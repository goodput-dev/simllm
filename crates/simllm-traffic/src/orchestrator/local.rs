//! Local process orchestration.

use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tokio::time::sleep;

use crate::config::AutoStartConfig;

/// Local process orchestrator (non-Docker)
pub struct LocalOrchestrator {
    config: AutoStartConfig,
    simllm_process: Option<Child>,
    gateway_process: Option<Child>,
}

impl LocalOrchestrator {
    /// Create a new local orchestrator
    pub fn new(config: AutoStartConfig) -> Self {
        Self {
            config,
            simllm_process: None,
            gateway_process: None,
        }
    }

    /// Start all services
    pub async fn start(&mut self) -> Result<(), OrchestratorError> {
        // 1. Start SimLLM
        tracing::info!("Starting SimLLM server...");
        self.simllm_process = Some(self.start_simllm()?);

        // 2. Wait for SimLLM to be healthy
        self.wait_for_simllm_healthy().await?;

        // 3. Start gateway (if configured)
        if self.config.litellm_config.is_some() {
            tracing::info!("Starting LiteLLM gateway...");
            self.gateway_process = Some(self.start_litellm()?);
            self.wait_for_gateway_healthy().await?;
        }

        Ok(())
    }

    fn start_simllm(&self) -> Result<Child, OrchestratorError> {
        let binary = self
            .config
            .simllm_binary
            .clone()
            .unwrap_or_else(|| "simllm".to_string());

        let child = Command::new(&binary)
            .arg("serve")
            .arg("--config")
            .arg(&self.config.simllm_config)
            .arg("--listen")
            .arg(format!("0.0.0.0:{}", self.config.ports.simllm))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| OrchestratorError::ProcessStart {
                process: "simllm".to_string(),
                error: e.to_string(),
            })?;

        Ok(child)
    }

    fn start_litellm(&self) -> Result<Child, OrchestratorError> {
        let config_path =
            self.config.litellm_config.as_ref().ok_or_else(|| {
                OrchestratorError::Config("LiteLLM config not specified".to_string())
            })?;

        let python = self.get_python_executable()?;

        let child = Command::new(&python)
            .arg("-m")
            .arg("litellm")
            .arg("--config")
            .arg(config_path)
            .arg("--port")
            .arg(self.config.ports.gateway.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| OrchestratorError::ProcessStart {
                process: "litellm".to_string(),
                error: e.to_string(),
            })?;

        Ok(child)
    }

    fn get_python_executable(&self) -> Result<String, OrchestratorError> {
        if let Some(ref venv) = self.config.python_venv {
            // Use venv python
            let python_path = if cfg!(windows) {
                format!("{}/Scripts/python.exe", venv)
            } else {
                format!("{}/bin/python", venv)
            };

            if !std::path::Path::new(&python_path).exists() {
                return Err(OrchestratorError::VenvNotFound(venv.clone()));
            }

            Ok(python_path)
        } else {
            // Use system python
            Ok("python3".to_string())
        }
    }

    async fn wait_for_simllm_healthy(&self) -> Result<(), OrchestratorError> {
        let url = format!("http://localhost:{}/health", self.config.ports.simllm);
        self.wait_for_health(&url, "SimLLM").await
    }

    async fn wait_for_gateway_healthy(&self) -> Result<(), OrchestratorError> {
        let url = format!(
            "http://localhost:{}/health/liveliness",
            self.config.ports.gateway
        );
        self.wait_for_health(&url, "Gateway").await
    }

    async fn wait_for_health(&self, url: &str, service: &str) -> Result<(), OrchestratorError> {
        let client = reqwest::Client::new();
        let max_retries = 30;
        let retry_interval = Duration::from_secs(1);

        for i in 0..max_retries {
            match client.get(url).timeout(Duration::from_secs(5)).send().await {
                Ok(resp) if resp.status().is_success() => {
                    tracing::info!("{} is healthy", service);
                    return Ok(());
                }
                _ => {
                    if i % 5 == 0 {
                        tracing::debug!(
                            "Waiting for {} to be healthy... ({}/{})",
                            service,
                            i,
                            max_retries
                        );
                    }
                    sleep(retry_interval).await;
                }
            }
        }

        Err(OrchestratorError::HealthTimeout(service.to_string()))
    }

    /// Stop all services
    pub async fn stop(&mut self) -> Result<(), OrchestratorError> {
        if let Some(ref mut process) = self.gateway_process {
            tracing::info!("Stopping LiteLLM gateway...");
            let _ = process.kill();
        }

        if let Some(ref mut process) = self.simllm_process {
            tracing::info!("Stopping SimLLM server...");
            let _ = process.kill();
        }

        Ok(())
    }

    /// Get gateway URL
    pub fn gateway_url(&self) -> String {
        if self.config.litellm_config.is_some() {
            format!("http://localhost:{}", self.config.ports.gateway)
        } else {
            format!("http://localhost:{}", self.config.ports.simllm)
        }
    }

    /// Get SimLLM URL
    pub fn simllm_url(&self) -> String {
        format!("http://localhost:{}", self.config.ports.simllm)
    }

    /// Get gateway PID
    pub fn gateway_pid(&self) -> Option<u32> {
        self.gateway_process.as_ref().map(|p| p.id())
    }

    /// Get SimLLM PID
    pub fn simllm_pid(&self) -> Option<u32> {
        self.simllm_process.as_ref().map(|p| p.id())
    }
}

impl Drop for LocalOrchestrator {
    fn drop(&mut self) {
        // Try to kill processes on drop
        if let Some(ref mut p) = self.gateway_process {
            let _ = p.kill();
        }
        if let Some(ref mut p) = self.simllm_process {
            let _ = p.kill();
        }
    }
}

/// Orchestrator errors
#[derive(Debug, thiserror::Error)]
pub enum OrchestratorError {
    #[error("Failed to start {process}: {error}")]
    ProcessStart { process: String, error: String },

    #[error("Python venv not found: {0}")]
    VenvNotFound(String),

    #[error("Service not healthy after timeout: {0}")]
    HealthTimeout(String),

    #[error("Configuration error: {0}")]
    Config(String),
}

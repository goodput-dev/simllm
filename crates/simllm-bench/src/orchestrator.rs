//! Docker Compose orchestration for SimLLM Bench
//!
//! Manages the lifecycle of SimLLM and gateway containers.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tempfile::TempDir;
use tokio::process::Command;

use crate::GatewayType;

/// Docker Compose orchestrator for benchmark environment
pub struct DockerOrchestrator {
    project_name: String,
    gateway: GatewayType,
    simllm_config: String,
    temp_dir: TempDir,
    gateway_port: u16,
    simllm_port: u16,
}

impl DockerOrchestrator {
    /// Create a new orchestrator
    pub fn new(
        project_name: String,
        gateway: GatewayType,
        simllm_config: String,
        simllm_port: u16,
        gateway_port: Option<u16>,
    ) -> anyhow::Result<Self> {
        let temp_dir = TempDir::new()?;

        let gateway_port = gateway_port.unwrap_or(match gateway {
            GatewayType::Litellm => 4000,
            GatewayType::Portkey => 8787,
        });

        Ok(Self {
            project_name,
            gateway,
            simllm_config,
            temp_dir,
            gateway_port,
            simllm_port,
        })
    }

    /// Start the Docker Compose environment
    pub async fn start(&self, pull: bool) -> anyhow::Result<()> {
        // Write configs to temp directory
        self.write_configs().await?;

        // Pull images if requested
        if pull {
            self.docker_compose(&["pull"]).await?;
        }

        // Start containers
        self.docker_compose(&["up", "-d", "--wait"]).await?;

        Ok(())
    }

    /// Wait for all services to be healthy
    pub async fn wait_for_healthy(&self) -> anyhow::Result<()> {
        let start = std::time::Instant::now();
        let timeout = Duration::from_secs(120);

        loop {
            if start.elapsed() > timeout {
                anyhow::bail!("Timeout waiting for services to be healthy");
            }

            // Check SimLLM health
            let simllm_healthy = self
                .check_health(&format!("http://localhost:{}/health", self.simllm_port))
                .await;

            // Check gateway health
            let gateway_health_url = match self.gateway {
                GatewayType::Litellm => {
                    format!("http://localhost:{}/health/liveliness", self.gateway_port)
                }
                GatewayType::Portkey => format!("http://localhost:{}/v1/health", self.gateway_port),
            };
            let gateway_healthy = self.check_health(&gateway_health_url).await;

            if simllm_healthy && gateway_healthy {
                tracing::info!("All services healthy");
                return Ok(());
            }

            tracing::debug!(
                simllm = simllm_healthy,
                gateway = gateway_healthy,
                "Waiting for services..."
            );

            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    /// Stop and remove containers
    pub async fn stop(&self) -> anyhow::Result<()> {
        self.docker_compose(&["down", "-v", "--remove-orphans"])
            .await?;
        Ok(())
    }

    /// Get the gateway URL for load testing
    pub fn gateway_url(&self) -> String {
        format!("http://localhost:{}", self.gateway_port)
    }

    /// Get the SimLLM artifacts URL
    pub fn simllm_artifacts_url(&self) -> String {
        format!("http://localhost:{}/artifacts", self.simllm_port)
    }

    /// Write configuration files to temp directory
    async fn write_configs(&self) -> anyhow::Result<()> {
        let temp_path = self.temp_dir.path();

        // Write SimLLM config
        let simllm_config_path = temp_path.join("simllm-config.yaml");
        tokio::fs::write(&simllm_config_path, &self.simllm_config).await?;

        // Write compose files
        self.write_compose_files(temp_path).await?;

        // Write LiteLLM config if needed
        if self.gateway == GatewayType::Litellm {
            let litellm_config = self.generate_litellm_config();
            let litellm_config_path = temp_path.join("litellm-config.yaml");
            tokio::fs::write(&litellm_config_path, litellm_config).await?;
        }

        Ok(())
    }

    /// Write Docker Compose files
    async fn write_compose_files(&self, temp_path: &Path) -> anyhow::Result<()> {
        // Base compose file
        let base_compose = self.generate_base_compose();
        tokio::fs::write(temp_path.join("compose.yaml"), base_compose).await?;

        // Gateway overlay
        let gateway_overlay = match self.gateway {
            GatewayType::Litellm => self.generate_litellm_compose(),
            GatewayType::Portkey => self.generate_portkey_compose(),
        };
        tokio::fs::write(temp_path.join("compose-gateway.yaml"), gateway_overlay).await?;

        Ok(())
    }

    /// Generate base compose file
    fn generate_base_compose(&self) -> String {
        let simllm_config_path = self.temp_dir.path().join("simllm-config.yaml");
        format!(
            r#"# Generated by simllm bench
services:
  simllm:
    image: {image}
    container_name: {project}-simllm
    ports:
      - "{simllm_port}:8080"
    volumes:
      - {config_path}:/etc/simllm/config.yaml:ro
    command: ["serve", "--config", "/etc/simllm/config.yaml"]
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 5s
      timeout: 3s
      retries: 10
      start_period: 10s
    networks:
      - bench-net
    restart: unless-stopped

networks:
  bench-net:
    driver: bridge
"#,
            image = simllm_image(),
            project = self.project_name,
            simllm_port = self.simllm_port,
            config_path = simllm_config_path.display(),
        )
    }

    /// Generate LiteLLM compose overlay
    fn generate_litellm_compose(&self) -> String {
        let litellm_config_path = self.temp_dir.path().join("litellm-config.yaml");
        format!(
            r#"# LiteLLM Gateway Overlay
services:
  gateway:
    image: ghcr.io/berriai/litellm:main-latest
    container_name: {project}-litellm
    ports:
      - "{gateway_port}:4000"
    volumes:
      - {config_path}:/app/config.yaml:ro
    environment:
      - LITELLM_MASTER_KEY=sk-simllm-bench-1234
      - LITELLM_LOG=INFO
    command: ["--config", "/app/config.yaml", "--port", "4000"]
    depends_on:
      simllm:
        condition: service_healthy
    healthcheck:
      # the LiteLLM image has python but no curl
      test: ["CMD", "python3", "-c", "import urllib.request; urllib.request.urlopen('http://localhost:4000/health/liveliness')"]
      interval: 5s
      timeout: 3s
      retries: 10
      start_period: 15s
    networks:
      - bench-net
    restart: unless-stopped
"#,
            project = self.project_name,
            gateway_port = self.gateway_port,
            config_path = litellm_config_path.display(),
        )
    }

    /// Generate Portkey compose overlay
    fn generate_portkey_compose(&self) -> String {
        format!(
            r#"# Portkey Gateway Overlay
services:
  gateway:
    image: portkeyai/gateway:latest
    container_name: {project}-portkey
    ports:
      - "{gateway_port}:8787"
    environment:
      - PORTKEY_LOG_LEVEL=info
    depends_on:
      simllm:
        condition: service_healthy
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8787/v1/health"]
      interval: 5s
      timeout: 3s
      retries: 10
      start_period: 15s
    networks:
      - bench-net
    restart: unless-stopped
"#,
            project = self.project_name,
            gateway_port = self.gateway_port,
        )
    }

    /// Generate LiteLLM configuration
    fn generate_litellm_config(&self) -> String {
        r#"# LiteLLM Configuration for SimLLM Bench
model_list:
  - model_name: gpt-4
    litellm_params:
      model: openai/gpt-4
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

  - model_name: gpt-4-turbo
    litellm_params:
      model: openai/gpt-4-turbo
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

  - model_name: gpt-4o-mini
    litellm_params:
      model: openai/gpt-4o-mini
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

  - model_name: claude-3-opus
    litellm_params:
      model: openai/claude-3-opus
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

  - model_name: claude-3-sonnet
    litellm_params:
      model: openai/claude-3-sonnet
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

litellm_settings:
  telemetry: false
  request_timeout: 120
  stream: true

general_settings:
  master_key: sk-simllm-bench-1234
"#
        .to_string()
    }

    /// Check if a health endpoint is responding
    async fn check_health(&self, url: &str) -> bool {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .ok();

        if let Some(client) = client {
            client
                .get(url)
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false)
        } else {
            false
        }
    }

    /// Run docker compose command
    async fn docker_compose(&self, args: &[&str]) -> anyhow::Result<()> {
        let temp_path = self.temp_dir.path();

        let mut cmd = Command::new("docker");
        cmd.arg("compose")
            .arg("-p")
            .arg(&self.project_name)
            .arg("-f")
            .arg(temp_path.join("compose.yaml"))
            .arg("-f")
            .arg(temp_path.join("compose-gateway.yaml"))
            .args(args)
            .current_dir(temp_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        tracing::debug!(cmd = ?cmd, "Running docker compose");

        let output = cmd.output().await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            anyhow::bail!(
                "Docker compose failed: {}\nstdout: {}\nstderr: {}",
                output.status,
                stdout,
                stderr
            );
        }

        Ok(())
    }
}

/// Container image for the simllm service: `SIMLLM_IMAGE`, or the published image.
fn simllm_image() -> String {
    std::env::var("SIMLLM_IMAGE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_SIMLLM_IMAGE.to_string())
}

/// Published multi-arch image, built by the release workflow.
pub const DEFAULT_SIMLLM_IMAGE: &str = "ghcr.io/goodput-dev/simllm:latest";

//! Docker Compose orchestration for SimLLM Bench
//!
//! Manages the lifecycle of SimLLM and gateway containers.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tempfile::TempDir;
use tokio::process::Command;

use crate::profiles::BENCH_MODELS;
use crate::GatewayType;

/// Master key LiteLLM is started with (a throwaway value for a local stack).
pub const LITELLM_MASTER_KEY: &str = "sk-simllm-bench-1234";

/// API key the gateways pass on to simllm (simllm ignores it).
pub const UPSTREAM_API_KEY: &str = "sk-simllm-fake-key";

/// simllm's OpenAI base URL as seen from the gateway container.
pub const SIMLLM_UPSTREAM: &str = "http://simllm:8080/v1";

/// Docker Compose orchestrator for benchmark environment
pub struct DockerOrchestrator {
    project_name: String,
    gateway: GatewayType,
    simllm_config: String,
    temp_dir: TempDir,
    gateway_port: u16,
    simllm_port: u16,
    /// Per-run master key for ultrallm (random; ultrallm refuses weak keys).
    ultrallm_master_key: String,
    /// Per-run JWT secret for ultrallm.
    ultrallm_jwt_secret: String,
}

/// 64 random hex characters (no words that ultrallm's weak-secret check
/// rejects can appear in hex).
fn random_hex() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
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

        let gateway_port = gateway_port.unwrap_or(gateway.default_port());

        Ok(Self {
            project_name,
            gateway,
            simllm_config,
            temp_dir,
            gateway_port,
            simllm_port,
            ultrallm_master_key: format!("sk-{}", random_hex()),
            ultrallm_jwt_secret: random_hex(),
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
            let gateway_health_url = format!(
                "http://localhost:{}{}",
                self.gateway_port,
                self.gateway.health_path()
            );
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

    /// Base URL of simllm on the host (serves `/health`, `/metrics` and
    /// `/artifacts/*`)
    pub fn simllm_url(&self) -> String {
        format!("http://localhost:{}", self.simllm_port)
    }

    /// Headers every load request carries: the gateway's auth, and for
    /// Portkey the routing headers that send the request to simllm.
    pub fn request_headers(&self) -> Vec<(String, String)> {
        let h = |k: &str, v: &str| (k.to_string(), v.to_string());
        match self.gateway {
            GatewayType::Litellm => {
                vec![h("Authorization", &format!("Bearer {LITELLM_MASTER_KEY}"))]
            }
            // Portkey's open-source gateway forwards the Authorization header
            // to the provider and picks the provider and upstream from these
            // headers (https://portkey.ai/docs/product/ai-gateway/universal-api).
            GatewayType::Portkey => vec![
                h("Authorization", &format!("Bearer {UPSTREAM_API_KEY}")),
                h("x-portkey-provider", "openai"),
                h("x-portkey-custom-host", SIMLLM_UPSTREAM),
            ],
            GatewayType::Ultrallm => vec![h(
                "Authorization",
                &format!("Bearer {}", self.ultrallm_master_key),
            )],
        }
    }

    /// Write configuration files to temp directory
    async fn write_configs(&self) -> anyhow::Result<()> {
        let temp_path = self.temp_dir.path();

        // Write SimLLM config
        let simllm_config_path = temp_path.join("simllm-config.yaml");
        tokio::fs::write(&simllm_config_path, &self.simllm_config).await?;

        // Write compose files
        self.write_compose_files(temp_path).await?;

        // Gateway config, if the gateway takes one
        match self.gateway {
            GatewayType::Litellm => {
                tokio::fs::write(
                    temp_path.join("litellm-config.yaml"),
                    generate_litellm_config(),
                )
                .await?;
            }
            GatewayType::Ultrallm => {
                tokio::fs::write(
                    temp_path.join("ultrallm-config.yaml"),
                    generate_ultrallm_config(),
                )
                .await?;
            }
            GatewayType::Portkey => {}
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
            GatewayType::Ultrallm => self.generate_ultrallm_compose(),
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
    image: {image}
    container_name: {project}-litellm
    ports:
      - "{gateway_port}:4000"
    volumes:
      - {config_path}:/app/config.yaml:ro
    environment:
      - LITELLM_MASTER_KEY={master_key}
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
            image = gateway_image(GatewayType::Litellm),
            project = self.project_name,
            gateway_port = self.gateway_port,
            config_path = litellm_config_path.display(),
            master_key = LITELLM_MASTER_KEY,
        )
    }

    /// Generate Portkey compose overlay
    fn generate_portkey_compose(&self) -> String {
        format!(
            r#"# Portkey Gateway Overlay
services:
  gateway:
    image: {image}
    container_name: {project}-portkey
    ports:
      - "{gateway_port}:8787"
    environment:
      - PORTKEY_LOG_LEVEL=info
      # Requests name simllm with x-portkey-custom-host; the gateway refuses
      # private addresses unless the host is trusted.
      - TRUSTED_CUSTOM_HOSTS=simllm
    depends_on:
      simllm:
        condition: service_healthy
    healthcheck:
      # the Portkey image has wget but no curl, and no health route ("/" answers)
      test: ["CMD", "wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8787/"]
      interval: 5s
      timeout: 3s
      retries: 10
      start_period: 15s
    networks:
      - bench-net
    restart: unless-stopped
"#,
            image = gateway_image(GatewayType::Portkey),
            project = self.project_name,
            gateway_port = self.gateway_port,
        )
    }

    /// Generate ultrallm compose overlay
    fn generate_ultrallm_compose(&self) -> String {
        let config_path = self.temp_dir.path().join("ultrallm-config.yaml");
        format!(
            r#"# ultrallm Gateway Overlay
services:
  gateway:
    image: {image}
    container_name: {project}-ultrallm
    ports:
      - "{gateway_port}:4000"
    volumes:
      - {config_path}:/etc/ultrallm/config.yaml:ro
    environment:
      - MASTER_KEY={master_key}
      - JWT_SECRET={jwt_secret}
      - HOST=0.0.0.0
      - PORT=4000
      - RUST_LOG=info
    command: ["server", "--config", "/etc/ultrallm/config.yaml"]
    depends_on:
      simllm:
        condition: service_healthy
    healthcheck:
      test: ["CMD", "curl", "-fs", "http://127.0.0.1:4000/health"]
      interval: 5s
      timeout: 3s
      retries: 10
      start_period: 10s
    networks:
      - bench-net
    restart: unless-stopped
"#,
            image = gateway_image(GatewayType::Ultrallm),
            project = self.project_name,
            gateway_port = self.gateway_port,
            config_path = config_path.display(),
            master_key = self.ultrallm_master_key,
            jwt_secret = self.ultrallm_jwt_secret,
        )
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

/// `model_list` entries routing every bench model to simllm (LiteLLM and
/// ultrallm read the same shape).
fn model_list() -> String {
    let mut out = String::from("model_list:\n");
    for model in BENCH_MODELS {
        out.push_str(&format!(
            "  - model_name: {model}\n    litellm_params:\n      model: openai/{model}\n      api_base: {SIMLLM_UPSTREAM}\n      api_key: {UPSTREAM_API_KEY}\n\n"
        ));
    }
    out
}

/// LiteLLM configuration: the bench models, routed to simllm.
pub fn generate_litellm_config() -> String {
    format!(
        "# LiteLLM Configuration for SimLLM Bench\n{}litellm_settings:\n  telemetry: false\n  request_timeout: 120\n  stream: true\n\ngeneral_settings:\n  master_key: {LITELLM_MASTER_KEY}\n",
        model_list()
    )
}

/// ultrallm configuration: the bench models, routed to simllm. The master
/// key comes from the `MASTER_KEY` environment variable (random per run).
pub fn generate_ultrallm_config() -> String {
    format!(
        "# ultrallm configuration for simllm bench\n{}general_settings:\n  master_key: ${{MASTER_KEY}}\n",
        model_list()
    )
}

/// Image for a gateway: `LITELLM_IMAGE`, `PORTKEY_IMAGE` or `ULTRALLM_IMAGE`,
/// else the default below.
pub fn gateway_image(gateway: GatewayType) -> String {
    let (var, default) = match gateway {
        GatewayType::Litellm => ("LITELLM_IMAGE", "ghcr.io/berriai/litellm:main-latest"),
        GatewayType::Portkey => ("PORTKEY_IMAGE", "portkeyai/gateway:latest"),
        GatewayType::Ultrallm => ("ULTRALLM_IMAGE", "ghcr.io/goodput-dev/ultrallm:latest"),
    };
    std::env::var(var)
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn orch(gateway: GatewayType) -> DockerOrchestrator {
        DockerOrchestrator::new("t".into(), gateway, String::new(), 18080, None).unwrap()
    }

    #[test]
    fn configs_route_every_bench_model_to_simllm() {
        for yaml in [generate_litellm_config(), generate_ultrallm_config()] {
            let v: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
            let list = v["model_list"].as_sequence().unwrap();
            let names: Vec<_> = list
                .iter()
                .map(|m| m["model_name"].as_str().unwrap())
                .collect();
            assert_eq!(names, BENCH_MODELS);
            for m in list {
                assert_eq!(m["litellm_params"]["api_base"], SIMLLM_UPSTREAM);
            }
        }
        assert!(generate_ultrallm_config().contains("master_key: ${MASTER_KEY}"));
    }

    #[test]
    fn portkey_requests_carry_routing_headers() {
        let headers = orch(GatewayType::Portkey).request_headers();
        let get = |k: &str| {
            headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("x-portkey-provider"), Some("openai"));
        assert_eq!(get("x-portkey-custom-host"), Some("http://simllm:8080/v1"));
        assert!(get("authorization").is_some());
        let compose = orch(GatewayType::Portkey).generate_portkey_compose();
        assert!(compose.contains("TRUSTED_CUSTOM_HOSTS=simllm"));
        assert!(
            compose.contains(r#"test: ["CMD", "wget""#),
            "the Portkey image has no curl"
        );
    }

    #[test]
    fn ultrallm_gets_a_strong_random_master_key() {
        let a = orch(GatewayType::Ultrallm);
        let b = orch(GatewayType::Ultrallm);
        assert_ne!(a.ultrallm_master_key, b.ultrallm_master_key);
        for key in [&a.ultrallm_master_key, &a.ultrallm_jwt_secret] {
            assert!(key.len() >= 32);
            for weak in ["dev", "test", "change", "secret", "insecure"] {
                assert!(!key.to_lowercase().contains(weak), "weak word {weak}");
            }
        }
        assert_eq!(
            a.request_headers(),
            vec![(
                "Authorization".to_string(),
                format!("Bearer {}", a.ultrallm_master_key)
            )]
        );
        let compose = a.generate_ultrallm_compose();
        assert!(compose.contains(&format!("MASTER_KEY={}", a.ultrallm_master_key)));
        assert!(compose.contains("\"server\", \"--config\""));
        assert_eq!(a.gateway_port, 4000);
        assert_eq!(GatewayType::Ultrallm.health_path(), "/health");
    }
}

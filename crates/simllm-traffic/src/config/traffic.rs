//! Traffic configuration types.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use crate::prompt::PromptConfig;
use crate::scenario::ScenarioConfig;
use crate::user::PersonaConfig;

/// Root configuration for traffic generation
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TrafficConfig {
    /// Global seed for reproducibility
    #[serde(default)]
    pub seed: Option<u64>,

    /// Target gateway configuration
    pub gateway: GatewayConfig,

    /// User personas to simulate
    pub personas: Vec<PersonaConfig>,

    /// Prompt configuration
    #[serde(default)]
    pub prompts: PromptConfig,

    /// Model selection strategy
    #[serde(default)]
    pub model_selection: ModelSelectionConfig,

    /// Optional scenario to run
    #[serde(default)]
    pub scenario: Option<ScenarioConfig>,

    /// Monitoring configuration
    #[serde(default)]
    pub monitoring: MonitoringConfig,

    /// Results configuration
    #[serde(default)]
    pub results: ResultsConfig,
}

impl TrafficConfig {
    /// Load configuration from a YAML file
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| ConfigError::ReadError(e.to_string()))?;
        let config: Self =
            serde_yaml::from_str(&content).map_err(|e| ConfigError::ParseError(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    /// Load configuration from a YAML string
    ///
    /// Also usable via `std::str::FromStr` (`"traffic.yaml".parse::<TrafficConfig>()`).
    fn from_yaml_str(content: &str) -> Result<Self, ConfigError> {
        let config: Self =
            serde_yaml::from_str(content).map_err(|e| ConfigError::ParseError(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    /// Get total concurrent users across all personas
    pub fn total_concurrent_users(&self) -> u32 {
        self.personas.iter().map(|p| p.concurrent_users).sum()
    }
}

impl std::str::FromStr for TrafficConfig {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_yaml_str(s)
    }
}

/// Gateway configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GatewayConfig {
    /// Gateway type
    pub gateway_type: GatewayType,

    /// Gateway URL (for existing gateway)
    #[serde(default)]
    pub url: Option<String>,

    /// API key for gateway authentication
    #[serde(default)]
    pub api_key: Option<String>,

    /// Auto-start configuration (for local orchestration)
    #[serde(default)]
    pub auto_start: Option<AutoStartConfig>,

    /// Health check configuration
    #[serde(default)]
    pub health_check: HealthCheckConfig,
}

impl GatewayConfig {
    /// Get the effective gateway URL
    pub fn effective_url(&self) -> String {
        if let Some(ref url) = self.url {
            url.clone()
        } else if let Some(ref auto_start) = self.auto_start {
            format!("http://localhost:{}", auto_start.ports.gateway)
        } else {
            "http://localhost:4000".to_string()
        }
    }
}

/// Gateway type enum
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum GatewayType {
    /// LiteLLM proxy gateway
    #[serde(rename = "litellm")]
    #[default]
    LiteLLM,
    /// ultrallm, Goodput's OpenAI-compatible gateway
    #[serde(rename = "ultrallm")]
    UltraLLM,
    /// Direct connection to SimLLM
    Direct,
    /// Custom gateway (user-provided URL)
    Custom,
}

/// Auto-start configuration for local orchestration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AutoStartConfig {
    /// SimLLM configuration file path
    pub simllm_config: String,

    /// LiteLLM configuration file path (for LiteLLM gateway)
    #[serde(default)]
    pub litellm_config: Option<String>,

    /// Python venv path for LiteLLM
    #[serde(default)]
    pub python_venv: Option<String>,

    /// SimLLM binary path (defaults to finding in PATH or cargo target)
    #[serde(default)]
    pub simllm_binary: Option<String>,

    /// Ports configuration
    #[serde(default)]
    pub ports: PortsConfig,
}

/// Ports configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PortsConfig {
    /// SimLLM server port
    #[serde(default = "default_simllm_port")]
    pub simllm: u16,

    /// Gateway port
    #[serde(default = "default_gateway_port")]
    pub gateway: u16,

    /// Prometheus metrics port
    #[serde(default = "default_metrics_port")]
    pub metrics: u16,
}

impl Default for PortsConfig {
    fn default() -> Self {
        Self {
            simllm: default_simllm_port(),
            gateway: default_gateway_port(),
            metrics: default_metrics_port(),
        }
    }
}

fn default_simllm_port() -> u16 {
    8080
}

fn default_gateway_port() -> u16 {
    4000
}

fn default_metrics_port() -> u16 {
    9091
}

/// Health check configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HealthCheckConfig {
    /// Health check interval in seconds
    #[serde(default = "default_health_interval")]
    pub interval_secs: u64,

    /// Health check timeout in seconds
    #[serde(default = "default_health_timeout")]
    pub timeout_secs: u64,

    /// Number of retries on startup
    #[serde(default = "default_health_retries")]
    pub retries: u32,
}

impl Default for HealthCheckConfig {
    fn default() -> Self {
        Self {
            interval_secs: default_health_interval(),
            timeout_secs: default_health_timeout(),
            retries: default_health_retries(),
        }
    }
}

fn default_health_interval() -> u64 {
    30
}

fn default_health_timeout() -> u64 {
    5
}

fn default_health_retries() -> u32 {
    30
}

/// Model selection configuration
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ModelSelectionConfig {
    /// Available models
    #[serde(default)]
    pub models: Vec<ModelConfig>,

    /// Selection strategy
    #[serde(default)]
    pub strategy: ModelStrategy,
}

/// Individual model configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelConfig {
    /// Model name as exposed to traffic generator
    pub name: String,

    /// Actual model name to send to gateway (if different)
    #[serde(default)]
    pub gateway_model: Option<String>,

    /// Model capabilities
    #[serde(default)]
    pub capabilities: ModelCapabilities,

    /// Weight for random selection
    #[serde(default = "default_weight")]
    pub weight: f64,
}

fn default_weight() -> f64 {
    1.0
}

/// Model capabilities
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ModelCapabilities {
    /// Supports function/tool calling
    #[serde(default)]
    pub supports_tools: bool,

    /// Supports vision/image input
    #[serde(default)]
    pub supports_vision: bool,

    /// Supports structured JSON output
    #[serde(default)]
    pub supports_structured_output: bool,

    /// Maximum context window tokens
    #[serde(default)]
    pub max_context_tokens: Option<u32>,

    /// Maximum output tokens
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
}

/// Model selection strategy
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelStrategy {
    /// Random selection based on weights
    #[default]
    Weighted,
    /// Round-robin across models
    RoundRobin,
    /// Route based on prompt category
    CategoryBased { routing: HashMap<String, String> },
    /// Route based on persona preferences
    PersonaBased,
}

/// Monitoring configuration
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct MonitoringConfig {
    /// Process metrics collection
    #[serde(default)]
    pub process_metrics: ProcessMetricsConfig,

    /// Prometheus export
    #[serde(default)]
    pub prometheus: PrometheusConfig,

    /// TUI dashboard
    #[serde(default)]
    pub tui: TuiConfig,
}

/// Process metrics configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProcessMetricsConfig {
    /// Enable process metrics collection
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Collection interval in seconds
    #[serde(default = "default_one")]
    pub interval_secs: u64,
}

impl Default for ProcessMetricsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: 1,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one() -> u64 {
    1
}

/// Prometheus configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PrometheusConfig {
    /// Enable Prometheus export
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Prometheus metrics port
    #[serde(default = "default_metrics_port")]
    pub port: u16,
}

impl Default for PrometheusConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: default_metrics_port(),
        }
    }
}

/// TUI configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TuiConfig {
    /// Enable TUI dashboard
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Refresh interval in milliseconds
    #[serde(default = "default_refresh_ms")]
    pub refresh_ms: u64,
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            refresh_ms: default_refresh_ms(),
        }
    }
}

fn default_refresh_ms() -> u64 {
    100
}

/// Results configuration
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ResultsConfig {
    /// Export path for results
    #[serde(default)]
    pub export_path: Option<String>,

    /// Export formats
    #[serde(default)]
    pub formats: Vec<ExportFormat>,
}

/// Export format
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Json,
    Csv,
}

/// Configuration errors
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(String),

    #[error("Failed to parse config: {0}")]
    ParseError(String),

    #[error("Validation error: {0}")]
    ValidationError(String),
}

/// Duration specification that supports both numeric and string formats
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum DurationSpec {
    /// Duration in seconds
    Seconds(u64),
    /// Duration as human-readable string (e.g., "5m", "1h")
    String(String),
}

impl DurationSpec {
    /// Convert to std::time::Duration
    pub fn to_duration(&self) -> Result<Duration, ConfigError> {
        match self {
            DurationSpec::Seconds(s) => Ok(Duration::from_secs(*s)),
            DurationSpec::String(s) => humantime::parse_duration(s).map_err(|e| {
                ConfigError::ValidationError(format!("Invalid duration '{}': {}", s, e))
            }),
        }
    }
}

impl Default for DurationSpec {
    fn default() -> Self {
        DurationSpec::Seconds(60)
    }
}

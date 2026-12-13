mod bot;
mod profile;
mod server;

pub use bot::*;
pub use profile::*;
pub use server::*;

use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse YAML: {0}")]
    ParseError(#[from] serde_yaml::Error),
    #[error("Validation error: {0}")]
    ValidationError(String),
}

/// Root configuration structure
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Config {
    pub server: ServerConfig,
    pub profiles: Vec<ProviderProfile>,
    pub bots: Vec<BotConfig>,
    #[serde(default)]
    pub observability: ObservabilityConfig,
    #[serde(default)]
    pub storage: StorageConfig,
}

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct ObservabilityConfig {
    pub otel: Option<OtelConfig>,
    pub prometheus: Option<PrometheusConfig>,
    /// OTLP GenAI trace emitter: one `gen_ai.*` span per simulated model call.
    #[serde(default)]
    pub genai_traces: Option<GenAiTracesConfig>,
}

/// Exports a span per simulated model call as OTLP/HTTP JSON.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct GenAiTracesConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Collector base URL, e.g. `http://localhost:4318` (`/v1/traces` is appended).
    pub endpoint: String,
    #[serde(default = "default_service_name")]
    pub service_name: String,
    /// Extra HTTP headers, e.g. an authorization header for the collector.
    #[serde(default)]
    pub headers: std::collections::BTreeMap<String, String>,
    #[serde(default = "default_flush_ms")]
    pub flush_interval_ms: u64,
}

fn default_true() -> bool {
    true
}

fn default_service_name() -> String {
    "simllm".into()
}

fn default_flush_ms() -> u64 {
    1000
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct OtelConfig {
    pub enabled: bool,
    pub endpoint: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct PrometheusConfig {
    pub enabled: bool,
    pub listen: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct StorageConfig {
    #[serde(default = "default_storage_path")]
    pub path: String,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            path: default_storage_path(),
        }
    }
}

fn default_storage_path() -> String {
    "./simllm_data".to_string()
}

/// Load and validate configuration from a YAML file
pub fn load_config(path: &Path) -> Result<Config, ConfigError> {
    let content = std::fs::read_to_string(path)?;
    let config: Config = serde_yaml::from_str(&content)?;
    validate_config(&config)?;
    Ok(config)
}

/// Validate configuration constraints
fn validate_config(config: &Config) -> Result<(), ConfigError> {
    // Validate bot weights sum to approximately 1.0
    let total_weight: f64 = config.bots.iter().map(|b| b.weight).sum();
    if (total_weight - 1.0).abs() > 0.01 {
        return Err(ConfigError::ValidationError(format!(
            "Bot weights must sum to 1.0, got {}",
            total_weight
        )));
    }

    // Validate each profile
    for profile in &config.profiles {
        profile.validate()?;
    }

    // Validate each bot
    for bot in &config.bots {
        bot.validate()?;
    }

    Ok(())
}

//! User persona configuration.

use serde::{Deserialize, Serialize};
use simllm_core::Distribution;

use crate::config::ConfigError;

/// User persona configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PersonaConfig {
    /// Unique persona name
    pub name: String,

    /// Weight for persona selection (should sum to ~1.0 across all personas)
    #[serde(default = "default_weight")]
    pub weight: f64,

    /// Concurrent user count for this persona
    pub concurrent_users: u32,

    /// Behavior profile
    pub behavior: BehaviorConfig,

    /// Preferred prompt categories
    #[serde(default)]
    pub prompt_categories: Vec<String>,

    /// Model preferences for this persona
    #[serde(default)]
    pub model_preferences: Option<ModelPreferences>,

    /// Session characteristics
    #[serde(default)]
    pub session: SessionConfig,
}

fn default_weight() -> f64 {
    1.0
}

impl PersonaConfig {
    /// Validate the persona configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.name.is_empty() {
            return Err(ConfigError::ValidationError(
                "Persona name cannot be empty".to_string(),
            ));
        }

        if self.weight < 0.0 {
            return Err(ConfigError::ValidationError(format!(
                "Persona '{}' has negative weight",
                self.name
            )));
        }

        if self.concurrent_users == 0 {
            return Err(ConfigError::ValidationError(format!(
                "Persona '{}' has zero concurrent users",
                self.name
            )));
        }

        self.behavior.validate(&self.name)?;
        self.session.validate(&self.name)?;

        Ok(())
    }
}

/// Behavior configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BehaviorConfig {
    /// Think time between requests
    pub think_time: ThinkTimeConfig,

    /// Probability of abandoning mid-stream (0.0 - 1.0)
    #[serde(default)]
    pub abandon_rate: f64,

    /// Retry behavior on errors
    #[serde(default)]
    pub retry: RetryBehavior,
}

impl BehaviorConfig {
    /// Validate behavior configuration
    pub fn validate(&self, persona_name: &str) -> Result<(), ConfigError> {
        if self.abandon_rate < 0.0 || self.abandon_rate > 1.0 {
            return Err(ConfigError::ValidationError(format!(
                "Persona '{}' has invalid abandon_rate (must be 0.0-1.0)",
                persona_name
            )));
        }

        self.think_time.validate(persona_name)?;
        Ok(())
    }
}

/// Think time configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ThinkTimeConfig {
    /// Fixed think time
    Fixed {
        /// Think time in seconds
        seconds: f64,
    },

    /// Distribution-based think time
    Distribution {
        /// Distribution to sample from
        dist: Distribution,
    },

    /// Adaptive based on response length
    Adaptive {
        /// Base think time in seconds
        base_seconds: f64,
        /// Additional seconds per token received
        per_token_seconds: f64,
        /// Maximum think time
        max_seconds: f64,
    },

    /// Realistic reading-then-thinking model
    ReadThenThink {
        /// Words per minute for reading the response
        reading_wpm: f64,
        /// Additional think time distribution after reading
        think_dist: Distribution,
    },
}

impl ThinkTimeConfig {
    /// Validate think time configuration
    pub fn validate(&self, persona_name: &str) -> Result<(), ConfigError> {
        match self {
            ThinkTimeConfig::Fixed { seconds } => {
                if *seconds < 0.0 {
                    return Err(ConfigError::ValidationError(format!(
                        "Persona '{}' has negative fixed think time",
                        persona_name
                    )));
                }
            }
            ThinkTimeConfig::Adaptive {
                base_seconds,
                per_token_seconds,
                max_seconds,
            } => {
                if *base_seconds < 0.0 || *per_token_seconds < 0.0 || *max_seconds < 0.0 {
                    return Err(ConfigError::ValidationError(format!(
                        "Persona '{}' has negative adaptive think time values",
                        persona_name
                    )));
                }
                if *max_seconds < *base_seconds {
                    return Err(ConfigError::ValidationError(format!(
                        "Persona '{}' adaptive max_seconds must be >= base_seconds",
                        persona_name
                    )));
                }
            }
            ThinkTimeConfig::ReadThenThink { reading_wpm, .. } => {
                if *reading_wpm <= 0.0 {
                    return Err(ConfigError::ValidationError(format!(
                        "Persona '{}' has non-positive reading_wpm",
                        persona_name
                    )));
                }
            }
            ThinkTimeConfig::Distribution { .. } => {
                // Distribution validation is handled by simllm-core
            }
        }
        Ok(())
    }
}

/// Retry behavior configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RetryBehavior {
    /// Maximum retry attempts
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,

    /// Backoff strategy
    #[serde(default)]
    pub backoff: BackoffStrategy,

    /// Retry on these status codes
    #[serde(default = "default_retry_codes")]
    pub retry_on: Vec<u16>,

    /// First delay of the exponential backoff in milliseconds (doubles per
    /// retry, capped at 30 s). Default 1000.
    #[serde(default)]
    pub backoff_base_ms: Option<u64>,
}

impl Default for RetryBehavior {
    fn default() -> Self {
        Self {
            max_retries: default_max_retries(),
            backoff: BackoffStrategy::default(),
            retry_on: default_retry_codes(),
            backoff_base_ms: None,
        }
    }
}

fn default_max_retries() -> u32 {
    3
}

fn default_retry_codes() -> Vec<u16> {
    vec![429, 500, 502, 503, 504]
}

/// Backoff strategy for retries
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackoffStrategy {
    /// Exponential backoff (default): `backoff_base_ms` (1 s), doubling
    #[default]
    Exponential,

    /// Linear backoff
    Linear {
        /// Increment per retry in seconds
        increment_secs: f64,
    },

    /// Fixed delay
    Fixed {
        /// Delay in seconds
        delay_secs: f64,
    },
}

/// Session configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SessionConfig {
    /// Number of turns per session
    #[serde(default = "default_turns")]
    pub turns: Distribution,

    /// Session timeout (seconds of inactivity)
    #[serde(default = "default_session_timeout")]
    pub timeout_secs: u64,

    /// Probability of starting a new session vs continuing
    #[serde(default)]
    pub new_session_probability: f64,

    /// Context carryover mode
    #[serde(default)]
    pub context_mode: ContextMode,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            turns: default_turns(),
            timeout_secs: default_session_timeout(),
            new_session_probability: 0.0,
            context_mode: ContextMode::default(),
        }
    }
}

fn default_turns() -> Distribution {
    Distribution::Negbin {
        mean: 3.0,
        dispersion: 0.5,
    }
}

fn default_session_timeout() -> u64 {
    1800 // 30 minutes
}

impl SessionConfig {
    /// Validate session configuration
    pub fn validate(&self, persona_name: &str) -> Result<(), ConfigError> {
        if self.new_session_probability < 0.0 || self.new_session_probability > 1.0 {
            return Err(ConfigError::ValidationError(format!(
                "Persona '{}' has invalid new_session_probability (must be 0.0-1.0)",
                persona_name
            )));
        }
        Ok(())
    }
}

/// Context carryover mode
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContextMode {
    /// Carry full conversation history
    #[default]
    Full,

    /// Sliding window of last N messages
    SlidingWindow {
        /// Number of messages to keep
        messages: usize,
    },

    /// Summarize older context (placeholder for future)
    Summarized {
        /// Number of recent messages to keep verbatim
        keep_recent: usize,
    },

    /// No context (each turn is independent)
    None,
}

/// Model preferences for a persona
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelPreferences {
    /// Preferred models with weights
    pub models: Vec<WeightedModel>,

    /// Fallback model if preferred unavailable
    #[serde(default)]
    pub fallback: Option<String>,
}

/// Weighted model preference
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WeightedModel {
    /// Model name
    pub model: String,
    /// Selection weight
    pub weight: f64,
}

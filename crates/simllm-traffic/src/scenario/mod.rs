//! Scenario system for traffic generation.

mod builtin;
mod plan;
mod runner;

pub use builtin::*;
pub use plan::*;
pub use runner::*;

use serde::{Deserialize, Serialize};

use crate::config::{ConfigError, DurationSpec};

/// Scenario configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ScenarioConfig {
    /// Scenario name (or built-in scenario reference)
    pub name: String,

    /// Total scenario duration
    pub duration: DurationSpec,

    /// Scenario phases
    #[serde(default)]
    pub phases: Vec<PhaseConfig>,

    /// Scheduled events during the scenario
    #[serde(default)]
    pub events: Vec<ScheduledEvent>,

    /// Warmup period before measurement
    #[serde(default)]
    pub warmup: Option<DurationSpec>,

    /// Cooldown period after main phase
    #[serde(default)]
    pub cooldown: Option<DurationSpec>,

    /// Upper bound on simulated users. Phases with a `target_rps` add users
    /// on demand (when every user is busy) up to this many; explicit
    /// `target_concurrency` values are capped by it as well.
    /// Default: the larger of 1000 and the largest user count the scenario
    /// or the personas ask for.
    #[serde(default)]
    pub max_users: Option<u32>,
}

impl ScenarioConfig {
    /// Validate the scenario configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Validate duration
        self.duration.to_duration()?;

        // Validate phases
        for phase in &self.phases {
            phase.duration.to_duration()?;
        }

        // Validate events
        for event in &self.events {
            event.at.to_duration()?;
        }

        if let Some(ref warmup) = self.warmup {
            warmup.to_duration()?;
        }

        if let Some(ref cooldown) = self.cooldown {
            cooldown.to_duration()?;
        }

        for phase in &self.phases {
            phase.validate()?;
        }

        for event in &self.events {
            if let Some(ref d) = event.duration {
                d.to_duration()?;
            }
            if let EventType::Spike { multiplier } = event.event {
                if !(multiplier.is_finite() && multiplier >= 0.0) {
                    return Err(ConfigError::ValidationError(format!(
                        "Scenario '{}': spike multiplier must be >= 0",
                        self.name
                    )));
                }
            }
        }

        if self.max_users == Some(0) {
            return Err(ConfigError::ValidationError(format!(
                "Scenario '{}': max_users must be > 0",
                self.name
            )));
        }

        Ok(())
    }
}

/// Phase configuration within a scenario
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PhaseConfig {
    /// Phase name
    pub name: String,

    /// Phase duration
    pub duration: DurationSpec,

    /// Target RPS for this phase. When set, new conversation turns start at
    /// this rate (open-loop pacing); when unset, load comes from the active
    /// users and their think times.
    #[serde(default)]
    pub target_rps: Option<f64>,

    /// Target concurrent users (absolute). With `target_rps` this caps how
    /// many users may serve the rate; without it, it is the number of
    /// active users.
    #[serde(default)]
    pub target_concurrency: Option<u32>,

    /// Target users relative to the personas' total `concurrent_users`
    /// (1.0 = as configured, 3.0 = three times as many). Same meaning as
    /// `target_concurrency`; set at most one of the two.
    #[serde(default)]
    pub load_factor: Option<f64>,

    /// Ramp configuration: reach this phase's targets from the previous
    /// phase's over `ramp.duration` instead of switching at once.
    #[serde(default)]
    pub ramp: Option<RampConfig>,
}

impl PhaseConfig {
    /// Validate the phase's targets
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(rps) = self.target_rps {
            if !(rps.is_finite() && rps >= 0.0) {
                return Err(ConfigError::ValidationError(format!(
                    "Phase '{}': target_rps must be >= 0",
                    self.name
                )));
            }
        }
        if let Some(f) = self.load_factor {
            if !(f.is_finite() && f >= 0.0) {
                return Err(ConfigError::ValidationError(format!(
                    "Phase '{}': load_factor must be >= 0",
                    self.name
                )));
            }
            if self.target_concurrency.is_some() {
                return Err(ConfigError::ValidationError(format!(
                    "Phase '{}': set target_concurrency or load_factor, not both",
                    self.name
                )));
            }
        }
        if let Some(ref ramp) = self.ramp {
            ramp.duration.to_duration()?;
            if let RampType::StepFunction { steps: 0 } = ramp.ramp_type {
                return Err(ConfigError::ValidationError(format!(
                    "Phase '{}': step_function ramp needs steps >= 1",
                    self.name
                )));
            }
        }
        Ok(())
    }
}

/// Ramp configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RampConfig {
    /// Ramp type
    pub ramp_type: RampType,

    /// Ramp duration
    pub duration: DurationSpec,
}

/// Ramp type
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RampType {
    Linear,
    Exponential,
    StepFunction { steps: u32 },
}

/// Scheduled event during a scenario
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ScheduledEvent {
    /// Event trigger time (from scenario start)
    pub at: DurationSpec,

    /// Event type
    pub event: EventType,

    /// Event duration (for sustained events)
    #[serde(default)]
    pub duration: Option<DurationSpec>,
}

/// Event types that can occur during a scenario
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventType {
    /// Traffic spike
    Spike { multiplier: f64 },

    /// Model becomes unavailable. Not applied by the generator: failures
    /// have to come from the server side (simllm fault profiles), so the
    /// generator only logs this event when it is due.
    ModelFailure { model: String, error_rate: f64 },

    /// Pause traffic
    Pause,

    /// Resume traffic
    Resume,
}

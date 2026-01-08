//! Scenario system for traffic generation.

mod builtin;
mod runner;

pub use builtin::*;
pub use runner::*;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

    /// Target RPS for this phase
    #[serde(default)]
    pub target_rps: Option<f64>,

    /// Target concurrent users
    #[serde(default)]
    pub target_concurrency: Option<u32>,

    /// Ramp configuration
    #[serde(default)]
    pub ramp: Option<RampConfig>,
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

    /// Model becomes unavailable
    ModelFailure { model: String, error_rate: f64 },

    /// Pause traffic
    Pause,

    /// Resume traffic
    Resume,
}

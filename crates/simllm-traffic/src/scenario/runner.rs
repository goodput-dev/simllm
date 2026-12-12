//! Scenario runner: a clock over a [`LoadPlan`].

use std::time::{Duration, Instant};

use super::{LoadPlan, LoadTarget, ScenarioConfig};
use crate::config::ConfigError;

/// Tracks a running scenario: elapsed time, current phase and load target.
pub struct ScenarioRunner {
    config: ScenarioConfig,
    plan: LoadPlan,
    started_at: Option<Instant>,
}

impl ScenarioRunner {
    /// Create a runner for `config` lasting `total`, for personas with
    /// `base_users` users in all.
    pub fn new(
        config: ScenarioConfig,
        total: Duration,
        base_users: u32,
    ) -> Result<Self, ConfigError> {
        let plan = LoadPlan::new(&config, total, base_users)?;
        Ok(Self {
            config,
            plan,
            started_at: None,
        })
    }

    /// The scenario
    pub fn config(&self) -> &ScenarioConfig {
        &self.config
    }

    /// The resolved load plan
    pub fn plan(&self) -> &LoadPlan {
        &self.plan
    }

    /// Get total duration
    pub fn total_duration(&self) -> Duration {
        self.plan.total()
    }

    /// Start the scenario clock
    pub fn start(&mut self) {
        self.started_at = Some(Instant::now());
    }

    /// Get elapsed time since start
    pub fn elapsed(&self) -> Duration {
        self.started_at
            .map(|s| s.elapsed())
            .unwrap_or(Duration::ZERO)
    }

    /// Check if scenario is complete
    pub fn is_complete(&self) -> bool {
        self.started_at.is_some() && self.elapsed() >= self.total_duration()
    }

    /// Load target now
    pub fn current_target(&self) -> LoadTarget {
        self.plan.at(self.elapsed())
    }

    /// Get current phase name
    pub fn current_phase(&self) -> String {
        self.current_target().phase
    }

    /// Get target RPS for the current phase (`None` = closed-loop users)
    pub fn current_target_rps(&self) -> Option<f64> {
        self.current_target().target_rps
    }
}

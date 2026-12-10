//! Scenario runner.

use std::time::{Duration, Instant};
use tokio::sync::watch;

use super::ScenarioConfig;

/// Scenario runner
pub struct ScenarioRunner {
    config: ScenarioConfig,
    started_at: Option<Instant>,
    current_phase_idx: usize,
    /// Kept alongside the coordinator's shutdown channel for API symmetry;
    /// shutdown is currently observed by the coordinator loop directly
    /// (see TrafficCoordinator::run_scenario).
    _shutdown_rx: watch::Receiver<bool>,
}

impl ScenarioRunner {
    /// Create a new scenario runner
    pub fn new(config: ScenarioConfig, shutdown_rx: watch::Receiver<bool>) -> Self {
        Self {
            config,
            started_at: None,
            current_phase_idx: 0,
            _shutdown_rx: shutdown_rx,
        }
    }

    /// Get total duration
    pub fn total_duration(&self) -> Duration {
        self.config
            .duration
            .to_duration()
            .unwrap_or(Duration::from_secs(60))
    }

    /// Get warmup duration
    pub fn warmup_duration(&self) -> Duration {
        self.config
            .warmup
            .as_ref()
            .and_then(|d| d.to_duration().ok())
            .unwrap_or(Duration::ZERO)
    }

    /// Get cooldown duration
    pub fn cooldown_duration(&self) -> Duration {
        self.config
            .cooldown
            .as_ref()
            .and_then(|d| d.to_duration().ok())
            .unwrap_or(Duration::ZERO)
    }

    /// Start the scenario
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
        let total = self.total_duration() + self.warmup_duration() + self.cooldown_duration();
        self.elapsed() >= total
    }

    /// Get current phase name
    pub fn current_phase(&self) -> &str {
        if self.elapsed() < self.warmup_duration() {
            "warmup"
        } else if self.elapsed() >= self.total_duration() + self.warmup_duration() {
            "cooldown"
        } else {
            self.config
                .phases
                .get(self.current_phase_idx)
                .map(|p| p.name.as_str())
                .unwrap_or("unknown")
        }
    }

    /// Get target RPS for current phase
    pub fn current_target_rps(&self) -> Option<f64> {
        if self.elapsed() < self.warmup_duration() {
            // Ramp up during warmup
            let progress = self.elapsed().as_secs_f64() / self.warmup_duration().as_secs_f64();
            let base_rps = self
                .config
                .phases
                .first()
                .and_then(|p| p.target_rps)
                .unwrap_or(10.0);
            Some(base_rps * progress)
        } else {
            self.config
                .phases
                .get(self.current_phase_idx)
                .and_then(|p| p.target_rps)
        }
    }

    /// Update phase based on elapsed time
    pub fn update(&mut self) {
        let elapsed = self.elapsed();
        let warmup = self.warmup_duration();

        if elapsed < warmup {
            return;
        }

        let mut phase_time = warmup;
        for (idx, phase) in self.config.phases.iter().enumerate() {
            let phase_duration = phase.duration.to_duration().unwrap_or(Duration::ZERO);
            if elapsed < phase_time + phase_duration {
                self.current_phase_idx = idx;
                return;
            }
            phase_time += phase_duration;
        }
    }
}

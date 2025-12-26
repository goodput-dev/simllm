//! TUI application state

use std::time::{Duration, Instant};

use crate::load_generator::RequestResult;
use crate::metrics_collector::SimLLMMetrics;
use crate::results::BenchmarkResults;
use crate::BenchConfig;

/// Application state for the TUI
pub struct App {
    /// Benchmark configuration
    pub config: BenchConfig,
    /// Aggregated results
    pub results: BenchmarkResults,
    /// Latest SimLLM metrics
    pub simllm_metrics: Option<SimLLMMetrics>,
    /// Whether the app should quit
    pub should_quit: bool,
    /// Whether the benchmark is paused
    pub paused: bool,
    /// Start time
    pub start_time: Instant,
    /// Elapsed duration
    pub elapsed: Duration,
    /// Current active requests
    pub active_requests: u32,
    /// Error history for display
    pub recent_errors: Vec<String>,
}

impl App {
    /// Create a new app state
    pub fn new(config: BenchConfig) -> Self {
        Self {
            config,
            results: BenchmarkResults::new(),
            simllm_metrics: None,
            should_quit: false,
            paused: false,
            start_time: Instant::now(),
            elapsed: Duration::ZERO,
            active_requests: 0,
            recent_errors: Vec::new(),
        }
    }

    /// Record a request result
    pub fn record_result(&mut self, result: &RequestResult) {
        self.results.record_result(result);

        // Track recent errors
        if !result.success {
            let error_msg = if let Some(code) = result.status_code {
                format!("HTTP {}", code)
            } else if let Some(ref error) = result.error {
                error.chars().take(50).collect()
            } else {
                "Unknown error".to_string()
            };

            self.recent_errors.push(error_msg);
            if self.recent_errors.len() > 10 {
                self.recent_errors.remove(0);
            }
        }
    }

    /// Update with new SimLLM metrics
    pub fn update_metrics(&mut self, metrics: SimLLMMetrics) {
        self.active_requests = metrics.active_requests;
        self.simllm_metrics = Some(metrics);
    }

    /// Called on each tick
    pub fn tick(&mut self) {
        if !self.paused {
            self.elapsed = self.start_time.elapsed();
        }
    }

    /// Check if benchmark is complete
    pub fn is_complete(&self) -> bool {
        self.elapsed >= self.config.duration
    }

    /// Get progress as percentage
    pub fn progress(&self) -> f64 {
        (self.elapsed.as_secs_f64() / self.config.duration.as_secs_f64() * 100.0).min(100.0)
    }

    /// Get formatted elapsed time
    pub fn elapsed_str(&self) -> String {
        let secs = self.elapsed.as_secs();
        let mins = secs / 60;
        let secs = secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }

    /// Get formatted duration
    pub fn duration_str(&self) -> String {
        let secs = self.config.duration.as_secs();
        let mins = secs / 60;
        let secs = secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }
}

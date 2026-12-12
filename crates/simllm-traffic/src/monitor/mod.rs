//! Process monitoring and metrics collection.

mod collector;
mod process;
pub mod prometheus;

pub use collector::*;
pub use process::*;

/// Where the scenario's load plan is now (published by the coordinator)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadStatus {
    /// Current segment: `warmup`, a phase name or `cooldown`
    pub phase: String,
    /// Paced arrival rate, `None` in closed-loop mode
    pub target_rps: Option<f64>,
    /// Users currently allowed to send
    pub active_users: u32,
    /// User cap of the current phase
    pub users_cap: u32,
    /// Traffic paused (scenario event or the TUI's `p` key)
    pub paused: bool,
}

/// Gateway response metrics (aggregated)
#[derive(Debug, Clone, Default)]
pub struct GatewayResponseMetrics {
    /// Total request count
    pub request_count: u64,

    /// Successful request count
    pub success_count: u64,

    /// Error count
    pub error_count: u64,

    /// Latency p50 (ms)
    pub latency_p50_ms: f64,

    /// Latency p95 (ms)
    pub latency_p95_ms: f64,

    /// Latency p99 (ms)
    pub latency_p99_ms: f64,

    /// TTFT p50 (ms)
    pub ttft_p50_ms: f64,

    /// TTFT p95 (ms)
    pub ttft_p95_ms: f64,

    /// Current RPS
    pub rps: f64,

    /// Tokens per second
    pub tokens_per_second: f64,
}

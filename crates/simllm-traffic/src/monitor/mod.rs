//! Process monitoring and metrics collection.

mod collector;
mod process;

pub use collector::*;
pub use process::*;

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

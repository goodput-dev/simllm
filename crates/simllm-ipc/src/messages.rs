use serde::{Deserialize, Serialize};

/// Messages sent from HTTP handlers to worker pool
#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum WorkerRequest {
    /// Generate a streaming response
    GenerateStream {
        request_id: String,
        profile_name: String,
        bot_type: String,
        input_tokens: u32,
        output_tokens: u32,
        current_rps: f64,
        seed: u64,
    },
    /// Generate a non-streaming response
    GenerateComplete {
        request_id: String,
        profile_name: String,
        bot_type: String,
        input_tokens: u32,
        output_tokens: u32,
        current_rps: f64,
        seed: u64,
    },
    /// Shutdown worker
    Shutdown,
}

/// Messages sent from workers back to HTTP handlers
#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum WorkerResponse {
    /// Token chunk for streaming
    TokenChunk {
        request_id: String,
        content: Option<String>,
        is_first: bool,
        is_final: bool,
        finish_reason: Option<String>,
    },
    /// Complete response for non-streaming
    Complete {
        request_id: String,
        content: String,
        ttft_ms: f64,
        itl_ms_avg: f64,
        total_tokens: u32,
    },
    /// Error occurred
    Error {
        request_id: String,
        error_type: WorkerErrorType,
        message: String,
    },
    /// Stream aborted mid-way
    StreamAborted {
        request_id: String,
        tokens_sent: u32,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum WorkerErrorType {
    RateLimit,
    ServerError,
    Timeout,
    Refusal,
    QualityDegraded,
}

/// Metrics aggregation messages
#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum MetricsMessage {
    /// Record a completed request
    RecordRequest {
        request_id: String,
        profile: String,
        bot_type: String,
        ttft_ms: f64,
        itl_ms_avg: f64,
        input_tokens: u32,
        output_tokens: u32,
        cost_usd: f64,
        error_code: Option<u16>,
        stream_aborted: bool,
        quality_degraded: bool,
    },
    /// Request current load stats
    GetLoadStats,
    /// Response with load stats
    LoadStats {
        current_rps: f64,
        queue_depth: u32,
        p50_latency_ms: f64,
        p99_latency_ms: f64,
    },
    /// Flush to persistent store
    Flush,
}

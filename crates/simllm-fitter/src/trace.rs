//! Trace data structures for production trace capture

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A single trace record from production
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceRecord {
    /// Unique request identifier
    #[serde(default)]
    pub request_id: String,

    /// Timestamp of the request
    pub timestamp: DateTime<Utc>,

    /// Model name used
    pub model: String,

    /// Time to first token in milliseconds
    #[serde(default)]
    pub ttft_ms: Option<f64>,

    /// Total request latency in milliseconds
    #[serde(default)]
    pub total_latency_ms: Option<f64>,

    /// Inter-token latency samples in milliseconds
    #[serde(default)]
    pub itl_samples_ms: Vec<f64>,

    /// Number of input tokens
    #[serde(default)]
    pub input_tokens: Option<u32>,

    /// Number of output tokens
    #[serde(default)]
    pub output_tokens: Option<u32>,

    /// HTTP status code
    #[serde(default)]
    pub status_code: Option<u16>,

    /// Error message if any
    #[serde(default)]
    pub error: Option<String>,

    /// Whether this was a streaming request
    #[serde(default)]
    pub stream: bool,
}

/// Collection of traces with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceDataset {
    /// The trace records
    pub traces: Vec<TraceRecord>,

    /// Metadata about the collection
    #[serde(default)]
    pub metadata: TraceMetadata,
}

/// Metadata about the trace collection
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TraceMetadata {
    /// Source of the traces (e.g., "production-gateway")
    #[serde(default)]
    pub source: String,

    /// Collection time period
    #[serde(default)]
    pub collection_period: Option<CollectionPeriod>,

    /// Total number of requests in the original dataset
    #[serde(default)]
    pub total_requests: u64,
}

/// Time period for trace collection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionPeriod {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl TraceRecord {
    /// Check if this trace represents a successful request
    pub fn is_success(&self) -> bool {
        self.status_code.map(|c| c == 200).unwrap_or(false) && self.error.is_none()
    }

    /// Check if this trace has valid latency data
    pub fn has_latency_data(&self) -> bool {
        self.ttft_ms.is_some() || !self.itl_samples_ms.is_empty()
    }

    /// Check if this trace has token count data
    pub fn has_token_data(&self) -> bool {
        self.output_tokens.is_some()
    }
}

impl TraceDataset {
    /// Create a new empty dataset
    pub fn new() -> Self {
        Self {
            traces: Vec::new(),
            metadata: TraceMetadata::default(),
        }
    }

    /// Filter traces by model name
    pub fn filter_by_model(&self, model: &str) -> Self {
        Self {
            traces: self
                .traces
                .iter()
                .filter(|t| t.model == model)
                .cloned()
                .collect(),
            metadata: self.metadata.clone(),
        }
    }

    /// Get only successful traces
    pub fn successful_traces(&self) -> Vec<&TraceRecord> {
        self.traces.iter().filter(|t| t.is_success()).collect()
    }

    /// Get all TTFT samples from successful traces
    pub fn ttft_samples(&self) -> Vec<f64> {
        self.traces
            .iter()
            .filter(|t| t.is_success())
            .filter_map(|t| t.ttft_ms)
            .filter(|&v| v > 0.0)
            .collect()
    }

    /// Get all ITL samples from successful traces
    pub fn itl_samples(&self) -> Vec<f64> {
        self.traces
            .iter()
            .filter(|t| t.is_success())
            .flat_map(|t| &t.itl_samples_ms)
            .filter(|&&v| v > 0.0)
            .copied()
            .collect()
    }

    /// Get all output token counts from successful traces
    pub fn output_token_samples(&self) -> Vec<u32> {
        self.traces
            .iter()
            .filter(|t| t.is_success())
            .filter_map(|t| t.output_tokens)
            .filter(|&v| v > 0)
            .collect()
    }

    /// Count errors by status code
    pub fn error_counts(&self) -> std::collections::HashMap<u16, usize> {
        let mut counts = std::collections::HashMap::new();
        for trace in &self.traces {
            if let Some(code) = trace.status_code {
                if code != 200 {
                    *counts.entry(code).or_insert(0) += 1;
                }
            }
        }
        counts
    }
}

impl Default for TraceDataset {
    fn default() -> Self {
        Self::new()
    }
}

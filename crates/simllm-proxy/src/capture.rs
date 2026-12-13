//! Trace capture and storage

use std::fs::File;
use std::io::Write;
use std::sync::Arc;

use chrono::Utc;
use parking_lot::RwLock;
use simllm_fitter::trace::{TraceDataset, TraceMetadata, TraceRecord};

use crate::config::TraceOutput;

/// Thread-safe trace collector
pub struct TraceCollector {
    traces: Arc<RwLock<Vec<TraceRecord>>>,
    output: TraceOutput,
}

impl TraceCollector {
    /// Create a new trace collector
    pub fn new(output: TraceOutput) -> Self {
        Self {
            traces: Arc::new(RwLock::new(Vec::new())),
            output,
        }
    }

    /// Record a trace
    pub fn record(&self, trace: TraceRecord) {
        match &self.output {
            TraceOutput::Memory | TraceOutput::File(_) => {
                self.traces.write().push(trace);
            }
            TraceOutput::None => {}
        }
    }

    /// Get all collected traces
    pub fn get_traces(&self) -> Vec<TraceRecord> {
        self.traces.read().clone()
    }

    /// Get trace count
    pub fn trace_count(&self) -> usize {
        self.traces.read().len()
    }

    /// Export traces to dataset
    pub fn to_dataset(&self) -> TraceDataset {
        let traces = self.traces.read().clone();
        TraceDataset {
            traces,
            metadata: TraceMetadata {
                source: "simllm-proxy".to_string(),
                collection_period: None,
                total_requests: self.trace_count() as u64,
            },
        }
    }

    /// Flush traces to file (if configured)
    pub fn flush(&self) -> Result<(), std::io::Error> {
        if let TraceOutput::File(path) = &self.output {
            let dataset = self.to_dataset();
            let json = serde_json::to_string_pretty(&dataset).map_err(std::io::Error::other)?;

            let mut file = File::create(path)?;
            file.write_all(json.as_bytes())?;

            tracing::info!("Flushed {} traces to {:?}", dataset.traces.len(), path);
        }
        Ok(())
    }

    /// Clear all traces
    pub fn clear(&self) {
        self.traces.write().clear();
    }
}

/// Builder for trace records
pub struct TraceBuilder {
    request_id: String,
    model: String,
    start_time: std::time::Instant,
    first_token_time: Option<std::time::Instant>,
    last_token_time: Option<std::time::Instant>,
    itl_samples: Vec<f64>,
    input_tokens: Option<u32>,
    output_tokens: u32,
    status_code: Option<u16>,
    error: Option<String>,
    is_streaming: bool,
}

impl TraceBuilder {
    /// Create a new trace builder
    pub fn new(request_id: String, model: String, is_streaming: bool) -> Self {
        Self {
            request_id,
            model,
            start_time: std::time::Instant::now(),
            first_token_time: None,
            last_token_time: None,
            itl_samples: Vec::new(),
            input_tokens: None,
            output_tokens: 0,
            status_code: None,
            error: None,
            is_streaming,
        }
    }

    /// Record first token received
    pub fn first_token(&mut self) {
        if self.first_token_time.is_none() {
            self.first_token_time = Some(std::time::Instant::now());
        }
    }

    /// Record a token received (for ITL calculation)
    pub fn token_received(&mut self) {
        let now = std::time::Instant::now();

        if self.first_token_time.is_none() {
            self.first_token_time = Some(now);
        } else if let Some(last) = self.last_token_time {
            let itl = now.duration_since(last).as_secs_f64() * 1000.0;
            self.itl_samples.push(itl);
        }

        self.last_token_time = Some(now);
        self.output_tokens += 1;
    }

    /// Set input tokens
    pub fn set_input_tokens(&mut self, tokens: u32) {
        self.input_tokens = Some(tokens);
    }

    /// Set the output token count (from a usage block), replacing the count
    /// of streamed chunks
    pub fn set_output_tokens(&mut self, tokens: u32) {
        self.output_tokens = tokens;
    }

    /// Set status code
    pub fn set_status_code(&mut self, code: u16) {
        self.status_code = Some(code);
    }

    /// Set error
    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    /// Build the final trace record
    pub fn build(self) -> TraceRecord {
        let total_latency_ms = self.start_time.elapsed().as_secs_f64() * 1000.0;

        let ttft_ms = self
            .first_token_time
            .map(|t| t.duration_since(self.start_time).as_secs_f64() * 1000.0);

        TraceRecord {
            request_id: self.request_id,
            timestamp: Utc::now(),
            model: self.model,
            ttft_ms,
            total_latency_ms: Some(total_latency_ms),
            itl_samples_ms: self.itl_samples,
            input_tokens: self.input_tokens,
            output_tokens: Some(self.output_tokens),
            status_code: self.status_code,
            error: self.error,
            stream: self.is_streaming,
        }
    }
}

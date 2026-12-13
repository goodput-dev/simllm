//! Proxy configuration

use std::path::PathBuf;

/// Configuration for the capture proxy
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// Address to listen on (e.g., "0.0.0.0:8080")
    pub listen: String,

    /// Upstream LLM API URL (e.g., "https://api.openai.com")
    pub upstream_url: String,

    /// Where to write captured traces
    pub trace_output: TraceOutput,

    /// Whether to capture streaming responses
    pub capture_streaming: bool,

    /// API key to pass to upstream (if any)
    pub api_key: Option<String>,

    /// Append every request/response exchange to this JSON Lines file, for
    /// `simllm serve --replay`
    pub record: Option<PathBuf>,
}

/// Where to output captured traces
#[derive(Debug, Clone)]
pub enum TraceOutput {
    /// Write to a JSON file
    File(PathBuf),

    /// Keep in memory (for live fitting)
    Memory,

    /// Don't capture (passthrough only)
    None,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:8080".to_string(),
            upstream_url: "https://api.openai.com".to_string(),
            trace_output: TraceOutput::Memory,
            capture_streaming: true,
            api_key: None,
            record: None,
        }
    }
}

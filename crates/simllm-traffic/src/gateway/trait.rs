//! Gateway trait definition.

use async_trait::async_trait;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::time::Instant;

use crate::user::ChatMessage;

/// Gateway abstraction for LLM routing
#[async_trait]
pub trait Gateway: Send + Sync {
    /// Send a chat completion request (non-streaming)
    async fn chat_completion(&self, request: ChatRequest) -> Result<GatewayResponse, GatewayError>;

    /// Send a streaming chat completion request
    async fn chat_completion_stream(
        &self,
        request: ChatRequest,
    ) -> Result<GatewayStreamResponse, GatewayError>;

    /// Check gateway health
    async fn health_check(&self) -> Result<HealthStatus, GatewayError>;

    /// List available models
    async fn list_models(&self) -> Result<Vec<String>, GatewayError>;

    /// Get gateway type identifier
    fn gateway_type(&self) -> &str;

    /// Get gateway URL
    fn url(&self) -> &str;
}

/// Chat request to send to gateway
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Model to use
    pub model: String,

    /// Messages in the conversation
    pub messages: Vec<ChatMessage>,

    /// Whether to stream the response
    #[serde(default)]
    pub stream: bool,

    /// Maximum tokens to generate
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,

    /// Temperature for sampling
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,

    /// Additional parameters
    #[serde(flatten)]
    pub extra: std::collections::HashMap<String, serde_json::Value>,
}

impl ChatRequest {
    /// Create a new chat request
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            stream: false,
            max_tokens: None,
            temperature: None,
            extra: std::collections::HashMap::new(),
        }
    }

    /// Set streaming mode
    pub fn with_stream(mut self, stream: bool) -> Self {
        self.stream = stream;
        self
    }

    /// Set max tokens
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// Set temperature
    pub fn with_temperature(mut self, temperature: f64) -> Self {
        self.temperature = Some(temperature);
        self
    }
}

/// Gateway response for non-streaming requests
#[derive(Debug, Clone)]
pub struct GatewayResponse {
    /// The completion response
    pub content: String,

    /// Model that was used
    pub model_used: String,

    /// Total latency in milliseconds
    pub latency_ms: f64,

    /// Token usage
    pub usage: Option<TokenUsage>,

    /// Finish reason
    pub finish_reason: Option<String>,
}

/// Token usage information
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Input/prompt tokens
    pub prompt_tokens: u32,

    /// Output/completion tokens
    pub completion_tokens: u32,

    /// Total tokens
    pub total_tokens: u32,
}

/// Streaming response wrapper
pub struct GatewayStreamResponse {
    /// The stream of chunks
    pub stream: Pin<Box<dyn Stream<Item = Result<StreamChunk, GatewayError>> + Send>>,

    /// Model that was used
    pub model_used: String,

    /// Request start time (for TTFT calculation)
    pub started_at: Instant,
}

/// A chunk in the streaming response
#[derive(Debug, Clone)]
pub struct StreamChunk {
    /// Content delta (if any)
    pub content: Option<String>,

    /// Whether this is the first chunk (for TTFT)
    pub is_first: bool,

    /// Whether this is the final chunk
    pub is_final: bool,

    /// Finish reason (on final chunk)
    pub finish_reason: Option<String>,
}

/// Health status
#[derive(Debug, Clone)]
pub struct HealthStatus {
    /// Whether the gateway is healthy
    pub healthy: bool,

    /// Health check latency in milliseconds
    pub latency_ms: f64,

    /// Additional details
    pub details: Option<String>,
}

/// Gateway errors
#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("HTTP error: {status} - {message}")]
    Http { status: u16, message: String },

    #[error("Connection error: {0}")]
    Connection(String),

    #[error("Timeout")]
    Timeout,

    #[error("Rate limited")]
    RateLimited,

    #[error("Model not found: {0}")]
    ModelNotFound(String),

    #[error("Stream error: {0}")]
    Stream(String),

    #[error("Parse error: {0}")]
    Parse(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl GatewayError {
    /// Check if this error is retryable
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            GatewayError::Timeout
                | GatewayError::RateLimited
                | GatewayError::Http {
                    status: 500..=599,
                    ..
                }
        )
    }

    /// Get HTTP status code if applicable
    pub fn status_code(&self) -> Option<u16> {
        match self {
            GatewayError::Http { status, .. } => Some(*status),
            GatewayError::RateLimited => Some(429),
            GatewayError::Timeout => Some(504),
            _ => None,
        }
    }
}

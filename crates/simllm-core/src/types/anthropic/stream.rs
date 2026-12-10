use serde::{Deserialize, Serialize};

/// SSE event types for Claude streaming
///
/// Claude uses a different streaming format than OpenAI:
/// - Named event types via the `event:` field
/// - Explicit block management (start/delta/stop)
/// - Sequence: `message_start` -> `content_block_start` -> `content_block_delta*` ->
///   `content_block_stop` -> `message_delta` -> `message_stop`
///
/// Message start event - sent at the beginning of the stream
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStartEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub message: MessageStart,
}

/// Message metadata at stream start
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStart {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub role: String,
    pub content: Vec<()>, // Empty at start
    pub model: String,
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
    pub usage: MessageStartUsage,
}

/// Usage at message start (only input tokens known)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStartUsage {
    pub input_tokens: u32,
    pub output_tokens: u32, // Always 0 at start
}

/// Content block start event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentBlockStartEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub index: u32,
    pub content_block: ContentBlockInfo,
}

/// Content block info at start
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentBlockInfo {
    #[serde(rename = "type")]
    pub type_: String,
    pub text: String, // Empty at start
}

/// Content block delta event - contains the actual text
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentBlockDeltaEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub index: u32,
    pub delta: TextDelta,
}

/// Text delta content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextDelta {
    #[serde(rename = "type")]
    pub type_: String,
    pub text: String,
}

/// Content block stop event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentBlockStopEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub index: u32,
}

/// Message delta event - sent before message_stop with final info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDeltaEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub delta: MessageDelta,
    pub usage: DeltaUsage,
}

/// Message delta with stop reason
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDelta {
    pub stop_reason: String,
    pub stop_sequence: Option<String>,
}

/// Usage in message delta (output tokens)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeltaUsage {
    pub output_tokens: u32,
}

/// Message stop event - final event in stream
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStopEvent {
    #[serde(rename = "type")]
    pub type_: String,
}

/// Ping event - sent periodically to keep connection alive
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PingEvent {
    #[serde(rename = "type")]
    pub type_: String,
}

/// Error event for streaming errors
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamErrorEvent {
    #[serde(rename = "type")]
    pub type_: String,
    pub error: StreamError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamError {
    #[serde(rename = "type")]
    pub error_type: String,
    pub message: String,
}

// Helper constructors

impl MessageStartEvent {
    pub fn new(request_id: &str, model: &str, input_tokens: u32) -> Self {
        Self {
            type_: "message_start".to_string(),
            message: MessageStart {
                id: format!("msg_{}", request_id),
                type_: "message".to_string(),
                role: "assistant".to_string(),
                content: vec![],
                model: model.to_string(),
                stop_reason: None,
                stop_sequence: None,
                usage: MessageStartUsage {
                    input_tokens,
                    output_tokens: 0,
                },
            },
        }
    }
}

impl ContentBlockStartEvent {
    pub fn new(index: u32) -> Self {
        Self {
            type_: "content_block_start".to_string(),
            index,
            content_block: ContentBlockInfo {
                type_: "text".to_string(),
                text: String::new(),
            },
        }
    }
}

impl ContentBlockDeltaEvent {
    pub fn new(index: u32, text: String) -> Self {
        Self {
            type_: "content_block_delta".to_string(),
            index,
            delta: TextDelta {
                type_: "text_delta".to_string(),
                text,
            },
        }
    }
}

impl ContentBlockStopEvent {
    pub fn new(index: u32) -> Self {
        Self {
            type_: "content_block_stop".to_string(),
            index,
        }
    }
}

impl MessageDeltaEvent {
    pub fn new(stop_reason: String, output_tokens: u32) -> Self {
        Self {
            type_: "message_delta".to_string(),
            delta: MessageDelta {
                stop_reason,
                stop_sequence: None,
            },
            usage: DeltaUsage { output_tokens },
        }
    }
}

impl MessageStopEvent {
    pub fn new() -> Self {
        Self {
            type_: "message_stop".to_string(),
        }
    }
}

impl Default for MessageStopEvent {
    fn default() -> Self {
        Self::new()
    }
}

impl PingEvent {
    pub fn new() -> Self {
        Self {
            type_: "ping".to_string(),
        }
    }
}

impl Default for PingEvent {
    fn default() -> Self {
        Self::new()
    }
}

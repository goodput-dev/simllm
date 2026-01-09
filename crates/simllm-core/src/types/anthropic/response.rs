use serde::{Deserialize, Serialize};
use super::request::ContentBlock;

/// Anthropic Messages API response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagesResponse {
    /// Unique message ID
    pub id: String,

    /// Object type (always "message")
    #[serde(rename = "type")]
    pub type_: String,

    /// Role (always "assistant")
    pub role: String,

    /// Response content blocks
    pub content: Vec<ContentBlock>,

    /// Model that generated the response
    pub model: String,

    /// Reason the model stopped generating
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,

    /// Stop sequence that triggered completion (if any)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_sequence: Option<String>,

    /// Token usage information
    pub usage: AnthropicUsage,
}

/// Token usage information for Anthropic
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicUsage {
    /// Number of input tokens
    pub input_tokens: u32,

    /// Number of output tokens
    pub output_tokens: u32,
}

/// Anthropic error response format
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicErrorResponse {
    #[serde(rename = "type")]
    pub type_: String,
    pub error: AnthropicErrorDetail,
}

/// Error detail for Anthropic errors
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicErrorDetail {
    #[serde(rename = "type")]
    pub error_type: String,
    pub message: String,
}

impl MessagesResponse {
    /// Create a new text response
    pub fn new_text(
        request_id: String,
        model: String,
        content: String,
        input_tokens: u32,
        output_tokens: u32,
    ) -> Self {
        Self {
            id: format!("msg_{}", request_id),
            type_: "message".to_string(),
            role: "assistant".to_string(),
            content: vec![ContentBlock::Text { text: content }],
            model,
            stop_reason: Some("end_turn".to_string()),
            stop_sequence: None,
            usage: AnthropicUsage {
                input_tokens,
                output_tokens,
            },
        }
    }

    /// Create a response that was stopped due to max tokens
    pub fn new_max_tokens(
        request_id: String,
        model: String,
        content: String,
        input_tokens: u32,
        output_tokens: u32,
    ) -> Self {
        Self {
            id: format!("msg_{}", request_id),
            type_: "message".to_string(),
            role: "assistant".to_string(),
            content: vec![ContentBlock::Text { text: content }],
            model,
            stop_reason: Some("max_tokens".to_string()),
            stop_sequence: None,
            usage: AnthropicUsage {
                input_tokens,
                output_tokens,
            },
        }
    }

    /// Create a response with a tool use
    pub fn new_tool_use(
        request_id: String,
        model: String,
        tool_id: String,
        tool_name: String,
        tool_input: serde_json::Value,
        input_tokens: u32,
        output_tokens: u32,
    ) -> Self {
        Self {
            id: format!("msg_{}", request_id),
            type_: "message".to_string(),
            role: "assistant".to_string(),
            content: vec![ContentBlock::ToolUse {
                id: tool_id,
                name: tool_name,
                input: tool_input,
            }],
            model,
            stop_reason: Some("tool_use".to_string()),
            stop_sequence: None,
            usage: AnthropicUsage {
                input_tokens,
                output_tokens,
            },
        }
    }
}

impl AnthropicErrorResponse {
    /// Create a rate limit error
    pub fn rate_limit() -> Self {
        Self {
            type_: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: "rate_limit_error".to_string(),
                message: "Rate limit exceeded. Please retry after a brief wait.".to_string(),
            },
        }
    }

    /// Create an API error (server error)
    pub fn api_error() -> Self {
        Self {
            type_: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: "api_error".to_string(),
                message: "An internal server error occurred.".to_string(),
            },
        }
    }

    /// Create an overloaded error (503)
    pub fn overloaded() -> Self {
        Self {
            type_: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: "overloaded_error".to_string(),
                message: "The API is temporarily overloaded. Please try again later.".to_string(),
            },
        }
    }

    /// Create an invalid request error
    pub fn invalid_request(message: String) -> Self {
        Self {
            type_: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: "invalid_request_error".to_string(),
                message,
            },
        }
    }

    /// Create an authentication error
    pub fn authentication_error() -> Self {
        Self {
            type_: "error".to_string(),
            error: AnthropicErrorDetail {
                error_type: "authentication_error".to_string(),
                message: "Invalid API key provided.".to_string(),
            },
        }
    }
}

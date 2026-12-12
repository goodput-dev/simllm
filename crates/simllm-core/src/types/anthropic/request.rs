use serde::{Deserialize, Serialize};

/// Anthropic Messages API request
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MessagesRequest {
    /// The model to use (e.g., "claude-3-opus-20240229")
    pub model: String,

    /// The messages in the conversation
    pub messages: Vec<AnthropicMessage>,

    /// Maximum number of tokens to generate (required in Claude API)
    pub max_tokens: u32,

    /// System prompt (separate from messages in Claude API): a string or an
    /// array of text blocks, as the Messages API accepts both
    #[serde(default)]
    pub system: Option<AnthropicContent>,

    /// Whether to stream the response
    #[serde(default)]
    pub stream: Option<bool>,

    /// Sampling temperature (0.0 to 1.0)
    #[serde(default)]
    pub temperature: Option<f64>,

    /// Nucleus sampling parameter
    #[serde(default)]
    pub top_p: Option<f64>,

    /// Top-k sampling parameter
    #[serde(default)]
    pub top_k: Option<u32>,

    /// Custom stop sequences
    #[serde(default)]
    pub stop_sequences: Option<Vec<String>>,

    /// Request metadata
    #[serde(default)]
    pub metadata: Option<RequestMetadata>,

    /// Tools available to the model
    #[serde(default)]
    pub tools: Option<Vec<AnthropicTool>>,

    /// Tool choice configuration
    #[serde(default)]
    pub tool_choice: Option<AnthropicToolChoice>,
}

/// Message in the conversation
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnthropicMessage {
    /// Role: "user" or "assistant"
    pub role: String,

    /// Message content (string or array of content blocks)
    pub content: AnthropicContent,
}

/// Message content can be a simple string or array of content blocks
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum AnthropicContent {
    /// Simple text content
    Text(String),
    /// Array of content blocks
    Blocks(Vec<ContentBlock>),
}

impl AnthropicContent {
    /// Get the text content if this is a simple text message
    pub fn as_text(&self) -> Option<&str> {
        match self {
            AnthropicContent::Text(s) => Some(s),
            AnthropicContent::Blocks(blocks) => blocks.iter().find_map(|b| {
                if let ContentBlock::Text { text } = b {
                    Some(text.as_str())
                } else {
                    None
                }
            }),
        }
    }

    /// Get total text length for token estimation
    pub fn text_len(&self) -> usize {
        match self {
            AnthropicContent::Text(s) => s.len(),
            AnthropicContent::Blocks(blocks) => blocks
                .iter()
                .map(|b| match b {
                    ContentBlock::Text { text } => text.len(),
                    ContentBlock::Image { .. } => 1000, // Approximate token cost for images
                    ContentBlock::ToolUse { input, .. } => input.to_string().len(),
                    ContentBlock::ToolResult { content, .. } => content.len(),
                })
                .sum(),
        }
    }
}

/// Content block types
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Text content
    Text { text: String },

    /// Image content
    Image { source: ImageSource },

    /// Tool use (function call)
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// Tool result (response to tool use)
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(default)]
        is_error: Option<bool>,
    },
}

/// Image source for image content blocks
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ImageSource {
    /// Type: "base64" or "url"
    #[serde(rename = "type")]
    pub source_type: String,

    /// Media type (e.g., "image/jpeg")
    pub media_type: String,

    /// Base64-encoded data or URL
    pub data: String,
}

/// Request metadata
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RequestMetadata {
    /// User ID for abuse detection
    #[serde(default)]
    pub user_id: Option<String>,
}

/// Tool definition for Claude
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AnthropicTool {
    /// Tool name
    pub name: String,

    /// Tool description
    #[serde(default)]
    pub description: Option<String>,

    /// Input schema (JSON Schema)
    pub input_schema: serde_json::Value,
}

/// Tool choice configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum AnthropicToolChoice {
    /// Simple mode: "auto" or "any"
    Mode {
        #[serde(rename = "type")]
        choice_type: String,
    },

    /// Specific tool
    Tool {
        #[serde(rename = "type")]
        choice_type: String,
        name: String,
    },
}

impl MessagesRequest {
    /// Estimate input token count (simplified)
    pub fn estimate_input_tokens(&self) -> u32 {
        let mut tokens = 0u32;

        // System prompt tokens
        if let Some(system) = &self.system {
            tokens += (system.text_len() / 4) as u32;
        }

        // Message tokens
        for msg in &self.messages {
            tokens += (msg.content.text_len() / 4) as u32;
            tokens += 4; // Role and structure overhead
        }

        // Tools overhead
        if let Some(tools) = &self.tools {
            for tool in tools {
                tokens += (tool.name.len() / 4) as u32;
                if let Some(desc) = &tool.description {
                    tokens += (desc.len() / 4) as u32;
                }
                tokens += (tool.input_schema.to_string().len() / 4) as u32;
            }
        }

        tokens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_accepts_string_and_blocks() {
        let s: MessagesRequest = serde_json::from_str(
            r#"{"model":"m","max_tokens":5,"system":"be brief",
                "messages":[{"role":"user","content":"hi"}]}"#,
        )
        .unwrap();
        assert_eq!(s.system.unwrap().text_len(), 8);

        let b: MessagesRequest = serde_json::from_str(
            r#"{"model":"m","max_tokens":5,
                "system":[{"type":"text","text":"be brief","cache_control":{"type":"ephemeral"}}],
                "messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}"#,
        )
        .unwrap();
        assert_eq!(b.system.unwrap().text_len(), 8);
    }
}

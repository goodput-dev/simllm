//! Prompt category and template types.

use serde::{Deserialize, Serialize};
use simllm_core::Distribution;

use crate::user::ChatMessage;

/// Prompt category definition
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PromptCategory {
    /// Category name (e.g., "coding", "writing", "qa")
    pub name: String,

    /// Description of this category
    #[serde(default)]
    pub description: Option<String>,

    /// Prompts in this category
    pub prompts: Vec<PromptTemplate>,

    /// Default parameters for this category
    #[serde(default)]
    pub defaults: PromptDefaults,
}

/// Prompt template definition
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PromptTemplate {
    /// Template ID for reference
    pub id: String,

    /// System message (if any)
    #[serde(default)]
    pub system: Option<String>,

    /// User message template (supports {placeholders})
    pub user: String,

    /// Variables that can be substituted
    #[serde(default)]
    pub variables: Vec<VariableDefinition>,

    /// Expected output length range
    #[serde(default)]
    pub expected_output_tokens: Option<Distribution>,

    /// Multi-turn follow-ups
    #[serde(default)]
    pub follow_ups: Vec<FollowUpTemplate>,

    /// Weight for selection within category
    #[serde(default = "default_weight")]
    pub weight: f64,
}

fn default_weight() -> f64 {
    1.0
}

/// Variable definition for template substitution
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VariableDefinition {
    /// Variable name (used in template as {name})
    pub name: String,

    /// Possible values
    pub values: VariableValues,
}

/// Variable value sources
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum VariableValues {
    /// List of literal values
    List(Vec<String>),

    /// File containing values (one per line)
    File {
        path: String,
    },
}

/// Follow-up template for multi-turn conversations
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FollowUpTemplate {
    /// Probability of this follow-up occurring (0.0 - 1.0)
    pub probability: f64,

    /// Follow-up user message
    pub user: String,
}

/// Default parameters for a prompt category
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PromptDefaults {
    /// Default max_tokens for this category
    #[serde(default)]
    pub max_tokens: Option<u32>,

    /// Default temperature
    #[serde(default)]
    pub temperature: Option<f64>,

    /// Whether to request streaming by default
    #[serde(default)]
    pub stream: Option<bool>,
}

/// A fully resolved prompt ready to send
#[derive(Debug, Clone)]
pub struct ResolvedPrompt {
    /// System message (if any)
    pub system: Option<String>,

    /// Messages to send
    pub messages: Vec<ChatMessage>,

    /// Max tokens
    pub max_tokens: Option<u32>,

    /// Temperature
    pub temperature: Option<f64>,

    /// Stream mode
    pub stream: bool,

    /// Category this prompt came from
    pub category: String,

    /// Template ID
    pub template_id: String,
}

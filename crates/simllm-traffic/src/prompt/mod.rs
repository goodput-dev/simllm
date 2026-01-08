//! Prompt system for traffic generation.

mod builtin;
mod category;
mod registry;

pub use builtin::*;
pub use category::*;
pub use registry::*;

use serde::{Deserialize, Serialize};

/// Prompt configuration
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PromptConfig {
    /// Use built-in prompt sets
    #[serde(default = "default_true")]
    pub use_builtins: bool,

    /// Additional prompt category files to load
    #[serde(default)]
    pub files: Vec<String>,

    /// Inline prompt categories
    #[serde(default)]
    pub categories: Vec<PromptCategory>,
}

fn default_true() -> bool {
    true
}

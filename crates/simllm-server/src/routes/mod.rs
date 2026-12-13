pub mod artifacts;
pub mod health;
pub mod metrics;

pub use artifacts::*;
pub use health::*;
pub use metrics::*;

// Generation endpoints live in `crate::dialects`; re-exported here for the
// routes that existed in v0.1.
pub use crate::dialects::anthropic::messages;
pub use crate::dialects::openai::{chat_completions, list_models};

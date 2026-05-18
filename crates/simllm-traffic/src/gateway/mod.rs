//! Gateway abstraction for LLM routing.

mod direct;
mod litellm;
mod r#trait;

pub use direct::DirectGateway;
pub use litellm::LiteLLMGateway;
pub use r#trait::*;

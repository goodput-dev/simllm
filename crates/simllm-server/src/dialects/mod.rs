//! One module per wire format. Each parses requests into an
//! [`crate::engine::GenSpec`] and renders plans and events back out.

pub mod anthropic;
pub mod azure;
pub mod bedrock;
pub mod cohere;
pub mod common;
pub mod files;
pub mod gemini;
pub mod media;
pub mod ollama;
pub mod openai;
pub mod rerank;
pub mod responses;

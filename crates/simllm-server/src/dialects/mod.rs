//! One module per wire format. Each parses requests into an
//! [`crate::engine::GenSpec`] and renders plans and events back out.

pub mod anthropic;
pub mod common;
pub mod files;
pub mod media;
pub mod openai;
pub mod rerank;
pub mod responses;

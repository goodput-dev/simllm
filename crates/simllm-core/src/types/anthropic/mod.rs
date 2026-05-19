//! Anthropic Claude Messages API types
//!
//! This module provides types for Anthropic's Messages API,
//! which uses a different format than OpenAI's chat completions.

mod request;
mod response;
mod stream;

pub use request::*;
pub use response::*;
pub use stream::*;

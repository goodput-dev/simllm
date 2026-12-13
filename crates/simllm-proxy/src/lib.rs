//! SimLLM Capture Proxy
//!
//! This crate provides a reverse proxy that captures LLM API traffic
//! for learning profile parameters from production data.
//!
//! Features:
//! - Transparent proxying to upstream LLM APIs
//! - TTFT and ITL timing measurement
//! - Token counting
//! - Trace recording for offline fitting
//! - Exchange recording (JSON Lines) for `simllm serve --replay`

pub mod capture;
pub mod config;
pub mod proxy;
pub mod recording;

pub use config::ProxyConfig;
pub use proxy::CaptureProxy;

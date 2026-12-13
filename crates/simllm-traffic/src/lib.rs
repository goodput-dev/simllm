//! SimLLM Traffic Generator
//!
//! A realistic LLM traffic generation library for testing gateways and infrastructure.
//!
//! # Features
//!
//! - **User Personas**: Simulate different user types with distinct behaviors
//! - **Multi-turn Conversations**: Maintain session state across requests
//! - **Think Time Modeling**: Realistic delays between requests
//! - **Gateway Abstraction**: Pluggable gateway support (LiteLLM, direct)
//! - **Process Monitoring**: Track gateway memory, CPU, and response times
//! - **Built-in Scenarios**: Pre-defined test scenarios (load-spike, fallback-test, etc.)
//!
//! # Example
//!
//! ```no_run
//! use simllm_traffic::{MetricsCollector, TrafficConfig, TrafficCoordinator};
//! use simllm_traffic::scenario::get_builtin_scenario;
//! use std::sync::Arc;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     let config = TrafficConfig::from_file("traffic.yaml")?;
//!     let scenario = get_builtin_scenario("load-spike").expect("built-in scenario");
//!     let mut coordinator = TrafficCoordinator::new(config, Arc::new(MetricsCollector::new())).await?;
//!     coordinator.run_scenario(&scenario).await?;
//!     Ok(())
//! }
//! ```

pub mod config;
pub mod engine;
pub mod gateway;
pub mod monitor;
pub mod orchestrator;
pub mod prompt;
pub mod scenario;
pub mod tui;
pub mod user;

mod cli;

// Re-export main types for convenience
pub use config::{GatewayConfig, GatewayType, MonitoringConfig, TrafficConfig};
pub use engine::{LoadControl, TrafficCoordinator, TrafficWorker, WorkerContext};
pub use gateway::{DirectGateway, Gateway, GatewayError, LiteLLMGateway, UltraLLMGateway};
pub use monitor::{GatewayResponseMetrics, MetricsCollector, ProcessMetrics, ProcessMonitor};
pub use orchestrator::{LocalOrchestrator, OrchestratorError};
pub use prompt::{PromptCategory, PromptRegistry, PromptTemplate, ResolvedPrompt};
pub use scenario::{ScenarioConfig, ScenarioRunner};
pub use user::{BehaviorConfig, PersonaConfig, SessionConfig, ThinkTimeConfig, UserSession};

/// Run the traffic generator CLI
pub fn run_cli() -> anyhow::Result<()> {
    cli::run()
}

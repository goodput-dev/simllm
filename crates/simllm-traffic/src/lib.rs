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
//! use simllm_traffic::{TrafficConfig, TrafficCoordinator};
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     let config = TrafficConfig::from_file("traffic.yaml")?;
//!     let mut coordinator = TrafficCoordinator::new(config).await?;
//!     coordinator.run().await?;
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
pub use engine::{TrafficCoordinator, TrafficWorker};
pub use gateway::{DirectGateway, Gateway, GatewayError, LiteLLMGateway};
pub use monitor::{GatewayResponseMetrics, ProcessMetrics, ProcessMonitor};
pub use orchestrator::{LocalOrchestrator, OrchestratorError};
pub use prompt::{PromptCategory, PromptRegistry, PromptTemplate, ResolvedPrompt};
pub use scenario::{ScenarioConfig, ScenarioRunner};
pub use user::{BehaviorConfig, PersonaConfig, SessionConfig, ThinkTimeConfig, UserSession};

/// Run the traffic generator CLI
pub fn run_cli() -> anyhow::Result<()> {
    cli::run()
}

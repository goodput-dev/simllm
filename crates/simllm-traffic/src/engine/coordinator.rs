//! Traffic coordinator - manages multiple workers.

use std::sync::Arc;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use super::{RequestResult, TrafficWorker};
use crate::config::{GatewayType, TrafficConfig};
use crate::gateway::{DirectGateway, Gateway, LiteLLMGateway};
use crate::monitor::MetricsCollector;
use crate::prompt::PromptRegistry;
use crate::scenario::ScenarioRunner;

/// Traffic coordinator that manages workers
pub struct TrafficCoordinator {
    config: TrafficConfig,
    gateway: Arc<dyn Gateway>,
    prompt_registry: Arc<PromptRegistry>,
    result_tx: mpsc::Sender<RequestResult>,
    result_rx: mpsc::Receiver<RequestResult>,
    shutdown_tx: watch::Sender<bool>,
    shutdown_rx: watch::Receiver<bool>,
    collector: Arc<MetricsCollector>,
    workers: Vec<JoinHandle<()>>,
}

impl TrafficCoordinator {
    /// Create a new traffic coordinator
    pub async fn new(
        config: TrafficConfig,
        collector: Arc<MetricsCollector>,
    ) -> anyhow::Result<Self> {
        // Create gateway
        let gateway: Arc<dyn Gateway> = match config.gateway.gateway_type {
            GatewayType::LiteLLM => {
                let url = config.gateway.effective_url();
                let api_key = config.gateway.api_key.clone();
                tracing::info!(url = %url, has_api_key = api_key.is_some(), "Creating LiteLLM gateway");
                Arc::new(LiteLLMGateway::new(url, api_key))
            }
            GatewayType::Direct | GatewayType::Custom => {
                let url = config.gateway.effective_url();
                tracing::info!(url = %url, "Creating direct gateway");
                Arc::new(DirectGateway::new(url))
            }
        };

        // Create prompt registry
        let prompt_registry = Arc::new(PromptRegistry::from_config(&config.prompts)?);

        // Create channels
        let (result_tx, result_rx) = mpsc::channel(10000);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        Ok(Self {
            config,
            gateway,
            prompt_registry,
            result_tx,
            result_rx,
            shutdown_tx,
            shutdown_rx,
            collector,
            workers: Vec::new(),
        })
    }

    /// Get the result receiver for collecting metrics
    /// Note: Must be called before start() as workers clone the sender
    pub fn take_result_rx(&mut self) -> mpsc::Receiver<RequestResult> {
        // Create a new channel and swap only the receiver
        // Workers will clone result_tx which stays the same
        let (new_tx, new_rx) = mpsc::channel(10000);
        let old_rx = std::mem::replace(&mut self.result_rx, new_rx);
        // Keep the same sender so workers use it
        drop(new_tx); // Don't need the new sender
        old_rx
    }

    /// Get the gateway
    pub fn gateway(&self) -> &Arc<dyn Gateway> {
        &self.gateway
    }

    /// Get the config
    pub fn config(&self) -> &TrafficConfig {
        &self.config
    }

    /// Start traffic generation
    pub async fn start(&mut self) -> anyhow::Result<()> {
        let base_seed = self.config.seed.unwrap_or(42);

        // Spawn workers for each persona
        let mut worker_id = 0;
        for persona in &self.config.personas {
            for i in 0..persona.concurrent_users {
                let worker_seed = base_seed.wrapping_add(worker_id as u64 * 1000 + i as u64);

                let worker = TrafficWorker::new(
                    worker_id,
                    worker_seed,
                    persona.clone(),
                    self.gateway.clone(),
                    self.prompt_registry.clone(),
                    self.config.model_selection.clone(),
                    self.result_tx.clone(),
                    self.shutdown_rx.clone(),
                    self.collector.clone(),
                );

                let handle = tokio::spawn(worker.run());
                self.workers.push(handle);
                worker_id += 1;
            }
        }

        tracing::info!(workers = self.workers.len(), "Started traffic generation");

        Ok(())
    }

    /// Stop traffic generation
    pub async fn stop(&mut self) {
        // Signal shutdown
        let _ = self.shutdown_tx.send(true);

        // Wait for workers to finish (with timeout)
        let timeout = tokio::time::Duration::from_secs(5);
        for handle in self.workers.drain(..) {
            let _ = tokio::time::timeout(timeout, handle).await;
        }

        tracing::info!("Stopped traffic generation");
    }

    /// Run with a scenario
    pub async fn run_scenario(
        &mut self,
        scenario: &crate::scenario::ScenarioConfig,
    ) -> anyhow::Result<()> {
        let mut runner = ScenarioRunner::new(scenario.clone(), self.shutdown_rx.clone());

        // Start traffic
        self.start().await?;
        runner.start();

        // Run until complete or shutdown
        while !runner.is_complete() && !*self.shutdown_rx.borrow() {
            runner.update();
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }

        // Stop traffic
        self.stop().await;

        Ok(())
    }

    /// Check gateway health
    pub async fn check_health(&self) -> anyhow::Result<()> {
        let status = self.gateway.health_check().await?;
        if !status.healthy {
            anyhow::bail!(
                "Gateway is not healthy: {}",
                status.details.unwrap_or_default()
            );
        }
        Ok(())
    }
}

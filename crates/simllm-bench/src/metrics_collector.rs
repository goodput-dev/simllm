//! Metrics collector for SimLLM Bench
//!
//! Polls SimLLM's /artifacts endpoints for server-side metrics.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

/// Metrics collected from SimLLM
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SimLLMMetrics {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub total_requests: u64,
    pub active_requests: u32,
    pub completed_requests: u64,
    pub failed_requests: u64,
    pub ttft_p50_ms: Option<f64>,
    pub ttft_p95_ms: Option<f64>,
    pub ttft_p99_ms: Option<f64>,
    pub total_latency_p50_ms: Option<f64>,
    pub total_latency_p95_ms: Option<f64>,
    pub total_latency_p99_ms: Option<f64>,
    pub tokens_per_second: Option<f64>,
}

/// Collector that polls SimLLM for metrics
pub struct MetricsCollector {
    simllm_url: String,
    poll_interval: Duration,
    client: reqwest::Client,
}

impl MetricsCollector {
    /// Create a new metrics collector
    pub fn new(simllm_url: String, poll_interval: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            simllm_url,
            poll_interval,
            client,
        }
    }

    /// Run the metrics collector
    pub async fn run(
        self,
        metrics_tx: mpsc::Sender<SimLLMMetrics>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> anyhow::Result<()> {
        let mut interval = tokio::time::interval(self.poll_interval);

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        tracing::info!("Metrics collector shutting down");
                        break;
                    }
                }
                _ = interval.tick() => {
                    match self.collect_metrics().await {
                        Ok(metrics) => {
                            if metrics_tx.send(metrics).await.is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "Failed to collect metrics");
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Collect metrics from SimLLM
    async fn collect_metrics(&self) -> anyhow::Result<SimLLMMetrics> {
        // Try to get metrics from /artifacts/metrics endpoint
        let metrics_url = format!("{}/metrics", self.simllm_url);

        let response = self.client.get(&metrics_url).send().await;

        match response {
            Ok(resp) if resp.status().is_success() => {
                let data: serde_json::Value = resp.json().await?;
                Ok(self.parse_metrics(&data))
            }
            Ok(resp) => {
                // Endpoint might not exist, return defaults
                tracing::debug!(status = %resp.status(), "Metrics endpoint returned non-success");
                Ok(SimLLMMetrics {
                    timestamp: chrono::Utc::now(),
                    ..Default::default()
                })
            }
            Err(e) => {
                tracing::debug!(error = %e, "Failed to fetch metrics");
                Ok(SimLLMMetrics {
                    timestamp: chrono::Utc::now(),
                    ..Default::default()
                })
            }
        }
    }

    /// Parse metrics from JSON response
    fn parse_metrics(&self, data: &serde_json::Value) -> SimLLMMetrics {
        SimLLMMetrics {
            timestamp: chrono::Utc::now(),
            total_requests: data.get("total_requests")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            active_requests: data.get("active_requests")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(0),
            completed_requests: data.get("completed_requests")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            failed_requests: data.get("failed_requests")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            ttft_p50_ms: data.get("ttft_p50_ms")
                .and_then(|v| v.as_f64()),
            ttft_p95_ms: data.get("ttft_p95_ms")
                .and_then(|v| v.as_f64()),
            ttft_p99_ms: data.get("ttft_p99_ms")
                .and_then(|v| v.as_f64()),
            total_latency_p50_ms: data.get("total_latency_p50_ms")
                .and_then(|v| v.as_f64()),
            total_latency_p95_ms: data.get("total_latency_p95_ms")
                .and_then(|v| v.as_f64()),
            total_latency_p99_ms: data.get("total_latency_p99_ms")
                .and_then(|v| v.as_f64()),
            tokens_per_second: data.get("tokens_per_second")
                .and_then(|v| v.as_f64()),
        }
    }
}

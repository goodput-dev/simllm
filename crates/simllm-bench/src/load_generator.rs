//! Load generator for SimLLM Bench
//!
//! Generates HTTP load against the gateway with SSE stream parsing.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use governor::{Quota, RateLimiter};
use nonzero_ext::nonzero;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

/// Configuration for the load generator
#[derive(Debug, Clone)]
pub struct LoadGeneratorConfig {
    pub gateway_url: String,
    pub model: String,
    pub concurrency: u32,
    pub duration: Duration,
    pub rps_limit: Option<u32>,
    pub ramp_up: Duration,
    /// Headers sent with every request (gateway auth and routing)
    pub headers: Vec<(String, String)>,
}

/// Result of a single request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestResult {
    pub request_id: String,
    pub success: bool,
    pub status_code: Option<u16>,
    pub error: Option<String>,
    pub ttft_ms: Option<u64>,
    pub total_latency_ms: u64,
    pub tokens_received: u32,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

/// Load generator that sends requests to the gateway
pub struct LoadGenerator {
    config: LoadGeneratorConfig,
    client: Client,
    active_requests: Arc<AtomicU32>,
    total_requests: Arc<AtomicU64>,
}

impl LoadGenerator {
    /// Create a new load generator
    pub fn new(config: LoadGeneratorConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .pool_max_idle_per_host(config.concurrency as usize)
            .build()
            .expect("Failed to create HTTP client");

        Self {
            config,
            client,
            active_requests: Arc::new(AtomicU32::new(0)),
            total_requests: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Get current active request count
    pub fn active_requests(&self) -> u32 {
        self.active_requests.load(Ordering::Relaxed)
    }

    /// Get total request count
    pub fn total_requests(&self) -> u64 {
        self.total_requests.load(Ordering::Relaxed)
    }

    /// Run the load generator
    pub async fn run(
        self,
        result_tx: mpsc::Sender<RequestResult>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> anyhow::Result<()> {
        let start = Instant::now();
        let ramp_up = self.config.ramp_up;
        let target_concurrency = self.config.concurrency;

        // Create rate limiter if specified
        let rate_limiter = self.config.rps_limit.map(|rps| {
            Arc::new(RateLimiter::direct(Quota::per_second(
                std::num::NonZeroU32::new(rps).unwrap_or(nonzero!(1u32)),
            )))
        });

        // Spawn worker tasks
        let mut handles = Vec::new();

        for worker_id in 0..target_concurrency {
            let client = self.client.clone();
            let config = self.config.clone();
            let result_tx = result_tx.clone();
            let shutdown_rx = shutdown_rx.clone();
            let active_requests = self.active_requests.clone();
            let total_requests = self.total_requests.clone();
            let rate_limiter = rate_limiter.clone();

            let handle = tokio::spawn(async move {
                Self::worker_loop(
                    worker_id,
                    client,
                    config,
                    result_tx,
                    shutdown_rx,
                    active_requests,
                    total_requests,
                    rate_limiter,
                    start,
                    ramp_up,
                    target_concurrency,
                )
                .await
            });
            handles.push(handle);
        }

        // Wait for shutdown signal or all workers to complete
        tokio::select! {
            _ = shutdown_rx.changed() => {
                tracing::info!("Load generator received shutdown signal");
            }
            _ = futures_util::future::join_all(handles) => {
                tracing::info!("All workers completed");
            }
        }

        Ok(())
    }

    /// Worker loop that sends requests
    //
    // Args are the fixed set of per-worker handles/params; grouping them in a
    // struct would only re-name the same fields.
    #[allow(clippy::too_many_arguments)]
    async fn worker_loop(
        worker_id: u32,
        client: Client,
        config: LoadGeneratorConfig,
        result_tx: mpsc::Sender<RequestResult>,
        shutdown_rx: watch::Receiver<bool>,
        active_requests: Arc<AtomicU32>,
        total_requests: Arc<AtomicU64>,
        rate_limiter: Option<
            Arc<
                RateLimiter<
                    governor::state::NotKeyed,
                    governor::state::InMemoryState,
                    governor::clock::DefaultClock,
                >,
            >,
        >,
        start: Instant,
        ramp_up: Duration,
        target_concurrency: u32,
    ) {
        loop {
            // Check shutdown
            if *shutdown_rx.borrow() {
                break;
            }

            // Ramp-up delay
            let elapsed = start.elapsed();
            if elapsed < ramp_up {
                let progress = elapsed.as_secs_f64() / ramp_up.as_secs_f64();
                let active_workers = (progress * target_concurrency as f64) as u32;
                if worker_id >= active_workers {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            }

            // Rate limiting
            if let Some(ref limiter) = rate_limiter {
                limiter.until_ready().await;
            }

            // Send request
            let request_id = uuid::Uuid::new_v4().to_string();
            active_requests.fetch_add(1, Ordering::Relaxed);
            total_requests.fetch_add(1, Ordering::Relaxed);

            let result = Self::send_request(&client, &config, &request_id).await;

            active_requests.fetch_sub(1, Ordering::Relaxed);

            // Send result
            if result_tx.send(result).await.is_err() {
                break;
            }

            // Small delay between requests
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Send a single request and measure timings
    async fn send_request(
        client: &Client,
        config: &LoadGeneratorConfig,
        request_id: &str,
    ) -> RequestResult {
        let start = Instant::now();
        let mut ttft: Option<Duration> = None;
        let mut tokens_received = 0u32;

        let url = format!("{}/v1/chat/completions", config.gateway_url);

        let body = serde_json::json!({
            "model": config.model,
            "messages": [
                {
                    "role": "user",
                    "content": "Write a short story about a robot learning to paint."
                }
            ],
            "stream": true,
            "max_tokens": 100
        });

        let mut request = client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);
        for (name, value) in &config.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let response = request.send().await;

        match response {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    return RequestResult {
                        request_id: request_id.to_string(),
                        success: false,
                        status_code: Some(status.as_u16()),
                        error: Some(format!("HTTP {}", status)),
                        ttft_ms: None,
                        total_latency_ms: start.elapsed().as_millis() as u64,
                        tokens_received: 0,
                        timestamp: chrono::Utc::now(),
                    };
                }

                // Stream SSE response
                let mut stream = resp.bytes_stream();
                let mut buffer = String::new();

                while let Some(chunk_result) = stream.next().await {
                    match chunk_result {
                        Ok(chunk) => {
                            // First chunk marks TTFT
                            if ttft.is_none() {
                                ttft = Some(start.elapsed());
                            }

                            buffer.push_str(&String::from_utf8_lossy(&chunk));

                            // Parse SSE events
                            while let Some(line_end) = buffer.find('\n') {
                                let line = buffer[..line_end].trim().to_string();
                                buffer = buffer[line_end + 1..].to_string();

                                if let Some(data) = line.strip_prefix("data: ") {
                                    if data == "[DONE]" {
                                        break;
                                    }

                                    // Try to parse and count tokens
                                    if let Ok(parsed) =
                                        serde_json::from_str::<serde_json::Value>(data)
                                    {
                                        if let Some(choices) =
                                            parsed.get("choices").and_then(|c| c.as_array())
                                        {
                                            for choice in choices {
                                                if choice
                                                    .get("delta")
                                                    .and_then(|d| d.get("content"))
                                                    .is_some()
                                                {
                                                    tokens_received += 1;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            return RequestResult {
                                request_id: request_id.to_string(),
                                success: false,
                                status_code: Some(status.as_u16()),
                                error: Some(format!("Stream error: {}", e)),
                                ttft_ms: ttft.map(|d| d.as_millis() as u64),
                                total_latency_ms: start.elapsed().as_millis() as u64,
                                tokens_received,
                                timestamp: chrono::Utc::now(),
                            };
                        }
                    }
                }

                RequestResult {
                    request_id: request_id.to_string(),
                    success: true,
                    status_code: Some(status.as_u16()),
                    error: None,
                    ttft_ms: ttft.map(|d| d.as_millis() as u64),
                    total_latency_ms: start.elapsed().as_millis() as u64,
                    tokens_received,
                    timestamp: chrono::Utc::now(),
                }
            }
            Err(e) => RequestResult {
                request_id: request_id.to_string(),
                success: false,
                status_code: None,
                error: Some(e.to_string()),
                ttft_ms: None,
                total_latency_ms: start.elapsed().as_millis() as u64,
                tokens_received: 0,
                timestamp: chrono::Utc::now(),
            },
        }
    }
}

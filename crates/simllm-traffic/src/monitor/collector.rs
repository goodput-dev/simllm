//! Metrics collector for aggregating request results.

use hdrhistogram::Histogram;
use parking_lot::RwLock;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use super::{GatewayResponseMetrics, LoadStatus, ProcessMetrics, ProcessMonitor};
use crate::engine::RequestResult;

/// Metrics collector
pub struct MetricsCollector {
    /// Latency histogram (microseconds)
    latency_hist: RwLock<Histogram<u64>>,

    /// TTFT histogram (microseconds)
    ttft_hist: RwLock<Histogram<u64>>,

    /// Request counts
    request_count: RwLock<u64>,
    success_count: RwLock<u64>,
    error_count: RwLock<u64>,

    /// Token count
    token_count: RwLock<u64>,

    /// Errors by status code
    errors_by_code: RwLock<HashMap<u16, u64>>,

    /// Errors by model
    errors_by_model: RwLock<HashMap<String, u64>>,

    /// Requests by model
    requests_by_model: RwLock<HashMap<String, u64>>,

    /// RPS samples
    rps_samples: RwLock<Vec<(Instant, u64)>>,

    /// Recent request times for rolling window RPS
    recent_request_times: RwLock<VecDeque<Instant>>,

    /// Process monitor
    process_monitor: RwLock<ProcessMonitor>,

    /// Latest process metrics
    latest_process_metrics: RwLock<Option<ProcessMetrics>>,

    /// In-flight requests (currently being processed)
    in_flight: AtomicU64,

    /// Retries sent (`behavior.retry`)
    retries: AtomicU64,

    /// Streams the user abandoned (`behavior.abandon_rate`)
    abandoned: AtomicU64,

    /// Paced arrivals no user could take (all users busy, at `max_users`)
    dropped_arrivals: AtomicU64,

    /// Current load plan status
    load_status: RwLock<LoadStatus>,

    /// Start time
    start_time: Instant,
}

impl MetricsCollector {
    /// Create a new metrics collector
    pub fn new() -> Self {
        Self {
            latency_hist: RwLock::new(
                Histogram::new_with_bounds(1, 60_000_000, 3).unwrap(), // 1us to 60s
            ),
            ttft_hist: RwLock::new(Histogram::new_with_bounds(1, 60_000_000, 3).unwrap()),
            request_count: RwLock::new(0),
            success_count: RwLock::new(0),
            error_count: RwLock::new(0),
            token_count: RwLock::new(0),
            errors_by_code: RwLock::new(HashMap::new()),
            errors_by_model: RwLock::new(HashMap::new()),
            requests_by_model: RwLock::new(HashMap::new()),
            rps_samples: RwLock::new(Vec::new()),
            recent_request_times: RwLock::new(VecDeque::with_capacity(1000)),
            process_monitor: RwLock::new(ProcessMonitor::new()),
            latest_process_metrics: RwLock::new(None),
            in_flight: AtomicU64::new(0),
            retries: AtomicU64::new(0),
            abandoned: AtomicU64::new(0),
            dropped_arrivals: AtomicU64::new(0),
            load_status: RwLock::new(LoadStatus::default()),
            start_time: Instant::now(),
        }
    }

    /// Set the gateway process PID for monitoring
    pub fn set_gateway_pid(&self, pid: u32) {
        self.process_monitor.write().set_pid(pid);
    }

    /// Record a request result
    pub fn record(&self, result: &RequestResult) {
        let now = Instant::now();

        *self.request_count.write() += 1;

        // Track recent request times for rolling window RPS
        {
            let mut recent = self.recent_request_times.write();
            recent.push_back(now);
            // Keep only last 60 seconds of data
            let cutoff = now - Duration::from_secs(60);
            while recent.front().map(|t| *t < cutoff).unwrap_or(false) {
                recent.pop_front();
            }
        }

        // Track by model
        *self
            .requests_by_model
            .write()
            .entry(result.model.clone())
            .or_insert(0) += 1;

        if result.success {
            *self.success_count.write() += 1;

            if result.abandoned {
                self.abandoned.fetch_add(1, Ordering::Relaxed);
            }

            // Record latency (not for abandoned streams: they were cut short)
            let latency_us = (result.total_latency_ms * 1000.0) as u64;
            let recorded = if result.abandoned {
                Ok(())
            } else {
                self.latency_hist.write().record(latency_us.max(1))
            };
            if let Err(e) = recorded {
                tracing::warn!(
                    error = %e,
                    latency_us,
                    "Failed to record latency - value out of histogram range"
                );
            }

            // Record TTFT
            if let Some(ttft) = result.ttft_ms {
                let ttft_us = (ttft * 1000.0) as u64;
                if let Err(e) = self.ttft_hist.write().record(ttft_us.max(1)) {
                    tracing::warn!(
                        error = %e,
                        ttft_us,
                        "Failed to record TTFT - value out of histogram range"
                    );
                }
            }

            // Record tokens
            *self.token_count.write() += result.tokens_received as u64;

            tracing::trace!(
                latency_ms = result.total_latency_ms,
                tokens = result.tokens_received,
                model = %result.model,
                "Recorded successful request"
            );
        } else {
            *self.error_count.write() += 1;

            // Track error by code
            if let Some(code) = result.status_code {
                *self.errors_by_code.write().entry(code).or_insert(0) += 1;
            }

            // Track error by model
            *self
                .errors_by_model
                .write()
                .entry(result.model.clone())
                .or_insert(0) += 1;

            tracing::debug!(
                error = ?result.error,
                status_code = ?result.status_code,
                model = %result.model,
                "Recorded failed request"
            );
        }

        // Update RPS samples
        let count = *self.request_count.read();
        self.rps_samples.write().push((now, count));

        // Clean old samples (keep last 60 seconds)
        let cutoff = now - Duration::from_secs(60);
        self.rps_samples.write().retain(|(t, _)| *t > cutoff);
    }

    /// Update process metrics
    pub fn update_process_metrics(&self) {
        if let Some(metrics) = self.process_monitor.write().collect() {
            *self.latest_process_metrics.write() = Some(metrics);
        }
    }

    /// Get aggregated gateway response metrics
    pub fn get_response_metrics(&self) -> GatewayResponseMetrics {
        let latency_hist = self.latency_hist.read();
        let ttft_hist = self.ttft_hist.read();

        // Check if histograms have data before getting percentiles
        // HDR histogram returns 0 for empty histograms which is misleading
        let (latency_p50, latency_p95, latency_p99) = if !latency_hist.is_empty() {
            (
                latency_hist.value_at_quantile(0.50) as f64 / 1000.0,
                latency_hist.value_at_quantile(0.95) as f64 / 1000.0,
                latency_hist.value_at_quantile(0.99) as f64 / 1000.0,
            )
        } else {
            (f64::NAN, f64::NAN, f64::NAN)
        };

        let (ttft_p50, ttft_p95) = if !ttft_hist.is_empty() {
            (
                ttft_hist.value_at_quantile(0.50) as f64 / 1000.0,
                ttft_hist.value_at_quantile(0.95) as f64 / 1000.0,
            )
        } else {
            (f64::NAN, f64::NAN)
        };

        let request_count = *self.request_count.read();
        let success_count = *self.success_count.read();
        let error_count = *self.error_count.read();
        let token_count = *self.token_count.read();

        // Calculate rolling window RPS (last 10 seconds)
        let window_secs = 10.0;
        let now = Instant::now();
        let cutoff = now - Duration::from_secs_f64(window_secs);
        let recent_count = {
            let recent = self.recent_request_times.read();
            recent.iter().filter(|t| **t > cutoff).count()
        };
        let rps = recent_count as f64 / window_secs;

        // Calculate tokens per second using rolling window too
        let elapsed = self.start_time.elapsed().as_secs_f64();
        let tokens_per_second = if elapsed > 0.0 {
            token_count as f64 / elapsed
        } else {
            0.0
        };

        GatewayResponseMetrics {
            request_count,
            success_count,
            error_count,
            latency_p50_ms: latency_p50,
            latency_p95_ms: latency_p95,
            latency_p99_ms: latency_p99,
            ttft_p50_ms: ttft_p50,
            ttft_p95_ms: ttft_p95,
            rps,
            tokens_per_second,
        }
    }

    /// Get latest process metrics
    pub fn get_process_metrics(&self) -> Option<ProcessMetrics> {
        self.latest_process_metrics.read().clone()
    }

    /// Get errors by status code
    pub fn get_errors_by_code(&self) -> HashMap<u16, u64> {
        self.errors_by_code.read().clone()
    }

    /// Get requests by model
    pub fn get_requests_by_model(&self) -> HashMap<String, u64> {
        self.requests_by_model.read().clone()
    }

    /// Get errors by model
    pub fn get_errors_by_model(&self) -> HashMap<String, u64> {
        self.errors_by_model.read().clone()
    }

    /// Count a retry
    pub fn record_retry(&self) {
        self.retries.fetch_add(1, Ordering::Relaxed);
    }

    /// Count a paced arrival that no user could take
    pub fn record_dropped_arrival(&self) {
        self.dropped_arrivals.fetch_add(1, Ordering::Relaxed);
    }

    /// Retries sent so far
    pub fn retries(&self) -> u64 {
        self.retries.load(Ordering::Relaxed)
    }

    /// Abandoned streams so far
    pub fn abandoned(&self) -> u64 {
        self.abandoned.load(Ordering::Relaxed)
    }

    /// Dropped paced arrivals so far
    pub fn dropped_arrivals(&self) -> u64 {
        self.dropped_arrivals.load(Ordering::Relaxed)
    }

    /// Publish the load plan's current status
    pub fn set_load_status(&self, status: LoadStatus) {
        *self.load_status.write() = status;
    }

    /// Current load plan status
    pub fn load_status(&self) -> LoadStatus {
        self.load_status.read().clone()
    }

    /// Mean and count of the latency histogram (ms), for Prometheus summaries
    pub fn latency_mean_count(&self) -> (f64, u64) {
        let h = self.latency_hist.read();
        (h.mean() / 1000.0, h.len())
    }

    /// Mean and count of the TTFT histogram (ms), for Prometheus summaries
    pub fn ttft_mean_count(&self) -> (f64, u64) {
        let h = self.ttft_hist.read();
        (h.mean() / 1000.0, h.len())
    }

    /// TTFT p99 (ms), NaN without data
    pub fn ttft_p99_ms(&self) -> f64 {
        let h = self.ttft_hist.read();
        if h.is_empty() {
            f64::NAN
        } else {
            h.value_at_quantile(0.99) as f64 / 1000.0
        }
    }

    /// Mark a request as started (in-flight)
    pub fn request_started(&self) {
        self.in_flight.fetch_add(1, Ordering::Relaxed);
    }

    /// Mark a request as finished (no longer in-flight)
    pub fn request_finished(&self) {
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
    }

    /// Get current in-flight request count
    pub fn get_in_flight(&self) -> u64 {
        self.in_flight.load(Ordering::Relaxed)
    }

    /// Get elapsed time
    pub fn elapsed(&self) -> Duration {
        self.start_time.elapsed()
    }

    /// Reset all metrics
    pub fn reset(&self) {
        self.latency_hist.write().reset();
        self.ttft_hist.write().reset();
        *self.request_count.write() = 0;
        *self.success_count.write() = 0;
        *self.error_count.write() = 0;
        *self.token_count.write() = 0;
        self.errors_by_code.write().clear();
        self.errors_by_model.write().clear();
        self.requests_by_model.write().clear();
        self.rps_samples.write().clear();
        self.recent_request_times.write().clear();
        self.in_flight.store(0, Ordering::Relaxed);
        self.retries.store(0, Ordering::Relaxed);
        self.abandoned.store(0, Ordering::Relaxed);
        self.dropped_arrivals.store(0, Ordering::Relaxed);
    }
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// Run the metrics collection loop
pub async fn run_collection_loop(
    collector: Arc<MetricsCollector>,
    mut result_rx: mpsc::Receiver<RequestResult>,
    interval: Duration,
) {
    let mut process_interval = tokio::time::interval(interval);

    loop {
        tokio::select! {
            Some(result) = result_rx.recv() => {
                collector.record(&result);
            }
            _ = process_interval.tick() => {
                collector.update_process_metrics();
            }
        }
    }
}

//! Benchmark results aggregation
//!
//! Collects and aggregates results using HDR histograms.

use std::collections::HashMap;
use std::path::Path;

use hdrhistogram::Histogram;
use serde::{Deserialize, Serialize};

use crate::load_generator::RequestResult;
use crate::metrics_collector::SimLLMMetrics;

/// Aggregated benchmark results
#[derive(Debug)]
pub struct BenchmarkResults {
    /// TTFT histogram (microseconds)
    ttft_histogram: Histogram<u64>,
    /// Total latency histogram (microseconds)
    latency_histogram: Histogram<u64>,
    /// Tokens received histogram
    tokens_histogram: Histogram<u64>,
    /// Error counts by type
    error_counts: HashMap<String, u64>,
    /// Total successful requests
    success_count: u64,
    /// Total failed requests
    failure_count: u64,
    /// Start time
    start_time: chrono::DateTime<chrono::Utc>,
    /// RPS samples for sparkline
    rps_samples: Vec<f64>,
    /// Last sample time
    last_sample_time: chrono::DateTime<chrono::Utc>,
    /// Requests in current second
    current_second_requests: u64,
    /// simllm's own view at the end of the run
    server: Option<SimLLMMetrics>,
}

impl BenchmarkResults {
    /// Create new results collector
    pub fn new() -> Self {
        Self {
            ttft_histogram: Histogram::new(3).expect("Failed to create TTFT histogram"),
            latency_histogram: Histogram::new(3).expect("Failed to create latency histogram"),
            tokens_histogram: Histogram::new(3).expect("Failed to create tokens histogram"),
            error_counts: HashMap::new(),
            success_count: 0,
            failure_count: 0,
            start_time: chrono::Utc::now(),
            rps_samples: Vec::new(),
            last_sample_time: chrono::Utc::now(),
            current_second_requests: 0,
            server: None,
        }
    }

    /// Attach simllm's server-side metrics (shown in the summary and export)
    pub fn set_server_metrics(&mut self, metrics: SimLLMMetrics) {
        self.server = Some(metrics);
    }

    /// simllm's server-side metrics, if collected
    pub fn server_metrics(&self) -> Option<&SimLLMMetrics> {
        self.server.as_ref()
    }

    /// Record a request result
    pub fn record_result(&mut self, result: &RequestResult) {
        // Update RPS tracking
        let now = chrono::Utc::now();
        let elapsed = (now - self.last_sample_time).num_milliseconds();
        if elapsed >= 1000 {
            self.rps_samples.push(self.current_second_requests as f64);
            self.current_second_requests = 0;
            self.last_sample_time = now;

            // Keep last 60 samples
            if self.rps_samples.len() > 60 {
                self.rps_samples.remove(0);
            }
        }
        self.current_second_requests += 1;

        if result.success {
            self.success_count += 1;

            // Record TTFT if available
            if let Some(ttft_ms) = result.ttft_ms {
                let _ = self.ttft_histogram.record(ttft_ms * 1000); // Convert to microseconds
            }

            // Record total latency
            let _ = self
                .latency_histogram
                .record(result.total_latency_ms * 1000);

            // Record tokens
            let _ = self.tokens_histogram.record(result.tokens_received as u64);
        } else {
            self.failure_count += 1;

            // Track error types
            let error_key = if let Some(code) = result.status_code {
                format!("HTTP {}", code)
            } else if let Some(ref error) = result.error {
                if error.contains("timeout") {
                    "Timeout".to_string()
                } else if error.contains("connection") {
                    "Connection".to_string()
                } else {
                    "Other".to_string()
                }
            } else {
                "Unknown".to_string()
            };

            *self.error_counts.entry(error_key).or_insert(0) += 1;
        }
    }

    /// Get total request count
    pub fn total_requests(&self) -> u64 {
        self.success_count + self.failure_count
    }

    /// Get success rate as percentage
    pub fn success_rate(&self) -> f64 {
        let total = self.total_requests();
        if total == 0 {
            100.0
        } else {
            (self.success_count as f64 / total as f64) * 100.0
        }
    }

    /// Get current RPS
    pub fn current_rps(&self) -> f64 {
        self.rps_samples.last().copied().unwrap_or(0.0)
    }

    /// Get average RPS
    pub fn average_rps(&self) -> f64 {
        if self.rps_samples.is_empty() {
            0.0
        } else {
            self.rps_samples.iter().sum::<f64>() / self.rps_samples.len() as f64
        }
    }

    /// Get RPS samples for sparkline
    pub fn rps_samples(&self) -> &[f64] {
        &self.rps_samples
    }

    /// Get TTFT percentile (ms)
    pub fn ttft_percentile(&self, p: f64) -> f64 {
        self.ttft_histogram.value_at_percentile(p) as f64 / 1000.0
    }

    /// Get latency percentile (ms)
    pub fn latency_percentile(&self, p: f64) -> f64 {
        self.latency_histogram.value_at_percentile(p) as f64 / 1000.0
    }

    /// Get tokens percentile
    pub fn tokens_percentile(&self, p: f64) -> u64 {
        self.tokens_histogram.value_at_percentile(p)
    }

    /// Get error breakdown
    pub fn error_breakdown(&self) -> &HashMap<String, u64> {
        &self.error_counts
    }

    /// Get success count
    pub fn success_count(&self) -> u64 {
        self.success_count
    }

    /// Get failure count
    pub fn failure_count(&self) -> u64 {
        self.failure_count
    }

    /// Generate summary string
    pub fn summary(&self) -> String {
        let duration = chrono::Utc::now() - self.start_time;
        let duration_secs = duration.num_seconds();

        let mut summary = String::new();
        summary.push_str("═══════════════════════════════════════════════════════════════\n");
        summary.push_str("                      BENCHMARK RESULTS                        \n");
        summary.push_str("═══════════════════════════════════════════════════════════════\n\n");

        summary.push_str(&format!("Duration: {}s\n", duration_secs));
        summary.push_str(&format!("Total Requests: {}\n", self.total_requests()));
        summary.push_str(&format!(
            "  Successful: {} ({:.1}%)\n",
            self.success_count,
            self.success_rate()
        ));
        summary.push_str(&format!(
            "  Failed: {} ({:.1}%)\n",
            self.failure_count,
            100.0 - self.success_rate()
        ));
        summary.push_str(&format!("Average RPS: {:.1}\n\n", self.average_rps()));

        summary.push_str("TTFT Latency:\n");
        summary.push_str(&format!("  p50: {:.0}ms\n", self.ttft_percentile(50.0)));
        summary.push_str(&format!("  p95: {:.0}ms\n", self.ttft_percentile(95.0)));
        summary.push_str(&format!("  p99: {:.0}ms\n\n", self.ttft_percentile(99.0)));

        summary.push_str("Total Latency:\n");
        summary.push_str(&format!("  p50: {:.0}ms\n", self.latency_percentile(50.0)));
        summary.push_str(&format!("  p95: {:.0}ms\n", self.latency_percentile(95.0)));
        summary.push_str(&format!(
            "  p99: {:.0}ms\n\n",
            self.latency_percentile(99.0)
        ));

        summary.push_str("Tokens per Response:\n");
        summary.push_str(&format!("  p50: {}\n", self.tokens_percentile(50.0)));
        summary.push_str(&format!("  p95: {}\n", self.tokens_percentile(95.0)));
        summary.push_str(&format!("  p99: {}\n\n", self.tokens_percentile(99.0)));

        if !self.error_counts.is_empty() {
            summary.push_str("Errors:\n");
            for (error_type, count) in &self.error_counts {
                summary.push_str(&format!("  {}: {}\n", error_type, count));
            }
        }

        if let Some(server) = &self.server {
            summary.push_str("\nsimllm (server side):\n");
            summary.push_str(&format!("  Requests served: {}\n", server.total_requests));
            summary.push_str(&format!(
                "  Injected errors: {}{}\n",
                server.failed_requests,
                if server.errors_by_code.is_empty() {
                    String::new()
                } else {
                    let codes: Vec<String> = server
                        .errors_by_code
                        .iter()
                        .map(|(c, n)| format!("{c}: {n}"))
                        .collect();
                    format!(" ({})", codes.join(", "))
                }
            ));
            if let Some(ttft) = server.ttft_mean_ms {
                summary.push_str(&format!("  Mean TTFT: {ttft:.0}ms\n"));
            }
            if let Some(lat) = server.total_latency_mean_ms {
                summary.push_str(&format!("  Mean duration: {lat:.0}ms\n"));
            }
            summary.push_str(&format!("  Output tokens: {}\n", server.tokens_out));
        }

        summary.push_str("\n═══════════════════════════════════════════════════════════════\n");

        summary
    }

    /// Export results to JSON file
    pub fn export_json(&self, path: &Path) -> anyhow::Result<()> {
        let export = ExportedResults {
            duration_seconds: (chrono::Utc::now() - self.start_time).num_seconds(),
            total_requests: self.total_requests(),
            success_count: self.success_count,
            failure_count: self.failure_count,
            success_rate: self.success_rate(),
            average_rps: self.average_rps(),
            ttft: LatencyStats {
                p50_ms: self.ttft_percentile(50.0),
                p95_ms: self.ttft_percentile(95.0),
                p99_ms: self.ttft_percentile(99.0),
            },
            total_latency: LatencyStats {
                p50_ms: self.latency_percentile(50.0),
                p95_ms: self.latency_percentile(95.0),
                p99_ms: self.latency_percentile(99.0),
            },
            tokens: TokenStats {
                p50: self.tokens_percentile(50.0),
                p95: self.tokens_percentile(95.0),
                p99: self.tokens_percentile(99.0),
            },
            errors: self.error_counts.clone(),
            rps_samples: self.rps_samples.clone(),
            server: self.server.clone(),
        };

        let json = serde_json::to_string_pretty(&export)?;
        std::fs::write(path, json)?;

        Ok(())
    }
}

impl Default for BenchmarkResults {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ExportedResults {
    duration_seconds: i64,
    total_requests: u64,
    success_count: u64,
    failure_count: u64,
    success_rate: f64,
    average_rps: f64,
    ttft: LatencyStats,
    total_latency: LatencyStats,
    tokens: TokenStats,
    errors: HashMap<String, u64>,
    rps_samples: Vec<f64>,
    /// simllm's own counters at the end of the run
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<SimLLMMetrics>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LatencyStats {
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct TokenStats {
    p50: u64,
    p95: u64,
    p99: u64,
}

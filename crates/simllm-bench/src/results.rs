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

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_result(
        ttft_ms: Option<u64>,
        total_latency_ms: u64,
        tokens_received: u32,
    ) -> RequestResult {
        RequestResult {
            request_id: "req-ok".to_string(),
            success: true,
            status_code: Some(200),
            error: None,
            ttft_ms,
            total_latency_ms,
            tokens_received,
            timestamp: chrono::Utc::now(),
        }
    }

    fn err_result(status_code: Option<u16>, error: Option<&str>) -> RequestResult {
        RequestResult {
            request_id: "req-err".to_string(),
            success: false,
            status_code,
            error: error.map(str::to_string),
            ttft_ms: None,
            total_latency_ms: 0,
            tokens_received: 0,
            timestamp: chrono::Utc::now(),
        }
    }

    fn assert_within(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected} ± {tolerance}, got {actual}"
        );
    }

    #[test]
    fn empty_collector_defaults() {
        let results = BenchmarkResults::new();

        assert_eq!(results.total_requests(), 0);
        assert_eq!(results.success_count(), 0);
        assert_eq!(results.failure_count(), 0);
        assert_within(results.success_rate(), 100.0, f64::EPSILON);
        assert!(results.error_breakdown().is_empty());
        assert_within(results.ttft_percentile(50.0), 0.0, f64::EPSILON);
        assert_within(results.latency_percentile(50.0), 0.0, f64::EPSILON);
        assert_eq!(results.tokens_percentile(50.0), 0);
        assert_within(results.current_rps(), 0.0, f64::EPSILON);
        assert_within(results.average_rps(), 0.0, f64::EPSILON);
        assert!(results.rps_samples().is_empty());
        assert!(results.server_metrics().is_none());

        let default_results = BenchmarkResults::default();
        assert_eq!(default_results.total_requests(), 0);
        assert_within(default_results.success_rate(), 100.0, f64::EPSILON);
    }

    #[test]
    fn mixed_successes_and_failures() {
        let mut results = BenchmarkResults::new();

        for _ in 0..3 {
            results.record_result(&ok_result(Some(100), 300, 40));
        }
        results.record_result(&err_result(Some(500), Some("HTTP 500")));

        assert_eq!(results.total_requests(), 4);
        assert_eq!(results.success_count(), 3);
        assert_eq!(results.failure_count(), 1);
        assert_within(results.success_rate(), 75.0, f64::EPSILON);

        results.record_result(&err_result(Some(503), Some("HTTP 503")));

        assert_eq!(results.total_requests(), 5);
        assert_eq!(results.success_count(), 3);
        assert_eq!(results.failure_count(), 2);
        assert_within(results.success_rate(), 60.0, 1e-9);
    }

    #[test]
    fn error_bucketing_and_accumulation() {
        let mut results = BenchmarkResults::new();

        // status_code takes precedence even when error text mentions timeout/connection
        results.record_result(&err_result(
            Some(429),
            Some("request timeout on connection"),
        ));
        results.record_result(&err_result(Some(429), None));
        results.record_result(&err_result(None, Some("request timeout after 120s")));
        results.record_result(&err_result(None, Some("connection timeout")));
        results.record_result(&err_result(None, Some("connection refused")));
        results.record_result(&err_result(None, Some("unexpected EOF while reading body")));
        results.record_result(&err_result(None, None));

        assert_eq!(results.total_requests(), 7);
        assert_eq!(results.success_count(), 0);
        assert_eq!(results.failure_count(), 7);
        assert_within(results.success_rate(), 0.0, f64::EPSILON);

        let errors = results.error_breakdown();
        assert_eq!(errors.len(), 5);
        assert_eq!(errors.get("HTTP 429"), Some(&2));
        assert_eq!(errors.get("Timeout"), Some(&2));
        assert_eq!(errors.get("Connection"), Some(&1));
        assert_eq!(errors.get("Other"), Some(&1));
        assert_eq!(errors.get("Unknown"), Some(&1));
    }

    #[test]
    fn percentiles_convert_microseconds_to_milliseconds() {
        let mut results = BenchmarkResults::new();

        for i in 1..=100u64 {
            results.record_result(&ok_result(Some(i * 10), i * 20, (i * 5) as u32));
        }

        // Histogram::new(3) preserves 3 significant digits (~0.1% relative precision)
        assert_within(results.ttft_percentile(50.0), 500.0, 1.0);
        assert_within(results.ttft_percentile(95.0), 950.0, 2.0);
        assert_within(results.ttft_percentile(99.0), 990.0, 2.0);

        assert_within(results.latency_percentile(50.0), 1000.0, 2.0);
        assert_within(results.latency_percentile(95.0), 1900.0, 4.0);
        assert_within(results.latency_percentile(99.0), 1980.0, 4.0);

        assert_eq!(results.tokens_percentile(50.0), 250);
        assert_eq!(results.tokens_percentile(95.0), 475);
        assert_eq!(results.tokens_percentile(99.0), 495);
    }

    #[test]
    fn missing_ttft_and_failed_requests_excluded_from_histograms() {
        let mut results = BenchmarkResults::new();

        // One success with TTFT, five successes without TTFT
        results.record_result(&ok_result(Some(250), 600, 80));
        for _ in 0..5 {
            results.record_result(&ok_result(None, 600, 80));
        }

        // Failed requests carrying non-zero timings/tokens must not affect histograms
        for _ in 0..5 {
            results.record_result(&RequestResult {
                request_id: "req-stream-err".to_string(),
                success: false,
                status_code: Some(200),
                error: Some("Stream error: reset".to_string()),
                ttft_ms: Some(9_000),
                total_latency_ms: 12_000,
                tokens_received: 999,
                timestamp: chrono::Utc::now(),
            });
        }

        assert_within(results.ttft_percentile(50.0), 250.0, 1.0);
        assert_within(results.ttft_percentile(99.0), 250.0, 1.0);
        assert_within(results.latency_percentile(50.0), 600.0, 1.0);
        assert_within(results.latency_percentile(99.0), 600.0, 1.0);
        assert_eq!(results.tokens_percentile(50.0), 80);
        assert_eq!(results.tokens_percentile(99.0), 80);

        // Collector with only ttft_ms: None successes still records latency and tokens
        let mut no_ttft = BenchmarkResults::new();
        no_ttft.record_result(&ok_result(None, 300, 42));
        assert_within(no_ttft.ttft_percentile(99.0), 0.0, f64::EPSILON);
        assert_within(no_ttft.latency_percentile(50.0), 300.0, 1.0);
        assert_eq!(no_ttft.tokens_percentile(50.0), 42);
    }

    #[test]
    fn export_json_round_trip() {
        let mut results = BenchmarkResults::new();

        for _ in 0..3 {
            results.record_result(&ok_result(Some(120), 400, 50));
        }
        results.record_result(&err_result(Some(429), Some("HTTP 429")));
        results.record_result(&err_result(None, Some("request timeout")));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.json");
        results.export_json(&path).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        let json: serde_json::Value = serde_json::from_str(&raw).unwrap();

        assert_eq!(json["total_requests"], 5);
        assert_eq!(json["success_count"], 3);
        assert_eq!(json["failure_count"], 2);
        assert_within(json["success_rate"].as_f64().unwrap(), 60.0, 1e-9);
        assert_within(json["ttft"]["p50_ms"].as_f64().unwrap(), 120.0, 1.0);
        assert_within(
            json["total_latency"]["p50_ms"].as_f64().unwrap(),
            400.0,
            1.0,
        );
        assert_eq!(json["tokens"]["p50"], 50);

        let errors = json["errors"].as_object().unwrap();
        assert_eq!(errors.len(), 2);
        assert_eq!(errors.get("HTTP 429").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(errors.get("Timeout").and_then(|v| v.as_u64()), Some(1));
        assert!(json.get("server").is_none());
    }
}

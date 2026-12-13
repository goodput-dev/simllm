//! Metrics collector for SimLLM Bench
//!
//! Polls the endpoints simllm serves for the server-side view of the run:
//!
//! - `GET /artifacts/load`: `current_rps`, `queue_depth`, `active_requests`
//! - `GET /artifacts/summary`: `total_requests`, `uptime_secs`
//! - `GET /metrics` (Prometheus text): request, error, token and stream-abort
//!   counters and the `_sum`/`_count` of the TTFT and request-duration
//!   summaries (means; per-label quantiles cannot be merged across labels)
//!
//! Each endpoint is optional: a field stays `None` when its source is
//! unavailable (for example `/metrics` when the simllm config has Prometheus
//! off).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

/// Server-side metrics read from simllm
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SimLLMMetrics {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    /// simllm answered `/health` or any metrics endpoint
    pub reachable: bool,
    /// Requests served (summary `total_requests`, else the
    /// `simllm_requests_total` counters)
    pub total_requests: u64,
    /// Requests being served now (`/artifacts/load`)
    pub active_requests: u32,
    /// Queue depth (`/artifacts/load`)
    pub queue_depth: u32,
    /// simllm's own RPS estimate (`/artifacts/load`)
    pub current_rps: Option<f64>,
    /// Server uptime (`/artifacts/summary`)
    pub uptime_secs: Option<u64>,
    /// Injected HTTP errors (`simllm_errors_total`)
    pub failed_requests: u64,
    /// Injected HTTP errors by status code
    pub errors_by_code: BTreeMap<u16, u64>,
    /// Streams simllm cut short (`simllm_stream_aborts_total`)
    pub stream_aborts: u64,
    /// Output tokens generated (`simllm_tokens_out_total`)
    pub tokens_out: u64,
    /// Output tokens per second between the last two polls
    pub tokens_per_second: Option<f64>,
    /// Mean server-side TTFT (`simllm_ttft_seconds` sum/count)
    pub ttft_mean_ms: Option<f64>,
    /// Mean server-side request duration (`simllm_request_duration_seconds`)
    pub total_latency_mean_ms: Option<f64>,
}

/// Collector that polls SimLLM for metrics
pub struct MetricsCollector {
    base_url: String,
    poll_interval: Duration,
    client: reqwest::Client,
}

impl MetricsCollector {
    /// Create a collector for the simllm at `base_url` (e.g.
    /// `http://localhost:8080`)
    pub fn new(base_url: String, poll_interval: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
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
        let mut previous: Option<(Instant, u64)> = None;

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        tracing::info!("Metrics collector shutting down");
                        break;
                    }
                }
                _ = interval.tick() => {
                    let mut metrics = self.collect().await;
                    let now = Instant::now();
                    if let Some((t, tokens)) = previous {
                        let dt = now.duration_since(t).as_secs_f64();
                        if dt > 0.0 && metrics.tokens_out >= tokens {
                            metrics.tokens_per_second =
                                Some((metrics.tokens_out - tokens) as f64 / dt);
                        }
                    }
                    if metrics.reachable {
                        previous = Some((now, metrics.tokens_out));
                    }
                    if metrics_tx.send(metrics).await.is_err() {
                        break;
                    }
                }
            }
        }

        Ok(())
    }

    /// Poll every endpoint once
    pub async fn collect(&self) -> SimLLMMetrics {
        let mut m = SimLLMMetrics {
            timestamp: chrono::Utc::now(),
            ..Default::default()
        };

        if let Some(load) = self.get_json("/artifacts/load").await {
            m.reachable = true;
            apply_load(&mut m, &load);
        }
        if let Some(summary) = self.get_json("/artifacts/summary").await {
            m.reachable = true;
            apply_summary(&mut m, &summary);
        }
        if let Some(text) = self.get_text("/metrics").await {
            m.reachable = true;
            apply_prometheus(&mut m, &text);
        }
        m
    }

    async fn get(&self, path: &str) -> Option<reqwest::Response> {
        let url = format!("{}{}", self.base_url, path);
        match self.client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => Some(resp),
            Ok(resp) => {
                tracing::debug!(%url, status = %resp.status(), "simllm metrics endpoint not available");
                None
            }
            Err(e) => {
                tracing::debug!(%url, error = %e, "simllm metrics endpoint unreachable");
                None
            }
        }
    }

    async fn get_json(&self, path: &str) -> Option<serde_json::Value> {
        self.get(path).await?.json().await.ok()
    }

    async fn get_text(&self, path: &str) -> Option<String> {
        self.get(path).await?.text().await.ok()
    }
}

/// Fold `/artifacts/load` into `m`
pub fn apply_load(m: &mut SimLLMMetrics, load: &serde_json::Value) {
    if let Some(v) = load.get("active_requests").and_then(|v| v.as_u64()) {
        m.active_requests = v as u32;
    }
    if let Some(v) = load.get("queue_depth").and_then(|v| v.as_u64()) {
        m.queue_depth = v as u32;
    }
    m.current_rps = load.get("current_rps").and_then(|v| v.as_f64());
}

/// Fold `/artifacts/summary` into `m`. A zero `total_requests` or
/// `uptime_secs` is treated as "not tracked" (simllm v0.1.0 always reports
/// zero for both).
pub fn apply_summary(m: &mut SimLLMMetrics, summary: &serde_json::Value) {
    if let Some(v) = summary
        .get("total_requests")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
    {
        m.total_requests = m.total_requests.max(v);
    }
    m.uptime_secs = summary
        .get("uptime_secs")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0);
}

/// Fold simllm's Prometheus text into `m`
pub fn apply_prometheus(m: &mut SimLLMMetrics, text: &str) {
    let mut requests = 0.0;
    let (mut ttft_sum, mut ttft_count) = (0.0, 0.0);
    let (mut dur_sum, mut dur_count) = (0.0, 0.0);
    let mut errors: BTreeMap<u16, u64> = BTreeMap::new();

    for line in text.lines() {
        let Some((name, labels, value)) = parse_sample(line) else {
            continue;
        };
        match name {
            "simllm_requests_total" => requests += value,
            "simllm_tokens_out_total" => m.tokens_out += value as u64,
            "simllm_stream_aborts_total" => m.stream_aborts += value as u64,
            "simllm_errors_total" => {
                let code = label(labels, "code")
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0);
                *errors.entry(code).or_default() += value as u64;
            }
            "simllm_ttft_seconds_sum" => ttft_sum += value,
            "simllm_ttft_seconds_count" => ttft_count += value,
            "simllm_request_duration_seconds_sum" => dur_sum += value,
            "simllm_request_duration_seconds_count" => dur_count += value,
            _ => {}
        }
    }

    m.total_requests = m.total_requests.max(requests as u64);
    m.failed_requests = errors.values().sum();
    m.errors_by_code = errors;
    if ttft_count > 0.0 {
        m.ttft_mean_ms = Some(ttft_sum / ttft_count * 1000.0);
    }
    if dur_count > 0.0 {
        m.total_latency_mean_ms = Some(dur_sum / dur_count * 1000.0);
    }
}

/// Split a Prometheus sample line into name, label block and value.
fn parse_sample(line: &str) -> Option<(&str, &str, f64)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (series, rest) = match line.find('{') {
        Some(_) => {
            let close = line.rfind('}')?;
            (&line[..close + 1], &line[close + 1..])
        }
        None => line.split_at(line.find(char::is_whitespace)?),
    };
    let value: f64 = rest.split_whitespace().next()?.parse().ok()?;
    let (name, labels) = match series.find('{') {
        Some(i) => (&series[..i], &series[i + 1..series.len() - 1]),
        None => (series, ""),
    };
    Some((name, labels, value))
}

/// Value of label `key` in a `k="v",k2="v2"` block (values without commas).
fn label<'a>(labels: &'a str, key: &str) -> Option<&'a str> {
    labels.split(',').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRICS: &str = r#"# TYPE simllm_requests_total counter
simllm_requests_total{profile="gpt-4",bot_type="bench",model="gpt-4"} 100
simllm_requests_total{profile="gpt-4",bot_type="other",model="gpt-4"} 20

simllm_errors_total{profile="gpt-4",code="500"} 2
simllm_errors_total{profile="gpt-4",code="429"} 3
simllm_errors_total{profile="gpt-4o-mini",code="429"} 1
simllm_tokens_out_total{profile="gpt-4",bot_type="bench",model="gpt-4"} 1500
simllm_stream_aborts_total{profile="gpt-4"} 4
simllm_ttft_seconds{profile="gpt-4",bot_type="bench",model="gpt-4",quantile="0.5"} 0
simllm_ttft_seconds_sum{profile="gpt-4",bot_type="bench",model="gpt-4"} 45
simllm_ttft_seconds_count{profile="gpt-4",bot_type="bench",model="gpt-4"} 100
simllm_ttft_seconds_sum{profile="gpt-4",bot_type="other",model="gpt-4"} 15
simllm_ttft_seconds_count{profile="gpt-4",bot_type="other",model="gpt-4"} 20
simllm_request_duration_seconds_sum{profile="gpt-4",bot_type="bench",model="gpt-4"} 480
simllm_request_duration_seconds_count{profile="gpt-4",bot_type="bench",model="gpt-4"} 120
simllm_active_requests 44
"#;

    #[test]
    fn parses_simllm_prometheus_text() {
        let mut m = SimLLMMetrics::default();
        apply_prometheus(&mut m, METRICS);
        assert_eq!(m.total_requests, 120);
        assert_eq!(m.failed_requests, 6);
        assert_eq!(m.errors_by_code.get(&429), Some(&4));
        assert_eq!(m.errors_by_code.get(&500), Some(&2));
        assert_eq!(m.tokens_out, 1500);
        assert_eq!(m.stream_aborts, 4);
        assert_eq!(m.ttft_mean_ms, Some(500.0));
        assert_eq!(m.total_latency_mean_ms, Some(4000.0));
    }

    #[test]
    fn load_and_summary_json() {
        let mut m = SimLLMMetrics::default();
        apply_load(
            &mut m,
            &serde_json::json!({"current_rps": 4.5, "queue_depth": 2, "active_requests": 7}),
        );
        assert_eq!((m.active_requests, m.queue_depth), (7, 2));
        assert_eq!(m.current_rps, Some(4.5));

        // v0.1.0 reports zeros: treated as not tracked
        apply_summary(
            &mut m,
            &serde_json::json!({"total_requests": 0, "uptime_secs": 0}),
        );
        assert_eq!(m.total_requests, 0);
        assert_eq!(m.uptime_secs, None);

        apply_summary(
            &mut m,
            &serde_json::json!({"total_requests": 321, "uptime_secs": 90}),
        );
        assert_eq!(m.total_requests, 321);
        assert_eq!(m.uptime_secs, Some(90));
    }

    #[test]
    fn sample_parsing_edge_cases() {
        assert_eq!(parse_sample("# HELP x y"), None);
        assert_eq!(parse_sample("up 1"), Some(("up", "", 1.0)));
        assert_eq!(
            parse_sample(r#"a{b="c d"} 2.5 1700000000"#),
            Some(("a", r#"b="c d""#, 2.5))
        );
        assert_eq!(label(r#"profile="x",code="503""#, "code"), Some("503"));
    }

    /// Serve fixed responses for the three endpoints and poll them.
    #[tokio::test]
    async fn polls_the_endpoints_simllm_serves() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                let (status, body) = match path.as_str() {
                    "/artifacts/load" => (
                        "200 OK",
                        r#"{"current_rps":3.0,"queue_depth":0,"active_requests":5}"#.to_string(),
                    ),
                    "/artifacts/summary" => (
                        "200 OK",
                        r#"{"total_requests":0,"active_requests":5,"current_rps":3.0,"profiles":[],"uptime_secs":0}"#
                            .to_string(),
                    ),
                    "/metrics" => ("200 OK", METRICS.to_string()),
                    _ => ("404 Not Found", String::new()),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            }
        });

        let c = MetricsCollector::new(format!("http://{addr}/"), Duration::from_secs(1));
        let m = c.collect().await;
        assert!(m.reachable);
        assert_eq!(m.active_requests, 5);
        assert_eq!(m.current_rps, Some(3.0));
        assert_eq!(m.total_requests, 120);
        assert_eq!(m.failed_requests, 6);

        let down = MetricsCollector::new("http://127.0.0.1:1".into(), Duration::from_secs(1));
        assert!(!down.collect().await.reachable);
    }
}

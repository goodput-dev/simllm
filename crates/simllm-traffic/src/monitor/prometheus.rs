//! Prometheus endpoint for the generator's own metrics.
//!
//! `GET /metrics` on `--prometheus-port` returns the Prometheus text format
//! (version 0.0.4), rendered from the [`MetricsCollector`] at scrape time.
//! Every name starts with `simllm_traffic_`. The listener is a minimal HTTP/1
//! responder on tokio, so it needs no extra dependencies.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::MetricsCollector;

/// Render the collector as Prometheus text.
pub fn render(collector: &MetricsCollector) -> String {
    let m = collector.get_response_metrics();
    let status = collector.load_status();
    let mut out = String::with_capacity(4096);

    let counter = |out: &mut String, name: &str, help: &str, samples: &[(String, f64)]| {
        metric(out, name, "counter", help, samples)
    };

    let mut by_model: Vec<_> = collector.get_requests_by_model().into_iter().collect();
    by_model.sort();
    let samples: Vec<_> = if by_model.is_empty() {
        vec![(String::new(), 0.0)]
    } else {
        by_model
            .iter()
            .map(|(model, n)| (labels(&[("model", model)]), *n as f64))
            .collect()
    };
    counter(
        &mut out,
        "simllm_traffic_requests_total",
        "Requests sent (each retry counts), by model",
        &samples,
    );
    counter(
        &mut out,
        "simllm_traffic_success_total",
        "Requests that completed (abandoned streams included)",
        &[(String::new(), m.success_count as f64)],
    );

    let mut by_code: Vec<_> = collector.get_errors_by_code().into_iter().collect();
    by_code.sort();
    let coded: u64 = by_code.iter().map(|(_, n)| n).sum();
    let mut samples: Vec<_> = by_code
        .iter()
        .map(|(code, n)| (labels(&[("code", &code.to_string())]), *n as f64))
        .collect();
    samples.push((
        labels(&[("code", "none")]),
        m.error_count.saturating_sub(coded) as f64,
    ));
    counter(
        &mut out,
        "simllm_traffic_errors_total",
        "Failed requests by HTTP status (code=\"none\": connection or stream errors)",
        &samples,
    );
    counter(
        &mut out,
        "simllm_traffic_retries_total",
        "Retries sent under behavior.retry",
        &[(String::new(), collector.retries() as f64)],
    );
    counter(
        &mut out,
        "simllm_traffic_abandoned_total",
        "Streams closed early by the user (behavior.abandon_rate)",
        &[(String::new(), collector.abandoned() as f64)],
    );
    counter(
        &mut out,
        "simllm_traffic_dropped_arrivals_total",
        "Paced arrivals no user could take (all users busy at max_users)",
        &[(String::new(), collector.dropped_arrivals() as f64)],
    );

    let gauge = |out: &mut String, name: &str, help: &str, v: f64| {
        metric(out, name, "gauge", help, &[(String::new(), v)])
    };
    gauge(
        &mut out,
        "simllm_traffic_in_flight",
        "Requests in flight",
        collector.get_in_flight() as f64,
    );
    gauge(
        &mut out,
        "simllm_traffic_rps",
        "Completed requests per second over the last 10 s",
        m.rps,
    );
    gauge(
        &mut out,
        "simllm_traffic_tokens_per_second",
        "Streamed tokens per second since start (estimated from content length)",
        m.tokens_per_second,
    );
    gauge(
        &mut out,
        "simllm_traffic_active_users",
        "Simulated users currently allowed to send",
        status.active_users as f64,
    );
    if let Some(rps) = status.target_rps {
        gauge(
            &mut out,
            "simllm_traffic_target_rps",
            "Paced arrival rate of the current phase (absent in closed-loop phases)",
            rps,
        );
    }
    gauge(
        &mut out,
        "simllm_traffic_paused",
        "1 while traffic is paused",
        if status.paused { 1.0 } else { 0.0 },
    );
    if !status.phase.is_empty() {
        metric(
            &mut out,
            "simllm_traffic_phase_info",
            "gauge",
            "Current scenario phase (value is always 1)",
            &[(labels(&[("phase", &status.phase)]), 1.0)],
        );
    }

    // Resource use of the watched process (--gateway-pid), if any
    if let Some(pm) = collector.get_process_metrics() {
        gauge(
            &mut out,
            "simllm_gateway_memory_bytes",
            "Resident memory of the watched process (--gateway-pid)",
            pm.memory_rss_bytes as f64,
        );
        gauge(
            &mut out,
            "simllm_gateway_cpu_percent",
            "CPU use of the watched process, percent of one core",
            pm.cpu_pct as f64,
        );
        gauge(
            &mut out,
            "simllm_gateway_threads",
            "Threads of the watched process",
            pm.num_threads as f64,
        );
        gauge(
            &mut out,
            "simllm_gateway_open_fds",
            "Open file descriptors of the watched process",
            pm.num_fds as f64,
        );
    }

    let (lat_mean, lat_n) = collector.latency_mean_count();
    summary(
        &mut out,
        "simllm_traffic_latency_seconds",
        "Total request latency of completed, non-abandoned requests",
        &[
            ("0.5", m.latency_p50_ms),
            ("0.95", m.latency_p95_ms),
            ("0.99", m.latency_p99_ms),
        ],
        lat_mean,
        lat_n,
    );
    let (ttft_mean, ttft_n) = collector.ttft_mean_count();
    summary(
        &mut out,
        "simllm_traffic_ttft_seconds",
        "Time to first token of completed requests",
        &[
            ("0.5", m.ttft_p50_ms),
            ("0.95", m.ttft_p95_ms),
            ("0.99", collector.ttft_p99_ms()),
        ],
        ttft_mean,
        ttft_n,
    );

    out
}

fn metric(out: &mut String, name: &str, kind: &str, help: &str, samples: &[(String, f64)]) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} {kind}");
    for (l, v) in samples {
        let _ = writeln!(out, "{name}{l} {}", fmt_value(*v));
    }
}

fn summary(
    out: &mut String,
    name: &str,
    help: &str,
    quantiles_ms: &[(&str, f64)],
    mean_ms: f64,
    count: u64,
) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} summary");
    for (q, ms) in quantiles_ms {
        let v = if count == 0 { f64::NAN } else { ms / 1000.0 };
        let _ = writeln!(out, "{name}{{quantile=\"{q}\"}} {}", fmt_value(v));
    }
    let sum = if count == 0 {
        0.0
    } else {
        mean_ms / 1000.0 * count as f64
    };
    let _ = writeln!(out, "{name}_sum {}", fmt_value(sum));
    let _ = writeln!(out, "{name}_count {count}");
}

fn fmt_value(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "+Inf" } else { "-Inf" }.to_string()
    } else {
        format!("{v}")
    }
}

fn labels(pairs: &[(&str, &str)]) -> String {
    let inner: Vec<String> = pairs
        .iter()
        .map(|(k, v)| {
            let v = v
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n");
            format!("{k}=\"{v}\"")
        })
        .collect();
    format!("{{{}}}", inner.join(","))
}

/// Bind the metrics listener. Returns the bound address (useful with port 0).
pub async fn bind(addr: SocketAddr) -> std::io::Result<TcpListener> {
    TcpListener::bind(addr).await
}

/// Serve `GET /metrics` until `shutdown` turns true.
pub async fn serve(
    listener: TcpListener,
    collector: Arc<MetricsCollector>,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    let collector = collector.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle(stream, &collector).await {
                            tracing::debug!(error = %e, "metrics connection error");
                        }
                    });
                }
                Err(e) => tracing::warn!(error = %e, "metrics listener accept failed"),
            },
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
        }
    }
}

async fn handle(mut stream: TcpStream, collector: &MetricsCollector) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    // Read the request head (bounded); the body, if any, is ignored.
    let head_end = loop {
        let n = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "read timeout"))??;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 16 * 1024 {
            return respond(
                &mut stream,
                "431 Request Header Fields Too Large",
                "text/plain",
                "",
            )
            .await;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let mut parts = head.lines().next().unwrap_or_default().split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();
    let path = path.split('?').next().unwrap_or_default();

    match (method, path) {
        ("GET", "/metrics") => {
            let body = render(collector);
            respond(
                &mut stream,
                "200 OK",
                "text/plain; version=0.0.4; charset=utf-8",
                &body,
            )
            .await
        }
        ("GET", "/") | ("GET", "/health") => {
            respond(
                &mut stream,
                "200 OK",
                "text/plain",
                "simllm-traffic: see /metrics\n",
            )
            .await
        }
        ("GET", _) => respond(&mut stream, "404 Not Found", "text/plain", "not found\n").await,
        _ => {
            respond(
                &mut stream,
                "405 Method Not Allowed",
                "text/plain",
                "method not allowed\n",
            )
            .await
        }
    }
}

async fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::RequestResult;
    use crate::monitor::LoadStatus;

    fn result(success: bool, code: Option<u16>, model: &str) -> RequestResult {
        RequestResult {
            request_id: "r".into(),
            success,
            status_code: code,
            error: None,
            ttft_ms: Some(100.0),
            total_latency_ms: 500.0,
            tokens_received: 10,
            model: model.into(),
            persona: "p".into(),
            category: "c".into(),
            timestamp: chrono::Utc::now(),
            attempt: 0,
            abandoned: false,
        }
    }

    #[test]
    fn renders_counters_gauges_and_summaries() {
        let c = MetricsCollector::new();
        c.record(&result(true, None, "gpt-4"));
        c.record(&result(false, Some(429), "gpt-4"));
        c.record(&result(false, None, "a\"b"));
        c.record_retry();
        c.set_load_status(LoadStatus {
            phase: "spike".into(),
            target_rps: Some(12.5),
            active_users: 7,
            users_cap: 7,
            paused: false,
        });
        let text = render(&c);
        assert!(text.contains("simllm_traffic_requests_total{model=\"gpt-4\"} 2"));
        assert!(text.contains("simllm_traffic_requests_total{model=\"a\\\"b\"} 1"));
        assert!(text.contains("simllm_traffic_errors_total{code=\"429\"} 1"));
        assert!(text.contains("simllm_traffic_errors_total{code=\"none\"} 1"));
        assert!(text.contains("simllm_traffic_retries_total 1"));
        assert!(text.contains("simllm_traffic_target_rps 12.5"));
        assert!(text.contains("simllm_traffic_active_users 7"));
        assert!(text.contains("simllm_traffic_phase_info{phase=\"spike\"} 1"));
        assert!(text.contains("# TYPE simllm_traffic_latency_seconds summary"));
        assert!(text.contains("simllm_traffic_latency_seconds_count 1"));
        // every sample line is "name[labels] value"
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            assert_eq!(line.rsplitn(2, ' ').count(), 2, "{line}");
        }
    }

    #[tokio::test]
    async fn serves_metrics_over_http() {
        let collector = Arc::new(MetricsCollector::new());
        collector.record(&result(true, None, "gpt-4"));
        let listener = bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = watch::channel(false);
        let server = tokio::spawn(serve(listener, collector, rx));

        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://{addr}/metrics"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert!(resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/plain; version=0.0.4"));
        let body = resp.text().await.unwrap();
        assert!(body.contains("simllm_traffic_success_total 1"));

        let resp = client
            .get(format!("http://{addr}/nope"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);

        tx.send(true).unwrap();
        server.await.unwrap();
    }
}

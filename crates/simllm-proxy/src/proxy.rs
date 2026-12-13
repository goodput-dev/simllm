//! Main proxy implementation.
//!
//! Every request is forwarded to the upstream unchanged (method, path, query,
//! headers other than hop-by-hop ones, body), and the upstream response is
//! streamed back byte for byte, so SSE `event:` lines, NDJSON and binary
//! bodies survive. Along the way the proxy measures timing for the fitter
//! (TTFT and inter-token latency of streamed responses) and can record each
//! exchange to a JSON Lines file for `simllm serve --replay`.

use std::sync::Arc;

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, get, post},
    Router,
};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use tracing::{info, warn};

use simllm_core::types::ChatCompletionRequest;

use crate::capture::{TraceBuilder, TraceCollector};
use crate::config::ProxyConfig;
use crate::recording::{Exchange, Recorder};

/// Capture proxy server
pub struct CaptureProxy {
    config: ProxyConfig,
    client: Client,
    collector: Arc<TraceCollector>,
    recorder: Option<Recorder>,
}

impl CaptureProxy {
    /// Create a new capture proxy
    pub fn new(config: ProxyConfig) -> Self {
        let collector = Arc::new(TraceCollector::new(config.trace_output.clone()));
        let recorder = config
            .record
            .as_ref()
            .and_then(|p| match Recorder::open(p) {
                Ok(r) => Some(r),
                Err(e) => {
                    warn!("cannot open recording file {}: {e}", p.display());
                    None
                }
            });
        Self {
            config,
            client: Client::builder()
                .build()
                .expect("Failed to create HTTP client"),
            collector,
            recorder,
        }
    }

    /// Get a clone of the trace collector
    pub fn collector(&self) -> Arc<TraceCollector> {
        self.collector.clone()
    }

    /// Build the axum router
    pub fn router(self) -> Router {
        let state = Arc::new(self);
        Router::new()
            .route("/proxy/traces", get(get_traces))
            .route("/proxy/flush", post(flush_traces))
            .route("/", any(forward))
            .route("/*path", any(forward))
            .with_state(state)
    }
}

type ProxyState = Arc<CaptureProxy>;

const HOP_BY_HOP: &[&str] = &[
    "host",
    "content-length",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "upgrade",
    "te",
    "trailer",
    "proxy-authorization",
    "proxy-connection",
];

/// Model-call paths whose timing feeds the fitter.
fn is_model_call(path: &str) -> bool {
    path.ends_with("/chat/completions")
        || path.ends_with("/completions")
        || path.ends_with("/messages")
        || path.ends_with("/responses")
        || path.contains(":generateContent")
        || path.contains(":streamGenerateContent")
        || path.ends_with("/converse")
        || path.ends_with("/converse-stream")
        || path.ends_with("/chat")
        || path.ends_with("/api/generate")
}

/// Whether one SSE event / NDJSON line carries generated output.
fn carries_output(event: &str) -> bool {
    event.contains("\"delta\"")
        || event.contains("\"content\"")
        || event.contains("\"text\"")
        || event.contains("\"response\"")
}

async fn forward(State(proxy): State<ProxyState>, req: Request) -> Response {
    let request_id = uuid::Uuid::new_v4().to_string();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();
    let headers = req.headers().clone();
    let body = match axum::body::to_bytes(req.into_body(), usize::MAX).await {
        Ok(b) => b,
        Err(e) => {
            return (StatusCode::BAD_REQUEST, format!("Failed to read body: {e}")).into_response()
        }
    };
    let json: Option<Value> = serde_json::from_slice(&body).ok();
    let model_call = is_model_call(&path);
    let model = json
        .as_ref()
        .and_then(|j| j.get("model"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "unknown".into());
    let streaming = json
        .as_ref()
        .and_then(|j| j.get("stream"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || path.contains("stream");

    let mut url = format!(
        "{}{}",
        proxy.config.upstream_url.trim_end_matches('/'),
        path
    );
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query);
    }
    let mut rb = proxy.client.request(method.clone(), &url);
    for (name, value) in headers.iter() {
        if !HOP_BY_HOP.contains(&name.as_str()) {
            rb = rb.header(name, value);
        }
    }
    if let Some(key) = &proxy.config.api_key {
        if path.ends_with("/messages") {
            if !headers.contains_key("x-api-key") {
                rb = rb.header("x-api-key", key);
            }
        } else if !headers.contains_key("authorization") {
            rb = rb.header("authorization", format!("Bearer {key}"));
        }
    }
    if !body.is_empty() {
        rb = rb.body(body.clone());
    }

    // The clock starts before the upstream call, so TTFT includes it.
    let mut trace = TraceBuilder::new(request_id.clone(), model.clone(), streaming);
    if model_call && path.ends_with("/chat/completions") {
        if let Ok(r) = serde_json::from_slice::<ChatCompletionRequest>(&body) {
            trace.set_input_tokens(r.estimate_input_tokens());
        }
    }
    info!(request_id = %request_id, %method, %path, model = %model, streaming, "proxying");

    let upstream = match rb.send().await {
        Ok(r) => r,
        Err(e) => {
            warn!(request_id = %request_id, "Upstream request failed: {}", e);
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {e}")).into_response();
        }
    };
    let status = upstream.status();
    trace.set_status_code(status.as_u16());
    let mut resp_headers = HeaderMap::new();
    for (name, value) in upstream.headers() {
        if !HOP_BY_HOP.contains(&name.as_str()) {
            if let Ok(n) = HeaderName::from_bytes(name.as_str().as_bytes()) {
                resp_headers.insert(n, value.clone());
            }
        }
    }
    let content_type = upstream
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let event_stream = content_type
        .as_deref()
        .map(|c| c.contains("event-stream") || c.contains("ndjson"))
        .unwrap_or(false);

    let mut exchange = Exchange {
        method: method.to_string(),
        path: path.clone(),
        query,
        request: Exchange::request_value(&body),
        status: status.as_u16(),
        content_type: content_type.clone(),
        response: None,
        response_base64: None,
        ttft_ms: None,
        duration_ms: None,
        timestamp: Some(chrono::Utc::now().to_rfc3339()),
    };

    let proxy2 = proxy.clone();
    let out = async_stream::stream! {
        let started = std::time::Instant::now();
        let mut first: Option<f64> = None;
        let mut all: Vec<u8> = Vec::new();
        let mut pending = String::new();
        let mut usage_tokens: Option<u32> = None;
        let mut stream = upstream.bytes_stream();
        let mut error: Option<String> = None;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) => {
                    if first.is_none() {
                        first = Some(started.elapsed().as_secs_f64() * 1000.0);
                    }
                    all.extend_from_slice(&chunk);
                    if model_call && streaming && event_stream && status.is_success() {
                        pending.push_str(&String::from_utf8_lossy(&chunk));
                        // SSE events end with a blank line, NDJSON records with a newline.
                        let sep = if pending.contains("\n\n") || !pending.contains('\n') { "\n\n" } else { "\n" };
                        while let Some(end) = pending.find(sep) {
                            let ev: String = pending.drain(..end + sep.len()).collect();
                            if carries_output(&ev) {
                                trace.token_received();
                            }
                        }
                    }
                    yield Ok::<Bytes, std::io::Error>(chunk);
                }
                Err(e) => {
                    warn!("Upstream stream error: {e}");
                    error = Some(e.to_string());
                    break;
                }
            }
        }
        if !status.is_success() {
            error = Some(String::from_utf8_lossy(&all).into_owned());
        } else if !streaming {
            usage_tokens = output_tokens_from(&all);
        }
        if let Some(e) = error {
            trace.set_error(e);
        }
        if let Some(n) = usage_tokens {
            trace.set_output_tokens(n);
        }
        if model_call {
            proxy2.collector.record(trace.build());
        }
        if let Some(rec) = &proxy2.recorder {
            exchange.set_response(&all);
            exchange.ttft_ms = first;
            exchange.duration_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
            rec.write(&exchange);
        }
    };
    let mut resp = Response::new(Body::from_stream(out));
    *resp.status_mut() = status;
    *resp.headers_mut() = resp_headers;
    resp
}

/// Output token count from a non-streamed response's usage block (OpenAI,
/// Anthropic, Gemini, Bedrock, Cohere and Ollama spellings).
fn output_tokens_from(body: &[u8]) -> Option<u32> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let usage = v
        .get("usage")
        .or_else(|| v.get("usageMetadata"))
        .or_else(|| v.pointer("/meta/billed_units"))
        .unwrap_or(&v);
    [
        "completion_tokens",
        "output_tokens",
        "candidatesTokenCount",
        "outputTokens",
        "eval_count",
    ]
    .iter()
    .find_map(|k| usage.get(*k).and_then(Value::as_u64))
    .map(|n| n as u32)
}

/// Get captured traces
async fn get_traces(State(proxy): State<ProxyState>) -> Response {
    let dataset = proxy.collector.to_dataset();
    let json = serde_json::to_string_pretty(&dataset).unwrap_or_default();
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json")
        .body(Body::from(json))
        .unwrap()
}

/// Flush traces to file
async fn flush_traces(State(proxy): State<ProxyState>) -> Response {
    match proxy.collector.flush() {
        Ok(()) => (StatusCode::OK, "Traces flushed").into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Flush failed: {}", e),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_spellings() {
        assert_eq!(
            output_tokens_from(br#"{"usage":{"completion_tokens":7}}"#),
            Some(7)
        );
        assert_eq!(
            output_tokens_from(br#"{"usage":{"output_tokens":3}}"#),
            Some(3)
        );
        assert_eq!(
            output_tokens_from(br#"{"usageMetadata":{"candidatesTokenCount":4}}"#),
            Some(4)
        );
        assert_eq!(output_tokens_from(br#"{"eval_count":9}"#), Some(9));
        assert_eq!(output_tokens_from(b"not json"), None);
    }
}

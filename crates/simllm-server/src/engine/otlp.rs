//! OTLP GenAI trace emitter: one span per simulated model call, carrying the
//! OpenTelemetry GenAI semantic-convention attributes (`gen_ai.*`), exported
//! as OTLP/HTTP JSON to `<endpoint>/v1/traces` in batches.
//!
//! This is separate from `observability.otel`, which exports simllm's own
//! internal tracing spans over gRPC. The GenAI emitter produces the spans an
//! instrumented application would see for its LLM calls, so a trace store
//! (LMStore, Jaeger, Tempo, ...) can be filled with realistic GenAI traffic.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::state::{GenAiRecord, RecordSink};

/// Where and how to export.
#[derive(Debug, Clone)]
pub struct OtlpGenAiConfig {
    /// Collector base URL, e.g. `http://localhost:4318`. `/v1/traces` is
    /// appended unless the URL already ends with it.
    pub endpoint: String,
    pub service_name: String,
    pub headers: BTreeMap<String, String>,
    /// Flush at least this often.
    pub flush_interval: Duration,
    /// Flush as soon as this many spans are queued.
    pub max_batch: usize,
}

impl OtlpGenAiConfig {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            service_name: "simllm".into(),
            headers: BTreeMap::new(),
            flush_interval: Duration::from_millis(1000),
            max_batch: 512,
        }
    }

    pub fn traces_url(&self) -> String {
        let e = self.endpoint.trim_end_matches('/');
        if e.ends_with("/v1/traces") {
            e.to_string()
        } else {
            format!("{e}/v1/traces")
        }
    }
}

/// A [`RecordSink`] that queues spans for a background exporter task. Spans
/// are dropped (with a warning) when the queue is full, so a slow collector
/// never slows the simulated provider down.
pub struct OtlpGenAiSink {
    tx: mpsc::Sender<Value>,
}

impl OtlpGenAiSink {
    /// Starts the exporter task on the current Tokio runtime.
    pub fn spawn(cfg: OtlpGenAiConfig) -> Self {
        let (tx, rx) = mpsc::channel(16_384);
        tokio::spawn(export_loop(cfg, rx));
        Self { tx }
    }
}

impl RecordSink for OtlpGenAiSink {
    fn record(&self, r: GenAiRecord) {
        if self.tx.try_send(span_json(&r)).is_err() {
            tracing::warn!("OTLP GenAI queue full; dropping span");
        }
    }
}

async fn export_loop(cfg: OtlpGenAiConfig, mut rx: mpsc::Receiver<Value>) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("reqwest client");
    let url = cfg.traces_url();
    let mut buf: Vec<Value> = Vec::new();
    let mut tick = tokio::time::interval(cfg.flush_interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let (closed, ticked) = tokio::select! {
            msg = rx.recv() => match msg {
                Some(span) => { buf.push(span); (false, false) }
                None => (true, false),
            },
            _ = tick.tick() => (false, true),
        };
        if !buf.is_empty() && (ticked || closed || buf.len() >= cfg.max_batch) {
            let spans: Vec<Value> = std::mem::take(&mut buf);
            let body = export_request(&cfg.service_name, spans);
            let mut req = client.post(&url).json(&body);
            for (k, v) in &cfg.headers {
                req = req.header(k, v);
            }
            match req.send().await {
                Ok(r) if r.status().is_success() => {}
                Ok(r) => tracing::warn!("OTLP GenAI export to {url} returned {}", r.status()),
                Err(e) => tracing::warn!("OTLP GenAI export to {url} failed: {e}"),
            }
        }
        if closed {
            return;
        }
    }
}

/// Wraps spans in an `ExportTraceServiceRequest` (OTLP/JSON encoding).
pub fn export_request(service_name: &str, spans: Vec<Value>) -> Value {
    json!({"resourceSpans": [{
        "resource": {"attributes": [
            kv("service.name", json!(service_name)),
            kv("service.version", json!(env!("CARGO_PKG_VERSION"))),
            kv("telemetry.sdk.name", json!("simllm")),
        ]},
        "scopeSpans": [{
            "scope": {"name": "simllm.genai", "version": env!("CARGO_PKG_VERSION")},
            "spans": spans,
        }],
    }]})
}

fn kv(key: &str, v: Value) -> Value {
    let value = match v {
        Value::String(s) => json!({"stringValue": s}),
        Value::Bool(b) => json!({"boolValue": b}),
        Value::Number(n) if n.is_i64() || n.is_u64() => json!({"intValue": n.to_string()}),
        Value::Number(n) => json!({"doubleValue": n}),
        Value::Array(a) => json!({"arrayValue": {"values": a.into_iter()
            .map(|x| kv("", x)["value"].clone()).collect::<Vec<_>>()}}),
        other => json!({"stringValue": other.to_string()}),
    };
    json!({"key": key, "value": value})
}

fn nanos(t: SystemTime) -> u128 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

fn hex_id(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    for _ in 0..bytes {
        out.push_str(&format!("{:02x}", rand::random::<u8>()));
    }
    out
}

/// Builds one OTLP/JSON span for a model call.
pub fn span_json(r: &GenAiRecord) -> Value {
    let start = nanos(r.start);
    let end = start + r.duration.as_nanos();
    let u = &r.usage;
    let mut attrs = vec![
        kv("gen_ai.operation.name", json!(r.op)),
        kv("gen_ai.provider.name", json!(r.provider)),
        kv("gen_ai.system", json!(r.provider)),
        kv("gen_ai.request.model", json!(r.model)),
        kv("gen_ai.response.model", json!(r.response_model)),
        kv("gen_ai.response.id", json!(r.request_id)),
        kv("gen_ai.usage.input_tokens", json!(u.input)),
        kv("gen_ai.usage.output_tokens", json!(u.completion())),
        kv("simllm.stream", json!(r.stream)),
        kv("simllm.aborted", json!(r.aborted)),
    ];
    if r.ttft_ms > 0.0 {
        attrs.push(kv("simllm.ttft_ms", json!(r.ttft_ms)));
    }
    if u.cached > 0 {
        attrs.push(kv("gen_ai.usage.cache_read.input_tokens", json!(u.cached)));
    }
    if u.cache_write > 0 {
        attrs.push(kv(
            "gen_ai.usage.cache_creation.input_tokens",
            json!(u.cache_write),
        ));
    }
    if u.reasoning > 0 {
        attrs.push(kv(
            "gen_ai.usage.reasoning.output_tokens",
            json!(u.reasoning),
        ));
    }
    if !r.finish_reasons.is_empty() {
        attrs.push(kv(
            "gen_ai.response.finish_reasons",
            json!(r.finish_reasons),
        ));
    }
    let mut status = json!({"code": 1});
    if let Some(code) = r.error {
        attrs.push(kv("error.type", json!(code.to_string())));
        attrs.push(kv("http.response.status_code", json!(code)));
        status = json!({"code": 2, "message": format!("HTTP {code}")});
    } else if r.aborted {
        attrs.push(kv("error.type", json!("aborted")));
        status = json!({"code": 2, "message": "stream aborted"});
    }
    json!({
        "traceId": hex_id(16),
        "spanId": hex_id(8),
        "name": format!("{} {}", r.op, r.model),
        "kind": 3,
        "startTimeUnixNano": start.to_string(),
        "endTimeUnixNano": end.to_string(),
        "attributes": attrs,
        "status": status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Usage;

    fn attr<'a>(span: &'a Value, key: &str) -> Option<&'a Value> {
        span["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["key"] == key)
            .map(|a| &a["value"])
    }

    #[test]
    fn span_has_genai_attributes() {
        let r = GenAiRecord {
            provider: "openai",
            op: "chat",
            model: "gpt-4o".into(),
            response_model: "fast".into(),
            request_id: "req_1".into(),
            start: SystemTime::now(),
            duration: Duration::from_millis(120),
            ttft_ms: 40.0,
            usage: Usage {
                input: 100,
                cached: 64,
                cache_write: 0,
                output: 20,
                reasoning: 5,
            },
            finish_reasons: vec!["stop"],
            error: None,
            aborted: false,
            stream: true,
        };
        let s = span_json(&r);
        assert_eq!(s["name"], "chat gpt-4o");
        assert_eq!(s["traceId"].as_str().unwrap().len(), 32);
        assert_eq!(s["spanId"].as_str().unwrap().len(), 16);
        assert_eq!(
            attr(&s, "gen_ai.usage.input_tokens").unwrap()["intValue"],
            "100"
        );
        assert_eq!(
            attr(&s, "gen_ai.usage.output_tokens").unwrap()["intValue"],
            "25"
        );
        assert_eq!(
            attr(&s, "gen_ai.usage.cache_read.input_tokens").unwrap()["intValue"],
            "64"
        );
        assert_eq!(
            attr(&s, "gen_ai.response.finish_reasons").unwrap()["arrayValue"]["values"][0]
                ["stringValue"],
            "stop"
        );
        assert_eq!(s["status"]["code"], 1);
        let end: u128 = s["endTimeUnixNano"].as_str().unwrap().parse().unwrap();
        let start: u128 = s["startTimeUnixNano"].as_str().unwrap().parse().unwrap();
        assert_eq!(end - start, 120_000_000);
    }

    #[test]
    fn traces_url_appends_path_once() {
        assert_eq!(
            OtlpGenAiConfig::new("http://c:4318/").traces_url(),
            "http://c:4318/v1/traces"
        );
        assert_eq!(
            OtlpGenAiConfig::new("http://c:4318/v1/traces").traces_url(),
            "http://c:4318/v1/traces"
        );
    }
}

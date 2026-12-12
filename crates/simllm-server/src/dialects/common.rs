//! Helpers shared by the dialect modules.

use std::collections::HashMap;
use std::convert::Infallible;
use std::time::Duration;

use axum::{
    http::{HeaderMap, HeaderValue},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use futures_util::Stream;
use serde_json::Value;

use crate::engine::Dialect;

/// Where a request came from: its dialect, a model fixed by the URL (Azure
/// deployments, Gemini, Bedrock), and a `?key=` query parameter.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub dialect: Dialect,
    pub model: Option<String>,
    pub query: HashMap<String, String>,
    pub headers: HeaderMap,
    /// Base URL for links back to this server (image URLs).
    pub base_url: String,
}

impl Ctx {
    pub fn new(dialect: Dialect, headers: HeaderMap, query: HashMap<String, String>) -> Self {
        let host = headers
            .get("host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("localhost:8080")
            .to_string();
        Self {
            dialect,
            model: None,
            query,
            headers,
            base_url: format!("http://{host}"),
        }
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn query_key(&self) -> Option<&str> {
        self.query.get("key").map(String::as_str)
    }

    /// The model from the URL, else the body's `model`.
    pub fn model(&self, body: &Value) -> Option<String> {
        self.model
            .clone()
            .or_else(|| body.get("model").and_then(Value::as_str).map(String::from))
    }
}

pub fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

pub fn u32_of(v: &Value, k: &str) -> Option<u32> {
    v.get(k)
        .and_then(Value::as_u64)
        .map(|n| n.min(u32::MAX as u64) as u32)
}

pub fn b(v: &Value, k: &str) -> Option<bool> {
    v.get(k).and_then(Value::as_bool)
}

pub fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// `stop`: a string or a list of strings.
pub fn string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn json(v: Value) -> Response {
    Json(v).into_response()
}

pub fn set_header(resp: &mut Response, k: &'static str, v: &str) {
    if let Ok(v) = HeaderValue::from_str(v) {
        resp.headers_mut().insert(k, v);
    }
}

/// `data: <json>` (optionally with an `event:` name).
pub fn event(name: Option<&str>, v: &Value) -> Event {
    let e = Event::default().data(v.to_string());
    match name {
        Some(n) => e.event(n),
        None => e,
    }
}

pub fn sse<S>(stream: S) -> Response
where
    S: Stream<Item = Event> + Send + 'static,
{
    use futures_util::StreamExt;
    Sse::new(stream.map(Ok::<_, Infallible>))
        .keep_alive(KeepAlive::default().interval(Duration::from_secs(15)))
        .into_response()
}

/// Newline-delimited JSON streaming body (Ollama, Cohere v1).
pub fn ndjson<S>(stream: S, content_type: &'static str) -> Response
where
    S: Stream<Item = Value> + Send + 'static,
{
    use futures_util::StreamExt;
    let body = axum::body::Body::from_stream(stream.map(|v| Ok::<_, Infallible>(format!("{v}\n"))));
    let mut r = Response::new(body);
    r.headers_mut()
        .insert("content-type", HeaderValue::from_static(content_type));
    r
}

/// Raw byte stream body.
pub fn bytes_stream<S>(stream: S, content_type: &'static str) -> Response
where
    S: Stream<Item = bytes::Bytes> + Send + 'static,
{
    use futures_util::StreamExt;
    let body = axum::body::Body::from_stream(stream.map(Ok::<_, Infallible>));
    let mut r = Response::new(body);
    r.headers_mut()
        .insert("content-type", HeaderValue::from_static(content_type));
    r
}

/// Flatten OpenAI-style content (string or parts) to text; images and audio
/// add a fixed token cost.
pub fn openai_content(v: Option<&Value>) -> (String, u32) {
    match v {
        Some(Value::String(s)) => (s.clone(), 0),
        Some(Value::Array(parts)) => {
            let mut text = String::new();
            let mut extra = 0;
            for p in parts {
                match s(p, "type") {
                    Some("text") | Some("input_text") | Some("output_text") => {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(s(p, "text").unwrap_or(""));
                    }
                    Some("image_url") | Some("input_image") => extra += 85,
                    Some("input_audio") => extra += 100,
                    Some("file") | Some("input_file") => extra += 500,
                    Some("refusal") => text.push_str(s(p, "refusal").unwrap_or("")),
                    _ => {}
                }
            }
            (text, extra)
        }
        _ => (String::new(), 0),
    }
}

/// A field under its camelCase or snake_case name (Google APIs accept both).
pub fn g<'a>(v: &'a Value, camel: &str, snake: &str) -> Option<&'a Value> {
    v.get(camel).or_else(|| v.get(snake))
}

/// Copy the dialect headers of `from` (rate limits, request ids) onto `to`.
pub fn copy_headers(from: &Response, to: &mut Response) {
    for (k, v) in from.headers() {
        if k != "content-type" && k != "content-length" {
            to.headers_mut().insert(k.clone(), v.clone());
        }
    }
}

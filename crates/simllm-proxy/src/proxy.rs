//! Main proxy implementation

use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, Sse},
        IntoResponse, Response,
    },
    routing::{any, post},
    Router,
};
use futures_util::{Stream, StreamExt};
use reqwest::Client;
use tokio::sync::mpsc;
use tracing::{info, warn};

use simllm_core::types::ChatCompletionRequest;

use crate::capture::{TraceBuilder, TraceCollector};
use crate::config::{ProxyConfig, TraceOutput};

/// Capture proxy server
pub struct CaptureProxy {
    config: ProxyConfig,
    client: Client,
    collector: Arc<TraceCollector>,
}

impl CaptureProxy {
    /// Create a new capture proxy
    pub fn new(config: ProxyConfig) -> Self {
        let collector = Arc::new(TraceCollector::new(config.trace_output.clone()));

        Self {
            config,
            client: Client::builder()
                .build()
                .expect("Failed to create HTTP client"),
            collector,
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
            // OpenAI-compatible endpoints
            .route("/v1/chat/completions", post(handle_chat_completions))
            // Anthropic-compatible endpoints
            .route("/v1/messages", post(handle_messages))
            // Pass through everything else
            .route("/*path", any(handle_passthrough))
            // Control endpoints
            .route("/proxy/traces", axum::routing::get(get_traces))
            .route("/proxy/flush", axum::routing::post(flush_traces))
            .with_state(state)
    }
}

/// State shared with handlers
type ProxyState = Arc<CaptureProxy>;

/// Handle chat completions (OpenAI format)
async fn handle_chat_completions(
    State(proxy): State<ProxyState>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let request_id = uuid::Uuid::new_v4().to_string();

    // Parse request to extract model and check if streaming
    let chat_request: ChatCompletionRequest = match serde_json::from_str(&body) {
        Ok(r) => r,
        Err(e) => {
            warn!("Failed to parse request: {}", e);
            return (StatusCode::BAD_REQUEST, format!("Invalid request: {}", e)).into_response();
        }
    };

    let is_streaming = chat_request.stream;
    let model = chat_request.model.clone();
    let input_tokens = chat_request.estimate_input_tokens();

    info!(
        request_id = %request_id,
        model = %model,
        streaming = is_streaming,
        "Proxying chat completion request"
    );

    // Forward to upstream
    let upstream_url = format!("{}/v1/chat/completions", proxy.config.upstream_url);

    let mut req_builder = proxy.client.post(&upstream_url).body(body);

    // Copy relevant headers
    if let Some(auth) = headers.get("authorization") {
        req_builder = req_builder.header("authorization", auth);
    } else if let Some(api_key) = &proxy.config.api_key {
        req_builder = req_builder.header("authorization", format!("Bearer {}", api_key));
    }

    if let Some(content_type) = headers.get("content-type") {
        req_builder = req_builder.header("content-type", content_type);
    } else {
        req_builder = req_builder.header("content-type", "application/json");
    }

    let response = match req_builder.send().await {
        Ok(r) => r,
        Err(e) => {
            warn!(request_id = %request_id, "Upstream request failed: {}", e);
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {}", e)).into_response();
        }
    };

    let status = response.status();
    let mut trace_builder = TraceBuilder::new(request_id.clone(), model, is_streaming);
    trace_builder.set_input_tokens(input_tokens);
    trace_builder.set_status_code(status.as_u16());

    if !status.is_success() {
        let error_body = response.text().await.unwrap_or_default();
        trace_builder.set_error(error_body.clone());
        let trace = trace_builder.build();
        proxy.collector.record(trace);
        return (status, error_body).into_response();
    }

    if is_streaming {
        // Handle streaming response with capture
        let collector = proxy.collector.clone();
        let stream = capture_streaming_response(response, trace_builder, collector);

        Sse::new(stream).into_response()
    } else {
        // Handle non-streaming response
        let body = response.text().await.unwrap_or_default();

        // Try to extract output tokens from response
        if let Ok(resp) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(usage) = resp.get("usage") {
                if let Some(output) = usage.get("completion_tokens").and_then(|v| v.as_u64()) {
                    for _ in 0..output {
                        trace_builder.token_received();
                    }
                }
            }
        }

        let trace = trace_builder.build();
        proxy.collector.record(trace);

        Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    }
}

/// Handle messages (Anthropic format) - similar to chat completions
async fn handle_messages(
    State(proxy): State<ProxyState>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let request_id = uuid::Uuid::new_v4().to_string();

    // Parse to check streaming
    let request_json: serde_json::Value = match serde_json::from_str(&body) {
        Ok(r) => r,
        Err(e) => {
            warn!("Failed to parse request: {}", e);
            return (StatusCode::BAD_REQUEST, format!("Invalid request: {}", e)).into_response();
        }
    };

    let is_streaming = request_json
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let model = request_json
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    info!(
        request_id = %request_id,
        model = %model,
        streaming = is_streaming,
        "Proxying messages request"
    );

    // Forward to upstream
    let upstream_url = format!("{}/v1/messages", proxy.config.upstream_url);

    let mut req_builder = proxy.client.post(&upstream_url).body(body);

    // Copy relevant headers
    for (name, value) in headers.iter() {
        if name.as_str().starts_with("x-api-key")
            || name.as_str() == "anthropic-version"
            || name.as_str() == "content-type"
        {
            req_builder = req_builder.header(name, value);
        }
    }

    if let Some(api_key) = &proxy.config.api_key {
        req_builder = req_builder.header("x-api-key", api_key);
    }

    let response = match req_builder.send().await {
        Ok(r) => r,
        Err(e) => {
            warn!(request_id = %request_id, "Upstream request failed: {}", e);
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {}", e)).into_response();
        }
    };

    let status = response.status();
    let mut trace_builder = TraceBuilder::new(request_id, model, is_streaming);
    trace_builder.set_status_code(status.as_u16());

    if !status.is_success() {
        let error_body = response.text().await.unwrap_or_default();
        trace_builder.set_error(error_body.clone());
        let trace = trace_builder.build();
        proxy.collector.record(trace);
        return (status, error_body).into_response();
    }

    if is_streaming {
        let collector = proxy.collector.clone();
        let stream = capture_streaming_response(response, trace_builder, collector);
        Sse::new(stream).into_response()
    } else {
        let body = response.text().await.unwrap_or_default();
        let trace = trace_builder.build();
        proxy.collector.record(trace);

        Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    }
}

/// Capture streaming response and measure ITL
fn capture_streaming_response(
    response: reqwest::Response,
    mut trace_builder: TraceBuilder,
    collector: Arc<TraceCollector>,
) -> impl Stream<Item = Result<Event, std::convert::Infallible>> {
    async_stream::stream! {
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();

        while let Some(chunk_result) = stream.next().await {
            match chunk_result {
                Ok(chunk) => {
                    let chunk_str = String::from_utf8_lossy(&chunk);
                    buffer.push_str(&chunk_str);

                    // Parse SSE events from buffer
                    while let Some(event_end) = buffer.find("\n\n") {
                        let event_str = buffer[..event_end].to_string();
                        buffer = buffer[event_end + 2..].to_string();

                        // Check for content in the event
                        if event_str.contains("\"content\"") || event_str.contains("\"text\"") {
                            trace_builder.token_received();
                        }

                        // Check for [DONE] marker
                        if event_str.contains("[DONE]") || event_str.contains("message_stop") {
                            break;
                        }

                        // Forward the event
                        for line in event_str.lines() {
                            if let Some(data) = line.strip_prefix("data: ") {
                                yield Ok(Event::default().data(data));
                            }
                        }
                    }
                }
                Err(e) => {
                    warn!("Stream error: {}", e);
                    trace_builder.set_error(e.to_string());
                    break;
                }
            }
        }

        // Record final trace
        let trace = trace_builder.build();
        collector.record(trace);

        // Send [DONE] if not already sent
        yield Ok(Event::default().data("[DONE]"));
    }
}

/// Passthrough handler for other endpoints
async fn handle_passthrough(
    State(proxy): State<ProxyState>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();

    let upstream_url = format!("{}{}", proxy.config.upstream_url, path);

    let body = match axum::body::to_bytes(req.into_body(), usize::MAX).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("Failed to read body: {}", e),
            )
                .into_response();
        }
    };

    let mut req_builder = proxy.client.request(method, &upstream_url);

    // Copy headers
    for (name, value) in headers.iter() {
        req_builder = req_builder.header(name, value);
    }

    if !body.is_empty() {
        req_builder = req_builder.body(body);
    }

    match req_builder.send().await {
        Ok(response) => {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            Response::builder()
                .status(status)
                .body(Body::from(body))
                .unwrap()
        }
        Err(e) => (StatusCode::BAD_GATEWAY, format!("Upstream error: {}", e)).into_response(),
    }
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

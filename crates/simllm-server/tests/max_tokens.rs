//! Output limits are hard limits: simllm must never send more completion tokens
//! than `max_tokens` / `max_completion_tokens` allow, on any path, and must say
//! when it stopped because of the limit.

use axum::{body::Body, http::Request, routing::post, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

use simllm_core::config::Config;
use simllm_server::{routes, state::AppState};
use simllm_store::Store;

// Fast, error-free profile whose sampled lengths (mean 400) are far above the
// limits used below, so the limit is what ends each response.
const CONFIG: &str = r#"
server:
  listen: 127.0.0.1:0
  seed: 7
profiles:
  - name: test
    protocol: openai
    latency:
      ttft_ms: { dist: normal_pos, mean: 1, jitter_pct: 10 }
      itl_ms: { dist: normal_pos, mean: 0.05, jitter_pct: 10 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 400, dispersion: 0.1 }
bots:
  - name: default
    weight: 1.0
    prompt_set: general
"#;

fn app() -> Router {
    let config: Config = serde_yaml::from_str(CONFIG).unwrap();
    let state = AppState::new(config, Store::open_temporary().unwrap(), None);
    Router::new()
        .route("/v1/chat/completions", post(routes::chat_completions))
        .route("/v1/messages", post(routes::messages))
        .with_state(state)
}

async fn post_json(path: &str, body: Value) -> String {
    let req = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = app().oneshot(req).await.unwrap();
    assert!(resp.status().is_success(), "status {}", resp.status());
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn sse_events(body: &str) -> Vec<Value> {
    body.lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter(|d| *d != "[DONE]")
        .map(|d| serde_json::from_str(d).unwrap())
        .collect()
}

fn words(s: &str) -> u64 {
    s.split_whitespace().count() as u64
}

fn chat(limit_field: &str, limit: u32, stream: bool, seed: u64) -> Value {
    json!({
        "model": "test",
        "seed": seed,
        "stream": stream,
        "stream_options": { "include_usage": true },
        limit_field: limit,
        "messages": [{ "role": "user", "content": "Hi" }]
    })
}

#[tokio::test]
async fn non_streaming_respects_max_tokens_and_max_completion_tokens() {
    for field in ["max_tokens", "max_completion_tokens"] {
        for seed in 0..10 {
            let body: Value = serde_json::from_str(
                &post_json("/v1/chat/completions", chat(field, 40, false, seed)).await,
            )
            .unwrap();
            let choice = &body["choices"][0];
            let content = choice["message"]["content"].as_str().unwrap();
            let completion = body["usage"]["completion_tokens"].as_u64().unwrap();
            assert_eq!(completion, words(content), "{field} seed {seed}");
            assert_eq!(completion, 40, "{field} seed {seed}");
            assert_eq!(choice["finish_reason"], "length", "{field} seed {seed}");
        }
    }
}

#[tokio::test]
async fn streaming_respects_max_tokens_and_reports_usage() {
    for field in ["max_tokens", "max_completion_tokens"] {
        for seed in 0..10 {
            let events =
                sse_events(&post_json("/v1/chat/completions", chat(field, 40, true, seed)).await);
            let content: Vec<&str> = events
                .iter()
                .filter_map(|e| e["choices"][0]["delta"]["content"].as_str())
                .collect();
            assert_eq!(content.len(), 40, "{field} seed {seed}");
            assert_eq!(words(&content.concat()), 40, "{field} seed {seed}");

            let finish: Vec<&str> = events
                .iter()
                .filter_map(|e| e["choices"][0]["finish_reason"].as_str())
                .collect();
            assert_eq!(finish, ["length"], "{field} seed {seed}");

            let usage = events.last().unwrap();
            assert_eq!(usage["choices"], json!([]));
            assert_eq!(
                usage["usage"]["completion_tokens"], 40,
                "{field} seed {seed}"
            );
        }
    }
}

#[tokio::test]
async fn generous_limit_ends_with_stop() {
    let body: Value = serde_json::from_str(
        &post_json(
            "/v1/chat/completions",
            chat("max_tokens", 1_000_000, false, 3),
        )
        .await,
    )
    .unwrap();
    assert_eq!(body["choices"][0]["finish_reason"], "stop");
    let completion = body["usage"]["completion_tokens"].as_u64().unwrap();
    assert_eq!(
        completion,
        words(body["choices"][0]["message"]["content"].as_str().unwrap())
    );
}

#[tokio::test]
async fn anthropic_messages_respect_max_tokens() {
    let req = |stream: bool| {
        json!({
            "model": "test",
            "max_tokens": 25,
            "stream": stream,
            "messages": [{ "role": "user", "content": "Hi" }]
        })
    };

    let body: Value = serde_json::from_str(&post_json("/v1/messages", req(false)).await).unwrap();
    assert_eq!(words(body["content"][0]["text"].as_str().unwrap()), 25);
    assert_eq!(body["usage"]["output_tokens"], 25);
    assert_eq!(body["stop_reason"], "max_tokens");

    let events = sse_events(&post_json("/v1/messages", req(true)).await);
    let text: String = events
        .iter()
        .filter_map(|e| e["delta"]["text"].as_str())
        .collect();
    assert_eq!(words(&text), 25);
    let delta = events
        .iter()
        .find(|e| e["type"] == "message_delta")
        .unwrap();
    assert_eq!(delta["delta"]["stop_reason"], "max_tokens");
    assert_eq!(delta["usage"]["output_tokens"], 25);
}

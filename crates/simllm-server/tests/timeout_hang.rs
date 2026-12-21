//! `errors.timeout`: without `hang_ms` the 504 comes right after the TTFT;
//! with `hang_ms` the request is held open first, so a client's own read
//! timeout fires before any response.

use std::time::{Duration, Instant};

use axum::{body::Body, http::Request, Router};
use serde_json::json;
use tower::ServiceExt;

use simllm_core::config::Config;
use simllm_server::state::AppState;
use simllm_store::Store;

const CONFIG: &str = r#"
server:
  listen: 127.0.0.1:0
  seed: 7
profiles:
  - name: timeout
    protocol: openai
    latency:
      ttft_ms: { dist: normal_pos, mean: 1, jitter_pct: 0 }
      itl_ms: { dist: normal_pos, mean: 0.05, jitter_pct: 0 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 20, dispersion: 0.5 }
    errors:
      timeout: { base_prob: 1.0 }
  - name: hang-short
    protocol: openai
    latency:
      ttft_ms: { dist: normal_pos, mean: 1, jitter_pct: 0 }
      itl_ms: { dist: normal_pos, mean: 0.05, jitter_pct: 0 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 20, dispersion: 0.5 }
    errors:
      timeout: { base_prob: 1.0, hang_ms: 1500 }
  - name: hang
    protocol: openai
    latency:
      ttft_ms: { dist: normal_pos, mean: 1, jitter_pct: 0 }
      itl_ms: { dist: normal_pos, mean: 0.05, jitter_pct: 0 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 20, dispersion: 0.5 }
    errors:
      timeout: { base_prob: 1.0, hang_ms: 600000 }
bots:
  - name: default
    weight: 1.0
    prompt_set: general
"#;

fn app() -> Router {
    let config: Config = serde_yaml::from_str(CONFIG).unwrap();
    let state = AppState::new(config, Store::open_temporary().unwrap(), None);
    simllm_server::app(state)
}

fn chat(model: &str, path: &str) -> Request<Body> {
    let body = if path.ends_with("/messages") {
        json!({ "model": model, "max_tokens": 10, "messages": [{ "role": "user", "content": "Hi" }] })
    } else {
        json!({ "model": model, "messages": [{ "role": "user", "content": "Hi" }] })
    };
    Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn timeout_without_hang_answers_at_once() {
    let app = app();
    let start = Instant::now();
    let resp = app
        .oneshot(chat("timeout", "/v1/chat/completions"))
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 504);
    assert!(
        start.elapsed() < Duration::from_millis(1000),
        "answered after {:?}",
        start.elapsed()
    );
}

#[tokio::test]
async fn hang_ms_delays_the_504() {
    let app = app();
    let start = Instant::now();
    let resp = app
        .oneshot(chat("hang-short", "/v1/chat/completions"))
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 504);
    assert!(
        start.elapsed() >= Duration::from_millis(1500),
        "answered after {:?}",
        start.elapsed()
    );
}

#[tokio::test]
async fn hang_outlasts_a_client_timeout_on_every_dialect() {
    for path in ["/v1/chat/completions", "/v1/messages"] {
        let res = tokio::time::timeout(
            Duration::from_millis(1500),
            app().oneshot(chat("hang", path)),
        )
        .await;
        assert!(res.is_err(), "{path}: expected the request to hang");
    }
}

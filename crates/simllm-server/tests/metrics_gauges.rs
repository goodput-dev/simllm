//! /metrics reports the load gauges and a non-zero ITL for streamed responses.

use axum::{body::Body, http::Request};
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
  - name: test
    protocol: openai
    latency:
      ttft_ms: { dist: normal_pos, mean: 1, jitter_pct: 10 }
      itl_ms: { dist: normal_pos, mean: 2, jitter_pct: 10 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 10, dispersion: 0.1 }
bots:
  - name: default
    weight: 1.0
    prompt_set: general
"#;

#[tokio::test]
async fn gauges_and_streamed_itl() {
    let handle = simllm_telemetry::init_prometheus().unwrap();
    let config: Config = serde_yaml::from_str(CONFIG).unwrap();
    let app = simllm_server::app(AppState::new(
        config,
        Store::open_temporary().unwrap(),
        Some(handle),
    ));
    let req = Request::post("/v1/chat/completions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"model": "test", "stream": true, "max_tokens": 8,
                "messages": [{"role": "user", "content": "hi"}]})
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let resp = app
        .oneshot(Request::get("/metrics").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let text = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(text.contains("simllm_current_rps"), "{text}");
    assert!(text.contains("simllm_queue_depth"), "{text}");
    let itl_sum: f64 = text
        .lines()
        .find(|l| l.starts_with("simllm_itl_seconds_sum"))
        .and_then(|l| l.rsplit(' ').next())
        .and_then(|v| v.parse().ok())
        .expect("simllm_itl_seconds_sum");
    assert!(itl_sum > 0.0, "streamed ITL recorded as 0: {itl_sum}");
}

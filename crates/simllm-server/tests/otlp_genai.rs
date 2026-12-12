//! The OTLP GenAI emitter posts one `gen_ai.*` span per model call to a
//! collector's `/v1/traces` endpoint as OTLP/HTTP JSON.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{body::Body, http::Request, routing::post, Json, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

use simllm_core::config::Config;
use simllm_server::engine::fixtures::Fixtures;
use simllm_server::engine::otlp::{OtlpGenAiConfig, OtlpGenAiSink};
use simllm_server::engine::state::Extras;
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
      itl_ms: { dist: normal_pos, mean: 0.05, jitter_pct: 10 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 20, dispersion: 0.1 }
bots:
  - name: default
    weight: 1.0
    prompt_set: general
"#;

fn attr<'a>(span: &'a Value, key: &str) -> &'a Value {
    &span["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["key"] == key)
        .unwrap_or_else(|| panic!("missing attribute {key}"))["value"]
}

#[tokio::test]
async fn exports_genai_spans_to_collector() {
    let received: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = received.clone();
    let collector = Router::new().route(
        "/v1/traces",
        post(move |Json(v): Json<Value>| {
            let sink = sink.clone();
            async move {
                sink.lock().unwrap().push(v);
                Json(json!({}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, collector).await.unwrap() });

    let mut cfg = OtlpGenAiConfig::new(format!("http://{addr}"));
    cfg.flush_interval = Duration::from_millis(50);
    cfg.service_name = "otlp-test".into();
    let config: Config = serde_yaml::from_str(CONFIG).unwrap();
    let state =
        AppState::new(config, Store::open_temporary().unwrap(), None).with_extras(Extras::new(
            Fixtures::default(),
            Some(Arc::new(OtlpGenAiSink::spawn(cfg))),
        ));
    let app = simllm_server::app(state);
    let req = Request::post("/v1/chat/completions")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"model": "test", "messages": [{"role": "user", "content": "hello there"}]})
                .to_string(),
        ))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert!(resp.status().is_success());
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    let mut export = None;
    for _ in 0..100 {
        if let Some(v) = received.lock().unwrap().first() {
            export = Some(v.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let export = export.expect("collector received no spans");
    let rs = &export["resourceSpans"][0];
    assert_eq!(
        rs["resource"]["attributes"][0]["value"]["stringValue"],
        "otlp-test"
    );
    let span = &rs["scopeSpans"][0]["spans"][0];
    assert_eq!(span["name"], "chat test");
    assert_eq!(attr(span, "gen_ai.operation.name")["stringValue"], "chat");
    assert_eq!(attr(span, "gen_ai.provider.name")["stringValue"], "openai");
    assert_eq!(attr(span, "gen_ai.request.model")["stringValue"], "test");
    assert_eq!(
        attr(span, "gen_ai.usage.output_tokens")["intValue"],
        body["usage"]["completion_tokens"].to_string()
    );
    assert_eq!(
        attr(span, "gen_ai.usage.input_tokens")["intValue"],
        body["usage"]["prompt_tokens"].to_string()
    );
    assert_eq!(span["status"]["code"], 1);
}

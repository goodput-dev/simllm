//! `simllm proxy --record` captures exchanges byte for byte (SSE event lines
//! included), and `simllm serve --replay` answers matching requests with them.

use serde_json::{json, Value};
use simllm_core::config::Config;
use simllm_proxy::{config::TraceOutput, recording, CaptureProxy, ProxyConfig};
use simllm_server::engine::{fixtures::Fixtures, replay::Replay, state::Extras};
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

async fn serve(app: axum::Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    format!("http://{addr}")
}

fn state(extras: Extras) -> AppState {
    let config: Config = serde_yaml::from_str(CONFIG).unwrap();
    AppState::new(config, Store::open_temporary().unwrap(), None).with_extras(extras)
}

#[tokio::test]
async fn record_through_proxy_then_replay() {
    let dir = std::env::temp_dir().join(format!("simllm-rr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rec.jsonl");
    let _ = std::fs::remove_file(&file);

    let upstream = serve(simllm_server::app(state(Extras::default()))).await;
    let proxy = CaptureProxy::new(ProxyConfig {
        listen: "127.0.0.1:0".into(),
        upstream_url: upstream,
        trace_output: TraceOutput::Memory,
        capture_streaming: true,
        api_key: None,
        record: Some(file.clone()),
    });
    let collector = proxy.collector();
    let proxy_url = serve(proxy.router()).await;
    let c = reqwest::Client::new();

    let chat = json!({"model": "test", "messages": [{"role": "user", "content": "hi"}]});
    let msgs = json!({"model": "test", "max_tokens": 50, "stream": true,
        "messages": [{"role": "user", "content": "hello"}]});
    let r1 = c
        .post(format!("{proxy_url}/v1/chat/completions"))
        .json(&chat)
        .send()
        .await
        .unwrap();
    assert_eq!(r1.status(), 200);
    let body1: Value = r1.json().await.unwrap();
    let r2 = c
        .post(format!("{proxy_url}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&msgs)
        .send()
        .await
        .unwrap();
    assert!(r2.headers()["content-type"]
        .to_str()
        .unwrap()
        .contains("event-stream"));
    let body2 = r2.text().await.unwrap();
    assert!(
        body2.contains("event: message_start"),
        "SSE event lines must pass through"
    );
    assert!(!body2.contains("[DONE]"));

    // Timing traces for the fitter: the non-streamed one has no TTFT.
    let mut traces = Vec::new();
    for _ in 0..50 {
        traces = collector.get_traces();
        if traces.len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(traces.len(), 2);
    let chat_trace = traces.iter().find(|t| !t.stream).unwrap();
    assert_eq!(chat_trace.ttft_ms, None);
    assert_eq!(
        chat_trace.output_tokens,
        Some(body1["usage"]["completion_tokens"].as_u64().unwrap() as u32)
    );
    assert!(traces.iter().find(|t| t.stream).unwrap().ttft_ms.is_some());

    let mut rec = Vec::new();
    for _ in 0..50 {
        rec = recording::load(&file).unwrap();
        if rec.len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(rec.len(), 2);

    // Replay: matching requests (any key order) get the recorded bytes.
    let replay = serve(simllm_server::app(state(
        Extras::new(Fixtures::default(), None).with_replay(Replay::new(rec)),
    )))
    .await;
    let reordered = json!({"messages": [{"content": "hi", "role": "user"}], "model": "test"});
    let a = c
        .post(format!("{replay}/v1/chat/completions"))
        .json(&reordered)
        .send()
        .await
        .unwrap();
    assert_eq!(a.headers()["x-simllm-replay"], "hit");
    assert_eq!(a.json::<Value>().await.unwrap(), body1);
    let b = c
        .post(format!("{replay}/v1/messages"))
        .json(&msgs)
        .send()
        .await
        .unwrap();
    assert_eq!(b.text().await.unwrap(), body2);
    // Unrecorded requests are simulated.
    let other = json!({"model": "test", "messages": [{"role": "user", "content": "new"}]});
    let m = c
        .post(format!("{replay}/v1/chat/completions"))
        .json(&other)
        .send()
        .await
        .unwrap();
    assert_eq!(m.status(), 200);
    assert!(m.headers().get("x-simllm-replay").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

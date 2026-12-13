//! Gateway abstraction for LLM routing.

mod direct;
mod litellm;
mod r#trait;
mod ultrallm;

use std::sync::Arc;

pub use direct::DirectGateway;
pub use litellm::LiteLLMGateway;
pub use r#trait::*;
pub use ultrallm::{UltraLLMGateway, ULTRALLM_HEALTH_PATH};

use crate::config::{GatewayConfig, GatewayType};

/// Build the gateway client described by `config`.
pub fn build_gateway(config: &GatewayConfig) -> Arc<dyn Gateway> {
    let url = config.effective_url();
    match config.gateway_type {
        GatewayType::LiteLLM => {
            let api_key = config.api_key.clone();
            tracing::info!(url = %url, has_api_key = api_key.is_some(), "Creating LiteLLM gateway");
            Arc::new(LiteLLMGateway::new(url, api_key))
        }
        GatewayType::UltraLLM => {
            let api_key = config.api_key.clone();
            tracing::info!(url = %url, has_api_key = api_key.is_some(), "Creating ultrallm gateway");
            Arc::new(UltraLLMGateway::new(url, api_key))
        }
        GatewayType::Direct | GatewayType::Custom => {
            tracing::info!(url = %url, "Creating direct gateway");
            Arc::new(DirectGateway::new(url))
        }
    }
}

/// Human-readable name of what the generator talks to, for dashboards:
/// `LiteLLM`, `ultrallm`, `direct` or `custom`, with the host and port of
/// the URL.
pub fn target_label(config: &GatewayConfig) -> String {
    let kind = match config.gateway_type {
        GatewayType::LiteLLM => "LiteLLM",
        GatewayType::UltraLLM => "ultrallm",
        GatewayType::Direct => "direct",
        GatewayType::Custom => "custom",
    };
    let url = config.effective_url();
    let host = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        kind.to_string()
    } else {
        format!("{kind} @ {host}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(t: GatewayType, url: &str) -> GatewayConfig {
        GatewayConfig {
            gateway_type: t,
            url: Some(url.to_string()),
            api_key: None,
            auto_start: None,
            health_check: Default::default(),
        }
    }

    #[test]
    fn labels_name_the_actual_target() {
        assert_eq!(
            target_label(&cfg(GatewayType::Direct, "http://127.0.0.1:8080")),
            "direct @ 127.0.0.1:8080"
        );
        assert_eq!(
            target_label(&cfg(GatewayType::LiteLLM, "https://gw.example.com/v1")),
            "LiteLLM @ gw.example.com"
        );
        assert_eq!(
            target_label(&cfg(GatewayType::Custom, "http://h:1")),
            "custom @ h:1"
        );
        assert_eq!(
            target_label(&cfg(GatewayType::UltraLLM, "http://localhost:4000")),
            "ultrallm @ localhost:4000"
        );
    }

    /// One-shot HTTP server answering every request with `status` and
    /// `body`, recording the request heads.
    async fn serve_once(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            let mut heads = Vec::new();
            for (status, body) in responses {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap();
                heads.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                s.write_all(resp.as_bytes()).await.unwrap();
            }
            heads
        });
        (url, handle)
    }

    #[tokio::test]
    async fn ultrallm_uses_bearer_key_and_health_route() {
        use futures_util::StreamExt;
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n\n";
        let (url, server) = serve_once(vec![("200 OK", "ok"), ("200 OK", sse)]).await;
        let mut c = cfg(GatewayType::UltraLLM, &url);
        c.api_key = Some("sk-abc".into());
        let gw = build_gateway(&c);
        assert_eq!(gw.gateway_type(), "ultrallm");
        assert!(gw.health_check().await.unwrap().healthy);
        let req = ChatRequest::new("gpt-4", vec![crate::user::ChatMessage::user("x")]);
        let mut resp = gw.chat_completion_stream(req).await.unwrap();
        let first = resp.stream.next().await.unwrap().unwrap();
        assert_eq!(first.content.as_deref(), Some("hi"));
        let heads = server.await.unwrap();
        assert!(heads[0].starts_with("GET /health HTTP/1.1"), "{}", heads[0]);
        assert!(heads[1].starts_with("POST /v1/chat/completions"));
        assert!(heads[1]
            .to_ascii_lowercase()
            .contains("authorization: bearer sk-abc"));
    }
}

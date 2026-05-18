//! LiteLLM gateway implementation.

use async_trait::async_trait;
use futures_util::{Stream, StreamExt};
use reqwest::Client;
use std::pin::Pin;
use std::time::{Duration, Instant};

use super::{
    ChatRequest, Gateway, GatewayError, GatewayResponse, GatewayStreamResponse, HealthStatus,
    StreamChunk, TokenUsage,
};

/// LiteLLM gateway implementation
pub struct LiteLLMGateway {
    client: Client,
    base_url: String,
    api_key: Option<String>,
}

impl LiteLLMGateway {
    /// Create a new LiteLLM gateway
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            client,
            base_url: base_url.into(),
            api_key,
        }
    }

    /// Build authorization header
    fn auth_header(&self) -> Option<String> {
        self.api_key.as_ref().map(|key| format!("Bearer {}", key))
    }
}

#[async_trait]
impl Gateway for LiteLLMGateway {
    async fn chat_completion(
        &self,
        request: ChatRequest,
    ) -> Result<GatewayResponse, GatewayError> {
        let start = Instant::now();
        let url = format!("{}/v1/chat/completions", self.base_url);

        let mut req = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&request);

        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }

        let response = req
            .send()
            .await
            .map_err(|e| GatewayError::Connection(e.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            let message = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(GatewayError::RateLimited);
            }

            return Err(GatewayError::Http {
                status: status.as_u16(),
                message,
            });
        }

        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| GatewayError::Parse(e.to_string()))?;

        let content = body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();

        let model_used = body["model"].as_str().unwrap_or("").to_string();

        let finish_reason = body["choices"][0]["finish_reason"]
            .as_str()
            .map(String::from);

        let usage = if let Some(usage_obj) = body.get("usage") {
            Some(TokenUsage {
                prompt_tokens: usage_obj["prompt_tokens"].as_u64().unwrap_or(0) as u32,
                completion_tokens: usage_obj["completion_tokens"].as_u64().unwrap_or(0) as u32,
                total_tokens: usage_obj["total_tokens"].as_u64().unwrap_or(0) as u32,
            })
        } else {
            None
        };

        Ok(GatewayResponse {
            content,
            model_used,
            latency_ms: start.elapsed().as_secs_f64() * 1000.0,
            usage,
            finish_reason,
        })
    }

    async fn chat_completion_stream(
        &self,
        mut request: ChatRequest,
    ) -> Result<GatewayStreamResponse, GatewayError> {
        request.stream = true;
        let url = format!("{}/v1/chat/completions", self.base_url);
        let started_at = Instant::now();

        let mut req = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&request);

        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }

        let response = req
            .send()
            .await
            .map_err(|e| GatewayError::Connection(e.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            let message = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(GatewayError::RateLimited);
            }

            return Err(GatewayError::Http {
                status: status.as_u16(),
                message,
            });
        }

        // Get model from response headers or use request model
        let model_used = request.model.clone();

        // Create stream from response bytes
        let byte_stream = response.bytes_stream();

        let stream = parse_sse_stream(byte_stream);

        Ok(GatewayStreamResponse {
            stream: Box::pin(stream),
            model_used,
            started_at,
        })
    }

    async fn health_check(&self) -> Result<HealthStatus, GatewayError> {
        let start = Instant::now();
        let url = format!("{}/health/liveliness", self.base_url);

        let response = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(5))
            .send()
            .await;

        match response {
            Ok(resp) if resp.status().is_success() => Ok(HealthStatus {
                healthy: true,
                latency_ms: start.elapsed().as_secs_f64() * 1000.0,
                details: None,
            }),
            Ok(resp) => Ok(HealthStatus {
                healthy: false,
                latency_ms: start.elapsed().as_secs_f64() * 1000.0,
                details: Some(format!("Status: {}", resp.status())),
            }),
            Err(e) => Ok(HealthStatus {
                healthy: false,
                latency_ms: start.elapsed().as_secs_f64() * 1000.0,
                details: Some(e.to_string()),
            }),
        }
    }

    async fn list_models(&self) -> Result<Vec<String>, GatewayError> {
        let url = format!("{}/v1/models", self.base_url);

        let mut req = self.client.get(&url);

        if let Some(auth) = self.auth_header() {
            req = req.header("Authorization", auth);
        }

        let response = req
            .send()
            .await
            .map_err(|e| GatewayError::Connection(e.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            let status_code = status.as_u16();
            let message = response.text().await.unwrap_or_default();
            return Err(GatewayError::Http {
                status: status_code,
                message,
            });
        }

        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| GatewayError::Parse(e.to_string()))?;

        let models = body["data"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m["id"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        Ok(models)
    }

    fn gateway_type(&self) -> &str {
        "litellm"
    }

    fn url(&self) -> &str {
        &self.base_url
    }
}

/// Parse SSE stream into StreamChunk stream
fn parse_sse_stream<S>(
    byte_stream: S,
) -> impl Stream<Item = Result<StreamChunk, GatewayError>>
where
    S: Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send + 'static,
{
    async_stream::stream! {
        let mut buffer = String::new();
        let mut is_first = true;

        tokio::pin!(byte_stream);

        while let Some(chunk_result) = byte_stream.next().await {
            let chunk = match chunk_result {
                Ok(c) => c,
                Err(e) => {
                    yield Err(GatewayError::Stream(e.to_string()));
                    return;
                }
            };

            // Append to buffer
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            // Process complete SSE events
            while let Some(event_end) = buffer.find("\n\n") {
                let event = buffer[..event_end].to_string();
                buffer = buffer[event_end + 2..].to_string();

                // Parse SSE event
                for line in event.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        if data == "[DONE]" {
                            yield Ok(StreamChunk {
                                content: None,
                                is_first: false,
                                is_final: true,
                                finish_reason: Some("stop".to_string()),
                            });
                            return;
                        }

                        // Parse JSON
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                            let content = json["choices"][0]["delta"]["content"]
                                .as_str()
                                .map(String::from);

                            let finish_reason = json["choices"][0]["finish_reason"]
                                .as_str()
                                .map(String::from);

                            let is_final = finish_reason.is_some();

                            yield Ok(StreamChunk {
                                content,
                                is_first,
                                is_final,
                                finish_reason,
                            });

                            is_first = false;
                        }
                    }
                }
            }
        }
    }
}

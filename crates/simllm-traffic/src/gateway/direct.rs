//! Direct SimLLM gateway implementation.

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use std::time::{Duration, Instant};

use super::{
    ChatRequest, Gateway, GatewayError, GatewayResponse, GatewayStreamResponse, HealthStatus,
    StreamChunk, TokenUsage,
};

/// Direct gateway to SimLLM (bypasses LiteLLM routing)
pub struct DirectGateway {
    client: Client,
    base_url: String,
}

impl DirectGateway {
    /// Create a new direct gateway to SimLLM
    pub fn new(base_url: impl Into<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            client,
            base_url: base_url.into(),
        }
    }
}

#[async_trait]
impl Gateway for DirectGateway {
    async fn chat_completion(
        &self,
        request: ChatRequest,
    ) -> Result<GatewayResponse, GatewayError> {
        let start = Instant::now();
        let url = format!("{}/v1/chat/completions", self.base_url);

        let response = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| GatewayError::Connection(e.to_string()))?;

        let status = response.status();
        tracing::debug!(status = %status, url = %url, "Direct gateway response received");

        if !status.is_success() {
            let message = response.text().await.unwrap_or_default();
            tracing::warn!(status = %status, message = %message, "Direct gateway request failed");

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
            .map_err(|e| {
                tracing::warn!(error = %e, "Failed to parse response JSON");
                GatewayError::Parse(e.to_string())
            })?;

        let content = body["choices"][0]["message"]["content"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| {
                tracing::warn!(body = %body, "No content in response choices");
                String::new()
            });

        let model_used = body["model"].as_str().unwrap_or("unknown").to_string();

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

        tracing::debug!(model = %request.model, url = %url, "Starting streaming request");

        let response = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "Connection error in streaming request");
                GatewayError::Connection(e.to_string())
            })?;

        let status = response.status();
        tracing::debug!(status = %status, "Streaming response status");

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

        let model_used = request.model.clone();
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
        let url = format!("{}/health", self.base_url);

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

        let response = self
            .client
            .get(&url)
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
        "direct"
    }

    fn url(&self) -> &str {
        &self.base_url
    }
}

/// Parse SSE stream into StreamChunk stream
fn parse_sse_stream<S>(
    byte_stream: S,
) -> impl futures_util::Stream<Item = Result<StreamChunk, GatewayError>>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send + 'static,
{
    async_stream::stream! {
        let mut buffer = String::new();
        let mut is_first = true;

        tokio::pin!(byte_stream);

        while let Some(chunk_result) = byte_stream.next().await {
            let chunk: bytes::Bytes = match chunk_result {
                Ok(c) => c,
                Err(e) => {
                    let err: GatewayError = GatewayError::Stream(e.to_string());
                    yield Err(err);
                    return;
                }
            };

            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(event_end) = buffer.find("\n\n") {
                let event = buffer[..event_end].to_string();
                buffer = buffer[event_end + 2..].to_string();

                for line in event.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        if data == "[DONE]" {
                            tracing::trace!("SSE stream complete - received [DONE]");
                            yield Ok(StreamChunk {
                                content: None,
                                is_first: false,
                                is_final: true,
                                finish_reason: Some("stop".to_string()),
                            });
                            return;
                        }

                        match serde_json::from_str::<serde_json::Value>(data) {
                            Ok(json) => {
                                let content = json["choices"][0]["delta"]["content"]
                                    .as_str()
                                    .map(String::from);

                                let finish_reason = json["choices"][0]["finish_reason"]
                                    .as_str()
                                    .map(String::from);

                                let is_final = finish_reason.is_some();

                                if content.is_some() {
                                    tracing::trace!(
                                        content_len = content.as_ref().map(|c| c.len()).unwrap_or(0),
                                        is_first,
                                        "SSE chunk received"
                                    );
                                }

                                yield Ok(StreamChunk {
                                    content,
                                    is_first,
                                    is_final,
                                    finish_reason,
                                });

                                is_first = false;
                            }
                            Err(e) => {
                                let preview = if data.len() > 100 { &data[..100] } else { data };
                                tracing::warn!(
                                    error = %e,
                                    data_preview = %preview,
                                    "SSE JSON parse failed - skipping chunk"
                                );
                                // Continue processing other chunks
                            }
                        }
                    }
                }
            }
        }
    }
}

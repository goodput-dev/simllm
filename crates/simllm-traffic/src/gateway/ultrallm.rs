//! ultrallm gateway implementation.
//!
//! ultrallm (Goodput's OpenAI-compatible gateway) serves
//! `/v1/chat/completions` with SSE streaming, authenticates with
//! `Authorization: Bearer <master key or API key>` and answers `GET /health`.

use async_trait::async_trait;

use super::{
    ChatRequest, Gateway, GatewayError, GatewayResponse, GatewayStreamResponse, HealthStatus,
    LiteLLMGateway,
};

/// Health route of ultrallm
pub const ULTRALLM_HEALTH_PATH: &str = "/health";

/// ultrallm gateway
pub struct UltraLLMGateway {
    inner: LiteLLMGateway,
}

impl UltraLLMGateway {
    /// Create a client for the ultrallm at `base_url`, sending `api_key` (its
    /// master key or an API key) as a bearer token.
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        Self {
            inner: LiteLLMGateway::openai_compatible(
                base_url,
                api_key,
                "ultrallm",
                ULTRALLM_HEALTH_PATH,
            ),
        }
    }
}

#[async_trait]
impl Gateway for UltraLLMGateway {
    async fn chat_completion(&self, request: ChatRequest) -> Result<GatewayResponse, GatewayError> {
        self.inner.chat_completion(request).await
    }

    async fn chat_completion_stream(
        &self,
        request: ChatRequest,
    ) -> Result<GatewayStreamResponse, GatewayError> {
        self.inner.chat_completion_stream(request).await
    }

    async fn health_check(&self) -> Result<HealthStatus, GatewayError> {
        self.inner.health_check().await
    }

    async fn list_models(&self) -> Result<Vec<String>, GatewayError> {
        self.inner.list_models().await
    }

    fn gateway_type(&self) -> &str {
        self.inner.gateway_type()
    }

    fn url(&self) -> &str {
        self.inner.url()
    }
}

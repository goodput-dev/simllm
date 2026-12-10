//! Traffic worker - simulates a single user.

use futures_util::StreamExt;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

use crate::config::ModelSelectionConfig;
use crate::gateway::{ChatRequest, Gateway};
use crate::monitor::MetricsCollector;
use crate::prompt::{PromptRegistry, ResolvedPrompt};
use crate::user::{ChatMessage, PersonaConfig, ThinkTimeConfig, UserSession};

/// Result of a single request
#[derive(Debug, Clone)]
pub struct RequestResult {
    /// Request ID
    pub request_id: String,

    /// Whether the request succeeded
    pub success: bool,

    /// HTTP status code (if applicable)
    pub status_code: Option<u16>,

    /// Error message (if failed)
    pub error: Option<String>,

    /// Time to first token (ms)
    pub ttft_ms: Option<f64>,

    /// Total latency (ms)
    pub total_latency_ms: f64,

    /// Tokens received
    pub tokens_received: u32,

    /// Model used
    pub model: String,

    /// Persona name
    pub persona: String,

    /// Prompt category
    pub category: String,

    /// Timestamp
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

/// Traffic worker representing a single simulated user
pub struct TrafficWorker {
    id: u32,
    persona: PersonaConfig,
    gateway: Arc<dyn Gateway>,
    prompt_registry: Arc<PromptRegistry>,
    model_config: ModelSelectionConfig,
    result_tx: mpsc::Sender<RequestResult>,
    shutdown_rx: watch::Receiver<bool>,
    collector: Arc<MetricsCollector>,
    rng: ChaCha8Rng,
    session: Option<UserSession>,
}

impl TrafficWorker {
    /// Create a new traffic worker
    //
    // Args are the fixed per-worker wiring (id, seed, persona, gateway,
    // registry, channels, metrics); a params struct would only re-name them.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u32,
        seed: u64,
        persona: PersonaConfig,
        gateway: Arc<dyn Gateway>,
        prompt_registry: Arc<PromptRegistry>,
        model_config: ModelSelectionConfig,
        result_tx: mpsc::Sender<RequestResult>,
        shutdown_rx: watch::Receiver<bool>,
        collector: Arc<MetricsCollector>,
    ) -> Self {
        Self {
            id,
            persona,
            gateway,
            prompt_registry,
            model_config,
            result_tx,
            shutdown_rx,
            collector,
            rng: ChaCha8Rng::seed_from_u64(seed),
            session: None,
        }
    }

    /// Run the worker loop
    pub async fn run(mut self) {
        loop {
            // Check for shutdown
            if *self.shutdown_rx.borrow() {
                break;
            }

            // Ensure we have a session
            self.ensure_session();

            // Select a prompt
            let prompt = self.select_prompt();

            // Select a model
            let model = self.select_model();

            // Build and send the request (track in-flight)
            self.collector.request_started();
            let result = self.send_request(&prompt, &model).await;
            self.collector.request_finished();

            // Record the result
            tracing::debug!(
                worker_id = self.id,
                success = result.success,
                latency_ms = result.total_latency_ms,
                tokens = result.tokens_received,
                model = %result.model,
                "Request completed"
            );

            if let Err(e) = self.result_tx.send(result.clone()).await {
                tracing::error!(
                    worker_id = self.id,
                    error = %e,
                    "Failed to send result to collector - channel closed?"
                );
            }

            // Update session if successful
            if result.success {
                if let Some(ref mut session) = self.session {
                    let user_msg = prompt
                        .messages
                        .last()
                        .cloned()
                        .unwrap_or_else(|| ChatMessage::user("..."));
                    let assistant_msg = ChatMessage::assistant("...");
                    session.record_turn(user_msg, assistant_msg);
                }
            }

            // Calculate think time
            let think_time = self.calculate_think_time(&result);

            // Wait with shutdown check
            tokio::select! {
                _ = tokio::time::sleep(think_time) => {}
                _ = self.shutdown_rx.changed() => {
                    break;
                }
            }
        }
    }

    fn ensure_session(&mut self) {
        let should_new_session = self.session.is_none()
            || self
                .session
                .as_ref()
                .map(|s| s.should_end())
                .unwrap_or(true)
            || self.rng.random::<f64>() < self.persona.session.new_session_probability;

        if should_new_session {
            self.session = Some(UserSession::new(&self.persona, &mut self.rng));
        }
    }

    fn select_prompt(&mut self) -> ResolvedPrompt {
        self.prompt_registry
            .select(&mut self.rng, &self.persona.prompt_categories)
            .unwrap_or_else(|| {
                // Fallback prompt
                ResolvedPrompt {
                    system: None,
                    messages: vec![ChatMessage::user("Hello, how are you?")],
                    max_tokens: Some(100),
                    temperature: Some(0.7),
                    stream: true,
                    category: "fallback".to_string(),
                    template_id: "default".to_string(),
                }
            })
    }

    fn select_model(&mut self) -> String {
        // Check persona preferences first
        if let Some(ref prefs) = self.persona.model_preferences {
            let total_weight: f64 = prefs.models.iter().map(|m| m.weight).sum();
            if total_weight > 0.0 {
                let mut roll = self.rng.random::<f64>() * total_weight;
                for model in &prefs.models {
                    roll -= model.weight;
                    if roll <= 0.0 {
                        return model.model.clone();
                    }
                }
            }
        }

        // Fall back to global model selection
        if !self.model_config.models.is_empty() {
            let total_weight: f64 = self.model_config.models.iter().map(|m| m.weight).sum();
            if total_weight > 0.0 {
                let mut roll = self.rng.random::<f64>() * total_weight;
                for model in &self.model_config.models {
                    roll -= model.weight;
                    if roll <= 0.0 {
                        return model.gateway_model.clone().unwrap_or(model.name.clone());
                    }
                }
            }
        }

        // Default model
        "gpt-4".to_string()
    }

    async fn send_request(&mut self, prompt: &ResolvedPrompt, model: &str) -> RequestResult {
        let request_id = uuid::Uuid::new_v4().to_string();
        let start = Instant::now();

        tracing::debug!(
            worker_id = self.id,
            model = %model,
            category = %prompt.category,
            "Sending request"
        );

        // Build messages including session context
        let mut messages = Vec::new();
        if let Some(ref session) = self.session {
            messages.extend(session.get_context_messages());
        }
        messages.extend(prompt.messages.clone());

        let request = ChatRequest::new(model, messages)
            .with_stream(prompt.stream)
            .with_max_tokens(prompt.max_tokens.unwrap_or(500));

        // Send streaming request
        let stream_result = self.gateway.chat_completion_stream(request).await;

        match stream_result {
            Ok(mut response) => {
                let mut ttft_ms: Option<f64> = None;
                let mut tokens_received: u32 = 0;
                let mut total_content_len: usize = 0;
                let mut error: Option<String> = None;

                // Process stream
                while let Some(chunk_result) = response.stream.next().await {
                    match chunk_result {
                        Ok(chunk) => {
                            if chunk.is_first && ttft_ms.is_none() {
                                ttft_ms =
                                    Some(response.started_at.elapsed().as_secs_f64() * 1000.0);
                                tracing::trace!(
                                    worker_id = self.id,
                                    ttft_ms = ttft_ms,
                                    "First token received"
                                );
                            }

                            // Estimate tokens from content length (~4 chars per token)
                            if let Some(ref content) = chunk.content {
                                total_content_len += content.len();
                                let estimated_tokens = (content.len() as u32 / 4).max(1);
                                tokens_received += estimated_tokens;
                            }

                            if chunk.is_final {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::warn!(
                                worker_id = self.id,
                                error = %e,
                                "Stream error during request"
                            );
                            error = Some(e.to_string());
                            break;
                        }
                    }
                }

                let total_latency_ms = start.elapsed().as_secs_f64() * 1000.0;

                tracing::trace!(
                    worker_id = self.id,
                    total_content_len,
                    tokens_received,
                    total_latency_ms,
                    "Stream completed"
                );

                RequestResult {
                    request_id,
                    success: error.is_none(),
                    status_code: None,
                    error,
                    ttft_ms,
                    total_latency_ms,
                    tokens_received,
                    model: response.model_used,
                    persona: self.persona.name.clone(),
                    category: prompt.category.clone(),
                    timestamp: chrono::Utc::now(),
                }
            }
            Err(e) => {
                let total_latency_ms = start.elapsed().as_secs_f64() * 1000.0;

                RequestResult {
                    request_id,
                    success: false,
                    status_code: e.status_code(),
                    error: Some(e.to_string()),
                    ttft_ms: None,
                    total_latency_ms,
                    tokens_received: 0,
                    model: model.to_string(),
                    persona: self.persona.name.clone(),
                    category: prompt.category.clone(),
                    timestamp: chrono::Utc::now(),
                }
            }
        }
    }

    fn calculate_think_time(&self, result: &RequestResult) -> Duration {
        match &self.persona.behavior.think_time {
            ThinkTimeConfig::Fixed { seconds } => Duration::from_secs_f64(*seconds),

            ThinkTimeConfig::Distribution { dist } => {
                let mut rng = self.rng.clone();
                let seconds = dist.sample(&mut rng).max(0.0);
                Duration::from_secs_f64(seconds)
            }

            ThinkTimeConfig::Adaptive {
                base_seconds,
                per_token_seconds,
                max_seconds,
            } => {
                let tokens = result.tokens_received as f64;
                let seconds = (base_seconds + tokens * per_token_seconds).min(*max_seconds);
                Duration::from_secs_f64(seconds)
            }

            ThinkTimeConfig::ReadThenThink {
                reading_wpm,
                think_dist,
            } => {
                let mut rng = self.rng.clone();
                // Estimate words from tokens (roughly 0.75 words per token)
                let words = result.tokens_received as f64 * 0.75;
                let read_time_minutes = words / reading_wpm;
                let read_time_secs = read_time_minutes * 60.0;
                let think_secs = think_dist.sample(&mut rng).max(0.0);
                Duration::from_secs_f64(read_time_secs + think_secs)
            }
        }
    }
}

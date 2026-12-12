//! Traffic worker - simulates a single user.

use futures_util::StreamExt;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

use super::LoadControl;
use crate::config::ModelSelectionConfig;
use crate::gateway::{ChatRequest, Gateway};
use crate::monitor::MetricsCollector;
use crate::prompt::{PromptRegistry, ResolvedPrompt};
use crate::user::{
    BackoffStrategy, ChatMessage, PersonaConfig, RetryBehavior, ThinkTimeConfig, UserSession,
};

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

    /// Attempt number for this turn (0 = first try, 1+ = retries)
    pub attempt: u32,

    /// The user closed the stream before the end (`behavior.abandon_rate`).
    /// Counted as a success; total latency is not recorded for it.
    pub abandoned: bool,
}

/// Everything a user shares with the other users of a run.
#[derive(Clone)]
pub struct WorkerContext {
    /// Gateway to send requests to
    pub gateway: Arc<dyn Gateway>,
    /// Prompt registry
    pub prompt_registry: Arc<PromptRegistry>,
    /// Global model selection
    pub model_config: ModelSelectionConfig,
    /// Results channel
    pub result_tx: mpsc::Sender<RequestResult>,
    /// Shutdown signal
    pub shutdown_rx: watch::Receiver<bool>,
    /// Metrics
    pub collector: Arc<MetricsCollector>,
    /// Load control (active users, pacing, pause)
    pub control: Arc<LoadControl>,
}

/// Traffic worker representing a single simulated user
pub struct TrafficWorker {
    id: u32,
    persona: PersonaConfig,
    ctx: WorkerContext,
    rng: ChaCha8Rng,
    session: Option<UserSession>,
    /// Skip the first admission (a user added to serve a paced arrival).
    pre_admitted: bool,
}

/// Default first delay of the exponential backoff (doubles per retry).
pub const EXPONENTIAL_BASE_SECS: f64 = 1.0;
/// Upper bound on any backoff delay.
pub const MAX_BACKOFF_SECS: f64 = 30.0;

/// Delay before retry `attempt` (1-based).
pub fn backoff_delay(retry: &RetryBehavior, attempt: u32) -> Duration {
    let secs = match &retry.backoff {
        BackoffStrategy::Exponential => {
            let base = retry
                .backoff_base_ms
                .map(|ms| ms as f64 / 1000.0)
                .unwrap_or(EXPONENTIAL_BASE_SECS);
            base * 2f64.powi(attempt.saturating_sub(1).min(16) as i32)
        }
        BackoffStrategy::Linear { increment_secs } => increment_secs * attempt as f64,
        BackoffStrategy::Fixed { delay_secs } => *delay_secs,
    };
    Duration::from_secs_f64(secs.clamp(0.0, MAX_BACKOFF_SECS))
}

/// Whether a failed attempt should be retried under `retry`.
pub fn should_retry(retry: &RetryBehavior, result: &RequestResult) -> bool {
    !result.success
        && result.attempt < retry.max_retries
        && result
            .status_code
            .is_some_and(|code| retry.retry_on.contains(&code))
}

impl TrafficWorker {
    /// Create a new traffic worker. `id` is the user's index in the run (it
    /// decides when the user is active); `seed` makes its choices
    /// reproducible.
    pub fn new(id: u32, seed: u64, persona: PersonaConfig, ctx: WorkerContext) -> Self {
        Self {
            id,
            persona,
            ctx,
            rng: ChaCha8Rng::seed_from_u64(seed),
            session: None,
            pre_admitted: false,
        }
    }

    /// Start the first turn without waiting for admission (used for users
    /// added to serve a paced arrival that no existing user could take).
    pub fn pre_admitted(mut self) -> Self {
        self.pre_admitted = true;
        self
    }

    /// Run the worker loop
    pub async fn run(mut self) {
        let mut shutdown_rx = self.ctx.shutdown_rx.clone();
        loop {
            if *shutdown_rx.borrow() {
                break;
            }

            // Wait until this user may start a turn (active, not paused,
            // and in paced mode: holding an arrival).
            if !std::mem::take(&mut self.pre_admitted)
                && !self.ctx.control.admit(self.id, &mut shutdown_rx).await
            {
                break;
            }

            self.ensure_session();
            let prompt = self.select_prompt();
            let model = self.select_model();

            // One turn: the first attempt plus retries.
            let mut attempt = 0;
            let result = loop {
                self.ctx.collector.request_started();
                let mut result = self.send_request(&prompt, &model).await;
                self.ctx.collector.request_finished();
                result.attempt = attempt;

                tracing::debug!(
                    worker_id = self.id,
                    success = result.success,
                    attempt,
                    latency_ms = result.total_latency_ms,
                    tokens = result.tokens_received,
                    model = %result.model,
                    "Request completed"
                );

                if let Err(e) = self.ctx.result_tx.send(result.clone()).await {
                    tracing::error!(
                        worker_id = self.id,
                        error = %e,
                        "Failed to send result to collector - channel closed?"
                    );
                }

                if !should_retry(&self.persona.behavior.retry, &result) {
                    break result;
                }
                attempt += 1;
                self.ctx.collector.record_retry();
                let delay = backoff_delay(&self.persona.behavior.retry, attempt);
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = shutdown_rx.changed() => return,
                }
            };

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

            // Think time before the next turn
            let think_time = self.calculate_think_time(&result);
            tokio::select! {
                _ = tokio::time::sleep(think_time) => {}
                _ = shutdown_rx.changed() => {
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
        self.ctx
            .prompt_registry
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
        let model_config = &self.ctx.model_config;
        if !model_config.models.is_empty() {
            let total_weight: f64 = model_config.models.iter().map(|m| m.weight).sum();
            if total_weight > 0.0 {
                let mut roll = self.rng.random::<f64>() * total_weight;
                for model in &model_config.models {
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

        let max_tokens = prompt.max_tokens.unwrap_or(500);
        let request = ChatRequest::new(model, messages)
            .with_stream(prompt.stream)
            .with_max_tokens(max_tokens);

        // Abandonment: with probability `abandon_rate` the user stops reading
        // after a uniformly random number of content chunks (1 to half of
        // max_tokens) and closes the stream.
        let abandon_after = abandon_point(
            &mut self.rng,
            self.persona.behavior.abandon_rate,
            max_tokens,
        );

        // Send streaming request
        let stream_result = self.ctx.gateway.chat_completion_stream(request).await;

        match stream_result {
            Ok(mut response) => {
                let mut ttft_ms: Option<f64> = None;
                let mut tokens_received: u32 = 0;
                let mut total_content_len: usize = 0;
                let mut error: Option<String> = None;
                let mut content_chunks: u32 = 0;
                let mut abandoned = false;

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
                                content_chunks += 1;
                            }

                            if chunk.is_final {
                                break;
                            }

                            if abandon_after.is_some_and(|n| content_chunks >= n) {
                                // Dropping the stream closes the connection.
                                abandoned = true;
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
                    attempt: 0,
                    abandoned,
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
                    attempt: 0,
                    abandoned: false,
                }
            }
        }
    }

    fn calculate_think_time(&mut self, result: &RequestResult) -> Duration {
        match &self.persona.behavior.think_time {
            ThinkTimeConfig::Fixed { seconds } => Duration::from_secs_f64(*seconds),

            ThinkTimeConfig::Distribution { dist } => {
                let seconds = dist.sample(&mut self.rng).max(0.0);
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
                // Estimate words from tokens (roughly 0.75 words per token)
                let words = result.tokens_received as f64 * 0.75;
                let read_time_minutes = words / reading_wpm;
                let read_time_secs = read_time_minutes * 60.0;
                let think_secs = think_dist.sample(&mut self.rng).max(0.0);
                Duration::from_secs_f64(read_time_secs + think_secs)
            }
        }
    }
}

/// Number of content chunks after which the user abandons the stream, or
/// `None` if it reads to the end.
pub fn abandon_point<R: rand::Rng>(rng: &mut R, abandon_rate: f64, max_tokens: u32) -> Option<u32> {
    if abandon_rate <= 0.0 || rng.random::<f64>() >= abandon_rate {
        return None;
    }
    let upper = (max_tokens / 2).max(1);
    Some(rng.random_range(1..=upper))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(code: Option<u16>, attempt: u32) -> RequestResult {
        RequestResult {
            request_id: "r".into(),
            success: false,
            status_code: code,
            error: Some("x".into()),
            ttft_ms: None,
            total_latency_ms: 1.0,
            tokens_received: 0,
            model: "m".into(),
            persona: "p".into(),
            category: "c".into(),
            timestamp: chrono::Utc::now(),
            attempt,
            abandoned: false,
        }
    }

    #[test]
    fn retry_policy_follows_codes_and_max() {
        let retry = RetryBehavior::default(); // 3 retries on 429/5xx
        assert!(should_retry(&retry, &failed(Some(429), 0)));
        assert!(should_retry(&retry, &failed(Some(500), 2)));
        assert!(!should_retry(&retry, &failed(Some(500), 3)));
        assert!(!should_retry(&retry, &failed(Some(400), 0)));
        assert!(!should_retry(&retry, &failed(None, 0)));
        let mut ok = failed(Some(500), 0);
        ok.success = true;
        assert!(!should_retry(&retry, &ok));
        let none = RetryBehavior {
            max_retries: 0,
            ..RetryBehavior::default()
        };
        assert!(!should_retry(&none, &failed(Some(429), 0)));
    }

    #[test]
    fn backoff_strategies() {
        let with = |backoff, base| RetryBehavior {
            backoff,
            backoff_base_ms: base,
            ..RetryBehavior::default()
        };
        let e = with(BackoffStrategy::Exponential, None);
        assert_eq!(backoff_delay(&e, 1), Duration::from_secs(1));
        assert_eq!(backoff_delay(&e, 3), Duration::from_secs(4));
        assert_eq!(backoff_delay(&e, 20), Duration::from_secs(30));
        let e = with(BackoffStrategy::Exponential, Some(250));
        assert_eq!(backoff_delay(&e, 2), Duration::from_millis(500));
        let l = with(
            BackoffStrategy::Linear {
                increment_secs: 0.5,
            },
            None,
        );
        assert_eq!(backoff_delay(&l, 3), Duration::from_millis(1500));
        let f = with(BackoffStrategy::Fixed { delay_secs: 2.0 }, None);
        assert_eq!(backoff_delay(&f, 5), Duration::from_secs(2));
    }

    #[test]
    fn abandon_point_respects_rate() {
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        assert!((0..100).all(|_| abandon_point(&mut rng, 0.0, 100).is_none()));
        assert!((0..100)
            .all(|_| abandon_point(&mut rng, 1.0, 100).is_some_and(|n| (1..=50).contains(&n))));
        let hits = (0..10_000)
            .filter(|_| abandon_point(&mut rng, 0.25, 100).is_some())
            .count();
        assert!((2200..2800).contains(&hits), "{hits}");
    }
}

use std::convert::Infallible;
use std::pin::pin;
use std::time::{Duration, Instant};

use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
};
use futures_util::{Stream, StreamExt};
use tracing::{info, instrument, warn, Span};

use simllm_core::types::{
    ChatCompletionChunk, ChatCompletionRequest, ChatCompletionResponse, ErrorResponse,
};
use simllm_generator::{ContentGenerator, GeneratorError, OutputBudget, TokenStreamGenerator};
use simllm_telemetry::{dec_active_requests, inc_active_requests, record_request};

use crate::middleware::load_tracker::RequestGuard;
use crate::sse;
use crate::state::AppState;

/// POST /v1/chat/completions
#[instrument(
    skip(state, request),
    fields(
        request_id,
        model = %request.model,
        stream = request.stream,
        profile,
        bot_type,
        input_tokens,
        output_tokens,
        ttft_ms,
        itl_ms_avg,
    )
)]
pub async fn chat_completions(
    State(state): State<AppState>,
    Json(request): Json<ChatCompletionRequest>,
) -> Response {
    let start_time = Instant::now();
    inc_active_requests();

    // Track this request
    let _guard = RequestGuard::new(&state.load_tracker);

    // Get current load for drift calculation
    let current_rps = state.current_rps();

    // Find profile (use model name or default to first profile)
    let profile = state
        .get_profile(&request.model)
        .or_else(|| state.get_default_profile());

    let profile = match profile {
        Some(p) => p,
        None => {
            dec_active_requests();
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse::invalid_request(format!(
                    "Model '{}' not found",
                    request.model
                ))),
            )
                .into_response();
        }
    };

    // Select bot type
    let bot = state.select_bot();

    // Get seed for deterministic generation
    let seed = request.seed.unwrap_or_else(|| state.next_seed());

    // Generate request ID
    let request_id = uuid::Uuid::new_v4().to_string();

    // Record span fields
    let span = Span::current();
    span.record("request_id", &request_id);
    span.record("profile", &profile.name);
    span.record("bot_type", &bot.name);

    // Calculate tokens
    let input_tokens = request.estimate_input_tokens() + profile.tokens.input_overhead_tokens;
    let mut generator = TokenStreamGenerator::new(seed, profile.clone(), current_rps);
    // Sample a length from the profile, capped at max_completion_tokens / max_tokens
    let budget = generator.output_budget(request.output_token_limit());
    let output_tokens = budget.tokens;

    span.record("input_tokens", input_tokens);
    span.record("output_tokens", output_tokens);

    // Check for preflight errors
    if let Some(error) = generator.check_preflight_error(Some(&bot)) {
        let error_code = error_to_code(&error);
        let latency_ms = start_time.elapsed().as_secs_f64() * 1000.0;

        record_request(
            &profile.name,
            &bot.name,
            &request.model,
            input_tokens,
            0,
            0.0,
            0.0,
            0.0,
            Some(error_code),
            false,
            latency_ms,
        );
        dec_active_requests();
        return error_to_response(error, &request_id);
    }

    if request.stream {
        // Streaming response
        info!(request_id = %request_id, "Starting streaming response");

        let stream = generate_sse_stream(
            request_id,
            profile.name.clone(),
            bot.name.clone(),
            request.model.clone(),
            generator,
            budget,
            request.include_usage(),
            input_tokens,
            start_time,
            profile.pricing.clone(),
        );

        Sse::new(stream)
            .keep_alive(KeepAlive::default().interval(Duration::from_secs(15)))
            .into_response()
    } else {
        // Non-streaming response
        info!(request_id = %request_id, "Generating complete response");

        match generator.generate_complete(output_tokens, Some(&bot)).await {
            Ok((content, ttft_ms, itl_avg)) => {
                let latency_ms = start_time.elapsed().as_secs_f64() * 1000.0;

                span.record("ttft_ms", ttft_ms);
                span.record("itl_ms_avg", itl_avg);

                // Report what was actually generated (degraded modes can be shorter)
                let output_tokens = ContentGenerator::count_tokens(&content).min(output_tokens);

                // Calculate cost if pricing is configured
                let cost_usd = profile
                    .pricing
                    .as_ref()
                    .map(|p| p.calculate_cost(input_tokens, output_tokens))
                    .unwrap_or(0.0);

                record_request(
                    &profile.name,
                    &bot.name,
                    &request.model,
                    input_tokens,
                    output_tokens,
                    ttft_ms,
                    itl_avg,
                    cost_usd,
                    None,
                    false,
                    latency_ms,
                );
                dec_active_requests();

                let response = ChatCompletionResponse::new_text(
                    request_id,
                    profile.name,
                    content,
                    input_tokens,
                    output_tokens,
                )
                .with_finish_reason(budget.finish_reason());
                Json(response).into_response()
            }
            Err(e) => {
                let latency_ms = start_time.elapsed().as_secs_f64() * 1000.0;
                let error_code = error_to_code(&e);

                record_request(
                    &profile.name,
                    &bot.name,
                    &request.model,
                    input_tokens,
                    0,
                    0.0,
                    0.0,
                    0.0,
                    Some(error_code),
                    false,
                    latency_ms,
                );
                dec_active_requests();

                error_to_response(e, &request_id)
            }
        }
    }
}

// Args are the fixed SSE event context (request id, profile, bot type,
// model, params, latency); a params struct would only re-name them.
#[allow(clippy::too_many_arguments)]
fn generate_sse_stream(
    request_id: String,
    profile: String,
    bot_type: String,
    model: String,
    generator: TokenStreamGenerator,
    budget: OutputBudget,
    include_usage: bool,
    input_tokens: u32,
    start_time: Instant,
    pricing: Option<simllm_core::config::PricingConfig>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let created = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    async_stream::stream! {
        let token_stream = generator.generate_stream_limited(
            request_id.clone(),
            model.clone(),
            budget.tokens,
            budget.length_limited,
        );
        let mut token_stream = pin!(token_stream);

        let mut tokens_sent: u32 = 0;
        let mut first_token_time: Option<Instant> = None;
        let mut last_token_time: Option<Instant> = None;
        let mut stream_aborted = false;

        while let Some(result) = token_stream.next().await {
            match result {
                Ok(chunk) => {
                    if chunk.is_first {
                        first_token_time = Some(Instant::now());
                        // Initial chunk with role
                        let sse_chunk = ChatCompletionChunk::new_initial(
                            &request_id,
                            &model,
                            created,
                        );
                        if let Ok(event) = sse::create_event(&sse_chunk) {
                            yield Ok(event);
                        }
                    } else if let Some(content) = chunk.content {
                        tokens_sent += 1;
                        last_token_time = Some(Instant::now());
                        // Content chunk
                        let sse_chunk = ChatCompletionChunk::new_content(
                            &request_id,
                            &model,
                            created,
                            &content,
                        );
                        if let Ok(event) = sse::create_event(&sse_chunk) {
                            yield Ok(event);
                        }
                    }

                    if chunk.is_final {
                        // Final chunk with finish_reason
                        let finish_reason = chunk.finish_reason.as_deref().unwrap_or("stop");
                        let sse_chunk = ChatCompletionChunk::new_final(
                            &request_id,
                            &model,
                            created,
                            finish_reason,
                        );
                        if let Ok(event) = sse::create_event(&sse_chunk) {
                            yield Ok(event);
                        }
                        if include_usage {
                            // OpenAI sends usage in its own chunk with empty choices
                            let usage_chunk = ChatCompletionChunk::new_usage(
                                &request_id,
                                &model,
                                created,
                                input_tokens,
                                tokens_sent,
                            );
                            if let Ok(event) = sse::create_event(&usage_chunk) {
                                yield Ok(event);
                            }
                        }
                    }
                }
                Err(GeneratorError::StreamAborted { tokens_sent: sent }) => {
                    warn!(request_id = %request_id, tokens_sent = sent, "Stream aborted");
                    tokens_sent = sent;
                    stream_aborted = true;
                    break;
                }
                Err(e) => {
                    warn!(request_id = %request_id, error = %e, "Stream error");
                    yield Ok(sse::error_event(&e.to_string(), "stream_error"));
                    break;
                }
            }
        }

        // Calculate timing
        let latency_ms = start_time.elapsed().as_secs_f64() * 1000.0;
        let ttft_ms = first_token_time
            .map(|t| t.duration_since(start_time).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        let itl_avg = if tokens_sent > 1 {
            if let (Some(first), Some(last)) = (first_token_time, last_token_time) {
                last.duration_since(first).as_secs_f64() * 1000.0 / (tokens_sent - 1) as f64
            } else {
                0.0
            }
        } else {
            0.0
        };

        // Calculate cost if pricing is configured
        let cost_usd = pricing
            .as_ref()
            .map(|p| p.calculate_cost(input_tokens, tokens_sent))
            .unwrap_or(0.0);

        // Record metrics
        record_request(
            &profile,
            &bot_type,
            &model,
            input_tokens,
            tokens_sent,
            ttft_ms,
            itl_avg,
            cost_usd,
            None,
            stream_aborted,
            latency_ms,
        );
        dec_active_requests();

        // Send [DONE] marker
        yield Ok(sse::done_event());
    }
}

fn error_to_code(error: &GeneratorError) -> u16 {
    match error {
        GeneratorError::RateLimit => 429,
        GeneratorError::ServerError => 500,
        GeneratorError::Timeout => 504,
        GeneratorError::Refusal => 200, // Refusal is not an error
        GeneratorError::StreamAborted { .. } => 0,
        GeneratorError::QualityDegraded { .. } => 200, // Degraded is not an error
    }
}

fn error_to_response(error: GeneratorError, request_id: &str) -> Response {
    match error {
        GeneratorError::RateLimit => {
            warn!(request_id = %request_id, "Rate limit triggered");
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ErrorResponse::rate_limit()),
            )
                .into_response()
        }
        GeneratorError::ServerError => {
            warn!(request_id = %request_id, "Server error triggered");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::server_error()),
            )
                .into_response()
        }
        GeneratorError::Timeout => {
            warn!(request_id = %request_id, "Timeout triggered");
            (
                StatusCode::GATEWAY_TIMEOUT,
                Json(ErrorResponse::server_error()),
            )
                .into_response()
        }
        GeneratorError::Refusal => {
            info!(request_id = %request_id, "Refusal triggered");
            // Refusal is a valid response, not an error
            let response = ChatCompletionResponse::new_refusal(
                request_id.to_string(),
                "simllm".to_string(),
                "I can't help with that request.".to_string(),
                0,
            );
            Json(response).into_response()
        }
        GeneratorError::QualityDegraded { mode } => {
            info!(request_id = %request_id, mode = %mode, "Quality degraded");
            // Quality degradation still produces a valid response
            let response = ChatCompletionResponse::new_text(
                request_id.to_string(),
                "simllm".to_string(),
                format!("[Quality degraded: {}] Response content", mode),
                0,
                0,
            );
            Json(response).into_response()
        }
        GeneratorError::StreamAborted { .. } => {
            // Stream aborted is handled in the stream, shouldn't reach here
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::server_error()),
            )
                .into_response()
        }
    }
}

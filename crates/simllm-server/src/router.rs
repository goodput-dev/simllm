//! Every route simllm serves.

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use tower_http::trace::TraceLayer;

use crate::dialects::{anthropic, files, media, openai, rerank, responses};
use crate::routes;
use crate::state::AppState;

/// The OpenAI-shaped API under `/v1` (also mounted for Azure's `/openai/v1`).
fn openai_v1() -> Router<AppState> {
    Router::new()
        .route("/chat/completions", post(openai::chat_completions))
        .route("/completions", post(openai::completions))
        .route("/embeddings", post(openai::embeddings))
        .route("/moderations", post(openai::moderations))
        .route("/responses", post(responses::create))
        .route(
            "/responses/:id",
            get(responses::get).delete(responses::delete),
        )
        .route("/responses/:id/input_items", get(responses::input_items))
        .route("/images/generations", post(media::image_generations))
        .route("/images/edits", post(media::image_edits))
        .route("/images/variations", post(media::image_variations))
        .route("/audio/speech", post(media::speech))
        .route("/audio/transcriptions", post(media::transcriptions))
        .route("/audio/translations", post(media::translations))
        .route("/files", post(files::upload).get(files::list))
        .route("/files/:id", get(files::get).delete(files::delete))
        .route("/files/:id/content", get(files::content))
        .route("/batches", post(files::create).get(files::list_batches))
        .route("/batches/:id", get(files::get_batch))
        .route("/batches/:id/cancel", post(files::cancel_batch))
        .route("/models", get(openai::list_models))
        .route("/models/:id", get(openai::get_model))
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .nest("/v1", openai_v1())
        // Anthropic
        .route("/v1/messages", post(anthropic::messages))
        .route(
            "/v1/messages/count_tokens",
            post(anthropic::count_tokens_handler),
        )
        // Rerank (Cohere v1 / Jina, Cohere v2)
        .route("/v1/rerank", post(rerank::rerank))
        .route("/v2/rerank", post(rerank::rerank_v2))
        .route("/rerank", post(rerank::rerank))
        // Images served by URL
        .route("/simllm/images/:seed/:file", get(media::image_file))
        // Operational
        .route("/health", get(routes::health_check))
        .route("/ready", get(routes::readiness_check))
        .route("/metrics", get(routes::metrics))
        .route("/artifacts/summary", get(routes::artifacts_summary))
        .route("/artifacts/load", get(routes::artifacts_load))
        .route("/artifacts/models", get(routes::artifacts_models))
        .route("/artifacts/bots", get(routes::artifacts_bots))
        .route("/artifacts/config", get(routes::artifacts_config))
        .layer(DefaultBodyLimit::max(256 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

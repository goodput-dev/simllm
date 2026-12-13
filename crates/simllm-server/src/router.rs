//! Every route simllm serves.

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use tower_http::trace::TraceLayer;

use crate::dialects::{
    anthropic, azure, bedrock, cohere, files, gemini, media, ollama, openai, rerank, responses,
};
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
        // GET: OpenAI model; POST: Gemini v1 `models/{model}:{method}`
        .route(
            "/models/:id",
            get(openai::get_model).post(gemini::beta_action),
        )
        // Vertex AI
        .route(
            "/projects/:project/locations/:location/publishers/:publisher/models/:target",
            post(gemini::vertex_action),
        )
}

/// Google's OpenAI-compatible layers: the Gemini API at `/v1beta/openai` and
/// Vertex AI at `.../locations/{l}/endpoints/openapi`. Same handlers and wire
/// format as `/v1`.
fn google_openai_compat() -> Router<AppState> {
    Router::new()
        .route("/chat/completions", post(openai::chat_completions))
        .route("/embeddings", post(openai::embeddings))
        .route("/images/generations", post(media::image_generations))
        .route("/models", get(openai::list_models))
        .route("/models/:id", get(openai::get_model))
}

const VERTEX_OPENAPI: &str = "/projects/:project/locations/:location/endpoints/openapi";

pub fn app(state: AppState) -> Router {
    Router::new()
        .nest("/v1", openai_v1())
        // Google OpenAI-compatible endpoints (Gemini API, Vertex AI v1 and v1beta1)
        .nest("/v1beta/openai", google_openai_compat())
        .nest(&format!("/v1{VERTEX_OPENAPI}"), google_openai_compat())
        .nest(&format!("/v1beta1{VERTEX_OPENAPI}"), google_openai_compat())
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
        // Gemini API and Vertex AI (v1beta1)
        .route("/v1beta/models", get(gemini::list_models))
        .route(
            "/v1beta/models/:target",
            get(gemini::beta_get).post(gemini::beta_action),
        )
        .route(
            "/v1beta1/projects/:project/locations/:location/publishers/:publisher/models/:target",
            post(gemini::vertex_action),
        )
        // Amazon Bedrock Runtime
        .route("/model/:model/converse", post(bedrock::converse))
        .route(
            "/model/:model/converse-stream",
            post(bedrock::converse_stream),
        )
        .route("/model/:model/invoke", post(bedrock::invoke))
        .route(
            "/model/:model/invoke-with-response-stream",
            post(bedrock::invoke_stream),
        )
        // Cohere
        .route("/v2/chat", post(cohere::chat_v2))
        .route("/v1/chat", post(cohere::chat_v1))
        .route("/v1/embed", post(cohere::embed_v1))
        .route("/v2/embed", post(cohere::embed_v2))
        // Azure OpenAI
        .route(
            "/openai/deployments/:dep/chat/completions",
            post(azure::chat),
        )
        .route(
            "/openai/deployments/:dep/completions",
            post(azure::completions),
        )
        .route(
            "/openai/deployments/:dep/embeddings",
            post(azure::embeddings),
        )
        .route(
            "/openai/deployments/:dep/images/generations",
            post(azure::images),
        )
        .route("/openai/deployments/:dep/audio/speech", post(azure::speech))
        .route(
            "/openai/deployments/:dep/audio/transcriptions",
            post(azure::transcriptions),
        )
        .route(
            "/openai/deployments/:dep/audio/translations",
            post(azure::translations),
        )
        .route("/openai/responses", post(azure::responses_create))
        .nest("/openai/v1", openai_v1())
        // Ollama
        .route("/api/chat", post(ollama::chat))
        .route("/api/generate", post(ollama::generate))
        .route("/api/embed", post(ollama::embed))
        .route("/api/embeddings", post(ollama::embeddings_legacy))
        .route("/api/tags", get(ollama::tags))
        .route("/api/show", post(ollama::show))
        .route("/api/ps", get(ollama::ps))
        .route("/api/version", get(ollama::version))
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
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::engine::replay::middleware,
        ))
        .layer(DefaultBodyLimit::max(256 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

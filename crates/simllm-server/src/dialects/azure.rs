//! Azure OpenAI: `/openai/deployments/{deployment}/...?api-version=...` with
//! the deployment as the model and `api-key` auth. The newer `/openai/v1/...`
//! surface is the OpenAI router mounted under `/openai`.

use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::json;

use super::common::*;
use super::openai::Q;
use super::{media, openai, responses};
use crate::engine::{Dialect, Fault};
use crate::state::AppState;

/// Azure content-filter annotations, all "safe".
pub fn content_filter_results() -> serde_json::Value {
    let safe = json!({"filtered": false, "severity": "safe"});
    json!({"hate": safe, "self_harm": safe, "sexual": safe, "violence": safe,
        "jailbreak": {"filtered": false, "detected": false}})
}

fn ctx(
    headers: HeaderMap,
    q: std::collections::HashMap<String, String>,
    dep: &str,
) -> Result<Ctx, Response> {
    if !q.contains_key("api-version") {
        return Err(Fault::new(404, "Resource not found")
            .code("404")
            .render(Dialect::Azure, ""));
    }
    Ok(Ctx::new(Dialect::Azure, headers, q).with_model(dep))
}

macro_rules! json_route {
    ($name:ident, $imp:path) => {
        pub async fn $name(
            State(state): State<AppState>,
            Path(dep): Path<String>,
            headers: HeaderMap,
            Query(q): Q,
            body: Bytes,
        ) -> Response {
            match ctx(headers, q, &dep) {
                Ok(c) => $imp(state, c, body).await,
                Err(r) => r,
            }
        }
    };
}

json_route!(chat, openai::chat_impl);
json_route!(completions, openai::completions_impl);
json_route!(embeddings, openai::embeddings_impl);
json_route!(images, media::image_generations_impl);
json_route!(speech, media::speech_impl);

pub async fn responses_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    if !q.contains_key("api-version") {
        return Fault::new(404, "Resource not found")
            .code("404")
            .render(Dialect::Azure, "");
    }
    responses::create_impl(state, Ctx::new(Dialect::Azure, headers, q), body).await
}

pub async fn transcriptions(
    State(state): State<AppState>,
    Path(dep): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    match ctx(headers, q, &dep) {
        Ok(c) => media::transcribe_impl(state, c, mp, "transcribe").await,
        Err(r) => r,
    }
}

pub async fn translations(
    State(state): State<AppState>,
    Path(dep): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    match ctx(headers, q, &dep) {
        Ok(c) => media::transcribe_impl(state, c, mp, "translate").await,
        Err(r) => r,
    }
}

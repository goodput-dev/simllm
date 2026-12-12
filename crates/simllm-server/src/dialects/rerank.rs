//! Rerank in the Cohere (`/v1/rerank`, `/v2/rerank`) and Jina (`/v1/rerank`)
//! shapes: one response carries the fields both clients read.

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{json, Value};

use super::common::*;
use super::openai::{admit_simple, Q};
use crate::engine::util::count_tokens;
use crate::engine::{embed, parse_json, Dialect, Fault, Usage};
use crate::state::AppState;

pub async fn rerank(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    rerank_impl(state, Ctx::new(Dialect::Cohere, headers, q), body, false).await
}

pub async fn rerank_v2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    rerank_impl(state, Ctx::new(Dialect::Cohere, headers, q), body, true).await
}

pub async fn rerank_impl(state: AppState, ctx: Ctx, body: Bytes, v2: bool) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(query) = s(&body, "query") else {
        return Fault::bad_request("query is required").render(ctx.dialect, "");
    };
    let docs: Vec<String> = arr(&body, "documents")
        .iter()
        .map(|d| match d {
            Value::String(s) => s.clone(),
            o => s(o, "text")
                .map(String::from)
                .unwrap_or_else(|| o.to_string()),
        })
        .collect();
    if docs.is_empty() {
        return Fault::bad_request("documents must not be empty").render(ctx.dialect, "");
    }
    let model = ctx.model(&body).unwrap_or_else(|| "rerank-v3.5".into());
    let tokens =
        count_tokens(query) * docs.len() as u32 + docs.iter().map(|d| count_tokens(d)).sum::<u32>();
    let mut adm = match admit_simple(&state, &ctx, "rerank", &model, tokens, query).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let mut scored: Vec<(usize, f64)> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| (i, embed::relevance(query, d)))
        .collect();
    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    if let Some(n) = u32_of(&body, "top_n") {
        scored.truncate(n as usize);
    }
    // Cohere v2 omits documents unless asked; Cohere v1 and Jina return them by default.
    let return_docs = b(&body, "return_documents").unwrap_or(!v2);
    let results: Vec<Value> = scored
        .iter()
        .map(|(i, sc)| {
            let mut r = json!({"index": i, "relevance_score": sc});
            if return_docs {
                r["document"] = json!({"text": docs[*i]});
            }
            r
        })
        .collect();
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = json(json!({
        "id": adm.request_id,
        "results": results,
        "meta": {"api_version": {"version": if v2 { "2" } else { "1" }}, "billed_units": {"search_units": 1}},
        "model": model,
        "usage": {"total_tokens": tokens, "prompt_tokens": tokens},
    }));
    adm.decorate(&mut r);
    r
}

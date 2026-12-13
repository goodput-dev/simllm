//! OpenAI Files and Batches. Files live in memory (512 MiB cap). A batch runs
//! every line of its input file through the matching simllm endpoint (with the
//! profile's latency and faults), then writes output and error files.

use std::collections::HashMap;

use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::common::*;
use super::media::read_form;
use super::openai::Q;
use crate::engine::state::StoredFile;
use crate::engine::util::{new_id, now_secs};
use crate::engine::{parse_json, Dialect, Fault};
use crate::state::AppState;

const PURPOSES: &[&str] = &[
    "assistants",
    "batch",
    "fine-tune",
    "vision",
    "user_data",
    "evals",
    "batch_output",
    "fine-tune-results",
];

fn file_obj(id: &str, filename: &str, purpose: &str, bytes: usize) -> Value {
    json!({
        "id": id, "object": "file", "bytes": bytes, "created_at": now_secs(),
        "filename": filename, "purpose": purpose, "status": "processed",
        "expires_at": null, "status_details": null,
    })
}

pub fn put_file(
    state: &AppState,
    filename: &str,
    purpose: &str,
    content: Bytes,
) -> Result<Value, Fault> {
    let id = new_id("file-");
    let meta = file_obj(&id, filename, purpose, content.len());
    state
        .extras
        .store_file(
            &id,
            StoredFile {
                meta: meta.clone(),
                content,
            },
        )
        .map_err(|e| Fault::new(413, e))?;
    Ok(meta)
}

fn err(f: Fault) -> Response {
    f.render(Dialect::OpenAI, "")
}

pub async fn upload(State(state): State<AppState>, mp: Multipart) -> Response {
    let form = match read_form(mp).await {
        Ok(f) => f,
        Err(f) => return err(f),
    };
    let Some(purpose) = form.fields.get("purpose") else {
        return err(Fault::bad_request("Missing required parameter: 'purpose'.").param("purpose"));
    };
    if !PURPOSES.contains(&purpose.as_str()) {
        return err(
            Fault::bad_request(format!("Invalid value for 'purpose': '{purpose}'."))
                .param("purpose"),
        );
    }
    let Some((_, filename, data)) = form.files.into_iter().find(|(n, _, _)| n == "file") else {
        return err(Fault::bad_request("Missing required parameter: 'file'.").param("file"));
    };
    if purpose == "batch" {
        for (i, line) in String::from_utf8_lossy(&data).lines().enumerate() {
            if !line.trim().is_empty() && serde_json::from_str::<Value>(line).is_err() {
                return err(Fault::bad_request(format!(
                    "Line {} of the batch file is not valid JSON.",
                    i + 1
                ))
                .param("file"));
            }
        }
    }
    match put_file(&state, &filename, purpose, data) {
        Ok(meta) => json(meta),
        Err(f) => err(f),
    }
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let files = state.extras.files.lock();
    let mut data: Vec<Value> = files
        .values()
        .map(|f| f.meta.clone())
        .filter(|m| q.get("purpose").is_none_or(|p| m["purpose"] == **p))
        .collect();
    if q.get("order").map(String::as_str) != Some("asc") {
        data.reverse();
    }
    let limit = q
        .get("limit")
        .and_then(|l| l.parse().ok())
        .unwrap_or(10_000usize);
    data.truncate(limit);
    json(json!({
        "object": "list", "data": data, "has_more": false,
        "first_id": data.first().map(|d| d["id"].clone()), "last_id": data.last().map(|d| d["id"].clone()),
    }))
}

pub async fn get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.files.lock().get(&id) {
        Some(f) => json(f.meta.clone()),
        None => err(Fault::not_found(&format!("file with id '{id}'"))),
    }
}

pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.files.lock().get(&id) {
        Some(f) => {
            let mut r = f.content.clone().into_response();
            r.headers_mut().insert(
                "content-type",
                HeaderValue::from_static("application/octet-stream"),
            );
            r
        }
        None => err(Fault::not_found(&format!("file with id '{id}'"))),
    }
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.files.lock().remove(&id) {
        Some(_) => json(json!({"id": id, "object": "file", "deleted": true})),
        None => err(Fault::not_found(&format!("file with id '{id}'"))),
    }
}

// ---------------------------------------------------------------------------
// Batches
// ---------------------------------------------------------------------------

const ENDPOINTS: &[&str] = &[
    "/v1/chat/completions",
    "/v1/completions",
    "/v1/embeddings",
    "/v1/responses",
    "/v1/moderations",
];

/// Run one request against the in-process endpoint for `url`.
pub async fn dispatch(state: AppState, headers: HeaderMap, url: &str, body: Value) -> (u16, Value) {
    let ctx = Ctx::new(Dialect::OpenAI, headers, HashMap::new());
    let bytes = Bytes::from(body.to_string());
    let resp = match url {
        "/v1/chat/completions" => super::openai::chat_impl(state, ctx, bytes).await,
        "/v1/completions" => super::openai::completions_impl(state, ctx, bytes).await,
        "/v1/embeddings" => super::openai::embeddings_impl(state, ctx, bytes).await,
        "/v1/responses" => super::responses::create_impl(state, ctx, bytes).await,
        "/v1/moderations" => super::openai::moderations_impl(state, ctx, bytes).await,
        _ => err(Fault::bad_request(format!(
            "Unsupported batch url '{url}'."
        ))),
    };
    let status = resp.status().as_u16();
    let body = axum::body::to_bytes(resp.into_body(), 64 * 1024 * 1024)
        .await
        .unwrap_or_default();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn update(state: &AppState, id: &str, f: impl FnOnce(&mut Value)) {
    if let Some(b) = state.extras.batches.lock().get_mut(id) {
        f(b);
    }
}

pub async fn create(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let body = match parse_json(Dialect::OpenAI, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let (Some(file_id), Some(endpoint)) = (s(&body, "input_file_id"), s(&body, "endpoint")) else {
        return err(Fault::bad_request(
            "Missing required parameter: 'input_file_id' or 'endpoint'.",
        ));
    };
    if !ENDPOINTS.contains(&endpoint) {
        return err(
            Fault::bad_request(format!("Invalid value for 'endpoint': '{endpoint}'."))
                .param("endpoint"),
        );
    }
    let window = s(&body, "completion_window").unwrap_or("24h");
    if window != "24h" {
        return err(Fault::bad_request(
            "Invalid value for 'completion_window': only '24h' is supported.",
        )
        .param("completion_window"));
    }
    let Some(file) = state.extras.files.lock().get(file_id).cloned() else {
        return err(Fault::not_found(&format!("file with id '{file_id}'")).param("input_file_id"));
    };
    let lines: Vec<Value> = String::from_utf8_lossy(&file.content)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let id = new_id("batch_");
    let now = now_secs();
    let batch = json!({
        "id": id, "object": "batch", "endpoint": endpoint, "errors": null,
        "input_file_id": file_id, "completion_window": window, "status": "validating",
        "output_file_id": null, "error_file_id": null, "created_at": now,
        "in_progress_at": null, "expires_at": now + 86_400, "finalizing_at": null,
        "completed_at": null, "failed_at": null, "expired_at": null, "cancelling_at": null,
        "cancelled_at": null, "request_counts": {"total": lines.len(), "completed": 0, "failed": 0},
        "metadata": body.get("metadata").cloned().unwrap_or(Value::Null),
    });
    state
        .extras
        .batches
        .lock()
        .insert(id.clone(), batch.clone());
    let endpoint = endpoint.to_string();
    let st = state.clone();
    let bid = id.clone();
    tokio::spawn(async move { run_batch(st, headers, bid, endpoint, lines).await });
    json(batch)
}

async fn run_batch(
    state: AppState,
    headers: HeaderMap,
    id: String,
    endpoint: String,
    lines: Vec<Value>,
) {
    update(&state, &id, |b| {
        b["status"] = json!("in_progress");
        b["in_progress_at"] = json!(now_secs());
    });
    let results: Vec<(String, String, u16, Value)> = futures_util::stream::iter(lines)
        .map(|line| {
            let state = state.clone();
            let headers = headers.clone();
            let endpoint = endpoint.clone();
            let id = id.clone();
            async move {
                let cancelled = state.extras.batches.lock().get(&id).is_some_and(|b| b["status"] == "cancelling");
                let custom_id = s(&line, "custom_id").unwrap_or("").to_string();
                if cancelled {
                    return (custom_id, String::new(), 0, Value::Null);
                }
                let url = s(&line, "url").unwrap_or(&endpoint).to_string();
                if url != endpoint {
                    return (custom_id, String::new(), 400, json!({"error": {"message": format!("The url '{url}' does not match the batch endpoint '{endpoint}'.")}}));
                }
                let mut body = line.get("body").cloned().unwrap_or(json!({}));
                body["stream"] = json!(false);
                let (status, resp) = dispatch(state.clone(), headers, &url, body).await;
                let rid = new_id("req_");
                update(&state, &id, |b| {
                    let key = if status < 400 { "completed" } else { "failed" };
                    let n = b["request_counts"][key].as_u64().unwrap_or(0);
                    b["request_counts"][key] = json!(n + 1);
                });
                (custom_id, rid, status, resp)
            }
        })
        .buffer_unordered(16)
        .collect()
        .await;
    let cancelled = state
        .extras
        .batches
        .lock()
        .get(&id)
        .is_some_and(|b| b["status"] == "cancelling");
    update(&state, &id, |b| {
        b["status"] = json!("finalizing");
        b["finalizing_at"] = json!(now_secs());
    });
    let mut out = String::new();
    let mut errs = String::new();
    for (custom_id, rid, status, body) in results {
        if status == 0 {
            continue;
        }
        let line = json!({"id": new_id("batch_req_"), "custom_id": custom_id,
            "response": {"status_code": status, "request_id": rid, "body": body}, "error": null});
        let target = if status < 400 { &mut out } else { &mut errs };
        target.push_str(&line.to_string());
        target.push('\n');
    }
    let output_id = (!out.is_empty())
        .then(|| {
            put_file(
                &state,
                &format!("{id}_output.jsonl"),
                "batch_output",
                Bytes::from(out),
            )
            .ok()
        })
        .flatten()
        .map(|m| m["id"].clone());
    let error_id = (!errs.is_empty())
        .then(|| {
            put_file(
                &state,
                &format!("{id}_error.jsonl"),
                "batch_output",
                Bytes::from(errs),
            )
            .ok()
        })
        .flatten()
        .map(|m| m["id"].clone());
    update(&state, &id, |b| {
        b["output_file_id"] = output_id.unwrap_or(Value::Null);
        b["error_file_id"] = error_id.unwrap_or(Value::Null);
        if cancelled {
            b["status"] = json!("cancelled");
            b["cancelled_at"] = json!(now_secs());
        } else {
            b["status"] = json!("completed");
            b["completed_at"] = json!(now_secs());
        }
    });
}

pub async fn get_batch(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.batches.lock().get(&id) {
        Some(b) => json(b.clone()),
        None => err(Fault::not_found(&format!("batch with id '{id}'"))),
    }
}

pub async fn cancel_batch(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let mut batches = state.extras.batches.lock();
    match batches.get_mut(&id) {
        Some(b) => {
            if b["status"] == "in_progress" || b["status"] == "validating" {
                b["status"] = json!("cancelling");
                b["cancelling_at"] = json!(now_secs());
            }
            json(b.clone())
        }
        None => err(Fault::not_found(&format!("batch with id '{id}'"))),
    }
}

pub async fn list_batches(State(state): State<AppState>, Query(q): Q) -> Response {
    let mut data: Vec<Value> = state.extras.batches.lock().values().cloned().collect();
    data.reverse();
    let limit = q
        .get("limit")
        .and_then(|l| l.parse().ok())
        .unwrap_or(10_000usize);
    data.truncate(limit);
    json(json!({
        "object": "list", "data": data, "has_more": false,
        "first_id": data.first().map(|d| d["id"].clone()), "last_id": data.last().map(|d| d["id"].clone()),
    }))
}

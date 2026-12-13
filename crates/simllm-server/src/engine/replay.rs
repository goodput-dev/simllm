//! Replay of recorded traffic (`simllm serve --replay FILE`).
//!
//! A recording is the JSON Lines file `simllm proxy --record` writes. A request
//! whose method, path and JSON body (key order ignored) match a recorded
//! exchange gets the recorded status, content type and body back verbatim,
//! with `x-simllm-replay: hit`. When the same request was recorded several
//! times, the responses are returned in recorded order, the last one
//! repeating. Requests without a match fall through to the simulator.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
};
use simllm_proxy::recording::{replay_key, Exchange};

use crate::state::AppState;

#[derive(Default)]
pub struct Replay {
    entries: HashMap<String, (Vec<Exchange>, AtomicUsize)>,
}

impl Replay {
    pub fn new(exchanges: Vec<Exchange>) -> Self {
        let mut entries: HashMap<String, (Vec<Exchange>, AtomicUsize)> = HashMap::new();
        for ex in exchanges {
            entries
                .entry(ex.key())
                .or_insert_with(|| (Vec::new(), AtomicUsize::new(0)))
                .0
                .push(ex);
        }
        Self { entries }
    }

    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        Ok(Self::new(simllm_proxy::recording::load(path)?))
    }

    pub fn len(&self) -> usize {
        self.entries.values().map(|(v, _)| v.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn lookup(&self, key: &str) -> Option<&Exchange> {
        let (list, next) = self.entries.get(key)?;
        let i = next.fetch_add(1, Ordering::Relaxed).min(list.len() - 1);
        list.get(i)
    }
}

/// Middleware: answer from the recording when it has the request.
pub async fn middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let Some(replay) = state.extras.replay.as_ref().filter(|r| !r.is_empty()) else {
        return next.run(req).await;
    };
    let (parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, 256 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => return Response::builder().status(413).body(Body::empty()).unwrap(),
    };
    let key = replay_key(
        parts.method.as_str(),
        parts.uri.path(),
        &Exchange::request_value(&bytes),
    );
    if let Some(ex) = replay.lookup(&key) {
        let mut resp = Response::new(Body::from(ex.response_bytes()));
        *resp.status_mut() = StatusCode::from_u16(ex.status).unwrap_or(StatusCode::OK);
        if let Some(ct) = ex
            .content_type
            .as_deref()
            .and_then(|c| HeaderValue::from_str(c).ok())
        {
            resp.headers_mut().insert("content-type", ct);
        }
        resp.headers_mut()
            .insert("x-simllm-replay", HeaderValue::from_static("hit"));
        return resp;
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

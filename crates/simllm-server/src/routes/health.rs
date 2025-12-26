use axum::{
    extract::State,
    response::Json,
};
use serde::Serialize;

use crate::state::AppState;

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub rps: f64,
    pub queue_depth: u32,
}

/// GET /health
pub async fn health_check(
    State(state): State<AppState>,
) -> Json<HealthResponse> {
    let stats = state.load_tracker.stats();

    Json(HealthResponse {
        status: "healthy".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        rps: stats.rps,
        queue_depth: stats.queue_depth,
    })
}

/// GET /ready
pub async fn readiness_check() -> &'static str {
    "OK"
}

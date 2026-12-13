use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

use crate::state::AppState;

/// Summary artifact returned by /artifacts/summary
#[derive(Debug, Serialize)]
pub struct SummaryResponse {
    pub total_requests: u64,
    pub active_requests: u32,
    pub current_rps: f64,
    pub profiles: Vec<String>,
    pub uptime_secs: u64,
}

/// Load stats artifact returned by /artifacts/load
#[derive(Debug, Serialize)]
pub struct LoadResponse {
    pub current_rps: f64,
    pub queue_depth: u32,
    pub active_requests: u32,
}

/// Model info returned by /artifacts/models
#[derive(Debug, Serialize)]
pub struct ModelsResponse {
    pub models: Vec<ModelInfo>,
}

#[derive(Debug, Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub protocol: String,
    pub model_family: Option<String>,
}

/// GET /artifacts/summary - Get test summary
pub async fn artifacts_summary(State(state): State<AppState>) -> Response {
    let profiles: Vec<String> = state
        .profiles
        .load()
        .iter()
        .map(|p| p.name.clone())
        .collect();

    let summary = SummaryResponse {
        total_requests: state
            .extras
            .total_requests
            .load(std::sync::atomic::Ordering::Relaxed),
        active_requests: state.load_tracker.active_requests(),
        current_rps: state.current_rps(),
        profiles,
        uptime_secs: state.extras.started.elapsed().as_secs(),
    };

    Json(summary).into_response()
}

/// GET /artifacts/load - Get current load stats
pub async fn artifacts_load(State(state): State<AppState>) -> Response {
    let load = LoadResponse {
        current_rps: state.current_rps(),
        queue_depth: state.load_tracker.queue_depth(),
        active_requests: state.load_tracker.active_requests(),
    };

    Json(load).into_response()
}

/// GET /artifacts/models - Get configured models info
pub async fn artifacts_models(State(state): State<AppState>) -> Response {
    let models: Vec<ModelInfo> = state
        .profiles
        .load()
        .iter()
        .map(|p| ModelInfo {
            name: p.name.clone(),
            protocol: p.protocol.clone(),
            model_family: p.model_family.clone(),
        })
        .collect();

    Json(ModelsResponse { models }).into_response()
}

/// GET /artifacts/bots - Get configured bots info
pub async fn artifacts_bots(State(state): State<AppState>) -> Response {
    #[derive(Serialize)]
    struct BotInfo {
        name: String,
        weight: f64,
    }

    let bots: Vec<BotInfo> = state
        .bots
        .load()
        .iter()
        .map(|b| BotInfo {
            name: b.name.clone(),
            weight: b.weight,
        })
        .collect();

    Json(serde_json::json!({ "bots": bots })).into_response()
}

/// GET /artifacts/config - Get current configuration summary
pub async fn artifacts_config(State(state): State<AppState>) -> Response {
    #[derive(Serialize)]
    struct ConfigSummary {
        server_listen: String,
        storage_path: String,
        profile_count: usize,
        bot_count: usize,
        otel_enabled: bool,
        prometheus_enabled: bool,
    }

    let config = &state.config;
    let summary = ConfigSummary {
        server_listen: config.server.listen.clone(),
        storage_path: config.storage.path.clone(),
        profile_count: config.profiles.len(),
        bot_count: config.bots.len(),
        otel_enabled: config
            .observability
            .otel
            .as_ref()
            .map(|o| o.enabled)
            .unwrap_or(false),
        prometheus_enabled: config
            .observability
            .prometheus
            .as_ref()
            .map(|p| p.enabled)
            .unwrap_or(false),
    };

    Json(summary).into_response()
}

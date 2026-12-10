use axum::{extract::State, response::Json};

use crate::state::AppState;
use simllm_core::types::{ModelInfo, ModelsResponse};

/// GET /v1/models
pub async fn list_models(State(state): State<AppState>) -> Json<ModelsResponse> {
    let profiles = state.profiles.load();

    let data: Vec<ModelInfo> = profiles
        .iter()
        .map(|p| {
            ModelInfo {
                id: p.name.clone(),
                object: "model".to_string(),
                created: 1700000000, // Fixed timestamp
                owned_by: "simllm".to_string(),
            }
        })
        .collect();

    Json(ModelsResponse {
        object: "list".to_string(),
        data,
    })
}

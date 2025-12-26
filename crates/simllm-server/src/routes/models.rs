use axum::{
    extract::State,
    response::Json,
};

use simllm_core::types::{ModelsResponse, ModelInfo};
use crate::state::AppState;

/// GET /v1/models
pub async fn list_models(
    State(state): State<AppState>,
) -> Json<ModelsResponse> {
    let profiles = state.profiles.load();

    let data: Vec<ModelInfo> = profiles.iter().map(|p| {
        ModelInfo {
            id: p.name.clone(),
            object: "model".to_string(),
            created: 1700000000, // Fixed timestamp
            owned_by: "simllm".to_string(),
        }
    }).collect();

    Json(ModelsResponse {
        object: "list".to_string(),
        data,
    })
}

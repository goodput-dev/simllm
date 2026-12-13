use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};

use crate::state::AppState;

/// GET /metrics - Prometheus metrics endpoint
pub async fn metrics(State(state): State<AppState>) -> Response {
    match &state.prometheus_handle {
        Some(handle) => {
            // Load gauges are sampled at scrape time.
            simllm_telemetry::update_load_gauges(
                state.load_tracker.current_rps(),
                state.load_tracker.queue_depth(),
                state.load_tracker.active_requests(),
            );
            let metrics = handle.render();
            (
                StatusCode::OK,
                [(
                    header::CONTENT_TYPE,
                    "text/plain; version=0.0.4; charset=utf-8",
                )],
                metrics,
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "Prometheus metrics not enabled").into_response(),
    }
}

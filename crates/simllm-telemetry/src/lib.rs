mod artifacts;
mod otel;
mod prometheus;

pub use artifacts::*;
pub use otel::{init_otel, init_tracing_only, shutdown_otel, LlmSpanAttributes};
pub use prometheus::{
    dec_active_requests, inc_active_requests, init_prometheus, record_request, update_load_gauges,
};

use metrics_exporter_prometheus::PrometheusHandle;
use simllm_core::config::ObservabilityConfig;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TelemetryError {
    #[error("OpenTelemetry error: {0}")]
    Otel(String),
    #[error("Prometheus error: {0}")]
    Prometheus(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Telemetry handles returned from initialization
pub struct TelemetryHandles {
    pub prometheus: Option<PrometheusHandle>,
}

/// Initialize telemetry based on configuration
pub fn init(config: &ObservabilityConfig) -> Result<TelemetryHandles, TelemetryError> {
    let mut handles = TelemetryHandles { prometheus: None };

    // Check if OpenTelemetry is configured
    let otel_enabled = config.otel.as_ref().map(|c| c.enabled).unwrap_or(false);

    if otel_enabled {
        let otel_config = config.otel.as_ref().unwrap();
        init_otel(&otel_config.endpoint, "simllm")?;
    } else {
        // Just initialize basic tracing
        init_tracing_only();
    }

    // Initialize Prometheus if configured
    if let Some(prom_config) = &config.prometheus {
        if prom_config.enabled {
            handles.prometheus = Some(init_prometheus()?);
        }
    }

    Ok(handles)
}

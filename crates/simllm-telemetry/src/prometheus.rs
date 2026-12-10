use metrics::{counter, describe_counter, describe_gauge, describe_histogram, gauge, histogram};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use tracing::info;

use crate::TelemetryError;

/// Initialize Prometheus metrics and return handle for scraping
pub fn init_prometheus() -> Result<PrometheusHandle, TelemetryError> {
    info!("Initializing Prometheus metrics");

    // Build the prometheus recorder
    let builder = PrometheusBuilder::new();
    let handle = builder
        .install_recorder()
        .map_err(|e| TelemetryError::Prometheus(e.to_string()))?;

    // Describe all metrics
    describe_counter!(
        "simllm_requests_total",
        "Total number of requests processed"
    );
    describe_counter!("simllm_tokens_in_total", "Total input tokens processed");
    describe_counter!("simllm_tokens_out_total", "Total output tokens generated");
    describe_counter!(
        "simllm_cost_usd_total",
        "Total estimated cost in USD (microdollars)"
    );
    describe_counter!("simllm_errors_total", "Total errors by code");
    describe_counter!("simllm_stream_aborts_total", "Total stream aborts");

    describe_histogram!("simllm_ttft_seconds", "Time to first token in seconds");
    describe_histogram!(
        "simllm_itl_seconds",
        "Average inter-token latency in seconds"
    );
    describe_histogram!(
        "simllm_request_duration_seconds",
        "Total request duration in seconds"
    );

    describe_gauge!("simllm_current_rps", "Current requests per second");
    describe_gauge!("simllm_queue_depth", "Current queue depth");
    describe_gauge!("simllm_active_requests", "Number of active requests");

    Ok(handle)
}

/// Record metrics for a completed request
//
// The arguments mirror the metric label/value set of a completed request
// exactly; a params struct would only re-hide the same fields.
#[allow(clippy::too_many_arguments)]
pub fn record_request(
    profile: &str,
    bot_type: &str,
    model: &str,
    input_tokens: u32,
    output_tokens: u32,
    ttft_ms: f64,
    itl_ms_avg: f64,
    cost_usd: f64,
    error_code: Option<u16>,
    stream_aborted: bool,
    latency_ms: f64,
) {
    let labels = [
        ("profile", profile.to_string()),
        ("bot_type", bot_type.to_string()),
        ("model", model.to_string()),
    ];

    // Request counter
    counter!("simllm_requests_total", &labels).increment(1);

    // Token counters
    counter!("simllm_tokens_in_total", &labels).increment(input_tokens as u64);
    counter!("simllm_tokens_out_total", &labels).increment(output_tokens as u64);

    // Cost counter (store in microdollars to avoid float precision issues)
    counter!("simllm_cost_usd_total", &labels).increment((cost_usd * 1_000_000.0) as u64);

    // TTFT histogram (convert to seconds for Prometheus convention)
    histogram!("simllm_ttft_seconds", &labels).record(ttft_ms / 1000.0);

    // ITL histogram
    histogram!("simllm_itl_seconds", &labels).record(itl_ms_avg / 1000.0);

    // Request latency histogram
    histogram!("simllm_request_duration_seconds", &labels).record(latency_ms / 1000.0);

    // Error tracking
    if let Some(code) = error_code {
        counter!("simllm_errors_total",
            "profile" => profile.to_string(),
            "code" => code.to_string(),
        )
        .increment(1);
    }

    // Stream abort tracking
    if stream_aborted {
        counter!("simllm_stream_aborts_total",
            "profile" => profile.to_string(),
        )
        .increment(1);
    }
}

/// Update current load gauges
pub fn update_load_gauges(rps: f64, queue_depth: u32, active_requests: u32) {
    gauge!("simllm_current_rps").set(rps);
    gauge!("simllm_queue_depth").set(queue_depth as f64);
    gauge!("simllm_active_requests").set(active_requests as f64);
}

/// Increment active request gauge
pub fn inc_active_requests() {
    gauge!("simllm_active_requests").increment(1.0);
}

/// Decrement active request gauge
pub fn dec_active_requests() {
    gauge!("simllm_active_requests").decrement(1.0);
}

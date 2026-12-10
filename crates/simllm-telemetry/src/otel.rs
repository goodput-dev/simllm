use opentelemetry::trace::TracerProvider as _;
use opentelemetry::KeyValue;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::{trace::SdkTracerProvider, Resource};
use std::sync::OnceLock;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::TelemetryError;

// otel 0.32 removed the global shutdown fn; keep a handle to shut down gracefully.
static PROVIDER: OnceLock<SdkTracerProvider> = OnceLock::new();

/// Initialize OpenTelemetry tracing with OTLP exporter
pub fn init_otel(endpoint: &str, service_name: &str) -> Result<(), TelemetryError> {
    info!("Initializing OpenTelemetry with endpoint: {}", endpoint);

    // Create OTLP exporter
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(endpoint)
        .build()
        .map_err(|e| TelemetryError::Otel(e.to_string()))?;

    // Create tracer provider (otel_sdk 0.32: SdkTracerProvider; batch exporter no
    // longer takes a runtime; Resource is built via its builder).
    let resource = Resource::builder()
        .with_attributes(vec![
            KeyValue::new("service.name", service_name.to_string()),
            KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
        ])
        .build();
    let tracer_provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build();

    // Create OpenTelemetry tracing layer
    let tracer = tracer_provider.tracer("simllm");
    let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);

    // Keep a handle for graceful shutdown, then install globally.
    let _ = PROVIDER.set(tracer_provider.clone());
    opentelemetry::global::set_tracer_provider(tracer_provider);

    // Set up tracing subscriber with OpenTelemetry layer
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(otel_layer)
        .init();

    Ok(())
}

/// Initialize tracing without OpenTelemetry (just console logging)
pub fn init_tracing_only() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();
}

/// Shutdown OpenTelemetry gracefully
pub fn shutdown_otel() {
    if let Some(provider) = PROVIDER.get() {
        let _ = provider.shutdown();
    }
}

/// LLM-specific span attributes for observability
#[derive(Debug, Clone)]
pub struct LlmSpanAttributes {
    pub request_id: String,
    pub model: String,
    pub profile: String,
    pub bot_type: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cost_usd: f64,
    pub ttft_ms: f64,
    pub itl_ms_avg: f64,
    pub stream: bool,
    pub stream_aborted: bool,
    pub quality_degraded: bool,
    pub error_code: Option<u16>,
}

impl LlmSpanAttributes {
    /// Record attributes on the current span using tracing
    pub fn record(&self) {
        let span = tracing::Span::current();
        span.record("request_id", &self.request_id);
        span.record("model", &self.model);
        span.record("profile", &self.profile);
        span.record("bot_type", &self.bot_type);
        span.record("llm.tokens.input", self.input_tokens);
        span.record("llm.tokens.output", self.output_tokens);
        span.record("llm.cost.usd", self.cost_usd);
        span.record("llm.ttft_ms", self.ttft_ms);
        span.record("llm.itl_ms_avg", self.itl_ms_avg);
        span.record("llm.stream", self.stream);
        span.record("llm.stream.aborted", self.stream_aborted);
        span.record("llm.quality.degraded", self.quality_degraded);
        if let Some(code) = self.error_code {
            span.record("llm.error.code", code);
        }
    }
}

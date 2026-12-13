use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tracing::info;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use simllm_core::config::load_config;
use simllm_server::state::AppState;
use simllm_store::Store;

#[derive(Parser, Debug)]
#[command(name = "simllm")]
#[command(about = "SimLLM - Synthetic LLM provider for gateway testing")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Start the SimLLM server
    Serve(ServeArgs),
    /// Run load testing benchmark
    Bench(simllm_bench::BenchArgs),
    /// Fit a profile from trace data
    Fit(FitArgs),
    /// Run capture proxy to learn from production traffic
    Proxy(ProxyArgs),
}

#[derive(Parser, Debug)]
struct ServeArgs {
    /// Path to configuration file
    #[arg(short, long, env = "SIMLLM_CONFIG", default_value = "simllm.yaml")]
    config: PathBuf,

    /// Override listen address
    #[arg(short, long, env = "SIMLLM_LISTEN")]
    listen: Option<String>,

    /// Override storage path
    #[arg(long, env = "SIMLLM_STORAGE")]
    storage: Option<String>,

    /// Scripted-response fixtures file (overrides server.fixtures)
    #[arg(long, env = "SIMLLM_FIXTURES")]
    fixtures: Option<String>,

    /// Export one OTLP GenAI span per model call to this collector
    /// (OTLP/HTTP JSON, e.g. http://localhost:4318); overrides
    /// observability.genai_traces.endpoint
    #[arg(long, env = "SIMLLM_OTLP_GENAI_ENDPOINT")]
    otlp_genai_endpoint: Option<String>,

    /// Replay recorded traffic (JSON Lines from `simllm proxy --record`):
    /// matching requests get the recorded response; overrides server.replay
    #[arg(long, env = "SIMLLM_REPLAY")]
    replay: Option<String>,
}

#[derive(Parser, Debug)]
struct FitArgs {
    /// Input trace file (JSON or CSV)
    #[arg(short, long)]
    input: PathBuf,

    /// Output profile file (YAML)
    #[arg(short, long)]
    output: PathBuf,

    /// Filter traces by model name
    #[arg(long)]
    model: Option<String>,

    /// Name for the fitted profile
    #[arg(long, default_value = "fitted_profile")]
    name: String,

    /// Minimum samples required for fitting
    #[arg(long, default_value = "30")]
    min_samples: usize,
}

#[derive(Parser, Debug)]
struct ProxyArgs {
    /// Upstream LLM API URL
    #[arg(long)]
    upstream: String,

    /// Address to listen on
    #[arg(long, default_value = "0.0.0.0:8080")]
    listen: String,

    /// Output file for captured traces (JSON)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// API key to pass to upstream
    #[arg(long, env = "LLM_API_KEY")]
    api_key: Option<String>,

    /// Append every exchange to this JSON Lines file, for `simllm serve --replay`
    #[arg(long)]
    record: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Serve(args)) => run_serve(args).await,
        Some(Commands::Bench(args)) => run_bench(args).await,
        Some(Commands::Fit(args)) => run_fit(args).await,
        Some(Commands::Proxy(args)) => run_proxy(args).await,
        // No subcommand: serve, reading the same flags' environment variables
        None => run_serve(ServeArgs::parse_from(["simllm"])).await,
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    // Load configuration
    let config = load_config(&args.config)?;

    // Initialize telemetry and get handles
    let telemetry_handles = simllm_telemetry::init(&config.observability)?;

    info!("SimLLM starting with config: {:?}", args.config);

    // Initialize store
    let storage_path = args.storage.as_deref().unwrap_or(&config.storage.path);
    let store = Store::open(storage_path)?;
    info!("Opened store at: {}", storage_path);

    // Build application state with prometheus handle
    let state = AppState::new(config.clone(), store, telemetry_handles.prometheus);

    // Engine extras: fixtures (scripted responses)
    let mut fixtures = simllm_server::engine::fixtures::Fixtures::default();
    if let Some(path) = args.fixtures.as_ref().or(config.server.fixtures.as_ref()) {
        fixtures = simllm_server::engine::fixtures::Fixtures::load(std::path::Path::new(path))
            .map_err(|e| anyhow::anyhow!("failed to load fixtures from {path}: {e}"))?;
        info!("Loaded {} fixtures from {}", fixtures.len(), path);
    }
    // OTLP GenAI trace emitter
    let genai_cfg = match (
        &args.otlp_genai_endpoint,
        &config.observability.genai_traces,
    ) {
        (Some(ep), cfg) => {
            let mut c = simllm_server::engine::otlp::OtlpGenAiConfig::new(ep.clone());
            if let Some(cfg) = cfg {
                c.service_name = cfg.service_name.clone();
                c.headers = cfg.headers.clone();
                c.flush_interval = std::time::Duration::from_millis(cfg.flush_interval_ms.max(10));
            }
            Some(c)
        }
        (None, Some(cfg)) if cfg.enabled => {
            let mut c = simllm_server::engine::otlp::OtlpGenAiConfig::new(cfg.endpoint.clone());
            c.service_name = cfg.service_name.clone();
            c.headers = cfg.headers.clone();
            c.flush_interval = std::time::Duration::from_millis(cfg.flush_interval_ms.max(10));
            Some(c)
        }
        _ => None,
    };
    let genai: Option<std::sync::Arc<dyn simllm_server::engine::state::RecordSink>> = genai_cfg
        .map(|c| {
            info!("Exporting OTLP GenAI spans to {}", c.traces_url());
            std::sync::Arc::new(simllm_server::engine::otlp::OtlpGenAiSink::spawn(c)) as _
        });
    let mut extras = simllm_server::engine::state::Extras::new(fixtures, genai);
    if let Some(path) = args.replay.as_ref().or(config.server.replay.as_ref()) {
        let replay = simllm_server::engine::replay::Replay::load(std::path::Path::new(path))
            .map_err(|e| anyhow::anyhow!("failed to load recording {path}: {e}"))?;
        info!(
            "Replaying {} recorded exchanges from {}",
            replay.len(),
            path
        );
        extras = extras.with_replay(replay);
    }
    let state = state.with_extras(extras);

    // Separate Prometheus listener (observability.prometheus.listen). /metrics
    // stays on the main listener too. A bind failure is logged, not fatal.
    let listen_addr = args.listen.as_deref().unwrap_or(&config.server.listen);
    if let Some(prom) = config
        .observability
        .prometheus
        .as_ref()
        .filter(|p| p.enabled)
    {
        if !prom.listen.is_empty() && prom.listen != listen_addr {
            let metrics_app = axum::Router::new()
                .route(
                    "/metrics",
                    axum::routing::get(simllm_server::routes::metrics),
                )
                .with_state(state.clone());
            match prom.listen.parse::<SocketAddr>() {
                Ok(prom_addr) => match tokio::net::TcpListener::bind(prom_addr).await {
                    Ok(l) => {
                        info!("Prometheus metrics listening on {}/metrics", prom_addr);
                        tokio::spawn(async move {
                            if let Err(e) = axum::serve(l, metrics_app).await {
                                tracing::warn!("Prometheus listener stopped: {e}");
                            }
                        });
                    }
                    Err(e) => tracing::warn!(
                        "could not bind prometheus.listen {prom_addr}: {e}; /metrics is still on the main listener"
                    ),
                },
                Err(e) => tracing::warn!("invalid prometheus.listen {:?}: {e}", prom.listen),
            }
        }
    }

    let app = simllm_server::app(state);

    // Listen address
    let addr: SocketAddr = listen_addr.parse()?;

    // Start server
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("SimLLM server listening on {}", addr);
    info!("Endpoints:");
    info!("  OpenAI     /v1/chat/completions /v1/completions /v1/responses /v1/embeddings");
    info!("             /v1/images/* /v1/audio/* /v1/moderations /v1/files /v1/batches /v1/models");
    info!("  Anthropic  /v1/messages /v1/messages/count_tokens");
    info!("  Gemini     /v1beta/models/{{model}}:generateContent (and :streamGenerateContent, :countTokens, :embedContent)");
    info!("  Vertex AI  /v1/projects/{{p}}/locations/{{l}}/publishers/{{google,anthropic}}/models/{{model}}:{{action}}");
    info!("  Google OpenAI-compatible  /v1beta/openai/*  /v1/projects/{{p}}/locations/{{l}}/endpoints/openapi/*");
    info!(
        "  Bedrock    /model/{{id}}/converse /converse-stream /invoke /invoke-with-response-stream"
    );
    info!("  Cohere     /v2/chat /v1/chat /v1/embed /v2/embed");
    info!("  Azure      /openai/deployments/{{deployment}}/* /openai/v1/* (needs ?api-version=)");
    info!("  Ollama     /api/chat /api/generate /api/embed /api/tags");
    info!("  Rerank     /v1/rerank /v2/rerank /rerank");
    info!("  Ops        /health /ready /metrics /artifacts/*");

    axum::serve(listener, app).await?;

    // Graceful shutdown
    simllm_telemetry::shutdown_otel();

    Ok(())
}

async fn run_bench(args: simllm_bench::BenchArgs) -> anyhow::Result<()> {
    // Initialize basic tracing for bench mode
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env().add_directive(if args.verbose {
                tracing::Level::DEBUG.into()
            } else {
                tracing::Level::INFO.into()
            }),
        )
        .init();

    simllm_bench::run_bench(args).await
}

async fn run_fit(args: FitArgs) -> anyhow::Result<()> {
    use simllm_fitter::{parser, DistributionSelectionMode, FitterConfig, ProfileFitter};

    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    info!("Loading traces from {:?}", args.input);

    // Parse input file
    let mut dataset = parser::parse_file(&args.input)?;

    info!("Loaded {} traces", dataset.traces.len());

    // Filter by model if specified
    if let Some(model) = &args.model {
        dataset = dataset.filter_by_model(model);
        info!(
            "Filtered to {} traces for model '{}'",
            dataset.traces.len(),
            model
        );
    }

    // Create fitter with config
    let config = FitterConfig {
        min_samples: args.min_samples,
        distribution_selection: DistributionSelectionMode::Auto,
        confidence_level: 0.95,
    };
    let fitter = ProfileFitter::with_config(config);

    // Fit profile
    info!("Fitting profile...");
    let profile = fitter.fit_profile(&dataset, &args.name)?;

    // Serialize to YAML
    let yaml = serde_yaml::to_string(&profile)?;

    // Write output
    std::fs::write(&args.output, yaml)?;

    info!("Profile written to {:?}", args.output);
    info!("Profile summary:");
    info!("  Name: {}", profile.name);
    info!("  TTFT: {:?}", profile.latency.ttft_ms.dist);
    info!("  ITL: {:?}", profile.latency.itl_ms.dist);
    info!("  Output tokens: {:?}", profile.tokens.output_len_tokens);

    Ok(())
}

async fn run_proxy(args: ProxyArgs) -> anyhow::Result<()> {
    use simllm_proxy::{config::TraceOutput, CaptureProxy, ProxyConfig};

    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    info!("Starting capture proxy");
    info!("  Upstream: {}", args.upstream);
    info!("  Listen: {}", args.listen);

    let trace_output = match &args.output {
        Some(path) => {
            info!("  Output: {:?}", path);
            TraceOutput::File(path.clone())
        }
        None => {
            info!("  Output: memory (use /proxy/traces to retrieve)");
            TraceOutput::Memory
        }
    };

    let config = ProxyConfig {
        listen: args.listen.clone(),
        upstream_url: args.upstream,
        trace_output,
        capture_streaming: true,
        api_key: args.api_key,
        record: args.record.clone(),
    };

    let proxy = CaptureProxy::new(config);
    let collector = proxy.collector();
    let app = proxy.router();

    let addr: SocketAddr = args.listen.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;

    info!("Capture proxy listening on {}", addr);
    info!("Endpoints:");
    info!("  *    /*                    - Forwarded to the upstream (bodies streamed as-is)");
    if let Some(r) = &args.record {
        info!("  Recording exchanges to {:?}", r);
    }
    info!("  GET  /proxy/traces         - Get captured traces");
    info!("  POST /proxy/flush          - Flush traces to file");

    // Handle shutdown
    let shutdown = async move {
        tokio::signal::ctrl_c().await.ok();
        info!("Shutting down...");

        // Flush traces on shutdown
        if let Err(e) = collector.flush() {
            tracing::warn!("Failed to flush traces: {}", e);
        }
        info!("Captured {} traces total", collector.trace_count());
    };

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;

    Ok(())
}

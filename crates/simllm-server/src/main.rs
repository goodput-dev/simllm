use std::net::SocketAddr;
use std::path::PathBuf;

use axum::{
    routing::{get, post},
    Router,
};
use clap::{Parser, Subcommand};
use tower_http::trace::TraceLayer;
use tracing::info;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use simllm_core::config::load_config;
use simllm_server::{routes, state::AppState};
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
    #[arg(short, long, default_value = "simllm.yaml")]
    config: PathBuf,

    /// Override listen address
    #[arg(short, long)]
    listen: Option<String>,

    /// Override storage path
    #[arg(long)]
    storage: Option<String>,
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
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Serve(args)) => run_serve(args).await,
        Some(Commands::Bench(args)) => run_bench(args).await,
        Some(Commands::Fit(args)) => run_fit(args).await,
        Some(Commands::Proxy(args)) => run_proxy(args).await,
        // Default to serve with default args for backwards compatibility
        None => {
            run_serve(ServeArgs {
                config: PathBuf::from("simllm.yaml"),
                listen: None,
                storage: None,
            })
            .await
        }
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    // Load configuration
    let config = load_config(&args.config)?;

    // Initialize telemetry and get handles
    let telemetry_handles = simllm_telemetry::init(&config.observability)?;

    info!("SimLLM starting with config: {:?}", args.config);

    // Initialize store
    let storage_path = args
        .storage
        .as_ref()
        .map(|s| s.as_str())
        .unwrap_or(&config.storage.path);
    let store = Store::open(storage_path)?;
    info!("Opened store at: {}", storage_path);

    // Build application state with prometheus handle
    let state = AppState::new(config.clone(), store, telemetry_handles.prometheus);

    // Build router
    let app = Router::new()
        // OpenAI-compatible endpoints
        .route("/v1/chat/completions", post(routes::chat_completions))
        .route("/v1/models", get(routes::list_models))
        // Anthropic-compatible endpoints
        .route("/v1/messages", post(routes::messages))
        // Health endpoints
        .route("/health", get(routes::health_check))
        .route("/ready", get(routes::readiness_check))
        // Metrics endpoint
        .route("/metrics", get(routes::metrics))
        // Artifact endpoints for test summaries
        .route("/artifacts/summary", get(routes::artifacts_summary))
        .route("/artifacts/load", get(routes::artifacts_load))
        .route("/artifacts/models", get(routes::artifacts_models))
        .route("/artifacts/bots", get(routes::artifacts_bots))
        .route("/artifacts/config", get(routes::artifacts_config))
        // Layers
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    // Determine listen address
    let listen_addr = args
        .listen
        .as_ref()
        .map(|s| s.as_str())
        .unwrap_or(&config.server.listen);
    let addr: SocketAddr = listen_addr.parse()?;

    // Start server
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("SimLLM server listening on {}", addr);
    info!("Endpoints:");
    info!("  POST /v1/chat/completions  - OpenAI-compatible chat completions");
    info!("  POST /v1/messages          - Anthropic-compatible messages");
    info!("  GET  /v1/models            - List available models");
    info!("  GET  /health               - Health check");
    info!("  GET  /metrics              - Prometheus metrics");
    info!("  GET  /artifacts/summary    - Test summary JSON");
    info!("  GET  /artifacts/load       - Current load stats");
    info!("  GET  /artifacts/models     - Configured models");
    info!("  GET  /artifacts/bots       - Configured bots");
    info!("  GET  /artifacts/config     - Configuration summary");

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
    };

    let proxy = CaptureProxy::new(config);
    let collector = proxy.collector();
    let app = proxy.router();

    let addr: SocketAddr = args.listen.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;

    info!("Capture proxy listening on {}", addr);
    info!("Endpoints:");
    info!("  POST /v1/chat/completions  - Proxied OpenAI chat");
    info!("  POST /v1/messages          - Proxied Anthropic messages");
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

use std::net::SocketAddr;
use std::path::PathBuf;

use axum::{routing::{get, post}, Router};
use clap::{Parser, Subcommand};
use tower_http::trace::TraceLayer;
use tracing::info;

use simllm_core::config::load_config;
use simllm_store::Store;
use simllm_server::{routes, state::AppState};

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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Serve(args)) => run_serve(args).await,
        Some(Commands::Bench(args)) => run_bench(args).await,
        // Default to serve with default args for backwards compatibility
        None => run_serve(ServeArgs {
            config: PathBuf::from("simllm.yaml"),
            listen: None,
            storage: None,
        }).await,
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    // Load configuration
    let config = load_config(&args.config)?;

    // Initialize telemetry and get handles
    let telemetry_handles = simllm_telemetry::init(&config.observability)?;

    info!("SimLLM starting with config: {:?}", args.config);

    // Initialize store
    let storage_path = args.storage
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
    let listen_addr = args.listen
        .as_ref()
        .map(|s| s.as_str())
        .unwrap_or(&config.server.listen);
    let addr: SocketAddr = listen_addr.parse()?;

    // Start server
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("SimLLM server listening on {}", addr);
    info!("Endpoints:");
    info!("  POST /v1/chat/completions  - OpenAI-compatible chat completions");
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
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(if args.verbose {
                    tracing::Level::DEBUG.into()
                } else {
                    tracing::Level::INFO.into()
                })
        )
        .init();

    simllm_bench::run_bench(args).await
}

//! SimLLM Bench - Load testing and benchmarking tool
//!
//! This crate provides the `simllm bench` subcommand functionality for
//! benchmarking LLM gateways against SimLLM's synthetic provider.

pub mod load_generator;
pub mod metrics_collector;
pub mod orchestrator;
pub mod profiles;
pub mod results;
pub mod tui;

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, ValueEnum};

/// Gateway types supported by the bench tool
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum GatewayType {
    /// LiteLLM proxy gateway
    Litellm,
    /// Portkey AI gateway (open-source, routed with x-portkey-* headers)
    Portkey,
    /// ultrallm, Goodput's OpenAI-compatible gateway
    Ultrallm,
}

impl GatewayType {
    /// Port the gateway listens on inside its container (and the default
    /// host port)
    pub fn default_port(self) -> u16 {
        match self {
            GatewayType::Litellm => 4000,
            GatewayType::Portkey => 8787,
            GatewayType::Ultrallm => 4000,
        }
    }

    /// Health route polled before the load starts
    pub fn health_path(self) -> &'static str {
        match self {
            GatewayType::Litellm => "/health/liveliness",
            // The Portkey gateway has no health route; `/` answers 200.
            GatewayType::Portkey => "/",
            GatewayType::Ultrallm => "/health",
        }
    }
}

impl std::fmt::Display for GatewayType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GatewayType::Litellm => write!(f, "LiteLLM"),
            GatewayType::Portkey => write!(f, "Portkey"),
            GatewayType::Ultrallm => write!(f, "ultrallm"),
        }
    }
}

/// Demo profiles with pre-configured SimLLM settings
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum DemoProfile {
    /// GPT-4 like: moderate latency (TTFT p50=450ms, p95=2200ms)
    Gpt4Like,
    /// GPT-4 Mini like: fast responses (TTFT p50=180ms, p95=800ms)
    Gpt4MiniLike,
    /// Claude-3 like: slower TTFT (p50=800ms, p95=3500ms)
    Claude3Like,
    /// Error-prone: high error rates for testing retry logic
    ErrorProne,
    /// High-load: aggressive drift for stress testing
    HighLoad,
}

impl std::fmt::Display for DemoProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DemoProfile::Gpt4Like => write!(f, "gpt4-like"),
            DemoProfile::Gpt4MiniLike => write!(f, "gpt4-mini-like"),
            DemoProfile::Claude3Like => write!(f, "claude3-like"),
            DemoProfile::ErrorProne => write!(f, "error-prone"),
            DemoProfile::HighLoad => write!(f, "high-load"),
        }
    }
}

/// Arguments for the bench subcommand
#[derive(Args, Debug, Clone)]
pub struct BenchArgs {
    /// Gateway to use for testing
    #[arg(long, value_enum, default_value = "litellm")]
    pub gateway: GatewayType,

    /// Test duration (e.g., "30s", "5m", "1h")
    #[arg(short, long, default_value = "60s")]
    pub duration: String,

    /// Number of concurrent connections
    #[arg(short, long, default_value = "10")]
    pub concurrency: u32,

    /// Maximum requests per second (0 = unlimited)
    #[arg(long, default_value = "0")]
    pub rps_limit: u32,

    /// Ramp-up time for concurrency (e.g., "5s")
    #[arg(long, default_value = "5s")]
    pub ramp_up: String,

    /// Use built-in demo profile
    #[arg(long, value_enum)]
    pub demo_profile: Option<DemoProfile>,

    /// Custom SimLLM config file (overrides demo-profile)
    #[arg(short = 'f', long)]
    pub config: Option<PathBuf>,

    /// Model name to use in requests
    #[arg(short, long, default_value = "gpt-4")]
    pub model: String,

    /// Host port for the simllm container
    #[arg(long, default_value = "8080")]
    pub simllm_port: u16,

    /// Host port for the gateway container (default: 4000 LiteLLM and ultrallm, 8787 Portkey)
    #[arg(long)]
    pub gateway_port: Option<u16>,

    /// Docker Compose project name
    #[arg(long, default_value = "simllm-bench")]
    pub project_name: String,

    /// Keep containers running after test
    #[arg(long)]
    pub keep_alive: bool,

    /// Pull latest images before running
    #[arg(long)]
    pub pull: bool,

    /// Disable TUI, output to stdout
    #[arg(long)]
    pub no_tui: bool,

    /// Export results to JSON file
    #[arg(long)]
    pub export_json: Option<PathBuf>,

    /// Verbose logging
    #[arg(short, long)]
    pub verbose: bool,
}

impl BenchArgs {
    /// Parse duration string into Duration
    pub fn parse_duration(&self) -> anyhow::Result<Duration> {
        humantime::parse_duration(&self.duration)
            .map_err(|e| anyhow::anyhow!("Invalid duration '{}': {}", self.duration, e))
    }

    /// Parse ramp-up time string into Duration
    pub fn parse_ramp_up(&self) -> anyhow::Result<Duration> {
        humantime::parse_duration(&self.ramp_up)
            .map_err(|e| anyhow::anyhow!("Invalid ramp-up time '{}': {}", self.ramp_up, e))
    }
}

/// Configuration for the benchmark run
#[derive(Debug, Clone)]
pub struct BenchConfig {
    pub gateway: GatewayType,
    pub duration: Duration,
    pub concurrency: u32,
    pub rps_limit: Option<u32>,
    pub ramp_up: Duration,
    pub model: String,
    pub project_name: String,
    pub keep_alive: bool,
    pub no_tui: bool,
    pub export_json: Option<PathBuf>,
}

impl TryFrom<BenchArgs> for BenchConfig {
    type Error = anyhow::Error;

    fn try_from(args: BenchArgs) -> Result<Self, Self::Error> {
        Ok(BenchConfig {
            gateway: args.gateway,
            duration: args.parse_duration()?,
            concurrency: args.concurrency,
            rps_limit: if args.rps_limit == 0 {
                None
            } else {
                Some(args.rps_limit)
            },
            ramp_up: args.parse_ramp_up()?,
            model: args.model,
            project_name: args.project_name,
            keep_alive: args.keep_alive,
            no_tui: args.no_tui,
            export_json: args.export_json,
        })
    }
}

/// Run the benchmark with the given arguments
pub async fn run_bench(args: BenchArgs) -> anyhow::Result<()> {
    let config = BenchConfig::try_from(args.clone())?;

    tracing::info!(
        gateway = %config.gateway,
        duration = ?config.duration,
        concurrency = config.concurrency,
        model = %config.model,
        "Starting benchmark"
    );

    // Get or generate SimLLM config
    let simllm_config = if let Some(config_path) = &args.config {
        std::fs::read_to_string(config_path)?
    } else {
        let profile = args.demo_profile.unwrap_or(DemoProfile::Gpt4Like);
        profiles::get_demo_profile(profile)
    };

    // Create orchestrator
    let orchestrator = orchestrator::DockerOrchestrator::new(
        config.project_name.clone(),
        config.gateway,
        simllm_config,
        args.simllm_port,
        args.gateway_port,
    )?;

    // Start containers
    tracing::info!("Starting Docker containers...");
    orchestrator.start(args.pull).await?;

    // Wait for services to be ready
    tracing::info!("Waiting for services to be ready...");
    orchestrator.wait_for_healthy().await?;

    let gateway_url = orchestrator.gateway_url();
    let simllm_url = orchestrator.simllm_url();

    tracing::info!(gateway_url = %gateway_url, "Services ready, starting load test");

    // Create channels for communication
    let (result_tx, result_rx) = tokio::sync::mpsc::channel(1000);
    let (metrics_tx, metrics_rx) = tokio::sync::mpsc::channel(100);
    let (shutdown_tx, _) = tokio::sync::watch::channel(false);

    // Create load generator
    let load_gen_config = load_generator::LoadGeneratorConfig {
        gateway_url: gateway_url.to_string(),
        model: config.model.clone(),
        concurrency: config.concurrency,
        duration: config.duration,
        rps_limit: config.rps_limit,
        ramp_up: config.ramp_up,
        headers: orchestrator.request_headers(),
    };
    let load_generator = load_generator::LoadGenerator::new(load_gen_config);

    // Create metrics collector
    let metrics_collector =
        metrics_collector::MetricsCollector::new(simllm_url, Duration::from_secs(1));

    // Run benchmark
    let mut results = if config.no_tui {
        // Text mode
        run_text_mode(
            load_generator,
            metrics_collector,
            result_tx,
            result_rx,
            metrics_tx,
            metrics_rx,
            shutdown_tx,
            config.duration,
        )
        .await?
    } else {
        // TUI mode
        tui::run_tui(
            load_generator,
            metrics_collector,
            result_tx,
            result_rx,
            metrics_tx,
            metrics_rx,
            shutdown_tx,
            config.clone(),
        )
        .await?
    };

    // Last server-side snapshot, taken after the load stopped
    let final_server =
        metrics_collector::MetricsCollector::new(orchestrator.simllm_url(), Duration::from_secs(1))
            .collect()
            .await;
    if final_server.reachable {
        results.set_server_metrics(final_server);
    }

    // Print final results
    println!("\n{}", results.summary());

    // Export if requested
    if let Some(path) = &config.export_json {
        results.export_json(path)?;
        println!("Results exported to: {}", path.display());
    }

    // Stop containers
    if !config.keep_alive {
        tracing::info!("Stopping containers...");
        orchestrator.stop().await?;
    } else {
        println!(
            "\nContainers left running. Stop with: docker compose -p {} down",
            config.project_name
        );
    }

    Ok(())
}

/// Run benchmark in text mode (no TUI)
//
// Args are the fixed wiring of the text-mode run (generator, collectors,
// channels, shutdown, config); a params struct would only re-name them.
#[allow(clippy::too_many_arguments)]
async fn run_text_mode(
    load_generator: load_generator::LoadGenerator,
    metrics_collector: metrics_collector::MetricsCollector,
    result_tx: tokio::sync::mpsc::Sender<load_generator::RequestResult>,
    result_rx: tokio::sync::mpsc::Receiver<load_generator::RequestResult>,
    metrics_tx: tokio::sync::mpsc::Sender<metrics_collector::SimLLMMetrics>,
    _metrics_rx: tokio::sync::mpsc::Receiver<metrics_collector::SimLLMMetrics>,
    shutdown_tx: tokio::sync::watch::Sender<bool>,
    duration: Duration,
) -> anyhow::Result<results::BenchmarkResults> {
    use std::io::Write;

    let start = std::time::Instant::now();

    // Spawn load generator - it owns result_tx
    let shutdown_rx = shutdown_tx.subscribe();
    let load_handle = tokio::spawn(async move {
        let result = load_generator.run(result_tx, shutdown_rx).await;
        // result_tx is dropped here when load_generator finishes
        result
    });

    // Spawn metrics collector
    let shutdown_rx = shutdown_tx.subscribe();
    let metrics_handle =
        tokio::spawn(async move { metrics_collector.run(metrics_tx, shutdown_rx).await });

    // Progress display
    let progress_handle = tokio::spawn({
        let shutdown_rx = shutdown_tx.subscribe();
        async move {
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                interval.tick().await;
                let elapsed = start.elapsed();
                let progress = (elapsed.as_secs_f64() / duration.as_secs_f64() * 100.0).min(100.0);
                print!(
                    "\rProgress: {:.0}% ({:.0}s / {:.0}s)",
                    progress,
                    elapsed.as_secs_f64(),
                    duration.as_secs_f64()
                );
                std::io::stdout().flush().ok();
            }
        }
    });

    // Collect results - it owns result_rx
    let collect_handle = tokio::spawn(async move {
        let mut collected = results::BenchmarkResults::new();
        let mut result_rx = result_rx;
        while let Some(result) = result_rx.recv().await {
            collected.record_result(&result);
        }
        collected
    });

    // Wait for duration
    tokio::time::sleep(duration).await;
    let _ = shutdown_tx.send(true);

    // Wait for tasks
    let _ = load_handle.await;
    let _ = metrics_handle.await;
    let _ = progress_handle.await;

    // Get final results (channel closes when load_handle drops result_tx)
    let final_results = collect_handle.await?;

    println!(); // New line after progress

    Ok(final_results)
}

//! CLI entry point.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use tokio::sync::watch;

use crate::config::TrafficConfig;
use crate::engine::TrafficCoordinator;
use crate::monitor::{run_collection_loop, MetricsCollector};
use crate::orchestrator::{LocalOrchestrator, VenvManager};
use crate::scenario::get_builtin_scenario;
use crate::tui::TuiApp;

/// SimLLM Traffic Generator
#[derive(Parser, Debug)]
#[command(name = "simllm-traffic")]
#[command(about = "Realistic LLM traffic generation for testing gateways")]
pub struct Cli {
    /// Configuration file
    #[arg(short, long, default_value = "traffic.yaml")]
    config: PathBuf,

    /// Gateway URL (overrides config)
    #[arg(long)]
    gateway_url: Option<String>,

    /// Scenario to run (built-in or from config)
    #[arg(long)]
    scenario: Option<String>,

    /// Duration for the scenario (e.g., "5m", "1h")
    #[arg(long)]
    duration: Option<String>,

    /// Enable TUI dashboard
    #[arg(long)]
    tui: bool,

    /// Disable auto-start (connect to existing services)
    #[arg(long)]
    no_autostart: bool,

    /// Setup venv and install LiteLLM
    #[arg(long)]
    setup: bool,

    /// Export results to JSON
    #[arg(long)]
    export_json: Option<PathBuf>,

    /// Random seed for reproducibility
    #[arg(long)]
    seed: Option<u64>,

    /// Prometheus metrics port
    #[arg(long, default_value = "9091")]
    prometheus_port: u16,

    /// Gateway process PID (for monitoring external gateway)
    #[arg(long)]
    gateway_pid: Option<u32>,
}

/// Run the CLI
pub fn run() -> anyhow::Result<()> {
    // Initialize logging
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    let cli = Cli::parse();

    // Run async main
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async_main(cli))
}

async fn async_main(cli: Cli) -> anyhow::Result<()> {
    // Setup mode
    if cli.setup {
        let config = TrafficConfig::from_file(&cli.config)?;
        if let Some(ref auto_start) = config.gateway.auto_start {
            if let Some(ref venv_path) = auto_start.python_venv {
                let venv = VenvManager::new(venv_path);
                venv.setup()?;
                tracing::info!("Setup complete!");
                return Ok(());
            }
        }
        anyhow::bail!("No python_venv configured in auto_start");
    }

    // Load config
    let mut config = TrafficConfig::from_file(&cli.config)?;

    // Override seed if provided
    if let Some(seed) = cli.seed {
        config.seed = Some(seed);
    }

    // Override gateway URL if provided
    if let Some(ref url) = cli.gateway_url {
        config.gateway.url = Some(url.clone());
        config.gateway.auto_start = None;
    }

    // Get scenario
    let mut scenario = if let Some(ref name) = cli.scenario {
        get_builtin_scenario(name).or_else(|| config.scenario.clone())
    } else {
        config.scenario.clone()
    };

    let scenario = scenario.get_or_insert_with(|| get_builtin_scenario("steady-state").unwrap());

    // Override duration if provided via CLI
    if let Some(ref duration_str) = cli.duration {
        scenario.duration = crate::config::DurationSpec::String(duration_str.clone());
    }

    // Update prometheus port from CLI
    config.monitoring.prometheus.port = cli.prometheus_port;

    let total_duration = scenario.duration.to_duration()?;

    // Setup orchestrator if auto-start
    let mut orchestrator = if !cli.no_autostart {
        if let Some(ref auto_start) = config.gateway.auto_start {
            let mut orch = LocalOrchestrator::new(auto_start.clone());
            orch.start().await?;

            // Update config with orchestrator URLs
            config.gateway.url = Some(orch.gateway_url());

            Some(orch)
        } else {
            None
        }
    } else {
        None
    };

    // Create metrics collector (must be created before coordinator)
    let collector = Arc::new(MetricsCollector::new());

    // Create coordinator with collector
    let mut coordinator = TrafficCoordinator::new(config.clone(), collector.clone()).await?;

    // Check health
    coordinator.check_health().await?;

    // Set gateway PID for monitoring
    if let Some(pid) = cli.gateway_pid {
        // PID provided via CLI
        collector.set_gateway_pid(pid);
        tracing::info!(pid = pid, "Monitoring external gateway process");
    } else if let Some(ref orch) = orchestrator {
        // PID from orchestrator
        if let Some(pid) = orch.gateway_pid() {
            collector.set_gateway_pid(pid);
        }
    }

    // Take result receiver
    let result_rx = coordinator.take_result_rx();

    // Spawn collection loop
    let collector_clone = collector.clone();
    let collection_handle = tokio::spawn(run_collection_loop(
        collector_clone,
        result_rx,
        Duration::from_secs(1),
    ));

    // Create shutdown channel
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    // Handle Ctrl+C
    let shutdown_tx_clone = shutdown_tx.clone();
    tokio::spawn(async move {
        tokio::signal::ctrl_c().await.ok();
        tracing::info!("Received shutdown signal");
        let _ = shutdown_tx_clone.send(true);
    });

    // Start traffic
    coordinator.start().await?;

    // Run TUI or wait
    if cli.tui || config.monitoring.tui.enabled {
        let total_users = config.total_concurrent_users();
        let mut app = TuiApp::new(
            collector.clone(),
            scenario.name.clone(),
            total_duration,
            total_users,
        );

        // Run TUI in blocking thread
        let tui_result = tokio::task::spawn_blocking(move || app.run()).await?;

        if let Err(e) = tui_result {
            tracing::error!("TUI error: {}", e);
        }
    } else {
        // Wait for scenario duration or shutdown
        let end_time = tokio::time::Instant::now() + total_duration;

        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(end_time) => {
                    tracing::info!("Scenario complete");
                    break;
                }
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }

            // Print periodic stats
            let metrics = collector.get_response_metrics();
            tracing::info!(
                rps = metrics.rps,
                success_rate =
                    (metrics.success_count as f64 / metrics.request_count.max(1) as f64) * 100.0,
                latency_p50 = metrics.latency_p50_ms,
                latency_p95 = metrics.latency_p95_ms,
                "Traffic stats"
            );
        }
    }

    // Stop traffic
    coordinator.stop().await;

    // Stop collection
    collection_handle.abort();

    // Export results if requested
    if let Some(export_path) = cli.export_json {
        let metrics = collector.get_response_metrics();
        let json = serde_json::to_string_pretty(&serde_json::json!({
            "request_count": metrics.request_count,
            "success_count": metrics.success_count,
            "error_count": metrics.error_count,
            "rps": metrics.rps,
            "latency_p50_ms": metrics.latency_p50_ms,
            "latency_p95_ms": metrics.latency_p95_ms,
            "latency_p99_ms": metrics.latency_p99_ms,
            "ttft_p50_ms": metrics.ttft_p50_ms,
            "ttft_p95_ms": metrics.ttft_p95_ms,
            "tokens_per_second": metrics.tokens_per_second,
            "errors_by_code": collector.get_errors_by_code(),
            "requests_by_model": collector.get_requests_by_model(),
        }))?;

        std::fs::write(&export_path, json)?;
        tracing::info!("Results exported to {}", export_path.display());
    }

    // Stop orchestrator
    if let Some(ref mut orch) = orchestrator {
        orch.stop().await?;
    }

    // Print final stats
    let metrics = collector.get_response_metrics();

    // Helper to format latency values (NaN means no data)
    let fmt_latency = |ms: f64| -> String {
        if ms.is_nan() {
            "--".to_string()
        } else {
            format!("{:.0}ms", ms)
        }
    };

    println!("\n=== Final Results ===");
    println!("Total Requests: {}", metrics.request_count);
    println!(
        "Successful: {} ({:.1}%)",
        metrics.success_count,
        (metrics.success_count as f64 / metrics.request_count.max(1) as f64) * 100.0
    );
    println!("Errors: {}", metrics.error_count);
    println!("Average RPS: {:.1}", metrics.rps);
    println!(
        "Latency p50: {}, p95: {}, p99: {}",
        fmt_latency(metrics.latency_p50_ms),
        fmt_latency(metrics.latency_p95_ms),
        fmt_latency(metrics.latency_p99_ms)
    );
    println!(
        "TTFT p50: {}, p95: {}",
        fmt_latency(metrics.ttft_p50_ms),
        fmt_latency(metrics.ttft_p95_ms)
    );

    Ok(())
}

//! CLI entry point.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use tokio::sync::watch;

use crate::config::TrafficConfig;
use crate::engine::TrafficCoordinator;
use crate::gateway::target_label;
use crate::monitor::{prometheus, run_collection_loop, MetricsCollector};
use crate::orchestrator::{LocalOrchestrator, VenvManager};
use crate::scenario::{get_builtin_scenario, ScenarioConfig, BUILTIN_SCENARIOS};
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

    /// Port for the generator's Prometheus metrics (GET /metrics); turns the
    /// listener on [default: monitoring.prometheus.port, else 9091; 0 picks a
    /// free port]
    #[arg(long)]
    prometheus_port: Option<u16>,

    /// Address the metrics listener binds to
    #[arg(long, default_value = "127.0.0.1")]
    prometheus_host: IpAddr,

    /// Don't start the metrics listener
    #[arg(long)]
    no_prometheus: bool,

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

/// Pick the scenario: `--scenario` (a built-in, or the config's scenario if
/// the name matches), else the config's scenario, else `steady-state`.
pub(crate) fn resolve_scenario(
    requested: Option<&str>,
    from_config: Option<&ScenarioConfig>,
) -> anyhow::Result<ScenarioConfig> {
    match requested {
        Some(name) => {
            if let Some(s) = from_config.filter(|s| s.name == name && !s.phases.is_empty()) {
                return Ok(s.clone());
            }
            if let Some(s) = get_builtin_scenario(name) {
                return Ok(s);
            }
            if let Some(s) = from_config.filter(|s| s.name == name) {
                return Ok(s.clone());
            }
            anyhow::bail!(
                "Unknown scenario '{name}': not a built-in ({}) and not the config's scenario",
                BUILTIN_SCENARIOS.join(", ")
            )
        }
        None => Ok(from_config
            .cloned()
            .unwrap_or_else(|| get_builtin_scenario("steady-state").expect("built-in"))),
    }
}

/// Results as written by `--export-json` and the TUI's `e` key.
pub(crate) fn results_json(collector: &MetricsCollector) -> serde_json::Value {
    let metrics = collector.get_response_metrics();
    let num = |v: f64| if v.is_nan() { None } else { Some(v) };
    serde_json::json!({
        "request_count": metrics.request_count,
        "success_count": metrics.success_count,
        "error_count": metrics.error_count,
        "retry_count": collector.retries(),
        "abandoned_count": collector.abandoned(),
        "dropped_arrivals": collector.dropped_arrivals(),
        "rps": metrics.rps,
        "latency_p50_ms": num(metrics.latency_p50_ms),
        "latency_p95_ms": num(metrics.latency_p95_ms),
        "latency_p99_ms": num(metrics.latency_p99_ms),
        "ttft_p50_ms": num(metrics.ttft_p50_ms),
        "ttft_p95_ms": num(metrics.ttft_p95_ms),
        "tokens_per_second": metrics.tokens_per_second,
        "errors_by_code": collector.get_errors_by_code(),
        "requests_by_model": collector.get_requests_by_model(),
    })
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

    let mut scenario = resolve_scenario(cli.scenario.as_deref(), config.scenario.as_ref())?;

    // Override duration if provided via CLI
    if let Some(ref duration_str) = cli.duration {
        scenario.duration = crate::config::DurationSpec::String(duration_str.clone());
    }
    scenario.validate()?;
    let total_duration = scenario.duration.to_duration()?;

    if let Some(port) = cli.prometheus_port {
        // An explicit port turns the listener on even if the config has
        // `monitoring.prometheus.enabled: false`.
        config.monitoring.prometheus.port = port;
        config.monitoring.prometheus.enabled = true;
    }
    if cli.no_prometheus {
        config.monitoring.prometheus.enabled = false;
    }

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
        collector.set_gateway_pid(pid);
        tracing::info!(pid = pid, "Monitoring external gateway process");
    } else if let Some(ref orch) = orchestrator {
        if let Some(pid) = orch.gateway_pid() {
            collector.set_gateway_pid(pid);
        }
    }

    // Create shutdown channel
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    // Prometheus listener for the generator's own metrics
    if config.monitoring.prometheus.enabled {
        let addr = SocketAddr::new(cli.prometheus_host, config.monitoring.prometheus.port);
        match prometheus::bind(addr).await {
            Ok(listener) => {
                let bound = listener.local_addr().unwrap_or(addr);
                tracing::info!("Prometheus metrics on http://{bound}/metrics");
                tokio::spawn(prometheus::serve(
                    listener,
                    collector.clone(),
                    shutdown_rx.clone(),
                ));
            }
            Err(e) => tracing::warn!(
                %addr,
                error = %e,
                "Could not start the Prometheus listener; continuing without it \
                 (use --prometheus-port to pick another port, or --no-prometheus)"
            ),
        }
    }

    // Take result receiver
    let result_rx = coordinator.take_result_rx();

    // Spawn collection loop
    let collection_handle = tokio::spawn(run_collection_loop(
        collector.clone(),
        result_rx,
        Duration::from_secs(1),
    ));

    // Handle Ctrl+C
    let shutdown_tx_clone = shutdown_tx.clone();
    tokio::spawn(async move {
        tokio::signal::ctrl_c().await.ok();
        tracing::info!("Received shutdown signal");
        let _ = shutdown_tx_clone.send(true);
    });

    // Start traffic, shaped by the scenario
    coordinator
        .start_scenario(&scenario, total_duration)
        .await?;

    // Run TUI or wait
    if cli.tui || config.monitoring.tui.enabled {
        let mut app = TuiApp::new(
            collector.clone(),
            coordinator.control().clone(),
            scenario.name.clone(),
            total_duration,
            target_label(&config.gateway),
            cli.export_json.clone(),
            shutdown_rx.clone(),
        );

        // Run TUI in blocking thread; it ends on `q`, Ctrl+C, shutdown or
        // when the run is over.
        let tui_result = tokio::task::spawn_blocking(move || app.run()).await?;
        if let Err(e) = tui_result {
            tracing::error!("TUI error: {}", e);
        }
    } else {
        // Wait for scenario duration or shutdown
        let end_time = tokio::time::Instant::now() + total_duration;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.tick().await;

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
                _ = tick.tick() => {}
            }

            // Print periodic stats
            let metrics = collector.get_response_metrics();
            let load = collector.load_status();
            tracing::info!(
                phase = %load.phase,
                users = load.active_users,
                target_rps = load.target_rps.map(|r| (r * 10.0).round() / 10.0),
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
    let _ = shutdown_tx.send(true);

    // Stop collection
    collection_handle.abort();

    // Export results if requested
    if let Some(export_path) = cli.export_json {
        let json = serde_json::to_string_pretty(&results_json(&collector))?;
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
    println!(
        "Retries: {}  Abandoned: {}  Dropped arrivals: {}",
        collector.retries(),
        collector.abandoned(),
        collector.dropped_arrivals()
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_resolution() {
        assert_eq!(resolve_scenario(None, None).unwrap().name, "steady-state");
        assert_eq!(
            resolve_scenario(Some("load-spike"), None).unwrap().name,
            "load-spike"
        );
        assert!(resolve_scenario(Some("nope"), None).is_err());

        let mut custom = get_builtin_scenario("steady-state").unwrap();
        custom.name = "mine".into();
        assert_eq!(
            resolve_scenario(Some("mine"), Some(&custom)).unwrap().name,
            "mine"
        );
        assert_eq!(resolve_scenario(None, Some(&custom)).unwrap().name, "mine");

        // A config scenario named like a built-in but without phases does not
        // hide the built-in's phases.
        let mut named = custom.clone();
        named.name = "load-spike".into();
        named.phases.clear();
        assert!(!resolve_scenario(Some("load-spike"), Some(&named))
            .unwrap()
            .phases
            .is_empty());
    }
}

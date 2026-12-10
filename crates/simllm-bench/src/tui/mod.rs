//! TUI module for SimLLM Bench
//!
//! Real-time dashboard using ratatui.

mod app;
mod ui;

pub use app::App;
pub use ui::draw;

use std::io;
use std::time::Duration;

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use tokio::sync::{mpsc, watch};

use crate::load_generator::{LoadGenerator, RequestResult};
use crate::metrics_collector::{MetricsCollector, SimLLMMetrics};
use crate::results::BenchmarkResults;
use crate::BenchConfig;

/// Run the TUI dashboard
//
// Args are the fixed wiring of the dashboard (generator, collectors,
// channels, shutdown, config); a params struct would only re-name them.
#[allow(clippy::too_many_arguments)]
pub async fn run_tui(
    load_generator: LoadGenerator,
    metrics_collector: MetricsCollector,
    result_tx: mpsc::Sender<RequestResult>,
    mut result_rx: mpsc::Receiver<RequestResult>,
    metrics_tx: mpsc::Sender<SimLLMMetrics>,
    mut metrics_rx: mpsc::Receiver<SimLLMMetrics>,
    shutdown_tx: watch::Sender<bool>,
    config: BenchConfig,
) -> anyhow::Result<BenchmarkResults> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Create app state
    let mut app = App::new(config.clone());

    // Spawn load generator
    let shutdown_rx = shutdown_tx.subscribe();
    let load_handle = tokio::spawn(async move { load_generator.run(result_tx, shutdown_rx).await });

    // Spawn metrics collector
    let shutdown_rx = shutdown_tx.subscribe();
    let metrics_handle =
        tokio::spawn(async move { metrics_collector.run(metrics_tx, shutdown_rx).await });

    // Main event loop
    let tick_rate = Duration::from_millis(100);
    let mut last_tick = std::time::Instant::now();

    loop {
        // Draw UI
        terminal.draw(|f| ui::draw(f, &app))?;

        // Handle events
        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if crossterm::event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => {
                            app.should_quit = true;
                        }
                        KeyCode::Char('p') => {
                            app.paused = !app.paused;
                        }
                        KeyCode::Char('e') => {
                            // Export results
                            if let Some(ref path) = config.export_json {
                                let _ = app.results.export_json(path);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        // Process results (non-blocking)
        while let Ok(result) = result_rx.try_recv() {
            if !app.paused {
                app.record_result(&result);
            }
        }

        // Process metrics (non-blocking)
        while let Ok(metrics) = metrics_rx.try_recv() {
            if !app.paused {
                app.update_metrics(metrics);
            }
        }

        // Update elapsed time
        if last_tick.elapsed() >= tick_rate {
            app.tick();
            last_tick = std::time::Instant::now();
        }

        // Check if we should quit
        if app.should_quit || app.is_complete() {
            break;
        }
    }

    // Signal shutdown
    let _ = shutdown_tx.send(true);

    // Wait for tasks
    let _ = load_handle.await;
    let _ = metrics_handle.await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    Ok(app.results)
}

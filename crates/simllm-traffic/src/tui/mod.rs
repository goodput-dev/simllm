//! Terminal UI dashboard.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph, Sparkline},
    Frame, Terminal,
};

use tokio::sync::watch;

use crate::engine::LoadControl;
use crate::monitor::{GatewayResponseMetrics, MetricsCollector, ProcessMetrics};

/// Where the `e` key writes results when `--export-json` is not set.
pub const DEFAULT_EXPORT_PATH: &str = "simllm-traffic-results.json";

/// TUI application state
pub struct TuiApp {
    collector: Arc<MetricsCollector>,
    control: Arc<LoadControl>,
    scenario_name: String,
    total_duration: Duration,
    target: String,
    export_path: PathBuf,
    shutdown: watch::Receiver<bool>,
    should_quit: bool,
    rps_history: Vec<u64>,
    message: Option<String>,
}

impl TuiApp {
    /// Create a new TUI app. `target` names what the generator talks to (see
    /// [`crate::gateway::target_label`]); it titles the process panel.
    pub fn new(
        collector: Arc<MetricsCollector>,
        control: Arc<LoadControl>,
        scenario_name: String,
        total_duration: Duration,
        target: String,
        export_path: Option<PathBuf>,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            collector,
            control,
            scenario_name,
            total_duration,
            target,
            export_path: export_path.unwrap_or_else(|| PathBuf::from(DEFAULT_EXPORT_PATH)),
            shutdown,
            should_quit: false,
            rps_history: vec![0; 60],
            message: None,
        }
    }

    /// Title of the process panel.
    pub fn process_panel_title(&self) -> String {
        format!("Process: {}", self.target)
    }

    fn export(&mut self) {
        let json = crate::cli::results_json(&self.collector);
        let msg = match serde_json::to_string_pretty(&json)
            .map_err(io::Error::other)
            .and_then(|s| std::fs::write(&self.export_path, s))
        {
            Ok(()) => format!("Exported to {}", self.export_path.display()),
            Err(e) => format!("Export failed: {e}"),
        };
        self.message = Some(msg);
    }

    /// Run the TUI
    pub fn run(&mut self) -> io::Result<()> {
        // Setup terminal
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;

        // Main loop
        let tick_rate = Duration::from_millis(100);
        let mut last_tick = std::time::Instant::now();

        loop {
            terminal.draw(|f| self.draw(f))?;

            let timeout = tick_rate
                .checked_sub(last_tick.elapsed())
                .unwrap_or_else(|| Duration::from_secs(0));

            if event::poll(timeout)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        match key.code {
                            KeyCode::Char('q') | KeyCode::Esc => {
                                self.should_quit = true;
                            }
                            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                self.should_quit = true;
                            }
                            KeyCode::Char('p') => {
                                let paused = self.control.toggle_manual_pause();
                                self.message =
                                    Some(if paused { "Paused" } else { "Resumed" }.to_string());
                            }
                            KeyCode::Char('e') => self.export(),
                            _ => {}
                        }
                    }
                }
            }

            if last_tick.elapsed() >= tick_rate {
                self.on_tick();
                last_tick = std::time::Instant::now();
            }

            if *self.shutdown.borrow() || self.collector.elapsed() >= self.total_duration {
                self.should_quit = true;
            }

            if self.should_quit {
                break;
            }
        }

        // Restore terminal
        disable_raw_mode()?;
        execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
        terminal.show_cursor()?;

        Ok(())
    }

    fn on_tick(&mut self) {
        // Update RPS history
        let metrics = self.collector.get_response_metrics();
        self.rps_history.push(metrics.rps as u64);
        if self.rps_history.len() > 60 {
            self.rps_history.remove(0);
        }
    }

    fn draw(&self, frame: &mut Frame) {
        let size = frame.area();

        // Create layout
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Header
                Constraint::Length(3), // Progress
                Constraint::Min(10),   // Main content
                Constraint::Length(3), // RPS history
                Constraint::Length(3), // Errors
                Constraint::Length(1), // Footer
            ])
            .split(size);

        // Get metrics
        let response_metrics = self.collector.get_response_metrics();
        let process_metrics = self.collector.get_process_metrics();

        // Header
        self.draw_header(frame, chunks[0]);

        // Progress
        self.draw_progress(frame, chunks[1]);

        // Main content (split into 3 columns)
        let main_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(33),
                Constraint::Percentage(34),
                Constraint::Percentage(33),
            ])
            .split(chunks[2]);

        self.draw_traffic_stats(frame, main_chunks[0], &response_metrics);
        self.draw_model_stats(frame, main_chunks[1]);
        self.draw_gateway_stats(frame, main_chunks[2], &process_metrics, &response_metrics);

        // RPS history
        self.draw_rps_history(frame, chunks[3]);

        // Errors
        self.draw_errors(frame, chunks[4]);

        // Footer
        self.draw_footer(frame, chunks[5]);
    }

    fn draw_header(&self, frame: &mut Frame, area: Rect) {
        let elapsed = self.collector.elapsed();
        let elapsed_str = format!(
            "{:02}:{:02}",
            elapsed.as_secs() / 60,
            elapsed.as_secs() % 60
        );
        let total_str = format!(
            "{:02}:{:02}",
            self.total_duration.as_secs() / 60,
            self.total_duration.as_secs() % 60
        );

        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                "SimLLM Traffic Demo",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" | "),
            Span::raw(format!("Scenario: {}", self.scenario_name)),
            Span::raw(" | "),
            Span::styled(
                format!("{} / {}", elapsed_str, total_str),
                Style::default().fg(Color::Yellow),
            ),
        ]))
        .block(Block::default().borders(Borders::ALL));

        frame.render_widget(header, area);
    }

    fn draw_progress(&self, frame: &mut Frame, area: Rect) {
        let elapsed = self.collector.elapsed();
        let progress = (elapsed.as_secs_f64() / self.total_duration.as_secs_f64()).min(1.0);

        let gauge = Gauge::default()
            .block(Block::default().title("Progress").borders(Borders::ALL))
            .gauge_style(Style::default().fg(Color::Green))
            .percent((progress * 100.0) as u16);

        frame.render_widget(gauge, area);
    }

    fn draw_traffic_stats(&self, frame: &mut Frame, area: Rect, metrics: &GatewayResponseMetrics) {
        let success_rate = if metrics.request_count > 0 {
            (metrics.success_count as f64 / metrics.request_count as f64) * 100.0
        } else {
            0.0
        };

        let in_flight = self.collector.get_in_flight();

        // Format latency values, showing "--" for no data (NaN)
        let format_latency = |ms: f64| -> String {
            if ms.is_nan() {
                "--".to_string()
            } else {
                format!("{:.0}ms", ms)
            }
        };

        let ttft_line = if metrics.request_count == 0 {
            "TTFT: waiting...".to_string()
        } else {
            format!(
                "TTFT p50: {}  p95: {}",
                format_latency(metrics.ttft_p50_ms),
                format_latency(metrics.ttft_p95_ms)
            )
        };

        let latency_line = if metrics.request_count == 0 {
            "Latency: waiting...".to_string()
        } else {
            format!(
                "Lat p50: {} p95: {} p99: {}",
                format_latency(metrics.latency_p50_ms),
                format_latency(metrics.latency_p95_ms),
                format_latency(metrics.latency_p99_ms)
            )
        };

        let load = self.collector.load_status();
        let target = match load.target_rps {
            Some(r) => format!("target {r:.1} RPS"),
            None => "closed loop".to_string(),
        };
        let phase = if load.paused {
            format!("Phase: {} (paused)", load.phase)
        } else {
            format!("Phase: {}  {}", load.phase, target)
        };

        let text = vec![
            Line::from(phase),
            Line::from(format!(
                "RPS: {:.1}  Users: {}",
                metrics.rps, load.active_users
            )),
            Line::from(format!(
                "In-flight: {}  Success: {:.1}%",
                in_flight, success_rate
            )),
            Line::from(format!("Total: {}", metrics.request_count)),
            Line::from(""),
            Line::from(ttft_line),
            Line::from(latency_line),
            Line::from(format!("Tokens/s: {:.0}", metrics.tokens_per_second)),
            Line::from(format!(
                "Retries: {}  Abandoned: {}  Dropped: {}",
                self.collector.retries(),
                self.collector.abandoned(),
                self.collector.dropped_arrivals()
            )),
        ];

        let paragraph = Paragraph::new(text).block(
            Block::default()
                .title("Traffic Stats")
                .borders(Borders::ALL),
        );

        frame.render_widget(paragraph, area);
    }

    fn draw_model_stats(&self, frame: &mut Frame, area: Rect) {
        let requests_by_model = self.collector.get_requests_by_model();
        let errors_by_model = self.collector.get_errors_by_model();

        let total_requests: u64 = requests_by_model.values().sum();

        // Sort models by request count (descending)
        let mut models: Vec<_> = requests_by_model.iter().collect();
        models.sort_by(|a, b| b.1.cmp(a.1));

        let mut lines = Vec::new();

        if models.is_empty() {
            lines.push(Line::from("Waiting for requests..."));
        } else {
            for (model, count) in models.iter().take(6) {
                let pct = if total_requests > 0 {
                    (**count as f64 / total_requests as f64) * 100.0
                } else {
                    0.0
                };
                let errors = errors_by_model.get(*model).copied().unwrap_or(0);

                // Truncate model name if too long
                let display_name = if model.len() > 14 {
                    format!("{}...", &model[..11])
                } else {
                    model.to_string()
                };

                let line = if errors > 0 {
                    Line::from(vec![
                        Span::raw(format!("{:<14} ", display_name)),
                        Span::styled(format!("{:>4}", count), Style::default().fg(Color::Green)),
                        Span::raw(format!(" ({:>4.1}%) ", pct)),
                        Span::styled(format!("{} err", errors), Style::default().fg(Color::Red)),
                    ])
                } else {
                    Line::from(format!("{:<14} {:>4} ({:>4.1}%)", display_name, count, pct))
                };
                lines.push(line);
            }
        }

        let paragraph = Paragraph::new(lines)
            .block(Block::default().title("Model Stats").borders(Borders::ALL));

        frame.render_widget(paragraph, area);
    }

    fn draw_gateway_stats(
        &self,
        frame: &mut Frame,
        area: Rect,
        process_metrics: &Option<ProcessMetrics>,
        response_metrics: &GatewayResponseMetrics,
    ) {
        // Format latency values, showing "--" for no data (NaN)
        let format_latency = |ms: f64| -> String {
            if ms.is_nan() {
                "--".to_string()
            } else {
                format!("{:.0}ms", ms)
            }
        };

        let text = if let Some(pm) = process_metrics {
            let memory_mb = pm.memory_rss_bytes as f64 / (1024.0 * 1024.0);
            let workers_line = if pm.num_workers > 0 {
                format!("Workers: {}", pm.num_workers)
            } else {
                "Workers: 1 (single)".to_string()
            };
            vec![
                Line::from(workers_line),
                Line::from(format!("Memory: {:.0} MB", memory_mb)),
                Line::from(format!("CPU: {:.1}%", pm.cpu_pct)),
                Line::from(format!("Threads: {}  FDs: {}", pm.num_threads, pm.num_fds)),
                Line::from(""),
                Line::from(format!(
                    "Resp p50: {}",
                    format_latency(response_metrics.latency_p50_ms)
                )),
                Line::from(format!(
                    "Resp p95: {}",
                    format_latency(response_metrics.latency_p95_ms)
                )),
            ]
        } else {
            vec![
                Line::from("Workers: -- (no PID)"),
                Line::from("Memory: --"),
                Line::from("CPU: --"),
                Line::from("Threads: --  FDs: --"),
                Line::from(""),
                Line::from(format!(
                    "Resp p50: {}",
                    format_latency(response_metrics.latency_p50_ms)
                )),
                Line::from(format!(
                    "Resp p95: {}",
                    format_latency(response_metrics.latency_p95_ms)
                )),
            ]
        };

        let paragraph = Paragraph::new(text).block(
            Block::default()
                .title(self.process_panel_title())
                .borders(Borders::ALL),
        );

        frame.render_widget(paragraph, area);
    }

    fn draw_rps_history(&self, frame: &mut Frame, area: Rect) {
        let sparkline = Sparkline::default()
            .block(Block::default().title("RPS History").borders(Borders::ALL))
            .data(&self.rps_history)
            .style(Style::default().fg(Color::Yellow));

        frame.render_widget(sparkline, area);
    }

    fn draw_errors(&self, frame: &mut Frame, area: Rect) {
        let errors = self.collector.get_errors_by_code();
        let error_text: Vec<String> = errors
            .iter()
            .map(|(code, count)| format!("{}: {}", code, count))
            .collect();

        let text = if error_text.is_empty() {
            "No errors".to_string()
        } else {
            error_text.join("  |  ")
        };

        let paragraph =
            Paragraph::new(text).block(Block::default().title("Errors").borders(Borders::ALL));

        frame.render_widget(paragraph, area);
    }

    fn draw_footer(&self, frame: &mut Frame, area: Rect) {
        let keys = "[q] Quit  [p] Pause/resume  [e] Export";
        let text = match &self.message {
            Some(m) => format!("{keys}   {m}"),
            None => keys.to_string(),
        };
        let footer = Paragraph::new(text).style(Style::default().fg(Color::DarkGray));

        frame.render_widget(footer, area);
    }

    /// Check if should quit
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_panel_is_titled_by_target() {
        let (_tx, rx) = watch::channel(false);
        let app = TuiApp::new(
            Arc::new(MetricsCollector::new()),
            Arc::new(LoadControl::new()),
            "steady-state".into(),
            Duration::from_secs(60),
            "direct @ 127.0.0.1:8080".into(),
            None,
            rx,
        );
        assert_eq!(
            app.process_panel_title(),
            "Process: direct @ 127.0.0.1:8080"
        );
    }
}

//! Terminal UI dashboard.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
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

use crate::monitor::{GatewayResponseMetrics, MetricsCollector, ProcessMetrics};
use crate::scenario::ScenarioRunner;

/// TUI application state
pub struct TuiApp {
    collector: Arc<MetricsCollector>,
    scenario_name: String,
    total_duration: Duration,
    should_quit: bool,
    rps_history: Vec<u64>,
}

impl TuiApp {
    /// Create a new TUI app
    pub fn new(collector: Arc<MetricsCollector>, scenario_name: String, total_duration: Duration) -> Self {
        Self {
            collector,
            scenario_name,
            total_duration,
            should_quit: false,
            rps_history: vec![0; 60],
        }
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
                            _ => {}
                        }
                    }
                }
            }

            if last_tick.elapsed() >= tick_rate {
                self.on_tick();
                last_tick = std::time::Instant::now();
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
                Constraint::Length(3),  // Header
                Constraint::Length(3),  // Progress
                Constraint::Min(10),    // Main content
                Constraint::Length(3),  // RPS history
                Constraint::Length(3),  // Errors
                Constraint::Length(1),  // Footer
            ])
            .split(size);

        // Get metrics
        let response_metrics = self.collector.get_response_metrics();
        let process_metrics = self.collector.get_process_metrics();

        // Header
        self.draw_header(frame, chunks[0]);

        // Progress
        self.draw_progress(frame, chunks[1]);

        // Main content (split horizontally)
        let main_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(chunks[2]);

        self.draw_traffic_stats(frame, main_chunks[0], &response_metrics);
        self.draw_gateway_stats(frame, main_chunks[1], &process_metrics, &response_metrics);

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
            Span::styled("SimLLM Traffic Demo", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::raw(" | "),
            Span::raw(format!("Scenario: {}", self.scenario_name)),
            Span::raw(" | "),
            Span::styled(format!("{} / {}", elapsed_str, total_str), Style::default().fg(Color::Yellow)),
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

        // Format latency values, showing "--" for no data (NaN)
        let format_latency = |ms: f64| -> String {
            if ms.is_nan() {
                "--".to_string()
            } else {
                format!("{:.0}ms", ms)
            }
        };

        let ttft_line = if metrics.request_count == 0 {
            "TTFT: waiting for data...".to_string()
        } else {
            format!(
                "TTFT p50: {}  p95: {}",
                format_latency(metrics.ttft_p50_ms),
                format_latency(metrics.ttft_p95_ms)
            )
        };

        let latency_line = if metrics.request_count == 0 {
            "Latency: waiting for data...".to_string()
        } else {
            format!(
                "Latency p50: {}  p95: {}  p99: {}",
                format_latency(metrics.latency_p50_ms),
                format_latency(metrics.latency_p95_ms),
                format_latency(metrics.latency_p99_ms)
            )
        };

        let text = vec![
            Line::from(format!("RPS: {:.1}      Active: --", metrics.rps)),
            Line::from(format!(
                "Total: {}   Success: {:.1}%",
                metrics.request_count, success_rate
            )),
            Line::from(""),
            Line::from(ttft_line),
            Line::from(latency_line),
            Line::from(""),
            Line::from(format!("Tokens/s: {:.0}", metrics.tokens_per_second)),
        ];

        let paragraph = Paragraph::new(text)
            .block(Block::default().title("Traffic Stats").borders(Borders::ALL));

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
            vec![
                Line::from(format!("Memory: {:.0} MB (RSS)", memory_mb)),
                Line::from(format!("CPU: {:.1}%", pm.cpu_pct)),
                Line::from(format!("Threads: {}", pm.num_threads)),
                Line::from(format!("FDs: {}", pm.num_fds)),
                Line::from(""),
                Line::from(format!("Response p50: {}", format_latency(response_metrics.latency_p50_ms))),
                Line::from(format!("Response p95: {}", format_latency(response_metrics.latency_p95_ms))),
                Line::from(format!("Response p99: {}", format_latency(response_metrics.latency_p99_ms))),
            ]
        } else {
            vec![
                Line::from("Memory: -- (no PID)"),
                Line::from("CPU: --"),
                Line::from("Threads: --"),
                Line::from("FDs: --"),
                Line::from(""),
                Line::from(format!("Response p50: {}", format_latency(response_metrics.latency_p50_ms))),
                Line::from(format!("Response p95: {}", format_latency(response_metrics.latency_p95_ms))),
                Line::from(format!("Response p99: {}", format_latency(response_metrics.latency_p99_ms))),
            ]
        };

        let paragraph = Paragraph::new(text)
            .block(Block::default().title("Gateway (LiteLLM)").borders(Borders::ALL));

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

        let paragraph = Paragraph::new(text)
            .block(Block::default().title("Errors").borders(Borders::ALL));

        frame.render_widget(paragraph, area);
    }

    fn draw_footer(&self, frame: &mut Frame, area: Rect) {
        let footer = Paragraph::new("[q] Quit  [p] Pause  [e] Export")
            .style(Style::default().fg(Color::DarkGray));

        frame.render_widget(footer, area);
    }

    /// Check if should quit
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }
}

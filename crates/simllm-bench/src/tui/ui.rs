//! TUI rendering

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph, Sparkline, Wrap},
    Frame,
};

use super::App;

/// Draw the TUI
pub fn draw(f: &mut Frame, app: &App) {
    let size = f.area();

    // Create layout
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header
            Constraint::Length(3), // Progress bar
            Constraint::Min(10),   // Main content
            Constraint::Length(3), // Sparkline
            Constraint::Length(3), // Errors
            Constraint::Length(1), // Footer
        ])
        .split(size);

    // Header
    draw_header(f, chunks[0], app);

    // Progress bar
    draw_progress(f, chunks[1], app);

    // Main content (stats + histograms)
    draw_main_content(f, chunks[2], app);

    // Sparkline
    draw_sparkline(f, chunks[3], app);

    // Errors
    draw_errors(f, chunks[4], app);

    // Footer
    draw_footer(f, chunks[5], app);
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let status = if app.paused {
        Span::styled(
            " PAUSED ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
    } else if app.is_complete() {
        Span::styled(
            " COMPLETE ",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " RUNNING ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
    };

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            "SimLLM Bench ",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(concat!("v", env!("CARGO_PKG_VERSION"))),
        Span::raw("  │  Gateway: "),
        Span::styled(
            format!("{}", app.config.gateway),
            Style::default().fg(Color::Cyan),
        ),
        Span::raw("  │  "),
        status,
        Span::raw("  │  "),
        Span::styled(
            format!("[{} / {}]", app.elapsed_str(), app.duration_str()),
            Style::default().fg(Color::Yellow),
        ),
    ]))
    .block(Block::default().borders(Borders::ALL).title("SimLLM Bench"));

    f.render_widget(header, area);
}

fn draw_progress(f: &mut Frame, area: Rect, app: &App) {
    let progress = app.progress() / 100.0;
    let gauge = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title("Progress"))
        .gauge_style(Style::default().fg(Color::Cyan))
        .ratio(progress)
        .label(format!("{:.0}%", app.progress()));

    f.render_widget(gauge, area);
}

fn draw_main_content(f: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(25),
            Constraint::Percentage(45),
            Constraint::Percentage(30),
        ])
        .split(area);

    // Left: Stats
    draw_stats(f, chunks[0], app);

    // Middle: Histograms
    draw_histograms(f, chunks[1], app);

    // Right: simllm's own view
    draw_server(f, chunks[2], app);
}

/// Lines of the server-side panel (polled from simllm's `/artifacts/load`,
/// `/artifacts/summary` and `/metrics`).
pub fn server_lines(m: Option<&crate::metrics_collector::SimLLMMetrics>) -> Vec<String> {
    let Some(m) = m.filter(|m| m.reachable) else {
        return vec!["waiting for simllm...".to_string()];
    };
    let ms = |v: Option<f64>| {
        v.map(|v| format!("{v:.0}ms"))
            .unwrap_or_else(|| "--".into())
    };
    let mut lines = vec![
        format!("Served: {}", m.total_requests),
        format!("Active: {}  Queue: {}", m.active_requests, m.queue_depth),
        format!(
            "RPS (simllm): {}",
            m.current_rps
                .map(|r| format!("{r:.1}"))
                .unwrap_or_else(|| "--".into())
        ),
        format!("Mean TTFT: {}", ms(m.ttft_mean_ms)),
        format!("Mean duration: {}", ms(m.total_latency_mean_ms)),
        format!(
            "Tokens/s: {}",
            m.tokens_per_second
                .map(|t| format!("{t:.0}"))
                .unwrap_or_else(|| "--".into())
        ),
    ];
    let errors = if m.errors_by_code.is_empty() {
        "none".to_string()
    } else {
        m.errors_by_code
            .iter()
            .map(|(c, n)| format!("{c}:{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    lines.push(format!("Injected errors: {errors}"));
    if m.stream_aborts > 0 {
        lines.push(format!("Stream aborts: {}", m.stream_aborts));
    }
    if let Some(up) = m.uptime_secs {
        lines.push(format!("Uptime: {up}s"));
    }
    lines
}

fn draw_server(f: &mut Frame, area: Rect, app: &App) {
    let lines: Vec<Line> = server_lines(app.simllm_metrics.as_ref())
        .into_iter()
        .map(Line::from)
        .collect();
    let paragraph = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("simllm (server side)"),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(paragraph, area);
}

fn draw_stats(f: &mut Frame, area: Rect, app: &App) {
    let stats = vec![
        Line::from(vec![
            Span::raw("RPS: "),
            Span::styled(
                format!("{:.1}", app.results.current_rps()),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::raw("Avg RPS: "),
            Span::styled(
                format!("{:.1}", app.results.average_rps()),
                Style::default().fg(Color::Cyan),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("Active: "),
            Span::styled(
                format!("{}", app.active_requests),
                Style::default().fg(Color::Yellow),
            ),
        ]),
        Line::from(vec![
            Span::raw("Concurrency: "),
            Span::styled(
                format!("{}", app.config.concurrency),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("Total: "),
            Span::styled(
                format!("{}", app.results.total_requests()),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::raw("Success: "),
            Span::styled(
                format!(
                    "{} ({:.1}%)",
                    app.results.success_count(),
                    app.results.success_rate()
                ),
                Style::default().fg(Color::Green),
            ),
        ]),
        Line::from(vec![
            Span::raw("Failed: "),
            Span::styled(
                format!(
                    "{} ({:.1}%)",
                    app.results.failure_count(),
                    100.0 - app.results.success_rate()
                ),
                Style::default().fg(if app.results.failure_count() > 0 {
                    Color::Red
                } else {
                    Color::White
                }),
            ),
        ]),
    ];

    let paragraph = Paragraph::new(stats)
        .block(Block::default().borders(Borders::ALL).title("Stats"))
        .wrap(Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn draw_histograms(f: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    // TTFT Histogram
    draw_histogram(
        f,
        chunks[0],
        "TTFT Latency",
        app.results.ttft_percentile(50.0),
        app.results.ttft_percentile(95.0),
        app.results.ttft_percentile(99.0),
    );

    // Total Latency Histogram
    draw_histogram(
        f,
        chunks[1],
        "Total Latency",
        app.results.latency_percentile(50.0),
        app.results.latency_percentile(95.0),
        app.results.latency_percentile(99.0),
    );
}

fn draw_histogram(f: &mut Frame, area: Rect, title: &str, p50: f64, p95: f64, p99: f64) {
    // Create a visual histogram representation
    let max_val = p99.max(1.0);
    let bar_width = (area.width as usize).saturating_sub(4);

    let p50_bar_len = ((p50 / max_val) * bar_width as f64) as usize;
    let p95_bar_len = ((p95 / max_val) * bar_width as f64) as usize;
    let p99_bar_len = ((p99 / max_val) * bar_width as f64) as usize;

    let make_bar = |len: usize, total: usize| {
        let filled = "█".repeat(len.min(total));
        let empty = "░".repeat(total.saturating_sub(len));
        format!("{}{}", filled, empty)
    };

    let lines = vec![
        Line::from(vec![
            Span::styled("p50: ", Style::default().fg(Color::Green)),
            Span::styled(
                format!("{:>6.0}ms ", p50),
                Style::default().fg(Color::Green),
            ),
            Span::styled(
                make_bar(p50_bar_len, bar_width / 2),
                Style::default().fg(Color::Green),
            ),
        ]),
        Line::from(vec![
            Span::styled("p95: ", Style::default().fg(Color::Yellow)),
            Span::styled(
                format!("{:>6.0}ms ", p95),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                make_bar(p95_bar_len, bar_width / 2),
                Style::default().fg(Color::Yellow),
            ),
        ]),
        Line::from(vec![
            Span::styled("p99: ", Style::default().fg(Color::Red)),
            Span::styled(format!("{:>6.0}ms ", p99), Style::default().fg(Color::Red)),
            Span::styled(
                make_bar(p99_bar_len, bar_width / 2),
                Style::default().fg(Color::Red),
            ),
        ]),
    ];

    let paragraph =
        Paragraph::new(lines).block(Block::default().borders(Borders::ALL).title(title));

    f.render_widget(paragraph, area);
}

fn draw_sparkline(f: &mut Frame, area: Rect, app: &App) {
    let data: Vec<u64> = app
        .results
        .rps_samples()
        .iter()
        .map(|&v| v as u64)
        .collect();

    let sparkline = Sparkline::default()
        .block(Block::default().borders(Borders::ALL).title("RPS History"))
        .data(&data)
        .style(Style::default().fg(Color::Cyan));

    f.render_widget(sparkline, area);
}

fn draw_errors(f: &mut Frame, area: Rect, app: &App) {
    let error_breakdown = app.results.error_breakdown();
    let errors: Vec<Span> = if error_breakdown.is_empty() {
        vec![Span::styled("No errors", Style::default().fg(Color::Green))]
    } else {
        error_breakdown
            .iter()
            .map(|(k, v)| Span::styled(format!("{}: {} ", k, v), Style::default().fg(Color::Red)))
            .collect()
    };

    let paragraph = Paragraph::new(Line::from(errors))
        .block(Block::default().borders(Borders::ALL).title("Errors"));

    f.render_widget(paragraph, area);
}

fn draw_footer(f: &mut Frame, area: Rect, _app: &App) {
    let footer = Paragraph::new(Line::from(vec![
        Span::styled("[q]", Style::default().fg(Color::Yellow)),
        Span::raw(" Quit  "),
        Span::styled("[p]", Style::default().fg(Color::Yellow)),
        Span::raw(" Pause  "),
        Span::styled("[e]", Style::default().fg(Color::Yellow)),
        Span::raw(" Export"),
    ]))
    .style(Style::default().fg(Color::DarkGray));

    f.render_widget(footer, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics_collector::SimLLMMetrics;

    #[test]
    fn server_panel_shows_polled_values() {
        assert_eq!(server_lines(None), vec!["waiting for simllm..."]);
        let mut m = SimLLMMetrics {
            reachable: true,
            total_requests: 42,
            active_requests: 3,
            current_rps: Some(2.5),
            ttft_mean_ms: Some(480.4),
            ..Default::default()
        };
        m.errors_by_code.insert(429, 2);
        let lines = server_lines(Some(&m)).join("\n");
        assert!(lines.contains("Served: 42"));
        assert!(lines.contains("Active: 3"));
        assert!(lines.contains("RPS (simllm): 2.5"));
        assert!(lines.contains("Mean TTFT: 480ms"));
        assert!(lines.contains("Injected errors: 429:2"));
    }
}

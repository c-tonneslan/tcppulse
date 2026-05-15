use std::io::{self, Stdout};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Sparkline},
    Frame, Terminal,
};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::metrics::{Sample, TargetMetrics};

pub async fn run_ui(
    mut targets: Vec<TargetMetrics>,
    mut rx: UnboundedReceiver<(usize, Sample)>,
) -> Result<()> {
    let mut term = setup_terminal().context("setup terminal")?;
    let result = event_loop(&mut term, &mut targets, &mut rx).await;
    restore_terminal(&mut term).context("restore terminal")?;
    result
}

async fn event_loop(
    term: &mut Terminal<ratatui::backend::CrosstermBackend<Stdout>>,
    targets: &mut [TargetMetrics],
    rx: &mut UnboundedReceiver<(usize, Sample)>,
) -> Result<()> {
    let frame_period = Duration::from_millis(100);
    let mut last_frame = Instant::now();
    let started = Instant::now();

    loop {
        // Drain anything available without blocking.
        while let Ok(Some((idx, sample))) =
            tokio::time::timeout(Duration::from_millis(0), rx.recv()).await
        {
            if let Some(t) = targets.get_mut(idx) {
                t.push(sample);
            }
        }

        if last_frame.elapsed() >= frame_period {
            term.draw(|f| draw(f, targets, started.elapsed()))?;
            last_frame = Instant::now();
        }

        // Poll for keyboard input; block briefly so we don't burn CPU.
        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q')
                    || key.code == KeyCode::Esc
                    || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    return Ok(());
                }
            }
        }
    }
}

fn draw(f: &mut Frame, targets: &[TargetMetrics], uptime: Duration) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)])
        .split(f.area());

    draw_header(f, outer[0], targets, uptime);
    draw_targets(f, outer[1], targets);
    draw_footer(f, outer[2]);
}

fn draw_header(f: &mut Frame, area: Rect, targets: &[TargetMetrics], uptime: Duration) {
    let total: u64 = targets.iter().map(|t| t.total).sum();
    let failed: u64 = targets.iter().map(|t| t.failed).sum();
    let header = Line::from(vec![
        Span::styled(" tcppulse ", Style::default().bg(Color::Rgb(0xd4, 0xa8, 0x44)).fg(Color::Black).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::raw(format!("{} targets · {} probes · {} failed · up {:02}:{:02}",
            targets.len(),
            total,
            failed,
            uptime.as_secs() / 60,
            uptime.as_secs() % 60,
        )),
    ]);
    f.render_widget(Paragraph::new(header), area);
}

fn draw_footer(f: &mut Frame, area: Rect) {
    let footer = Line::from(vec![
        Span::styled(" q ", Style::default().fg(Color::Black).bg(Color::DarkGray)),
        Span::raw(" quit  "),
    ]);
    f.render_widget(Paragraph::new(footer), area);
}

fn draw_targets(f: &mut Frame, area: Rect, targets: &[TargetMetrics]) {
    if targets.is_empty() {
        f.render_widget(Paragraph::new("no targets"), area);
        return;
    }
    // Each row: target name + stats on the left, sparkline on the right.
    let row_height = (area.height / targets.len() as u16).max(4);
    let mut y = area.y;
    for t in targets {
        let row = Rect { x: area.x, y, width: area.width, height: row_height };
        draw_target_row(f, row, t);
        y = y.saturating_add(row_height);
    }
}

fn draw_target_row(f: &mut Frame, area: Rect, t: &TargetMetrics) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(40), Constraint::Min(20)])
        .split(area);

    let pct = t.percentiles();
    let last_ok = t.last_ok().map(|v| format!("{:.1} ms", v)).unwrap_or_else(|| "—".into());
    let loss_pct = t.loss_rate() * 100.0;
    let loss_style = if loss_pct >= 5.0 {
        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
    } else if loss_pct > 0.0 {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::Green)
    };

    let last_err = t.last_error.as_deref().unwrap_or("");

    let lines = vec![
        Line::from(vec![
            Span::styled(format!(" {} ", t.target), Style::default().fg(Color::Rgb(0xd4, 0xa8, 0x44)).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::raw("  last "),
            Span::styled(last_ok, Style::default().fg(Color::Cyan)),
            Span::raw("   loss "),
            Span::styled(format!("{:.1}%", loss_pct), loss_style),
        ]),
        Line::from(vec![
            Span::raw(format!("  p50 {:>6.1}  p90 {:>6.1}  p99 {:>6.1}",
                pct.p50, pct.p90, pct.p99)),
        ]),
        Line::from(vec![
            Span::raw(format!("  min {:>6.1}  max {:>6.1}  n {}",
                pct.min, pct.max, pct.count)),
        ]),
        Line::from(vec![
            Span::styled(
                if !last_err.is_empty() { format!("  ! {}", truncate(last_err, 36)) } else { String::new() },
                Style::default().fg(Color::Red),
            ),
        ]),
    ];
    let left = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(left, cols[0]);

    // Sparkline of the most recent samples, scaled to fit the right panel width.
    let width = cols[1].width.saturating_sub(2) as usize;
    if width == 0 {
        return;
    }
    let recent = t.recent_for_sparkline(width);
    let max = recent.iter().cloned().fold(0.0_f64, f64::max).max(1.0);
    let values: Vec<u64> = recent.iter().map(|v| (v / max * 100.0).round() as u64).collect();
    let title = format!(" {:.0}ms ", max);
    let sparkline = Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::TOP | Borders::LEFT)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(Span::styled(title, Style::default().fg(Color::DarkGray))),
        )
        .data(&values)
        .max(100)
        .style(Style::default().fg(Color::Rgb(0x4a, 0x8f, 0xc1)))
        .bar_set(symbols::bar::NINE_LEVELS);
    f.render_widget(sparkline, cols[1]);
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let cut: String = s.chars().take(n.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn setup_terminal() -> Result<Terminal<ratatui::backend::CrosstermBackend<Stdout>>> {
    enable_raw_mode().context("enable raw mode")?;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen).context("enter alternate screen")?;
    let backend = ratatui::backend::CrosstermBackend::new(out);
    Terminal::new(backend).context("init terminal")
}

fn restore_terminal(
    term: &mut Terminal<ratatui::backend::CrosstermBackend<Stdout>>,
) -> Result<()> {
    disable_raw_mode().ok();
    execute!(term.backend_mut(), LeaveAlternateScreen).ok();
    term.show_cursor().ok();
    Ok(())
}

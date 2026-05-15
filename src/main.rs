use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;

mod metrics;
mod probe;
mod ui;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "tcppulse",
    version,
    about = "Multi-target TCP latency monitor with a live TUI",
    long_about = "\
tcppulse probes one or more TCP targets in parallel and renders live \
latency sparklines, percentiles, and loss rates in your terminal.

Targets are 'host:port' strings (1.1.1.1:443, github.com:22, ...). Each \
target gets its own async task that opens a TCP connection on the given \
interval and records the time to complete the handshake.

Quit with q or Ctrl+C."
)]
struct Cli {
    /// Targets to probe, formatted host:port (1.1.1.1:443, github.com:443, ...).
    #[arg(required = true)]
    targets: Vec<String>,

    /// Probe interval in milliseconds.
    #[arg(short, long, default_value_t = 500)]
    interval: u64,

    /// Per-probe connect timeout in milliseconds.
    #[arg(short, long, default_value_t = 2000)]
    timeout: u64,

    /// Number of samples to keep in the rolling window per target.
    #[arg(short = 'w', long, default_value_t = 600)]
    window: usize,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()
        .context("build tokio runtime")?;
    runtime.block_on(async move { run(cli).await })
}

async fn run(cli: Cli) -> Result<()> {
    let mut metrics_list = Vec::with_capacity(cli.targets.len());
    let mut handles = Vec::with_capacity(cli.targets.len());
    let interval = Duration::from_millis(cli.interval);
    let timeout = Duration::from_millis(cli.timeout);

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

    for (idx, target) in cli.targets.iter().enumerate() {
        metrics_list.push(metrics::TargetMetrics::new(target.clone(), cli.window));
        let target = target.clone();
        let tx = tx.clone();
        handles.push(tokio::spawn(async move {
            probe::run_probe(idx, target, interval, timeout, tx).await;
        }));
    }
    drop(tx);

    let result = ui::run_ui(metrics_list, rx).await;

    for h in handles {
        h.abort();
    }
    result
}

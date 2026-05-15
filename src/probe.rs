use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{interval, MissedTickBehavior};

use crate::metrics::Sample;

/// Result of a single TCP connect attempt to one target. We don't read
/// or write anything; the latency we care about is the time to complete
/// a handshake, which is what real-world clients pay first.
pub async fn run_probe(
    target_idx: usize,
    target: String,
    period: Duration,
    timeout: Duration,
    tx: UnboundedSender<(usize, Sample)>,
) {
    let mut ticker = interval(period);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        let started = Instant::now();
        let sample = match tokio::time::timeout(timeout, TcpStream::connect(&target)).await {
            Ok(Ok(_stream)) => Sample::ok(started.elapsed()),
            Ok(Err(e)) => Sample::err(format!("{e}")),
            Err(_) => Sample::timeout(),
        };
        if tx.send((target_idx, sample)).is_err() {
            return;
        }
    }
}

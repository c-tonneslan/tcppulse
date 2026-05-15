use std::collections::VecDeque;
use std::time::Duration;

/// One probe sample. Holds either the elapsed time of a successful TCP
/// handshake, or an error indicator. Failures are bucketed into
/// "timeout" vs "other" because timeouts are usually network and other
/// errors are usually DNS/refused.
#[derive(Clone, Debug)]
pub struct Sample {
    pub elapsed_ms: Option<f64>,
    pub kind: SampleKind,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SampleKind {
    Ok,
    Timeout,
    Error,
}

impl Sample {
    pub fn ok(elapsed: Duration) -> Self {
        Self {
            elapsed_ms: Some(elapsed.as_secs_f64() * 1000.0),
            kind: SampleKind::Ok,
            error: None,
        }
    }
    pub fn timeout() -> Self {
        Self { elapsed_ms: None, kind: SampleKind::Timeout, error: Some("timeout".into()) }
    }
    pub fn err(msg: String) -> Self {
        Self { elapsed_ms: None, kind: SampleKind::Error, error: Some(msg) }
    }
}

/// Rolling stats for one target. We keep a fixed-size ring buffer of
/// recent samples and compute percentiles lazily by sorting a clone of
/// the successful elapsed times. With a 600-sample window the sort is
/// trivial (microseconds) and avoids the bookkeeping of a streaming
/// estimator.
pub struct TargetMetrics {
    pub target: String,
    pub samples: VecDeque<Sample>,
    pub capacity: usize,
    pub last_error: Option<String>,
    pub total: u64,
    pub failed: u64,
}

impl TargetMetrics {
    pub fn new(target: String, capacity: usize) -> Self {
        Self {
            target,
            samples: VecDeque::with_capacity(capacity),
            capacity,
            last_error: None,
            total: 0,
            failed: 0,
        }
    }

    pub fn push(&mut self, sample: Sample) {
        self.total += 1;
        if sample.kind != SampleKind::Ok {
            self.failed += 1;
            if let Some(msg) = &sample.error {
                self.last_error = Some(msg.clone());
            }
        }
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    pub fn loss_rate(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.failed as f64 / self.total as f64
    }

    pub fn last_ok(&self) -> Option<f64> {
        self.samples.iter().rev().find_map(|s| s.elapsed_ms)
    }

    pub fn percentiles(&self) -> Percentiles {
        let mut ms: Vec<f64> = self.samples.iter().filter_map(|s| s.elapsed_ms).collect();
        if ms.is_empty() {
            return Percentiles::default();
        }
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Percentiles {
            count: ms.len(),
            p50: pick(&ms, 0.50),
            p90: pick(&ms, 0.90),
            p99: pick(&ms, 0.99),
            min: ms[0],
            max: *ms.last().unwrap(),
        }
    }

    /// Returns the most recent N elapsed-ms values, with failures filled
    /// in as None so the sparkline shows a gap where probes failed.
    pub fn recent_for_sparkline(&self, n: usize) -> Vec<f64> {
        // Sparklines in ratatui take a slice of u64. We convert to a
        // logarithmic-ish scale so a 5ms point and a 500ms point are
        // distinguishable in the same chart. Failures become 0.
        self.samples
            .iter()
            .rev()
            .take(n)
            .rev()
            .map(|s| s.elapsed_ms.unwrap_or(0.0))
            .collect()
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Percentiles {
    pub count: usize,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub min: f64,
    pub max: f64,
}

fn pick(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = (q * (sorted.len() - 1) as f64).round() as usize;
    sorted[pos.min(sorted.len() - 1)]
}

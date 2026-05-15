# tcppulse

Multi-target TCP latency monitor with a live TUI. Probes one or more hosts in parallel via TCP connect, draws sparklines, and reports p50/p90/p99 + loss rate per target. Written in Rust on top of Tokio and Ratatui.

```
 tcppulse   3 targets · 1,847 probes · 12 failed · up 15:22

 1.1.1.1:443                          ▁▂▁▂▃▂▁▂▁▂▂▁▂▁▁▂▁▂▂▃▂▁  4ms
   last 3.1 ms   loss 0.0%
   p50    3.0  p90    4.2  p99    6.1
   min    2.4  max    7.3  n 600
 ──────────────────────────────────────────────────────────────────
 8.8.8.8:443                          ▂▃▃▂▃▄▃▃▂▃▃▃▂▃▄▃▃▂▃▃▂▃ 12ms
   last 9.4 ms   loss 0.0%
   p50    9.1  p90   11.0  p99   14.7
   min    7.9  max   18.4  n 600
 ──────────────────────────────────────────────────────────────────
 github.com:443                       ▆▇█▆▇▆█▇▇▆█▇█▇▆█▆▇▇█▆▇ 88ms
   last 84.1 ms  loss 1.2%
   p50   85.4  p90   97.1  p99  142.3
   min   76.0  max  220.4  n 593

 q  quit
```

## Why

I wanted a single command for the "is my flaky internet the wifi, the ISP, or that one service?" question. The standard answer is to open three terminals and run `ping`, `curl -w`, and `mtr` in parallel and squint. tcppulse is just that, one process, one screen, sparklines so trends are obvious.

It's also a self-contained Rust + async + TUI exercise. About 400 lines of code across four files, no `unsafe`, no platform-specific bits.

## Install

Build from source:

```bash
git clone https://github.com/c-tonneslan/tcppulse
cd tcppulse
cargo install --path .
```

Or just `cargo run` from the repo.

## Usage

```bash
tcppulse 1.1.1.1:443 8.8.8.8:443 github.com:443
```

Options:

```
-i, --interval <MS>     probe interval (default 500ms)
-t, --timeout  <MS>     connect timeout (default 2000ms)
-w, --window   <N>      rolling window of samples to keep (default 600)
```

Press `q` or `Esc` to quit.

## What it measures

Each target gets an async task that opens a fresh TCP connection on every tick. The recorded latency is the time from `connect()` to the OS reporting a writable socket, which is essentially the SYN, SYN/ACK, ACK round-trip plus a tiny bit of scheduling jitter.

That's a different thing from ICMP ping. ICMP measures the kernel's bare round trip; TCP measures what your application actually waits for when opening a connection. On most networks they agree within a millisecond, but a CDN or load balancer can serve TCP slower than ICMP under load.

A failure is one of:
- **Timeout** (`-t` deadline expired): treated as 100% loss for that probe.
- **Refused / unreachable / DNS error**: surfaced as the last-error line under the target.

Both count as failed probes for the loss-rate stat. Real interactive use cares about both bucketed separately, so the most recent error message is shown verbatim.

## Stack

- [Tokio](https://tokio.rs/) for the async runtime and TCP probing.
- [Ratatui](https://ratatui.rs/) + [Crossterm](https://github.com/crossterm-rs/crossterm) for the TUI.
- [Clap](https://github.com/clap-rs/clap) for arg parsing.

Each probe is its own task; results funnel into a single `mpsc::unbounded_channel` so the UI loop drains and redraws without blocking the probes. The rendering loop runs at 10fps independent of probe rate, so a long timeout doesn't stutter the UI.

## Limitations

- No IPv6 selection logic. Whatever your DNS returns first is what gets used.
- No TLS handshake timing. The connection closes immediately after the TCP handshake; if you want full HTTPS RTT, you want a different tool.
- Loss-rate accounting uses lifetime totals, not just the rolling window. That's intentional ("how reliable has this been since I opened the app?") but means a single early failure stays visible for a while if your interval is long.

## Future ideas

- Optional UDP probe mode (would need a small echo helper since arbitrary UDP ports don't reply).
- Adaptive intervals (back off after consecutive failures).
- CSV export of the rolling window for offline analysis.

MIT. Built by [Charlie Tonneslan](https://c-tonneslan-portfolio.vercel.app/).

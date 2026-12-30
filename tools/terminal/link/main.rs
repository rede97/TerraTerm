// SPDX-License-Identifier: GPL-3.0-or-later
//! cargo run --release --locked --example terminal-link [-- --ssh --bridge-stdin]
//! Replay the same bytes before SSH or through an isolated pair of SSH peers.
mod codec;
mod ssh;
mod trace;

use codec::Codec;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env,
    io::{self, Write},
};
use trace::{Batch, Trace};

fn percentiles(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let rank = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
    json!({"n":values.len(),"p50":rank(50),"p95":rank(95),"p99":rank(99)})
}

// Ordered, work-conserving downstream. One effective payload rate, symmetric
// propagation, no packet overhead. During a pause no queued bytes leave.
// ACK is an observation point, not a send window or an existing protocol ACK.
fn link(batches: &[Batch<'_>], sizes: &[usize], kbps: u64, rtt_ms: u64, pause_ms: u64) -> Value {
    let rtt = rtt_ms * 1_000_000;
    let first = batches[0].reads[0].at_us;
    let pause = 500_000_000;
    let resume = pause + pause_ms * 1_000_000;
    let mut free = 0;
    let mut ack = VecDeque::new();
    let (mut outstanding, mut peak) = (0, 0);
    let mut age = Vec::new();
    for (batch, &size) in batches.iter().zip(sizes) {
        let ready = (batch.ready_us - first) * 1000;
        while ack.front().is_some_and(|&(at, _)| at <= ready) {
            outstanding -= ack.pop_front().unwrap().1;
        }
        outstanding += size;
        peak = peak.max(outstanding);
        let start = free.max(ready);
        free = start + (size as u64 * 8_000_000).div_ceil(kbps);
        if start < resume && free > pause {
            free += resume - pause.max(start);
        }
        ack.push_back((free + rtt, size));
        for read in batch.reads {
            let produced = (read.at_us - first) * 1000;
            age.push((free + rtt / 2 - produced).div_ceil(1000));
        }
    }
    json!({"kbps":kbps,"rtt_ms":rtt_ms,"pause_ms":pause_ms,
        "peak_unacked_bytes":peak,"last_read_us":age.last().copied(),"read_age_us":percentiles(age)})
}

fn profiles(batches: &[Batch<'_>], sizes: &[usize]) -> [Value; 4] {
    [
        (10_000, 20, 0),
        (256, 120, 0),
        (256, 120, 250),
        (64, 180, 0),
    ]
    .map(|(rate, rtt, stall)| link(batches, sizes, rate, rtt, stall))
}

async fn report(trace: Trace, over_ssh: bool, out: &mut impl Write) -> io::Result<()> {
    let records = trace.inspect()?;
    for hold_us in [0, 8_000] {
        let batches = trace.batches(hold_us);
        if over_ssh {
            for sample in ssh::measure(&batches).await? {
                writeln!(
                    out,
                    "{}",
                    json!({
                        "workload":trace.name, "reads":trace.reads.len(), "records":records,
                        "hold_us":hold_us, "flushes":batches.len(), "transport":sample.transport,
                        "source_bytes":trace.bytes.len(), "application_bytes":sample.application_bytes,
                        "ssh_bytes":sample.sizes.iter().sum::<usize>() + sample.trailer,
                        "ssh_eof_bytes":sample.trailer, "local_delivery_us":percentiles(sample.elapsed_us),
                        "model":profiles(&batches, &sample.sizes),
                    })
                )?;
            }
            continue;
        }
        for (label, codec) in [
            ("plain", Codec::Plain),
            ("zstd-1", Codec::Zstd(1)),
            ("zstd-3", Codec::Zstd(3)),
            ("gzip-1", Codec::Gzip(1)),
            ("gzip-6", Codec::Gzip(6)),
            ("br-1", Codec::Brotli(1)),
            ("br-4", Codec::Brotli(4)),
        ] {
            let sample = codec.run(&batches).map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("{} {label} hold_us={hold_us}: {e}", trace.name),
                )
            })?;
            writeln!(
                out,
                "{}",
                json!({
                    "workload":trace.name, "reads":trace.reads.len(), "records":records,
                    "hold_us":hold_us, "flushes":batches.len(), "codec":label,
                    "source_bytes":trace.bytes.len(), "encoded_bytes":sample.sizes.iter().sum::<usize>() + sample.trailer,
                    "eof_bytes":sample.trailer, "codec_timings":sample.timings, "model":profiles(&batches, &sample.sizes),
                })
            )?;
        }
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let (mut over_ssh, mut capture) = (false, false);
    for arg in env::args_os().skip(1) {
        match arg.to_str() {
            Some("--ssh") if !over_ssh => over_ssh = true,
            Some("--bridge-stdin") if !capture => capture = true,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "usage: terminal-link [--ssh] [--bridge-stdin]",
                ));
            }
        }
    }
    let mut out = io::stdout().lock();
    if capture {
        let trace = Trace::from_bridge(io::stdin().lock())?;
        return report(trace, over_ssh, &mut out).await;
    }
    for trace in trace::fixtures()? {
        report(trace, over_ssh, &mut out).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

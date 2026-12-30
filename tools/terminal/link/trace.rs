// SPDX-License-Identifier: GPL-3.0-or-later
//! Source timestamps are replayed, not slept. A read is not a display commit.
use reconsole_tty::{Activity, ActivityKind, Boundary, Capabilities, Output, OutputDecoder};
use serde_json::{Value, json};
use std::{
    io::{self, ErrorKind, Read, Write},
    time::Instant,
};

pub const READ_SIZE: usize = 32 * 1024; // reconsole bridge copy_output
const LIMIT: usize = 16 << 20;
const MAX_READS: usize = 65_536;

#[derive(Default)]
pub struct Trace {
    pub name: &'static str,
    pub bytes: Vec<u8>,
    pub reads: Vec<ReadAt>,
    caps: Capabilities,
}

pub struct ReadAt {
    pub at_us: u64,
    end: usize,
}

pub struct Batch<'a> {
    pub ready_us: u64,
    pub reads: &'a [ReadAt],
    pub data: &'a [u8],
}

impl Trace {
    pub fn record(&mut self, at_us: u64) {
        self.reads.push(ReadAt {
            at_us,
            end: self.bytes.len(),
        });
    }

    /// A finite test pipe starting with the framed attach reply, after hello.
    /// Retain neither the reply nor any terminal bytes in the report.
    pub fn from_bridge(mut input: impl Read) -> io::Result<Self> {
        let reply = reconsole_protocol::read_frame(&mut input, 64 << 10)?;
        let reply: Value = serde_json::from_slice(&reply).map_err(|_| ErrorKind::InvalidData)?;
        if reply["ok"].get("compression").is_some() {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "capture an attachment with compression off",
            ));
        }
        let caps = if reply["ok"] == true {
            Capabilities::default()
        } else {
            let caps = Capabilities::negotiate(&reply["ok"])?;
            if caps.session_id().is_none() && !caps.activity() {
                return Err(ErrorKind::InvalidData.into());
            }
            caps
        };
        let mut trace = Trace {
            name: "bridge",
            caps,
            ..Default::default()
        };
        let start = Instant::now();
        let mut buf = [0; READ_SIZE];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if trace.bytes.len() + n > LIMIT || trace.reads.len() == MAX_READS {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "fixture exceeds 16 MiB or 65536 reads",
                ));
            }
            trace.bytes.extend_from_slice(&buf[..n]);
            trace.record(start.elapsed().as_micros() as u64);
        }
        if trace.reads.is_empty() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(trace)
    }

    pub fn inspect(&self) -> io::Result<Value> {
        let mut decoder = OutputDecoder::new(&self.caps);
        let (mut vt, mut commits, mut activity) = (0usize, 0, 0);
        let (mut previous, mut last_vt, mut steady) = (None, 0, 0);
        let mut from = 0;
        for read in &self.reads {
            decoder.feed(&self.bytes[from..read.end], |record| match record {
                Output::Bytes(data) => vt += data.len(),
                Output::Commit(mark) => {
                    // Repeated history positions still publish new terminal output.
                    if previous.replace(mark) == Some(mark) && vt != last_vt {
                        steady += 1;
                    }
                    commits += 1;
                    last_vt = vt;
                }
                Output::Activity(..) => activity += 1,
            })?;
            from = read.end;
        }
        decoder.finish()?;
        Ok(json!({"vt_bytes":vt,"commits":commits,"activity":activity,
            "same_history_with_vt":steady}))
    }

    /// Coalesce bytes, never overwrite them. Flush at the first deadline,
    /// a full bridge buffer, or EOF. Do not reset the timer on each read.
    pub fn batches(&self, hold_us: u64) -> Vec<Batch<'_>> {
        let mut batches = Vec::new();
        let (mut start, mut from) = (0, 0);
        while start < self.reads.len() {
            let mut ready_us = self.reads[start].at_us + hold_us;
            let mut end = start + 1;
            while hold_us != 0 {
                let size = self.reads[end - 1].end - from;
                if end == self.reads.len() || size == READ_SIZE {
                    ready_us = self.reads[end - 1].at_us;
                    break;
                }
                let next = &self.reads[end];
                if next.at_us >= ready_us {
                    break;
                }
                if next.end - from > READ_SIZE {
                    ready_us = next.at_us;
                    break;
                }
                end += 1;
            }
            let to = self.reads[end - 1].end;
            batches.push(Batch {
                ready_us,
                reads: &self.reads[start..end],
                data: &self.bytes[from..to],
            });
            (start, from) = (end, to);
        }
        batches
    }
}

// Same fragments with and without a negotiated view. These are byte chunks,
// not a model tokenizer and not SSE envelopes. Splits can fall inside UTF-8.
const ANSWER: &[u8] = "在终端里输出增量数据时，不应丢失光标与滚动历史。\r\nfn paint(row: usize) { grid[row].draw(); }\r\nThe next update changes only part of this line.\r\n".as_bytes();

pub fn fixtures() -> io::Result<Vec<Trace>> {
    let caps = Capabilities::negotiate(&json!({"activity":1,"scrollback":{"version":1,
        "session_id":"0123456789abcdef0123456789abcdef"}}))?;
    let mut traces = Vec::new();
    let mut seed = 0x5243_5632_u32;
    let mut payload = Vec::new();
    for (name, count, hz, view) in [
        ("raw-delta", 320, 100, false),
        ("view-delta", 320, 100, true),
        ("tui", 120, 60, true),
        ("log-burst", 192, 1000, true),
        ("noise", 64, 100, false),
    ] {
        let mut trace = Trace {
            name,
            ..Default::default()
        };
        if view {
            trace.caps = caps.clone();
        }
        for i in 0..count {
            payload.clear();
            let mut mark = Boundary::default();
            match name {
                "raw-delta" | "view-delta" => {
                    for j in 0..4 {
                        payload.push(ANSWER[(4 * i + j) % ANSWER.len()]);
                    }
                }
                "tui" => {
                    payload.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
                    for y in 1..=30 {
                        write!(
                            payload,
                            "\x1b[{y};1H\x1b[2K\x1b[3{}m│ tool {y:02} │\x1b[m src/terminal.rs:{}  检查状态 e\u{301}  {:3}%",
                            y % 6 + 1,
                            i + y,
                            i % 101
                        )?;
                    }
                    payload.extend_from_slice(b"\x1b[?2026l");
                    if i % 10 == 0 {
                        let hint = Activity {
                            kind: ActivityKind::Progress,
                            value: (i % 101) as u8,
                        };
                        Output::Activity(hint, i == 0).append_frame(&mut trace.bytes)?;
                    }
                }
                "log-burst" => {
                    for row in 0..192 {
                        write!(
                            payload,
                            "\x1b[32mINFO\x1b[m build worker-{}: compiled src/part_{:08}.rs in {} ms\r\n",
                            row % 8,
                            i * 192 + row,
                            (i + row) % 97
                        )?;
                    }
                    mark.sequence = i as u64 + 1;
                    mark.next = (mark.sequence * 192).saturating_sub(36);
                    mark.first = mark.next.saturating_sub(10_000);
                }
                // Negative control for expansion, never displayed or interpreted.
                "noise" => {
                    for _ in 0..4096 {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        payload.push(seed as u8);
                    }
                }
                _ => unreachable!(),
            }
            if view {
                Output::Bytes(&payload).append_frame(&mut trace.bytes)?;
                Output::Commit(mark).append_frame(&mut trace.bytes)?;
            } else {
                trace.bytes.extend_from_slice(&payload);
            }
            trace.record((i as u64 * 1_000_000) / hz);
        }
        traces.push(trace);
    }
    Ok(traces)
}

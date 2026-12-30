// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    percentiles,
    trace::{Batch, READ_SIZE},
};
use brotli::{CompressorWriter, DecompressorWriter};
use flate2::{
    Compression,
    write::{GzDecoder, GzEncoder},
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    time::Instant,
};
use zstd::stream::write::{Decoder, Encoder};

pub struct Sample {
    pub sizes: Vec<usize>,
    pub trailer: usize,
    pub timings: Value,
}

#[derive(Clone, Copy)]
pub enum Codec {
    Plain,
    Gzip(u32),
    Brotli(u32),
    Zstd(i32),
}

// Match the ReConsole manager's stream settings, including the EOF checksum.
pub(super) fn zstd_encoder(level: i32) -> io::Result<Encoder<'static, Vec<u8>>> {
    let mut encoder = Encoder::new(Vec::new(), level)?;
    encoder.window_log(20)?;
    encoder.include_checksum(true)?;
    Ok(encoder)
}

impl Codec {
    pub fn run(self, batches: &[Batch<'_>]) -> io::Result<Sample> {
        match self {
            Self::Plain => Ok(Sample {
                sizes: batches.iter().map(|b| b.data.len()).collect(),
                trailer: 0,
                timings: Value::Null,
            }),
            Self::Gzip(level) => measure(
                batches,
                || {
                    Ok((
                        GzEncoder::new(Vec::new(), Compression::new(level)),
                        GzDecoder::new(Vec::new()),
                    ))
                },
                GzEncoder::get_mut,
                GzDecoder::get_mut,
                GzEncoder::finish,
                GzDecoder::finish,
            ),
            Self::Zstd(level) => measure(
                batches,
                || Ok((zstd_encoder(level)?, Decoder::new(Vec::new())?)),
                Encoder::get_mut,
                Decoder::get_mut,
                Encoder::finish,
                Decoder::finish,
            ),
            Self::Brotli(level) => measure(
                batches,
                || {
                    Ok((
                        CompressorWriter::new(Vec::new(), READ_SIZE, level, 20),
                        // flush() only flushes the sink. Give the decoder room
                        // for the entire batch before it asks for more input.
                        DecompressorWriter::new(Vec::new(), READ_SIZE),
                    ))
                },
                CompressorWriter::get_mut,
                DecompressorWriter::get_mut,
                CompressorWriter::finish,
                |decoder| {
                    decoder
                        .into_inner()
                        .map_err(|_| io::ErrorKind::UnexpectedEof.into())
                },
            ),
        }
    }
}

// Each trial owns one streaming context in each direction. Keep the write
// buffers' capacity, but never give the decoder anything from a later flush.
fn measure<E: Write, D: Write>(
    batches: &[Batch<'_>],
    open: impl Fn() -> io::Result<(E, D)>,
    wire: fn(&mut E) -> &mut Vec<u8>,
    plain: fn(&mut D) -> &mut Vec<u8>,
    finish: fn(E) -> io::Result<Vec<u8>>,
    close: fn(D) -> io::Result<Vec<u8>>,
) -> io::Result<Sample> {
    const RUNS: usize = 5;
    let mut sizes = Vec::with_capacity(batches.len());
    let mut trailer = 0;
    let mut first = Vec::with_capacity(RUNS);
    let mut compression = Vec::with_capacity(batches.len() * RUNS);
    let mut round_trip = Vec::with_capacity(batches.len() * RUNS);
    for trial in 0..=RUNS {
        let cold = Instant::now();
        let (mut encoder, mut decoder) = open()?;
        for (i, batch) in batches.iter().enumerate() {
            let start = if i == 0 { cold } else { Instant::now() };
            encoder.write_all(batch.data)?;
            encoder.flush()?;
            let encoded = start.elapsed();
            let bytes = wire(&mut encoder);
            decoder.write_all(bytes)?;
            decoder.flush()?;
            let elapsed = start.elapsed();
            let restored = plain(&mut decoder);
            if restored.as_slice() != batch.data {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "flush {i}: expected {} bytes, got {} or mismatched content",
                        batch.data.len(),
                        restored.len()
                    ),
                ));
            }
            if trial == 0 {
                sizes.push(bytes.len());
            } else {
                assert_eq!(sizes[i], bytes.len(), "non-reproducible encoded length");
                if i == 0 {
                    first.push(elapsed.as_nanos() as u64);
                } else {
                    compression.push(encoded.as_nanos() as u64);
                    round_trip.push(elapsed.as_nanos() as u64);
                }
            }
            restored.clear();
            bytes.clear();
        }
        let end = finish(encoder)?;
        decoder.write_all(&end)?;
        if !close(decoder)?.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected output at EOF",
            ));
        }
        if trial == 0 {
            trailer = end.len();
        } else {
            assert_eq!(trailer, end.len());
        }
    }
    Ok(Sample {
        sizes,
        trailer,
        timings: json!({
            "runs": RUNS, "first_roundtrip_ns": percentiles(first),
            "encode_flush_ns": percentiles(compression), "roundtrip_ns": percentiles(round_trip),
        }),
    })
}

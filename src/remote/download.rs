// SPDX-License-Identifier: GPL-3.0-or-later
//! Zstd is negotiated before reading bytes. Terminal output streams until EOF;
//! a framed JSON reply must finish exactly at its own wire boundary.
use super::bad_reply;
use std::io;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use zstd::stream::raw::{DParameter, Decoder, InBuffer, Operation, OutBuffer};

const CHUNK: usize = 16 * 1024;

pub(super) enum Download<R> {
    Plain(R),
    Zstd {
        source: BufReader<R>,
        decoder: Decoder<'static>,
        drain: bool,
        finished: bool,
    },
}

async fn decoder(source: &mut (impl AsyncRead + Unpin)) -> io::Result<Decoder<'static>> {
    let mut header = [0; 5];
    source.read_exact(&mut header).await?;
    // A standard frame, no dictionary ID, checksum required, reserved bit clear.
    if header[..4] != [0x28, 0xb5, 0x2f, 0xfd] || header[4] & 0x0f != 0x04 {
        return Err(bad_reply());
    }
    let mut decoder = Decoder::new()?;
    decoder.set_parameter(DParameter::WindowLogMax(20))?;
    decoder
        .run_on_buffers(&header, &mut [])
        .map_err(|_| bad_reply())?;
    Ok(decoder)
}

/// Both lengths have already been checked against the operation's budget.
/// Limit the reader before buffering: another event may follow in the same packet.
pub(super) async fn frame(
    input: &mut (impl AsyncRead + Unpin),
    encoded: usize,
    decoded: usize,
) -> io::Result<Vec<u8>> {
    let mut source = BufReader::with_capacity(encoded.min(CHUNK), input.take(encoded as u64));
    let mut decoder = decoder(&mut source).await?;
    let mut data = Vec::with_capacity(decoded);
    let mut output = OutBuffer::around(&mut data);
    loop {
        let mut input = InBuffer::around(source.fill_buf().await?);
        let start = output.pos();
        let done = decoder
            .run(&mut input, &mut output)
            .map_err(|_| bad_reply())?
            == 0;
        let consumed = input.pos();
        source.consume(consumed);
        if done {
            if output.pos() != decoded
                || !source.buffer().is_empty()
                || source.get_ref().limit() != 0
            {
                return Err(bad_reply());
            }
            return Ok(data);
        }
        if consumed == 0 && start == output.pos() {
            return Err(bad_reply());
        }
    }
}

impl<R: AsyncRead + Unpin> Download<R> {
    pub async fn new(reader: R, compressed: bool) -> io::Result<Self> {
        if !compressed {
            return Ok(Self::Plain(reader));
        }
        let mut source = BufReader::with_capacity(CHUNK, reader);
        let decoder = decoder(&mut source).await?;
        Ok(Self::Zstd {
            source,
            decoder,
            drain: false,
            finished: false,
        })
    }

    pub async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut data = Vec::with_capacity(CHUNK);
        match self {
            Self::Plain(reader) => {
                let n = reader.read_buf(&mut data).await?;
                Ok((n != 0).then_some(data))
            }
            Self::Zstd {
                source,
                decoder,
                drain,
                finished,
            } => loop {
                if *finished {
                    return if source.fill_buf().await?.is_empty() {
                        Ok(None)
                    } else {
                        Err(bad_reply())
                    };
                }
                // A full output buffer can leave decoded bytes inside Zstd.
                // Release them before waiting for another SSH packet.
                let bytes = if *drain {
                    &[][..]
                } else {
                    let bytes = source.fill_buf().await?;
                    if bytes.is_empty() {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    bytes
                };
                let mut input = InBuffer::around(bytes);
                *finished = decoder
                    .run(&mut input, &mut OutBuffer::around(&mut data))
                    .map_err(|_| bad_reply())?
                    == 0;
                let consumed = input.pos();
                source.consume(consumed);
                *drain = data.len() == CHUNK;
                if !data.is_empty() {
                    return Ok(Some(data));
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tokio::io::AsyncWriteExt;
    use tokio::time::{Duration, timeout};

    #[tokio::test]
    async fn flush_releases_large_output_while_the_sender_is_idle() {
        let (mut tx, rx) = tokio::io::duplex(4096);
        let mut encoder = zstd::Encoder::new(Vec::new(), 1).unwrap();
        encoder.include_checksum(true).unwrap();
        let text = "\x1b[32m进度 e\u{301}\x1b[m\r\n".repeat(12_000);
        encoder.write_all(text.as_bytes()).unwrap();
        encoder.flush().unwrap();
        tx.write_all(encoder.get_ref()).await.unwrap();
        encoder.get_mut().clear();
        let mut stream = Download::new(rx, true).await.unwrap();
        let mut got = Vec::new();
        timeout(Duration::from_secs(2), async {
            while got.len() < text.len() {
                let block = stream.next().await.unwrap().unwrap();
                assert!(block.len() <= CHUNK);
                got.extend(block);
            }
        })
        .await
        .unwrap();
        assert_eq!(got, text.as_bytes());
        tx.write_all(&encoder.finish().unwrap()).await.unwrap();
        drop(tx);
        assert!(stream.next().await.unwrap().is_none());
    }

    async fn decode(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut stream = Download::new(data, true).await?;
        let mut out = Vec::new();
        while let Some(chunk) = stream.next().await? {
            out.extend(chunk);
        }
        Ok(out)
    }

    #[tokio::test]
    async fn rejects_corruption_truncation_concatenation_and_excessive_windows() {
        let mut enc = zstd::Encoder::new(Vec::new(), 1).unwrap();
        enc.include_checksum(true).unwrap();
        enc.write_all(b"one frame").unwrap();
        let mut encoded = enc.finish().unwrap();
        assert_eq!(decode(&encoded).await.unwrap(), b"one frame");
        for end in 0..encoded.len() {
            assert!(decode(&encoded[..end]).await.is_err(), "cut at {end}");
        }
        assert!(decode(&encoded.repeat(2)).await.is_err());
        *encoded.last_mut().unwrap() ^= 1;
        assert!(decode(&encoded).await.is_err());
        assert!(decode(b"plain text").await.is_err());
        assert!(decode(&[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0]).await.is_err());
        let mut enc = zstd::Encoder::new(Vec::new(), 1).unwrap();
        assert!(
            decode(&zstd::encode_all(&b"no checksum"[..], 1).unwrap())
                .await
                .is_err()
        );
        enc.include_checksum(true).unwrap();
        enc.window_log(21).unwrap();
        enc.write_all(b"window too large").unwrap();
        enc.flush().unwrap();
        assert_eq!(
            decode(&enc.finish().unwrap()).await.unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}

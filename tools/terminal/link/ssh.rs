// SPDX-License-Identifier: GPL-3.0-or-later
//! One outstanding flush at a time. Count encrypted reads at the client, including
//! SSH framing, padding and tag, not TCP/IP. Time encode through verified delivery
//! on the local runtime, not handshake, replay delays or the final Zstd trailer.
use super::{codec::zstd_encoder, trace::Batch};
use russh::{
    Channel, ChannelMsg, Disconnect, Error, Preferred, cipher, client, compression, kex,
    keys::{Algorithm, PrivateKey, PublicKey, PublicKeyOrCertificate, key::safe_rng},
    server,
};
use std::{
    borrow::Cow,
    io::{self, Write},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    task::{Context, Poll, ready},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, duplex},
    sync::mpsc,
    time::timeout,
};
use zstd::stream::write::Decoder;

pub(super) struct Sample {
    pub transport: &'static str,
    pub sizes: Vec<usize>,
    pub trailer: usize,
    pub application_bytes: usize,
    pub elapsed_us: Vec<u64>,
}

pub(super) async fn measure(batches: &[Batch<'_>]) -> io::Result<Vec<Sample>> {
    let mut samples = Vec::with_capacity(3);
    for transport in ["plain", "ssh-zlib", "zstd-1"] {
        let sample = timeout(Duration::from_secs(30), replay(transport, batches))
            .await
            .map_err(|_| io::ErrorKind::TimedOut)?
            .map_err(io::Error::other)?;
        samples.push(sample);
    }
    Ok(samples)
}

async fn replay(transport: &'static str, batches: &[Batch<'_>]) -> Result<Sample, Error> {
    // No fallback to another cipher or to uncompressed SSH in the zlib run.
    let preferred = Preferred {
        kex: Cow::Borrowed(&[kex::CURVE25519]),
        key: Cow::Borrowed(&[Algorithm::Ed25519]),
        cipher: Cow::Borrowed(&[cipher::CHACHA20_POLY1305]),
        compression: if transport == "ssh-zlib" {
            Cow::Borrowed(&[compression::ZLIB_LEGACY]) // zlib@openssh.com, after login
        } else {
            Cow::Borrowed(&[compression::NONE])
        },
        ..Preferred::DEFAULT
    };
    let key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519)?;
    let peer = Client(key.public_key().clone());
    let host = server::Config {
        preferred: preferred.clone(),
        keys: vec![key],
        ..Default::default()
    };
    let guest = client::Config {
        preferred,
        // Even the largest capture stays above the half-window refill threshold.
        window_size: 64 << 20,
        ..Default::default()
    };
    let (down, up) = duplex(64 << 10);
    let bytes = Arc::new(AtomicUsize::new(0));
    let (send, mut recv) = mpsc::channel(1);
    let (server, mut client) = tokio::try_join!(
        server::run_stream(Arc::new(host), down, Server(send)),
        client::connect_stream(Arc::new(guest), Meter(up, bytes.clone()), peer),
    )?;
    if !client.authenticate_none("meter").await?.success() {
        return Err(Error::NotAuthenticated);
    }
    let mut rx = client.channel_open_session().await?;
    let tx = recv.recv().await.ok_or(Error::Disconnect)?;
    bytes.store(0, Relaxed); // channel open confirmed; no keepalives or other channels

    let mut zstd = if transport == "zstd-1" {
        Some((zstd_encoder(1)?, Decoder::new(Vec::new())?))
    } else {
        None
    };
    let mut sample = Sample {
        transport,
        sizes: Vec::with_capacity(batches.len()),
        trailer: 0,
        application_bytes: 0,
        elapsed_us: Vec::with_capacity(batches.len()),
    };
    for batch in batches {
        let start = Instant::now();
        let (data, decoder) = if let Some((encoder, decoder)) = &mut zstd {
            encoder.write_all(batch.data)?;
            encoder.flush()?;
            (std::mem::take(encoder.get_mut()), Some(decoder))
        } else {
            (batch.data.to_vec(), None)
        };
        sample.application_bytes += data.len();
        deliver(&tx, &mut rx, data, decoder, batch.data).await?;
        sample.elapsed_us.push(start.elapsed().as_micros() as u64);
        sample.sizes.push(bytes.swap(0, Relaxed));
    }
    if let Some((encoder, mut decoder)) = zstd {
        let trailer = encoder.finish()?;
        sample.application_bytes += trailer.len();
        deliver(&tx, &mut rx, trailer, Some(&mut decoder), &[]).await?;
        if !decoder.finish()?.is_empty() {
            return Err(Error::Inconsistent);
        }
        sample.trailer = bytes.load(Relaxed);
    }
    server
        .handle()
        .disconnect(Disconnect::ByApplication, String::new(), String::new())
        .await?;
    tokio::try_join!(server, client)?;
    Ok(sample)
}

// A flush can span multiple SSH packets (e.g. an incompressible 32 KiB read).
// Its known channel length is the barrier; no marker is added to either stream.
async fn deliver(
    tx: &Channel<server::Msg>,
    rx: &mut Channel<client::Msg>,
    data: Vec<u8>,
    mut decoder: Option<&mut Decoder<'_, Vec<u8>>>,
    mut expected: &[u8],
) -> Result<(), Error> {
    let mut left = data.len();
    tx.data_bytes(data).await?;
    while left != 0 {
        let Some(ChannelMsg::Data { data }) = rx.wait().await else {
            return Err(Error::RecvError);
        };
        left = left.checked_sub(data.len()).ok_or(Error::Inconsistent)?;
        let restored = if let Some(decoder) = decoder.as_deref_mut() {
            decoder.get_mut().clear();
            decoder.write_all(&data)?;
            decoder.flush()?;
            decoder.get_ref().as_slice()
        } else {
            &data[..]
        };
        expected = expected.strip_prefix(restored).ok_or(Error::Inconsistent)?;
    }
    if !expected.is_empty() {
        return Err(Error::Inconsistent);
    }
    Ok(())
}

struct Server(mpsc::Sender<Channel<server::Msg>>);

impl server::Handler for Server {
    type Error = Error;

    async fn auth_none(&mut self, _: &str) -> Result<server::Auth, Error> {
        Ok(server::Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Error> {
        self.0.send(channel).await.map_err(|_| Error::SendError)?;
        reply.accept().await;
        Ok(())
    }
}

struct Client(PublicKey);

impl client::Handler for Client {
    type Error = Error;

    async fn check_server_key(&mut self, host: &PublicKeyOrCertificate) -> Result<bool, Error> {
        Ok(matches!(host, PublicKeyOrCertificate::PublicKey { key, .. } if key == &self.0))
    }
}

struct Meter(DuplexStream, Arc<AtomicUsize>);

impl AsyncRead for Meter {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.0).poll_read(cx, buf))?;
        self.1.fetch_add(buf.filled().len() - before, Relaxed);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Meter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

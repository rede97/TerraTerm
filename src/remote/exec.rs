// SPDX-License-Identifier: GPL-3.0-or-later
//! Every bridge runs on its own exec channel on a pooled russh connection.
use super::{
    Client, Target,
    bridge::{disconnected, timed_out},
    pool,
};
use bytes::{Buf, Bytes};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client::Msg};
use std::{
    io,
    pin::{Pin, pin},
    sync::Arc,
    task::{Context, Poll, ready},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, ReadBuf},
    time::timeout,
};

const EXEC: Duration = Duration::from_secs(15);
const EXIT: Duration = Duration::from_secs(5);

pub(super) struct Exec {
    pub(super) input: Arc<ChannelWriteHalf<Msg>>,
    pub(super) output: SshOutput,
    pub(super) ssh_compressed: bool,
}

pub(super) struct SshOutput {
    reader: ChannelReadHalf,
    pending: Bytes,
    eof: bool,
    success: bool,
    _lease: pool::Lease,
}

// Neither stderr nor channel bookkeeping belongs in the frame/VT stream.
async fn message(reader: &mut ChannelReadHalf) -> io::Result<ChannelMsg> {
    loop {
        match reader.wait().await {
            Some(
                ChannelMsg::ExtendedData { .. }
                | ChannelMsg::WindowAdjusted { .. }
                | ChannelMsg::XonXoff { .. },
            ) => {}
            Some(msg) => return Ok(msg),
            None => return Err(disconnected()),
        }
    }
}

impl SshOutput {
    // russh's make_reader discards exit status and closes the receiver on
    // EOF. We need both events, in either order, and CLOSE can imply EOF.
    async fn receive(&mut self) -> io::Result<()> {
        match message(&mut self.reader).await? {
            ChannelMsg::Data { data } => self.pending = data,
            ChannelMsg::Eof => self.eof = true,
            ChannelMsg::ExitStatus { exit_status: 0 } => self.success = true,
            ChannelMsg::Close if self.success => self.eof = true,
            _ => return Err(disconnected()),
        }
        Ok(())
    }
}

impl AsyncRead for SshOutput {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let output = self.get_mut();
        // wait() is a cancel-safe mpsc receive. Poll it in place, keeping
        // just the unread tail of one packet rather than pumping into a pipe.
        while buf.remaining() != 0 && output.pending.is_empty() && !output.eof {
            ready!(pin!(output.receive()).poll(cx))?;
        }
        let n = buf.remaining().min(output.pending.len());
        buf.put_slice(&output.pending[..n]);
        output.pending.advance(n);
        Poll::Ready(Ok(()))
    }
}

impl Exec {
    pub(super) async fn open(target: &Target, client: &Client) -> io::Result<Self> {
        let pool::Channel {
            mut reader,
            writer,
            lease,
            ssh_compressed,
        } = client.channel(&target.host, &target.jumps).await?;
        timeout(EXEC, async {
            writer
                .exec(true, format!("reconsole bridge {}", target.service))
                .await
                .map_err(|_| disconnected())?;
            match message(&mut reader).await? {
                ChannelMsg::Success => Ok(()),
                _ => Err(disconnected()),
            }
        })
        .await
        .map_err(timed_out)??;
        Ok(Self {
            input: writer,
            ssh_compressed,
            output: SshOutput {
                reader,
                pending: Bytes::new(),
                eof: false,
                success: false,
                _lease: lease,
            },
        })
    }

    pub(super) async fn finish(mut self) -> io::Result<()> {
        timeout(EXIT, async move {
            self.input.eof().await.map_err(|_| disconnected())?;
            while !self.output.eof || !self.output.success {
                self.output.receive().await?;
            }
            Ok(())
        })
        .await
        .map_err(timed_out)?
    }
}

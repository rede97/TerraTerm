// SPDX-License-Identifier: GPL-3.0-or-later
//! A viewer never attaches, resizes, replies to VT queries or writes input.
use crate::{i18n::tr, pages::Pages, remote};
use cpui::Waker;
use reconsole::{OutputDecoder, Runtime};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

/// One wake per pending burst, never one per packet. The queue still owns
/// every byte. Clear before draining: a concurrent send either joins this
/// turn or posts another wake. A bounded drain also reports `Batch::more`.
#[derive(Default)]
pub(crate) struct OutputWake(AtomicBool);

impl OutputWake {
    pub fn notify(&self, wake: &Waker) {
        if !self.0.swap(true, Ordering::AcqRel) {
            wake.wake();
        }
    }

    pub fn take(&self) -> bool {
        self.0.load(Ordering::Acquire) && self.0.swap(false, Ordering::AcqRel)
    }
}

// The attach acknowledgement and bytes travel through the same bounded FIFO.
pub(crate) struct Stream {
    pub decoder: OutputDecoder,
    pub pages: Option<Pages>,
}

pub(crate) enum Frame<'a> {
    Attached(Box<Stream>),
    Bytes(&'a [u8]),
}

/// Work consumed by one pane. Network queues can contain many large messages;
/// yield between messages at the same byte budget as a burst of local reads.
/// A complete observer snapshot is indivisible.
#[derive(Default)]
pub(crate) struct Batch {
    pub chunks: usize,
    pub bytes: usize,
    pub closed: bool,
    pub more: bool,
}

impl Batch {
    pub const LIMIT: usize = 256 * 1024;

    pub fn received(&mut self, bytes: usize) -> bool {
        self.chunks += 1;
        self.bytes += bytes;
        self.bytes >= Self::LIMIT
    }
}

pub enum Connection {
    Local(Viewer),
    Remote(remote::Connection),
}

pub struct Viewer {
    pub name: String,
    pub pid: u32,
    frames: mpsc::Receiver<io::Result<Vec<u8>>>,
    _cancel: mpsc::Sender<()>,
}

impl Connection {
    pub fn observe(runtime: &Runtime, name: String, pid: u32, wake: Waker) -> io::Result<Self> {
        let runtime = runtime.clone();
        let id = name.clone();
        let (tx, frames) = mpsc::sync_channel(1);
        let (cancel, stop) = mpsc::channel();
        thread::Builder::new()
            .name("ReConsole viewer".into())
            .spawn(move || {
                let run = || -> io::Result<()> {
                    let session = runtime.get(&id)?;
                    let mut previous = None;
                    loop {
                        let text = session.snapshot_for(pid)?.text;
                        if previous.as_ref() != Some(&text) {
                            if tx.send(Ok(remote::snapshot(&text))).is_err() {
                                break;
                            }
                            previous = Some(text);
                            wake.wake();
                        }
                        if !matches!(
                            stop.recv_timeout(Duration::from_millis(350)),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                    Ok(())
                };
                if let Err(e) = run() {
                    crate::diagnostics::error("workspace.observe.failed", e.kind());
                    let _ = tx.send(Err(e));
                }
                drop(tx);
                wake.wake();
            })?;
        Ok(Self::Local(Viewer {
            name,
            pid,
            frames,
            _cancel: cancel,
        }))
    }

    pub fn read_only(&self) -> bool {
        match self {
            Self::Local(_) => true,
            Self::Remote(c) => c.read_only,
        }
    }
    pub fn status(&self) -> &'static str {
        match self {
            Self::Remote(c) if !c.ready => tr("Connecting…"),
            Self::Remote(c) if !c.read_only => tr("Remote control"),
            _ => tr("Read only"),
        }
    }
    pub fn session(&self) -> Option<(Option<&remote::Target>, &str, u32)> {
        match self {
            Self::Local(v) => Some((None, &v.name, v.pid)),
            Self::Remote(c) => Some((Some(&c.target), c.name.as_deref()?, c.pid?)),
        }
    }
    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        if let Self::Remote(c) = self
            && c.ready
            && !c.read_only
        {
            c.input(bytes)?;
        }
        Ok(())
    }
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        if let Self::Remote(c) = self
            && !c.read_only
        {
            c.resize(cols, rows)?;
        }
        Ok(())
    }
    pub(crate) fn drain(
        &mut self,
        mut feed: impl FnMut(Frame<'_>) -> io::Result<()>,
    ) -> io::Result<Batch> {
        match self {
            Self::Remote(c) => c.drain(feed),
            Self::Local(v) => {
                let mut batch = Batch::default();
                match v.frames.try_recv() {
                    Ok(frame) => {
                        let data = frame?;
                        feed(Frame::Bytes(&data))?;
                        batch.received(data.len());
                    }
                    Err(mpsc::TryRecvError::Disconnected) => batch.closed = true,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                Ok(batch)
            }
        }
    }
}

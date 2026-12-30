// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the reader and the serial write pump touch blocking View operations.
//! Winc and its decoder stay on the UI thread. A pump owns its original View
//! until accepted writes finish, even if the tab is detached in the meantime.
use crate::{
    diagnostics::ViewLog,
    pages::Pages,
    shared::{Batch, Frame, Stream},
};
use cpui::Waker;
use reconsole::View;
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
};

const BUFFERS: usize = 4;
const CHUNK: usize = 16 * 1024;
const BURST_CHUNK: usize = Batch::LIMIT / BUFFERS;
const READ_TIMEOUT_MS: u32 = 100;
type Buffer = Box<[u8]>;

// One blocking job per busy view, not a permanently parked writer per tab.
// This runtime needs no async driver, timers or networking.
#[derive(Clone)]
pub(crate) struct WriterPool {
    runtime: Arc<tokio::runtime::Runtime>,
    active: Arc<AtomicUsize>,
}

impl WriterPool {
    pub(crate) fn new() -> io::Result<Self> {
        Self::with_limit(16)
    }

    fn with_limit(limit: usize) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .thread_name("vt write")
            .max_blocking_threads(limit)
            .build()?;
        Ok(Self {
            runtime: Arc::new(runtime),
            active: Arc::default(),
        })
    }

    pub(crate) fn idle(&self) -> bool {
        self.active.load(Ordering::SeqCst) == 0
    }

    fn start(&self, stream: Arc<View>, state: Arc<State>, wake: Waker) {
        self.active.fetch_add(1, Ordering::SeqCst);
        let active = self.active.clone();
        self.runtime.spawn_blocking(move || {
            state.write(&stream, &wake);
            drop(stream);
            // Pair with Hosted::drop followed by idle() in App::update. Quit
            // after the final write, without blocking a close or a tab move.
            if active.fetch_sub(1, Ordering::SeqCst) == 1 && state.stop.load(Ordering::SeqCst) {
                wake.wake();
            }
        });
    }
}

const MAX_WRITES: usize = 64;
const QUEUED_BYTES: usize = 4 * 1024 * 1024;

enum Write {
    Input(Vec<u8>),
    Reply(Vec<u8>),
    Resize(u16, u16),
}

struct Request {
    op: Write,
    #[cfg(terra_perf)]
    queued: std::time::Instant,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Request>,
    bytes: usize,
    running: bool,
    blocked: bool,
    spare: Vec<u8>,
}

impl Queue {
    fn enqueue(&mut self, op: Write) {
        self.jobs.push_back(Request {
            op,
            #[cfg(terra_perf)]
            queued: std::time::Instant::now(),
        });
    }

    fn reserve(&mut self, bytes: usize) -> io::Result<()> {
        // Allow a single large native paste in an empty queue. Never send a
        // prefix and report the rest as refused, or copy an oversized paste.
        if self.jobs.len() == MAX_WRITES
            || (!self.jobs.is_empty() && self.bytes.saturating_add(bytes) > QUEUED_BYTES)
        {
            self.blocked = true;
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.bytes += bytes;
        Ok(())
    }

    fn data(&mut self, bytes: &mut Vec<u8>, reply: bool) -> io::Result<()> {
        self.reserve(bytes.len())?;
        if reply {
            self.enqueue(Write::Reply(std::mem::take(bytes)));
        } else {
            let input = std::mem::replace(bytes, std::mem::take(&mut self.spare));
            self.enqueue(Write::Input(input));
        }
        Ok(())
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        // No intervening input can observe an intermediate grid.
        if let Some(Request {
            op: Write::Resize(c, r),
            ..
        }) = self.jobs.back_mut()
        {
            (*c, *r) = (cols, rows);
            return Ok(());
        }
        self.reserve(0)?;
        self.enqueue(Write::Resize(cols, rows));
        Ok(())
    }

    fn next(&mut self) -> Option<Request> {
        let Some(request) = self.jobs.pop_front() else {
            self.running = false;
            return None;
        };
        if let Write::Input(data) | Write::Reply(data) = &request.op {
            self.bytes -= data.len();
        }
        Some(request)
    }
}

#[derive(Default)]
struct State {
    stop: AtomicBool,
    wake_pending: AtomicBool,
    queue: Mutex<Queue>,
    failure: OnceLock<(&'static str, io::Error)>,
}

impl State {
    fn write(&self, stream: &View, wake: &Waker) {
        let mut spare = Vec::new();
        loop {
            let (request, notify) = {
                let mut queue = self.queue.lock().unwrap();
                if spare.capacity() > queue.spare.capacity() {
                    queue.spare = std::mem::take(&mut spare);
                }
                let Some(request) = queue.next() else { return };
                (request, std::mem::take(&mut queue.blocked))
            };
            if notify {
                wake.wake();
            }
            #[cfg(terra_perf)]
            let started = std::time::Instant::now();
            let (stage, result) = match request.op {
                Write::Input(mut data) => {
                    let result = stream.input(&data);
                    if data.capacity() <= BURST_CHUNK {
                        data.clear();
                        spare = data;
                    }
                    ("input", result)
                }
                Write::Reply(data) => ("reply", stream.input(&data)),
                Write::Resize(cols, rows) => ("resize", stream.resize(cols, rows)),
            };
            #[cfg(terra_perf)]
            crate::perf::ipc(started.duration_since(request.queued), started.elapsed());
            if let Err(error) = result {
                // A timed-out IPC may have written a prefix. Never retry it or
                // let a later command run against an indeterminate stream.
                crate::diagnostics::error("terminal.write", error.kind());
                let _ = self.failure.set((stage, error));
                wake.wake();
                return;
            }
        }
    }
}

pub(super) struct Hosted {
    stream: Arc<View>,
    state: Arc<State>,
    pool: WriterPool,
    wake: Waker,
    pub(super) log: ViewLog,
    output: mpsc::Receiver<io::Result<(Buffer, usize)>>,
    recycle: mpsc::SyncSender<Buffer>,
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // Dropping recycle/output also unblocks a reader waiting on a buffer.
        self.state.stop.store(true, Ordering::SeqCst);
    }
}

impl Hosted {
    pub(super) fn open(view: View, wake: Waker, pool: &WriterPool) -> io::Result<(Self, Stream)> {
        let stream = Arc::new(view);
        let decoder = stream.decoder();
        let pages = stream
            .capabilities()
            .session_id()
            .map(|_| Pages::new(Arc::downgrade(&stream), wake.clone()));
        let state = Arc::new(State::default());
        let (recycle, free) = mpsc::sync_channel::<Buffer>(BUFFERS);
        let (send, output) = mpsc::sync_channel(BUFFERS);
        for _ in 0..BUFFERS {
            recycle.send(vec![0; CHUNK].into_boxed_slice()).unwrap();
        }
        let reader = stream.clone();
        let signal = state.clone();
        let waker = wake.clone();
        std::thread::Builder::new()
            .name("vt read".into())
            .spawn(move || {
                // Keep quiet tabs small. A full read grows the four recycled buffers
                // to drain up to 256 KiB per turn. Timeouts never wake the UI.
                let mut capacity = CHUNK;
                'read: for mut buf in free {
                    if buf.len() < capacity {
                        buf = vec![0; capacity].into_boxed_slice();
                    }
                    let n = loop {
                        if signal.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        match reader.read_chunk(&mut buf[..], READ_TIMEOUT_MS) {
                            Ok(0) => break 'read,
                            Ok(n) => break n,
                            Err(err) if err.kind() == io::ErrorKind::TimedOut => continue,
                            Err(err) => {
                                let _ = send.send(Err(err));
                                break 'read;
                            }
                        }
                    };
                    if n == buf.len() {
                        capacity = BURST_CHUNK;
                    }
                    if send.send(Ok((buf, n))).is_err() {
                        return;
                    }
                    if !signal.wake_pending.swap(true, Ordering::AcqRel) {
                        waker.wake();
                    }
                }
                drop(send);
                signal.wake_pending.store(true, Ordering::Release);
                waker.wake();
            })?;
        let hosted = Self {
            log: ViewLog::new(stream.target().1),
            stream,
            state,
            pool: pool.clone(),
            wake,
            output,
            recycle,
        };
        Ok((hosted, Stream { decoder, pages }))
    }

    pub(super) fn check_writer(&self) -> io::Result<()> {
        if let Some((stage, error)) = self.state.failure.get() {
            self.log.end(stage, Some(error));
            return Err(io::Error::new(error.kind(), error.to_string()));
        }
        Ok(())
    }

    fn submit(&self, enqueue: impl FnOnce(&mut Queue) -> io::Result<()>) -> io::Result<()> {
        let start = {
            let mut queue = self.state.queue.lock().unwrap();
            self.check_writer()?;
            enqueue(&mut queue)?;
            !std::mem::replace(&mut queue.running, true)
        };
        if start {
            self.pool
                .start(self.stream.clone(), self.state.clone(), self.wake.clone());
        }
        Ok(())
    }

    pub(super) fn input(&self, data: &mut Vec<u8>, reply: bool) -> io::Result<()> {
        self.submit(|queue| queue.data(data, reply))
    }

    pub(super) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.submit(|queue| queue.resize(cols, rows))
    }

    pub(super) fn drain(
        &mut self,
        mut receive: impl FnMut(Frame<'_>) -> io::Result<()>,
    ) -> io::Result<Batch> {
        // Rearm before receiving so a concurrent enqueue either belongs to
        // this bounded batch or leaves a wake for the next.
        let mut batch = Batch::default();
        if !self.state.wake_pending.load(Ordering::Acquire) {
            return Ok(batch);
        }
        self.state.wake_pending.swap(false, Ordering::AcqRel);
        for _ in 0..BUFFERS {
            match self.output.try_recv() {
                Ok(result) => {
                    let (buf, n) = result.inspect_err(|e| self.log.end("read", Some(e)))?;
                    self.log.received(n);
                    receive(Frame::Bytes(&buf[..n]))
                        .inspect_err(|e| self.log.end("decode", Some(e)))?;
                    let _ = self.recycle.send(buf);
                    batch.received(n);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    batch.closed = true;
                    break;
                }
            }
        }
        Ok(batch)
    }
}

#[cfg(test)]
mod tests;

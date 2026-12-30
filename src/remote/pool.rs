// SPDX-License-Identifier: GPL-3.0-or-later
//! One russh driver per login, shared by all windows. RPC workers are short-lived;
//! the transport and channel cleanup must outlive those workers' Tokio runtimes.
use super::bridge::{disconnected, timed_out};
use crate::{
    i18n::tr,
    ssh::{self, Host, Question, RemoteHandle},
};
use cpui::Waker;
use russh::{ChannelReadHalf, ChannelWriteHalf, client::Msg};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::{sleep, timeout},
};

#[cfg(test)]
mod tests;

const LOGIN: Duration = Duration::from_secs(180);
const OPEN: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub(crate) struct Pool(Arc<Inner>);
struct Inner {
    known: PathBuf,
    client_name: Mutex<String>,
    idle: Duration,
    entries: Mutex<Vec<Entry>>,
}
struct Entry {
    host: Arc<Host>,
    jumps: Arc<[Host]>,
    requests: mpsc::UnboundedSender<Open>,
}

/// The pool has no device keys or service capabilities. Login identity is
/// independent of the signed ReConsole operation performed on each channel.
fn same_login(a: &Host, b: &Host) -> bool {
    a.hostname == b.hostname
        && a.port == b.port
        && a.user == b.user
        && a.identity_file == b.identity_file
        && a.alias == b.alias
}

pub(crate) struct Prompt {
    pub endpoint: String,
    pub question: Question,
}

#[derive(Clone)]
pub(crate) struct Client {
    pool: Pool,
    prompts: mpsc::UnboundedSender<Prompt>,
    pub(super) wake: Waker,
}

struct Open {
    prompts: mpsc::UnboundedSender<Prompt>,
    wake: Waker,
    result: oneshot::Sender<io::Result<Channel>>,
}

pub(super) struct Channel {
    pub reader: ChannelReadHalf,
    pub writer: Arc<ChannelWriteHalf<Msg>>,
    pub lease: Lease,
    pub ssh_compressed: bool,
}

/// Dropping a worker (even while awaiting exec confirmation) releases just
/// this channel. Async close is driven by the login's runtime, not the caller.
pub(super) struct Lease {
    _release: oneshot::Sender<()>,
}

impl Pool {
    pub(crate) fn new(known: PathBuf, client_name: &str) -> Self {
        Self::with_idle_timeout(known, client_name, Duration::from_secs(60))
    }
    pub(crate) fn set_name(&self, name: &str) {
        name.clone_into(&mut self.0.client_name.lock().unwrap());
    }
    fn with_idle_timeout(known: PathBuf, client_name: &str, idle: Duration) -> Self {
        Self(Arc::new(Inner {
            known,
            client_name: Mutex::new(client_name.to_owned()),
            idle,
            entries: Mutex::new(Vec::new()),
        }))
    }
    pub(crate) fn client(&self, wake: Waker) -> (Client, mpsc::UnboundedReceiver<Prompt>) {
        let (prompts, inbox) = mpsc::unbounded_channel();
        (
            Client {
                pool: self.clone(),
                prompts,
                wake,
            },
            inbox,
        )
    }

    fn submit(&self, host: &Host, jumps: &Arc<[Host]>, mut request: Open) -> io::Result<()> {
        let mut entries = self.0.entries.lock().unwrap();
        entries.retain(|e| !e.requests.is_closed());
        // A direct login must never satisfy a request through a jump host,
        // even when both routes have the same final account and address.
        if let Some(entry) = entries
            .iter()
            .find(|e| same_login(&e.host, host) && &e.jumps == jumps)
        {
            match entry.requests.send(request) {
                Ok(()) => return Ok(()),
                // The driver exited without ever receiving this request.
                Err(e) => request = e.0,
            }
        }
        let host = Arc::new(Host {
            hostname: host.hostname.clone(),
            port: host.port,
            user: host.user.clone(),
            alias: host.alias.clone(),
            identity_file: host.identity_file.clone(),
            forwards: Vec::new(),
        });
        let (tx, rx) = mpsc::unbounded_channel();
        let driver = Driver {
            pool: Arc::downgrade(&self.0),
            host: host.clone(),
            jumps: jumps.clone(),
            requests: rx,
            idle: self.0.idle,
            known: self.0.known.clone(),
        };
        let runtime = super::runtime()?;
        tx.send(request).map_err(|_| disconnected())?;
        std::thread::Builder::new()
            .name("TerraTerm remote SSH".into())
            .spawn(move || {
                runtime.block_on(driver.run());
            })?;
        entries.push(Entry {
            host,
            jumps: jumps.clone(),
            requests: tx,
        });
        Ok(())
    }
}

impl Client {
    pub(super) fn name(&self) -> String {
        self.pool.0.client_name.lock().unwrap().clone()
    }

    pub(super) async fn channel(&self, host: &Host, jumps: &Arc<[Host]>) -> io::Result<Channel> {
        let (result, received) = oneshot::channel();
        self.pool.submit(
            host,
            jumps,
            Open {
                prompts: self.prompts.clone(),
                wake: self.wake.clone(),
                result,
            },
        )?;
        received.await.map_err(|_| disconnected())?
    }
}

struct Driver {
    pool: Weak<Inner>,
    host: Arc<Host>,
    jumps: Arc<[Host]>,
    requests: mpsc::UnboundedReceiver<Open>,
    idle: Duration,
    known: PathBuf,
}

// The entire chain belongs to the pooled login, not to any individual exec.
struct Session {
    destination: RemoteHandle,
    // Only the destination SSH transport sees plaintext terminal output.
    compressed: Arc<AtomicBool>,
    jumps: Vec<RemoteHandle>,
}

impl Session {
    fn closed(&self) -> bool {
        self.destination.is_closed() || self.jumps.iter().any(RemoteHandle::is_closed)
    }
}

impl Driver {
    async fn connect(&mut self, owner: &mut Open) -> io::Result<Session> {
        let mut jumps = Vec::with_capacity(self.jumps.len());
        for host in self.jumps.iter() {
            let (hop, _) =
                login(host, jumps.last(), &self.known, owner, &mut self.requests).await?;
            jumps.push(hop);
        }
        let (destination, compressed) = login(
            &self.host,
            jumps.last(),
            &self.known,
            owner,
            &mut self.requests,
        )
        .await?;
        Ok(Session {
            destination,
            compressed,
            jumps,
        })
    }

    // Serialize retirement with submit: a request arriving at the idle deadline
    // must either wake this driver or create a new one, never fall in between.
    fn retire(&mut self, idle: bool) -> bool {
        let Some(pool) = self.pool.upgrade() else {
            return true;
        };
        let mut entries = pool.entries.lock().unwrap();
        if idle && !self.requests.is_empty() {
            return false;
        }
        self.requests.close();
        entries.retain(|e| !Arc::ptr_eq(&e.host, &self.host));
        true
    }

    async fn run(mut self) {
        let mut channels = JoinSet::new();
        let mut session: Option<Arc<Session>> = None;
        loop {
            tokio::select! {
                _ = channels.join_next(), if !channels.is_empty() => {},
                _ = sleep(self.idle), if channels.is_empty() => {
                    if self.retire(true) {
                        crate::diagnostics::event("remote.ssh.idle");
                        return;
                    }
                }
                next = self.requests.recv() => {
                    let Some(mut open) = next else { return };
                    if open.result.is_closed() { continue; }
                    if session.as_ref().is_none_or(|s| s.closed()) {
                        if session.is_some() {
                            crate::diagnostics::event("remote.ssh.reconnect");
                        }
                        let login = timeout(LOGIN, self.connect(&mut open))
                            .await
                            .map_err(timed_out)
                            .inspect_err(|error| {
                                crate::diagnostics::error("remote.ssh.login.failed", error.kind())
                            });
                        match login.and_then(|result| result) {
                            Ok(handle) => session = Some(Arc::new(handle)),
                            Err(error) => {
                                self.retire(false);
                                // All waiters joined this one attempt. Never prompt in a
                                // loop or transparently fall back to another SSH backend.
                                while let Ok(waiter) = self.requests.try_recv() {
                                    let _ = waiter.result.send(Err(io::Error::new(error.kind(),error.to_string())));
                                }
                                let _ = open.result.send(Err(error));
                                open.wake.wake();
                                return;
                            }
                        }
                    }
                    channels.spawn(serve(session.as_ref().unwrap().clone(), open.result));
                }
            }
        }
    }
}

async fn serve(session: Arc<Session>, result: oneshot::Sender<io::Result<Channel>>) {
    // Complete the open even if the caller disappears, so that an accepted
    // channel always has an owner to send SSH_MSG_CHANNEL_CLOSE.
    let channel = match timeout(OPEN, session.destination.channel_open_session()).await {
        Ok(Ok(channel)) => channel,
        Ok(Err(_)) => {
            let _ = result.send(Err(disconnected()));
            return;
        }
        Err(e) => {
            let _ = result.send(Err(timed_out(e)));
            return;
        }
    };
    let (reader, writer) = channel.split();
    let writer = Arc::new(writer);
    let (release, closed) = oneshot::channel();
    if result
        .send(Ok(Channel {
            reader,
            writer: writer.clone(),
            lease: Lease { _release: release },
            ssh_compressed: session.compressed.load(Ordering::Relaxed),
        }))
        .is_ok()
    {
        let _ = closed.await;
    }
    let _ = timeout(Duration::from_secs(5), writer.close()).await;
}

fn cancelled() -> io::Error {
    crate::diagnostics::event("remote.ssh.cancelled");
    io::Error::new(io::ErrorKind::Interrupted, tr("SSH login cancelled."))
}

fn next_waiter(owner: &mut Open, requests: &mut mpsc::UnboundedReceiver<Open>) -> io::Result<()> {
    owner.wake.wake();
    loop {
        *owner = requests.try_recv().map_err(|_| cancelled())?;
        if !owner.result.is_closed() {
            return Ok(());
        }
    }
}

async fn login(
    host: &Host,
    via: Option<&RemoteHandle>,
    known: &Path,
    owner: &mut Open,
    requests: &mut mpsc::UnboundedReceiver<Open>,
) -> io::Result<(RemoteHandle, Arc<AtomicBool>)> {
    let (tx, mut questions) = mpsc::unbounded_channel();
    let connection = ssh::connect_remote(host, via, known, tx);
    tokio::pin!(connection);
    loop {
        tokio::select! {
            result = &mut connection => return result,
            _ = owner.result.closed() => next_waiter(owner, requests)?,
            Some(question) = questions.recv() => {
                // A cancelled window must not keep a challenge alive, nor
                // cancel login for another window waiting on the same host.
                loop {
                    let (reply, answer) = oneshot::channel();
                    let prompt = Prompt {
                        endpoint: host.endpoint(),
                        question: Question {
                            kind: question.kind.clone(),
                            answer: Default::default(),
                            reply,
                        },
                    };
                    if owner.prompts.send(prompt).is_err() {
                        next_waiter(owner, requests)?;
                        continue;
                    }
                    owner.wake.wake();
                    tokio::select! {
                        biased;
                        _ = owner.result.closed() => next_waiter(owner, requests)?,
                        response = answer => {
                            let secret = response.map_err(|_| cancelled())?;
                            question.reply.send(secret).map_err(|_| disconnected())?;
                            break;
                        }
                    }
                }
            }
        }
    }
}

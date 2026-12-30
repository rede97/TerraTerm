// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared russh login. Only embedded tabs own a terminal runtime and forwards;
//! Remote supplies its own runtime and receives an authenticated transport.
use super::{
    Forward, Host,
    forward::{Forwards, Routes},
};
use crate::{i18n::tr, shared::OutputWake};
use bytes::Bytes;
use cpui::Waker;
use russh::{
    ChannelMsg, client,
    keys::{self, PrivateKeyWithHashAlg, known_hosts, ssh_key},
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::{mpsc, oneshot},
    time::timeout,
};
use zeroize::Zeroizing;

const TIMEOUT: Duration = Duration::from_secs(15);
pub(super) type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;

#[derive(Clone)]
pub enum Prompt {
    Trust(String),
    Password,
    Passphrase(PathBuf),
    Challenge(String),
}
pub struct Question {
    pub kind: Prompt,
    pub answer: Zeroizing<String>,
    pub reply: oneshot::Sender<Zeroizing<String>>,
}

enum Event {
    Data(Bytes),
    Ask(Question),
    Rules(Vec<Forward>, Option<String>),
    Closed(Option<String>),
}

enum Command {
    Input(Bytes),
    Resize(u16, u16),
    Add(Forward),
    Remove(Forward),
}

struct Output {
    tx: mpsc::Sender<Event>,
    wake: Waker,
    pending: Arc<OutputWake>,
}
impl Output {
    async fn send(&self, event: Event) -> Result<()> {
        self.tx
            .send(event)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        self.pending.notify(&self.wake);
        Ok(())
    }
}

pub struct Connection {
    commands: mpsc::Sender<Command>,
    events: mpsc::Receiver<Event>,
    pending: Arc<OutputWake>,
    _cancel: oneshot::Sender<()>,
    pub endpoint: String,
    pub started: std::time::Instant,
    // Connection parameters only. A duplicate authenticates independently and
    // cannot claim the original tab's existing listener ports.
    pub destination: Arc<Host>,
    pub question: Option<Question>,
    pub rules: Vec<Forward>,
    pub busy: bool,
    pub error: Option<String>,
    pub ready: bool,
}

impl Connection {
    pub fn open(
        mut host: Host,
        known: PathBuf,
        cols: u16,
        rows: u16,
        wake: Waker,
    ) -> io::Result<Self> {
        host.validate()?;
        let endpoint = host.endpoint();
        let forwards = std::mem::take(&mut host.forwards);
        let destination = Arc::new(host);
        let host = destination.clone();
        let (commands, input) = mpsc::channel(64);
        let (tx, events) = mpsc::channel(64);
        let (cancel, stopped) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let pending = Arc::new(OutputWake::default());
        let output = Output {
            tx,
            wake,
            pending: pending.clone(),
        };
        std::thread::Builder::new().name("TerraTerm russh".into()).spawn(move || {
            runtime.block_on(async move {
                tokio::select! {
                    _ = stopped => crate::diagnostics::event("ssh.cancelled"),
                    result = run(&host,forwards,known,cols,rows,input,&output) => {
                        let _ = output.send(Event::Closed(result.err().map(|e| e.to_string()))).await;
                    }
                }
            });
        })?;
        Ok(Self {
            commands,
            events,
            pending,
            _cancel: cancel,
            endpoint,
            started: std::time::Instant::now(),
            destination,
            question: None,
            rules: Vec::new(),
            busy: false,
            error: None,
            ready: false,
        })
    }

    pub fn drain(&mut self, mut feed: impl FnMut(&[u8])) -> io::Result<crate::shared::Batch> {
        self.pending.take();
        let mut batch = crate::shared::Batch::default();
        for _ in 0..64 {
            match self.events.try_recv() {
                Ok(Event::Data(data)) => {
                    feed(&data);
                    if batch.received(data.len()) {
                        break;
                    }
                }
                Ok(Event::Ask(question)) => self.question = Some(question),
                Ok(Event::Rules(rules, error)) => {
                    self.rules = rules;
                    self.error = error;
                    self.ready = true;
                    self.busy = false;
                }
                Ok(Event::Closed(Some(message))) => {
                    return Err(io::Error::other(format!("{}: {message}", self.endpoint)));
                }
                Ok(Event::Closed(None)) | Err(mpsc::error::TryRecvError::Disconnected) => {
                    batch.closed = true;
                    return Ok(batch);
                }
                Err(mpsc::error::TryRecvError::Empty) => return Ok(batch),
            }
        }
        batch.more = !self.events.is_empty();
        Ok(batch)
    }

    fn reserve(&self) -> io::Result<mpsc::Permit<'_, Command>> {
        self.commands.try_reserve().map_err(|e| match e {
            mpsc::error::TrySendError::Closed(_) => io::ErrorKind::BrokenPipe.into(),
            mpsc::error::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
        })
    }
    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        if !self.ready {
            return Ok(());
        }
        self.reserve()?
            .send(Command::Input(Bytes::copy_from_slice(bytes)));
        Ok(())
    }
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.reserve()?.send(Command::Resize(cols, rows));
        Ok(())
    }
    pub fn change(&mut self, rule: Forward, add: bool) -> io::Result<()> {
        rule.validate()?;
        if !self.ready || self.busy {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.reserve()?.send(if add {
            Command::Add(rule)
        } else {
            Command::Remove(rule)
        });
        self.busy = true;
        self.error = None;
        Ok(())
    }
}

enum Login<'a> {
    Terminal(&'a Output, &'a Routes),
    Remote(mpsc::UnboundedSender<Question>, Arc<AtomicBool>),
}

impl Login<'_> {
    async fn ask(&self, kind: Prompt) -> Result<Zeroizing<String>> {
        let (reply, answer) = oneshot::channel();
        let question = Question {
            kind,
            answer: Zeroizing::default(),
            reply,
        };
        match self {
            Self::Terminal(output, _) => output.send(Event::Ask(question)).await?,
            Self::Remote(questions, _) => questions
                .send(question)
                .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?,
        }
        Ok(answer.await?)
    }
}

struct Offer {
    key: ssh_key::PublicKey,
    accept: oneshot::Sender<()>,
}

pub(crate) struct Handler {
    offer: Option<oneshot::Sender<Offer>>,
    routes: Option<Routes>,
    compressed: Option<Arc<AtomicBool>>,
}

pub(crate) type RemoteHandle = client::Handle<Handler>;

// russh accepts these server-initiated channels by default. Keep that behavior
// for tabs only; dropping ChannelOpenHandle rejects the request on Remote.
macro_rules! terminal_only {
    ($method:ident $(, $arg:ty)*) => {
        async fn $method(
            &mut self,
            _: russh::Channel<client::Msg>,
            $(_: $arg,)*
            reply: client::ChannelOpenHandle,
            _: &mut client::Session,
        ) -> Result<(), Self::Error> {
            if self.routes.is_some() {
                reply.accept().await;
            }
            Ok(())
        }
    };
}

impl client::Handler for Handler {
    type Error = russh::Error;

    async fn kex_done(
        &mut self,
        _: Option<&[u8]>,
        names: &russh::Names,
        _: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if let Some(compressed) = &self.compressed {
            compressed.store(
                !matches!(
                    names.server_compression,
                    russh::compression::Compression::None
                ),
                Ordering::Relaxed,
            );
        }
        Ok(())
    }
    async fn check_server_key(
        &mut self,
        offered: &keys::PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        // russh runs this callback on a separate task. Only the login future
        // may own a prompt: cancelling it must also invalidate any pending reply.
        let Some(tx) = self.offer.take() else {
            return Ok(false);
        };
        let (accept, approved) = oneshot::channel();
        let offer = Offer {
            key: offered.public_key(),
            accept,
        };
        Ok(tx.send(offer).is_ok() && approved.await.is_ok())
    }

    terminal_only!(server_channel_open_forwarded_streamlocal, &str);
    terminal_only!(server_channel_open_agent_forward);
    terminal_only!(server_channel_open_session);
    terminal_only!(server_channel_open_direct_tcpip, &str, u32, &str, u32);
    terminal_only!(server_channel_open_direct_streamlocal, &str);
    terminal_only!(server_channel_open_x11, &str, u32);

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        address: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> std::result::Result<(), Self::Error> {
        if let Some(routes) = &self.routes {
            routes.accept(channel, address, port, reply).await;
        }
        Ok(())
    }
}

async fn verify_key(
    host: &Host,
    known: &Path,
    key: &ssh_key::PublicKey,
    login: &Login<'_>,
) -> Result<bool> {
    let check = || -> Result<Option<bool>> {
        if !known.try_exists()? {
            return Ok(None);
        }
        // russh treats an unreadable file as an empty one.
        std::fs::File::open(known)?;
        let list = known_hosts::known_host_keys_path(&host.hostname, host.port, known)?;
        Ok((!list.is_empty()).then(|| list.iter().any(|(_, saved)| saved == key)))
    };
    if let Some(matches) = check()? {
        return Ok(matches);
    }
    let fingerprint = format!(
        "{}  {}",
        key.algorithm(),
        key.fingerprint(ssh_key::HashAlg::Sha256)
    );
    login.ask(Prompt::Trust(fingerprint)).await?;

    // Recheck under the writer lock: another window may have pinned a key.
    let lock = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(known.with_extension("lock"))?;
    let _lock = tokio::task::spawn_blocking(move || lock.lock().map(|()| lock)).await??;
    if let Some(matches) = check()? {
        return Ok(matches);
    }
    known_hosts::learn_known_hosts_path(&host.hostname, host.port, key, known)?;
    Ok(true)
}

async fn handshake(
    host: &Host,
    via: Option<&RemoteHandle>,
    known: &Path,
    login: &Login<'_>,
) -> Result<RemoteHandle, russh::Error> {
    if let Some(jump) = via {
        // Let this hop resolve the next address. Never dial directly if the
        // jump rejects the tunnel, and never request a shell or a listener.
        let tunnel = timeout(
            TIMEOUT,
            jump.channel_open_direct_tcpip(
                host.hostname.as_str(),
                u32::from(host.port),
                "127.0.0.1",
                0,
            ),
        )
        .await
        .map_err(|_| russh::Error::ConnectionTimeout)??;
        return negotiate(host, known, login, tunnel.into_stream(), TIMEOUT).await;
    }
    let tcp = timeout(
        TIMEOUT,
        TcpStream::connect((host.hostname.as_str(), host.port)),
    )
    .await
    .map_err(|_| russh::Error::ConnectionTimeout)??;
    tcp.set_nodelay(true)?;
    negotiate(host, known, login, tcp, TIMEOUT).await
}

async fn negotiate(
    host: &Host,
    known: &Path,
    login: &Login<'_>,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    network_timeout: Duration,
) -> Result<RemoteHandle, russh::Error> {
    let config = client::Config {
        keepalive_interval: Some(TIMEOUT),
        nodelay: true,
        ..Default::default()
    };
    let (tx, offer) = oneshot::channel();
    let (routes, compressed) = match login {
        Login::Terminal(_, routes) => (Some((*routes).clone()), None),
        Login::Remote(_, state) => (None, Some(state.clone())),
    };
    let handler = Handler {
        offer: Some(tx),
        routes,
        compressed,
    };
    let mut session = std::pin::pin!(client::connect_stream(Arc::new(config), stream, handler));
    tokio::select! {
        result = timeout(network_timeout, &mut session) => result,
        Ok(offer) = offer => {
            // User confirmation has no network deadline. Start a fresh one
            // when russh can resume the key exchange.
            if !verify_key(host, known, &offer.key, login).await.unwrap_or(false) {
                return Err(russh::Error::UnknownKey);
            }
            let _ = offer.accept.send(());
            timeout(network_timeout, session).await
        }
    }
    .map_err(|_| russh::Error::ConnectionTimeout)?
}

async fn connect(
    host: &Host,
    via: Option<&RemoteHandle>,
    known: &Path,
    login: Login<'_>,
) -> io::Result<RemoteHandle> {
    match login {
        Login::Terminal(..) => crate::diagnostics::event("ssh.connect"),
        Login::Remote(..) if via.is_some() => crate::diagnostics::event("remote.ssh.tunnel"),
        Login::Remote(..) => crate::diagnostics::event("remote.ssh.connect"),
    }
    let mut handle = handshake(host, via, known, &login)
        .await
        .inspect_err(|error| match error {
            russh::Error::IO(error) => {
                crate::diagnostics::error("ssh.connect.failed", error.kind())
            }
            russh::Error::ConnectionTimeout => {
                crate::diagnostics::error("ssh.connect.failed", io::ErrorKind::TimedOut)
            }
            russh::Error::UnknownKey => {
                crate::diagnostics::error("ssh.trust.failed", io::ErrorKind::PermissionDenied)
            }
            _ => crate::diagnostics::error("ssh.handshake.failed", io::ErrorKind::Other),
        })
        .map_err(|error| match error {
            russh::Error::UnknownKey => io::Error::new(
                io::ErrorKind::PermissionDenied,
                tr("SSH host key changed or cannot be verified. Connection refused."),
            ),
            _ if matches!(login, Login::Remote(..)) => {
                io::Error::other(tr("SSH connection failed."))
            }
            _ => io::Error::other(error),
        })?;
    authenticate(&mut handle, host, &login)
        .await
        .map_err(|error| match login {
            Login::Remote(..) => io::Error::new(
                io::ErrorKind::PermissionDenied,
                tr("SSH authentication failed."),
            ),
            Login::Terminal(..) => io::Error::other(error),
        })
        .inspect_err(|error| crate::diagnostics::error("ssh.auth.failed", error.kind()))?;
    crate::diagnostics::event("ssh.authenticated");
    Ok(handle)
}

pub(crate) async fn connect_remote(
    host: &Host,
    via: Option<&RemoteHandle>,
    known: &Path,
    questions: mpsc::UnboundedSender<Question>,
) -> io::Result<(RemoteHandle, Arc<AtomicBool>)> {
    let compressed = Arc::new(AtomicBool::new(false));
    let handle = connect(
        host,
        via,
        known,
        Login::Remote(questions, compressed.clone()),
    )
    .await?;
    Ok((handle, compressed))
}

async fn authenticate(handle: &mut RemoteHandle, host: &Host, login: &Login<'_>) -> Result<()> {
    let user = host.user.as_str();
    let client::AuthResult::Failure {
        mut remaining_methods,
        ..
    } = handle.authenticate_none(user).await?
    else {
        return Ok(());
    };
    if remaining_methods.contains(&russh::MethodKind::PublicKey) {
        let rsa = handle.best_supported_rsa_hash().await?.flatten();
        let paths = if !host.identity_file.is_empty() {
            vec![host.key_path()?]
        } else {
            use keys::agent::{AgentIdentity, client::AgentClient};
            if let Ok(Ok(mut agent)) = timeout(
                Duration::from_secs(2),
                AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent"),
            )
            .await
                && let Ok(Ok(ids)) =
                    timeout(Duration::from_secs(2), agent.request_identities()).await
            {
                for id in ids {
                    if let AgentIdentity::PublicKey { key, .. } = id
                        && handle
                            .authenticate_publickey_with(user, key, rsa, &mut agent)
                            .await
                            .is_ok_and(|r| r.success())
                    {
                        return Ok(());
                    }
                }
            }
            let dir = crate::profiles::directory_var("USERPROFILE").map(|p| p.join(".ssh"));
            ["id_ed25519", "id_ecdsa", "id_rsa"]
                .iter()
                .filter_map(|name| dir.as_ref().map(|p| p.join(name)))
                .filter(|p| p.is_file())
                .collect()
        };
        for path in paths {
            let key = match keys::load_secret_key(&path, None) {
                Ok(key) => key,
                Err(keys::Error::KeyIsEncrypted) => {
                    let secret = login.ask(Prompt::Passphrase(path.clone())).await?;
                    // A slow key derivation must not stall other pooled sessions.
                    tokio::task::spawn_blocking(move || keys::load_secret_key(path, Some(&secret)))
                        .await??
                }
                Err(_) if host.identity_file.is_empty() => continue,
                Err(e) => return Err(e.into()),
            };
            match handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), rsa))
                .await?
            {
                client::AuthResult::Success => return Ok(()),
                client::AuthResult::Failure {
                    remaining_methods: methods,
                    ..
                } => {
                    remaining_methods = methods;
                    if !remaining_methods.contains(&russh::MethodKind::PublicKey) {
                        break;
                    }
                }
            }
        }
    }
    for _ in 0..3 {
        if !remaining_methods.contains(&russh::MethodKind::Password) {
            break;
        }
        let mut password = login.ask(Prompt::Password).await?;
        match handle
            .authenticate_password(user, std::mem::take(&mut *password))
            .await?
        {
            client::AuthResult::Success => return Ok(()),
            client::AuthResult::Failure {
                remaining_methods: methods,
                ..
            } => remaining_methods = methods,
        }
    }
    if !remaining_methods.contains(&russh::MethodKind::KeyboardInteractive) {
        return Err(tr("SSH authentication failed.").into());
    }
    use client::KeyboardInteractiveAuthResponse as Response;
    let mut state = handle
        .authenticate_keyboard_interactive_start(user, None)
        .await?;
    loop {
        match state {
            Response::Success => return Ok(()),
            Response::Failure { .. } => return Err(tr("SSH authentication failed.").into()),
            Response::InfoRequest { prompts, .. } => {
                let mut answers = Vec::new();
                for p in prompts {
                    let label = p
                        .prompt
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(120)
                        .collect();
                    let mut answer = login.ask(Prompt::Challenge(label)).await?;
                    answers.push(std::mem::take(&mut *answer));
                }
                state = handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await?;
            }
        }
    }
}

async fn run(
    host: &Host,
    initial_forwards: Vec<Forward>,
    known: PathBuf,
    cols: u16,
    rows: u16,
    commands: mpsc::Receiver<Command>,
    output: &Output,
) -> Result<()> {
    let routes = Routes::default();
    let handle = connect(host, None, &known, Login::Terminal(output, &routes)).await?;
    let channel = handle.channel_open_session().await?;
    channel
        .request_pty(true, "xterm-256color", cols.into(), rows.into(), 0, 0, &[])
        .await?;
    channel.request_shell(true).await?;
    let handle = Arc::new(handle);
    let mut forwards = Forwards::new(routes);
    for rule in initial_forwards {
        forwards.add(&handle, rule).await?;
    }
    output.send(Event::Rules(forwards.list(), None)).await?;
    crate::diagnostics::event("ssh.terminal.ready");
    pump(channel, handle, forwards, commands, output).await
}

async fn pump(
    channel: russh::Channel<client::Msg>,
    handle: Arc<RemoteHandle>,
    mut forwards: Forwards,
    mut commands: mpsc::Receiver<Command>,
    output: &Output,
) -> Result<()> {
    let (mut reader, writer) = channel.split();
    let read = async {
        loop {
            match reader.wait().await {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    output.send(Event::Data(data)).await?;
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) => {
                    crate::diagnostics::event("ssh.terminal.closed");
                    return Ok(());
                }
                None => {
                    crate::diagnostics::event("ssh.disconnected");
                    return Ok(());
                }
                Some(ChannelMsg::Failure) => {
                    crate::diagnostics::event("ssh.terminal.rejected");
                    return Err(tr("SSH server rejected the terminal request.").into());
                }
                _ => {}
            }
        }
    };
    let write = async {
        while let Some(command) = commands.recv().await {
            // Wake even a minimized UI to retry pending VT replies and
            // resizes as soon as the full queue has a free slot.
            if commands.capacity() == 1 {
                output.wake.wake();
            }
            let result = match command {
                Command::Input(data) => {
                    writer.data_bytes(data).await?;
                    continue;
                }
                Command::Resize(cols, rows) => {
                    writer.window_change(cols.into(), rows.into(), 0, 0).await?;
                    continue;
                }
                Command::Add(rule) => forwards.add(&handle, rule).await,
                Command::Remove(rule) => forwards.remove(&handle, &rule).await,
            };
            let error = result.err().map(|e| e.to_string());
            output.send(Event::Rules(forwards.list(), error)).await?;
        }
        Ok(())
    };

    // Race the two loops, not individual writes: a paste can span many SSH
    // windows. Keep draining output without cancelling or replaying its prefix.
    tokio::select! {
        result = read => result,
        result = write => result,
    }
}

#[cfg(test)]
mod tests;

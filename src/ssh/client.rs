// SPDX-License-Identifier: GPL-3.0-or-later
//! One cancellable runtime per embedded connection. No command, credential,
//! socket or worker survives dropping its tab. This path never enters ReConsole.
use super::{
    Forward, Host,
    forward::{Forwards, Routes},
};
use crate::i18n::tr;
use bytes::Bytes;
use cpui::Waker;
use russh::{
    ChannelMsg, client,
    keys::{self, PrivateKeyWithHashAlg, known_hosts, ssh_key},
};
use std::{io, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    time::timeout,
};
use zeroize::Zeroizing;

const TIMEOUT: Duration = Duration::from_secs(15);
pub(super) type Result<T, E = Box<dyn std::error::Error + Send + Sync>> = std::result::Result<T, E>;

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

#[derive(Clone)]
struct Output {
    tx: mpsc::Sender<Event>,
    wake: Waker,
}
impl Output {
    async fn send(&self, event: Event) -> Result<()> {
        self.tx
            .send(event)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        self.wake.wake();
        Ok(())
    }
    async fn ask(&self, kind: Prompt) -> Result<Zeroizing<String>> {
        let (reply, answer) = oneshot::channel();
        self.send(Event::Ask(Question {
            kind,
            answer: Zeroizing::default(),
            reply,
        }))
        .await?;
        Ok(answer.await?)
    }
}

pub struct Connection {
    commands: mpsc::Sender<Command>,
    events: mpsc::Receiver<Event>,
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
        std::thread::Builder::new().name("TerraTerm russh".into()).spawn(move || {
            runtime.block_on(async move {
                let output = Output {tx,wake};
                tokio::select! {
                    _ = stopped => {},
                    result = run(&host,forwards,known,cols,rows,input,&output) => {
                        let _ = output.send(Event::Closed(result.err().map(|e| e.to_string()))).await;
                    }
                }
            });
        })?;
        Ok(Self {
            commands,
            events,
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

    pub fn drain(&mut self, mut feed: impl FnMut(&[u8])) -> io::Result<(usize, bool)> {
        let mut n = 0;
        for _ in 0..64 {
            match self.events.try_recv() {
                Ok(Event::Data(data)) => {
                    feed(&data);
                    n += 1;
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
                    return Ok((n, true));
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
            }
        }
        Ok((n, false))
    }

    fn send(&self, command: Command) -> io::Result<()> {
        self.commands.try_send(command).map_err(|e| match e {
            mpsc::error::TrySendError::Closed(_) => io::ErrorKind::BrokenPipe.into(),
            mpsc::error::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
        })
    }
    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        if !self.ready {
            return Ok(());
        }
        self.send(Command::Input(Bytes::copy_from_slice(bytes)))
    }
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.send(Command::Resize(cols, rows))
    }
    pub fn change(&mut self, rule: Forward, add: bool) -> io::Result<()> {
        rule.validate()?;
        if !self.ready || self.busy {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.send(if add {
            Command::Add(rule)
        } else {
            Command::Remove(rule)
        })?;
        self.busy = true;
        self.error = None;
        Ok(())
    }
}

pub(super) struct Handler {
    hostname: String,
    port: u16,
    known: PathBuf,
    output: Output,
    routes: Routes,
}

impl client::Handler for Handler {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        offered: &keys::PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let key = offered.public_key();
        let check = || -> Result<Option<bool>> {
            if !self.known.try_exists()? {
                return Ok(None);
            }
            std::fs::File::open(&self.known)?;
            let list = known_hosts::known_host_keys_path(&self.hostname, self.port, &self.known)?;
            Ok((!list.is_empty()).then(|| list.iter().any(|(_, saved)| *saved == key)))
        };
        match check() {
            Ok(Some(true)) => return Ok(true),
            Ok(None) => {}
            _ => {
                let _ = self
                    .output
                    .send(Event::Closed(Some(
                        tr("SSH host key changed or cannot be verified. Connection refused.")
                            .into(),
                    )))
                    .await;
                return Ok(false);
            }
        }
        let fingerprint = format!(
            "{}  {}",
            key.algorithm(),
            key.fingerprint(ssh_key::HashAlg::Sha256)
        );
        if self.output.ask(Prompt::Trust(fingerprint)).await.is_err() {
            return Ok(false);
        }
        // Recheck after prompting: a different window may have pinned a key.
        let lock = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.known.with_extension("lock"))?;
        lock.lock()?;
        Ok(match check() {
            Ok(Some(matches)) => matches,
            Ok(None) => {
                known_hosts::learn_known_hosts_path(&self.hostname, self.port, &key, &self.known)
                    .is_ok()
            }
            Err(_) => false,
        })
    }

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
        self.routes.accept(channel, address, port, reply).await;
        Ok(())
    }
}

async fn authenticate(
    handle: &mut client::Handle<Handler>,
    host: &Host,
    output: &Output,
) -> Result<()> {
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
                    let secret = output.ask(Prompt::Passphrase(path.clone())).await?;
                    keys::load_secret_key(&path, Some(&secret))?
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
        let mut password = output.ask(Prompt::Password).await?;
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
                    let mut answer = output.ask(Prompt::Challenge(label)).await?;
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
    mut commands: mpsc::Receiver<Command>,
    output: &Output,
) -> Result<()> {
    let config = client::Config {
        keepalive_interval: Some(Duration::from_secs(15)),
        nodelay: true,
        ..Default::default()
    };
    let routes = Routes::default();
    let handler = Handler {
        hostname: host.hostname.clone(),
        port: host.port,
        known,
        output: output.clone(),
        routes: routes.clone(),
    };
    let tcp = timeout(
        TIMEOUT,
        TcpStream::connect((host.hostname.as_str(), host.port)),
    )
    .await??;
    tcp.set_nodelay(true)?;
    let mut handle = client::connect_stream(Arc::new(config), tcp, handler).await?;
    authenticate(&mut handle, host, output).await?;
    let mut channel = handle.channel_open_session().await?;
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
    loop {
        tokio::select! {
            cmd = commands.recv() => match cmd {
                None => break,
                Some(Command::Input(data)) => channel.data_bytes(data).await?,
                Some(Command::Resize(cols,rows)) => channel.window_change(cols.into(),rows.into(),0,0).await?,
                Some(op) => {
                    let result = match op {
                        Command::Add(rule) => forwards.add(&handle,rule).await,
                        Command::Remove(rule) => forwards.remove(&handle,&rule).await,
                        _ => unreachable!(),
                    };
                    output.send(Event::Rules(forwards.list(),result.err().map(|e|e.to_string()))).await?;
                }
            },
            event = channel.wait() => match event {
                Some(ChannelMsg::Data {data} | ChannelMsg::ExtendedData {data,..}) => output.send(Event::Data(data)).await?,
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => break,
                Some(ChannelMsg::Failure) => return Err(tr("SSH server rejected the terminal request.").into()),
                _ => {}
            }
        }
    }
    Ok(())
}

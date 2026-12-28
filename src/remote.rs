// SPDX-License-Identifier: GPL-3.0-or-later
//! ReConsole sessions over authenticated SSH. Dropping the UI handle cancels only
//! its bridge, never a sibling channel or the hosted terminal.
mod bridge;
pub mod catalog;
mod exec;
mod monitor;
pub(crate) mod pins;
mod pool;

pub use monitor::{Monitor, Recent, Row};
pub(crate) use pool::{Client, Pool, Prompt};

use crate::{i18n::tr, ssh::Host};
use bridge::Bridge;
use reconsole_protocol::{MAX_REQUEST, valid_name};
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::{
    io::AsyncReadExt,
    sync::{mpsc, oneshot},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub host: Host,
    pub jumps: Arc<[Host]>,
    pub service: String,
}

#[derive(Clone, Debug)]
pub enum Location {
    Shell(String),
    Serial(String),
}

#[derive(Clone, Debug)]
pub enum Launch {
    Attach {
        name: String,
        pid: u32,
    },
    Observe {
        name: String,
        pid: u32,
    },
    Replay(String),
    Profile {
        alias: String,
        location: Location,
        history_mib: u32,
    },
    Command {
        command: Vec<String>,
        cwd: String,
        history_mib: u32,
    },
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, tr(reason))
}

fn bad_reply() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        tr("Invalid ReConsole service reply"),
    )
}

fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

fn worker(task: impl Future<Output = ()> + Send + 'static) -> io::Result<oneshot::Sender<()>> {
    let runtime = runtime()?;
    let (cancel, stopped) = oneshot::channel();
    std::thread::Builder::new()
        .name("TerraTerm ReConsole bridge".into())
        .spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    biased;
                    _ = stopped => {},
                    _ = task => {},
                }
            });
        })?;
    Ok(cancel)
}

fn live_pid(session: &Value) -> io::Result<u32> {
    session["host"]["pid"]
        .as_u64()
        .and_then(|p| u32::try_from(p).ok())
        .filter(|p| *p != 0)
        .ok_or_else(bad_reply)
}

pub(crate) fn control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Snapshot text is untrusted plain text, not terminal output. Only our own
/// clearing sequence and CRLF line breaks may reach the VT parser as controls.
pub fn snapshot(text: &str) -> Vec<u8> {
    const CLEAR: &str = "\x1b[?25l\x1b[0m\x1b[H\x1b[2J";
    let mut screen = String::with_capacity(CLEAR.len() + text.len());
    screen.push_str(CLEAR);
    // Padding below the last visible cell must not push the output out of
    // a smaller viewer's viewport. The clearing sequence already blanks it.
    for c in text.trim_end_matches(['\r', '\n']).chars() {
        match c {
            '\n' => screen.push_str("\r\n"),
            c if !control(c) => screen.push(c),
            _ => {}
        }
    }
    screen.into_bytes()
}

enum Event {
    Started(String, u32),
    Ready,
    Data(Vec<u8>),
    Closed(io::Result<()>),
}

struct Output {
    tx: mpsc::Sender<Event>,
    client: Client,
}

impl Output {
    async fn send(&self, event: Event) -> io::Result<()> {
        self.tx
            .send(event)
            .await
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.client.wake.wake();
        Ok(())
    }
}

pub struct Connection {
    pub target: Target,
    pub name: Option<String>,
    pub pid: Option<u32>,
    pub read_only: bool,
    pub ready: bool,
    commands: Option<mpsc::Sender<Vec<u8>>>,
    events: mpsc::Receiver<Event>,
    _cancel: oneshot::Sender<()>,
}

impl Connection {
    pub fn open(
        target: Target,
        launch: Launch,
        cols: u16,
        rows: u16,
        client: &Client,
    ) -> io::Result<Self> {
        target.validate()?;
        let read_only = matches!(launch, Launch::Observe { .. });
        if !read_only && !reconsole::valid_grid(cols, rows) {
            return Err(invalid("Invalid terminal size"));
        }
        let (name, pid) = match &launch {
            Launch::Attach { name, pid } | Launch::Observe { name, pid }
                if valid_name(name) && *pid != 0 =>
            {
                (Some(name.clone()), Some(*pid))
            }
            Launch::Replay(id) if valid_name(id) => (None, None),
            Launch::Profile { .. } | Launch::Command { .. } => (None, None),
            _ => return Err(invalid("Invalid ReConsole session or launch ID")),
        };
        let (commands, input) = if read_only {
            (None, None)
        } else {
            let (tx, rx) = mpsc::channel(64);
            (Some(tx), Some(rx))
        };
        // Observer frames are entire screens; do not queue a history of them.
        let (tx, events) = mpsc::channel(if read_only { 1 } else { 64 });
        let mut destination = target.clone();
        destination.service.make_ascii_lowercase();
        let client = client.clone();
        let cancel = worker(async move {
            let output = Output { tx, client };
            let result = run(&destination, launch, cols, rows, input, &output).await;
            let _ = output.send(Event::Closed(result)).await;
        })?;
        Ok(Self {
            target,
            name,
            pid,
            read_only,
            ready: false,
            commands,
            events,
            _cancel: cancel,
        })
    }

    pub fn drain(&mut self, mut feed: impl FnMut(&[u8])) -> io::Result<(usize, bool)> {
        let mut n = 0;
        for _ in 0..64 {
            match self.events.try_recv() {
                Ok(Event::Started(name, pid)) => {
                    self.name = Some(name);
                    self.pid = Some(pid);
                }
                Ok(Event::Ready) => {
                    self.ready = true;
                    if self.read_only {
                        crate::diagnostics::event("remote.observing");
                    } else {
                        crate::diagnostics::event("remote.attached");
                    }
                }
                Ok(Event::Data(data)) => {
                    feed(&data);
                    n += 1;
                }
                Ok(Event::Closed(result)) => {
                    match &result {
                        Ok(()) => crate::diagnostics::event("remote.session.closed"),
                        Err(error) if self.read_only => {
                            crate::diagnostics::error("remote.observe.failed", error.kind())
                        }
                        Err(error) if self.ready => {
                            crate::diagnostics::error("remote.stream.failed", error.kind())
                        }
                        Err(error) if self.name.is_none() => {
                            crate::diagnostics::error("remote.start.failed", error.kind())
                        }
                        Err(error) => {
                            crate::diagnostics::error("remote.attach.failed", error.kind())
                        }
                    }
                    self.ready = false;
                    return result.map(|_| (n, true));
                }
                Err(mpsc::error::TryRecvError::Disconnected) => return Ok((n, true)),
                Err(mpsc::error::TryRecvError::Empty) => break,
            }
        }
        Ok((n, false))
    }

    fn writer(&self) -> io::Result<&mpsc::Sender<Vec<u8>>> {
        self.commands
            .as_ref()
            .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
    }

    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        queue_input(self.writer()?, bytes)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let writer = self.writer()?;
        if !reconsole::valid_grid(cols, rows) {
            return Err(invalid("Invalid terminal size"));
        }
        let permit = writer.try_reserve().map_err(queue_error)?;
        let [cl, ch] = cols.to_le_bytes();
        let [rl, rh] = rows.to_le_bytes();
        let mut frame = Vec::with_capacity(9);
        reconsole_protocol::write_frame(&mut frame, &[1, cl, ch, rl, rh])?;
        permit.send(frame);
        Ok(())
    }
}

fn queue_error(error: mpsc::error::TrySendError<()>) -> io::Error {
    match error {
        mpsc::error::TrySendError::Closed(_) => io::ErrorKind::BrokenPipe.into(),
        mpsc::error::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
    }
}

fn queue_input(tx: &mpsc::Sender<Vec<u8>>, bytes: &[u8]) -> io::Result<()> {
    const CHUNK: usize = MAX_REQUEST - 1;
    if bytes.is_empty() {
        return Ok(());
    }
    // Reserve the entire paste before sending its first frame. Backpressure
    // must not turn a failed paste into a partial command on the remote host.
    let permits = tx
        .try_reserve_many(bytes.len().div_ceil(CHUNK))
        .map_err(queue_error)?;
    for (part, permit) in bytes.chunks(CHUNK).zip(permits) {
        let mut frame = Vec::with_capacity(5 + part.len());
        frame.extend_from_slice(&(1 + part.len() as u32).to_le_bytes());
        frame.push(0);
        frame.extend_from_slice(part);
        permit.send(frame);
    }
    Ok(())
}

fn started(session: &Value) -> io::Result<(&str, u32)> {
    let name = session["name"]
        .as_str()
        .filter(|n| valid_name(n))
        .ok_or_else(bad_reply)?;
    if !matches!(session["status"].as_str(), Some("attached" | "detached")) {
        return Err(io::Error::new(
            io::ErrorKind::NotConnected,
            tr("The new session is not running"),
        ));
    }
    Ok((name, live_pid(session)?))
}

fn start_request(launch: Launch) -> Value {
    match launch {
        Launch::Replay(id) => json!({"op":"recent.start","id":id}),
        Launch::Profile {
            alias,
            location,
            history_mib,
        } => {
            let mut request =
                json!({"op":"profile.start","alias":alias,"history":format!("{history_mib}MiB")});
            match location {
                Location::Shell(cwd) => request["cwd"] = cwd.into(),
                Location::Serial(port) => request["port"] = port.into(),
            }
            request
        }
        Launch::Command {
            command,
            cwd,
            history_mib,
        } => json!({
            "op":"start","command":command,"cwd":cwd,"history":format!("{history_mib}MiB")
        }),
        Launch::Attach { .. } | Launch::Observe { .. } => unreachable!(),
    }
}

async fn run(
    target: &Target,
    launch: Launch,
    cols: u16,
    rows: u16,
    input: Option<mpsc::Receiver<Vec<u8>>>,
    output: &Output,
) -> io::Result<()> {
    let (name, pid) = match launch {
        Launch::Attach { name, pid } | Launch::Observe { name, pid } => (name, pid),
        create => {
            let session = Bridge::call(&output.client, target, start_request(create)).await?;
            let (name, pid) = started(&session)?;
            output.send(Event::Started(name.into(), pid)).await?;
            (name.to_owned(), pid)
        }
    };
    let Some(mut input) = input else {
        let request = json!({"op":"observe", "name":name, "pid":pid});
        let mut bridge = Bridge::stream(&output.client, target, request).await?;
        output.send(Event::Ready).await?;
        loop {
            let frame = bridge.event().await?;
            let text = frame["text"].as_str().ok_or_else(bad_reply)?;
            output.send(Event::Data(snapshot(text))).await?;
        }
    };
    // A pre-dashboard manager could silently ignore a PID on ordinary attach.
    let request = json!({"op":"attach_for", "name":name, "pid":pid, "cols":cols, "rows":rows});
    let mut bridge = Bridge::stream(&output.client, target, request).await?;
    output.send(Event::Ready).await?;
    // Raw VT can flow even while the channel's send window blocks a large paste.
    tokio::select! {
        result = async {
            while let Some(frame) = input.recv().await {
                bridge.io.input.data_bytes(frame).await.map_err(|_|bridge::disconnected())?;
            }
            Ok(())
        } => return result,
        result = async {
            loop {
                let mut data = Vec::with_capacity(16384);
                if bridge.io.output.read_buf(&mut data).await? == 0 {
                    break Ok::<_, io::Error>(());
                }
                output.send(Event::Data(data)).await?;
            }
        } => result?,
    }
    bridge.finish().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use reconsole_protocol::{Input, read_frame};

    #[test]
    fn snapshots_cannot_emit_terminal_commands_or_scroll_on_the_final_line_break() {
        let screen = snapshot("a\r\n\x1b]52;c;data\x07\u{9b}2J\u{202e}文\n\n\n");
        assert_eq!(
            screen,
            "\x1b[?25l\x1b[0m\x1b[H\x1b[2Ja\r\n]52;c;data2J文".as_bytes()
        );
    }

    #[test]
    fn large_paste_is_atomic_and_never_encodes_detach() {
        let (tx, mut rx) = mpsc::channel(2);
        let data = vec![0x1d; MAX_REQUEST];
        queue_input(&tx, b"").unwrap();
        queue_input(&tx, b"x").unwrap();
        assert_eq!(
            queue_input(&tx, &data).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        rx.try_recv().unwrap();
        queue_input(&tx, &data).unwrap();
        for part in data.chunks(MAX_REQUEST - 1) {
            let frame = rx.try_recv().unwrap();
            let payload = read_frame(&mut &frame[..], MAX_REQUEST).unwrap();
            assert_eq!(Input::decode(&payload).unwrap(), Input::Bytes(part));
        }
    }

    #[test]
    fn replay_requires_a_live_process_not_just_a_registration() {
        for pid in [0, u32::MAX as u64 + 1] {
            assert!(started(&json!({"name":"a","status":"detached","host":{"pid":pid}})).is_err());
        }
        assert!(started(&json!({"name":"a","status":"exited"})).is_err());
    }
}

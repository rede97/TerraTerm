// SPDX-License-Identifier: GPL-3.0-or-later
//! ReConsole sessions over authenticated SSH. Dropping the UI handle cancels only
//! its bridge, never a sibling channel or the hosted terminal.
mod bridge;
pub mod catalog;
mod download;
mod exec;
mod monitor;
pub(crate) mod pins;
mod pool;
pub(crate) mod status;

pub use monitor::{Monitor, Recent, RecentKind, Row};
pub(crate) use pool::{Client, Pool, Prompt};

use crate::{
    i18n::tr,
    pages::{Pages, Server},
    shared::{Batch, Frame, OutputWake, Stream},
    ssh::Host,
};
use bridge::Bridge;
use reconsole::{Capabilities, OutputDecoder};
use reconsole_protocol::{MAX_REQUEST, valid_name};
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Compression {
    Off,
    #[default]
    Auto,
    On,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub host: Host,
    pub jumps: Arc<[Host]>,
    pub service: String,
    pub compression: Compression,
}

// A transport preference is not a different session, login or SSH route.
impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host && self.jumps == other.jumps && self.service == other.service
    }
}

#[derive(Clone, Debug)]
pub enum Location {
    Shell(String),
    Serial(String),
}

#[derive(Clone, Debug)]
pub enum Launch {
    Attach { name: String, pid: u32 },
    Observe { name: String, pid: u32 },
    Replay(String),
    Profile { alias: String, location: Location },
    Command { command: Vec<String>, cwd: String },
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

fn spawn(task: impl Future<Output = ()> + Send + 'static) -> io::Result<()> {
    let runtime = runtime()?;
    std::thread::Builder::new()
        .name("TerraTerm ReConsole bridge".into())
        .spawn(move || runtime.block_on(task))?;
    Ok(())
}

fn worker(task: impl Future<Output = ()> + Send + 'static) -> io::Result<oneshot::Sender<()>> {
    let (cancel, stopped) = oneshot::channel();
    spawn(async move {
        tokio::select! {
            biased;
            _ = stopped => {},
            _ = task => {},
        }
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
    Ready(Option<Box<Stream>>),
    Data(Vec<u8>),
    Closed(io::Result<()>),
}

fn attached(caps: &Capabilities) -> (Event, Option<Server>) {
    let (pages, server) = caps.session_id().map(|_| Pages::channel()).unzip();
    let stream = Stream {
        decoder: OutputDecoder::new(caps),
        pages,
    };
    (Event::Ready(Some(Box::new(stream))), server)
}

struct Output {
    tx: mpsc::Sender<Event>,
    pending: Arc<OutputWake>,
    client: Client,
}

impl Output {
    async fn send(&self, event: Event) -> io::Result<()> {
        self.tx
            .send(event)
            .await
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.pending.notify(&self.client.wake);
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
    pending: Arc<OutputWake>,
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
        let pending = Arc::new(OutputWake::default());
        let output = Output {
            tx,
            pending: pending.clone(),
            client: client.clone(),
        };
        spawn(async move {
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
            pending,
        })
    }

    pub(crate) fn drain(
        &mut self,
        mut feed: impl FnMut(Frame<'_>) -> io::Result<()>,
    ) -> io::Result<Batch> {
        self.pending.take();
        let mut batch = Batch::default();
        for _ in 0..64 {
            match self.events.try_recv() {
                Ok(Event::Started(name, pid)) => {
                    self.name = Some(name);
                    self.pid = Some(pid);
                }
                Ok(Event::Ready(stream)) => {
                    if let Some(stream) = stream {
                        feed(Frame::Attached(stream))?;
                    }
                    self.ready = true;
                    if self.read_only {
                        crate::diagnostics::event("remote.observing");
                    } else {
                        crate::diagnostics::event("remote.attached");
                    }
                }
                Ok(Event::Data(data)) => {
                    feed(Frame::Bytes(&data))?;
                    if batch.received(data.len()) {
                        break;
                    }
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
                    batch.closed = true;
                    return result.map(|_| batch);
                }
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    batch.closed = true;
                    return Ok(batch);
                }
                Err(mpsc::error::TryRecvError::Empty) => return Ok(batch),
            }
        }
        batch.more = !self.events.is_empty();
        Ok(batch)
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

pub(crate) const INPUT_CHUNK: usize = MAX_REQUEST - 1;

fn queue_input(tx: &mpsc::Sender<Vec<u8>>, bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    // Reserve the entire paste before sending its first frame. Backpressure
    // must not turn a failed paste into a partial command on the remote host.
    let permits = tx
        .try_reserve_many(bytes.len().div_ceil(INPUT_CHUNK))
        .map_err(queue_error)?;
    for (part, permit) in bytes.chunks(INPUT_CHUNK).zip(permits) {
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
        Launch::Profile { alias, location } => {
            let mut request = json!({
                "op":"profile.start","alias":alias,"history_default":true,"history":"0MiB"
            });
            match location {
                Location::Shell(cwd) => request["cwd"] = cwd.into(),
                Location::Serial(port) => request["port"] = port.into(),
            }
            request
        }
        Launch::Command { command, cwd } => json!({
            "op":"start","command":command,"cwd":cwd,"history_default":true,"history":"0MiB"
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
    let connect = async {
        let (name, pid) = match launch {
            Launch::Attach { name, pid } | Launch::Observe { name, pid } => (name, pid),
            create => {
                let session = Bridge::call(&output.client, target, start_request(create)).await?;
                let (name, pid) = started(&session)?;
                output.send(Event::Started(name.into(), pid)).await?;
                (name.to_owned(), pid)
            }
        };
        let Some(input) = input else {
            let request = json!({"op":"observe", "name":name, "pid":pid});
            let (mut bridge, _) = Bridge::stream(&output.client, target, request).await?;
            output.send(Event::Ready(None)).await?;
            loop {
                let frame = bridge.event().await?;
                let text = frame["text"].as_str().ok_or_else(bad_reply)?;
                output.send(Event::Data(snapshot(text))).await?;
            }
        };
        let (bridge, caps) = Bridge::attach(&output.client, target, &name, pid, cols, rows).await?;
        Ok::<_, io::Error>((name, pid, bridge, caps, input))
    };
    // Pending launches and read-only subscriptions never send an input frame.
    let (name, pid, mut bridge, caps, input) = tokio::select! {
        biased;
        _ = output.tx.closed() => return Ok(()),
        result = connect => result?,
    };
    let (ready, server) = attached(&caps);
    // If the view vanished during attach, we still own a seat to release.
    let _ = output.send(ready).await;
    // Page requests are independent of the input pump. Dropping the page
    // consumer must not interrupt a partially written paste or the detach frame.
    let pages = async {
        let mut server = server?;
        let session_id = caps.session_id()?;
        while let Some(request) = server.next().await {
            let page =
                Bridge::history_page(&output.client, target, &name, pid, session_id, request).await;
            if !server.reply(page) {
                break;
            }
            output.client.wake.wake();
        }
        Some(())
    };
    let mut relay = std::pin::pin!(async {
        {
            let mut stream = std::pin::pin!(control_seat(&mut bridge, input, output));
            tokio::select! {
                result = &mut stream => result?,
                _ = pages => stream.await?,
            }
        }
        bridge.finish().await
    });
    tokio::select! {
        result = &mut relay => result,
        _ = output.tx.closed() => {
            // Do not hold a pooled login indefinitely for a stalled peer.
            tokio::time::timeout(std::time::Duration::from_secs(2), relay).await.map_err(bridge::timed_out)?
        }
    }
}

async fn control_seat(
    bridge: &mut Bridge,
    mut input: mpsc::Receiver<Vec<u8>>,
    output: &Output,
) -> io::Result<()> {
    let compressed = bridge.terminal_zstd();
    tokio::select! {
        result = async {
            while let Some(frame) = input.recv().await {
                if input.is_closed() { break; }
                // Retry blocked replies and resize even in a minimized window.
                if input.capacity() == 1 {
                    output.client.wake.wake();
                }
                bridge.io.input.data_bytes(frame).await.map_err(|_|bridge::disconnected())?;
            }
            // ReConsole detach is an empty length-prefixed frame, not SSH EOF.
            bridge.io.input.data_bytes(bytes::Bytes::from_static(&[0; 4])).await.map_err(|_|bridge::disconnected())
        } => result,
        result = async {
            let mut download = download::Download::new(&mut bridge.io.output, compressed).await?;
            while let Some(data) = download.next().await? {
                // Keep draining the peer until the writer releases the seat.
                if !output.tx.is_closed() {
                    let _ = output.send(Event::Data(data)).await;
                }
            }
            Ok(())
        } => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        settings::Settings,
        shared,
        terminal::Terminal,
        ui::pane::{Pane, render::Layout},
    };
    use cpui::{App, Context, Offscreen, Rect, Ui};
    use reconsole::{Activity, ActivityKind, Boundary, HistoryLine, HistoryPage, Output as Record};
    use reconsole_protocol::{Input, read_frame};
    use winc_pty::protocol::Size;

    const INITIAL_SIZE: Size = Size {
        cols: 8,
        rows: 2,
        width: 80,
        height: 32,
    };

    fn participant(
        scrollback_rows: u32,
    ) -> (Terminal, mpsc::Sender<Event>, mpsc::Receiver<Vec<u8>>) {
        participant_mode(scrollback_rows, false)
    }

    fn participant_mode(
        scrollback_rows: u32,
        read_only: bool,
    ) -> (Terminal, mpsc::Sender<Event>, mpsc::Receiver<Vec<u8>>) {
        let (tx, events) = mpsc::channel(64);
        let (commands, input) = mpsc::channel(1);
        let connection = Connection {
            target: Target {
                host: Host::default(),
                jumps: Default::default(),
                service: "desktop".into(),
                compression: Compression::Auto,
            },
            name: Some("shell".into()),
            pid: Some(123),
            read_only,
            ready: false,
            commands: Some(commands),
            events,
            pending: Default::default(),
        };
        let terminal = Terminal::participant(
            shared::Connection::Remote(connection),
            INITIAL_SIZE,
            scrollback_rows,
        );
        (terminal, tx, input)
    }

    struct Window {
        pane: Pane,
        settings: Settings,
        interactive: bool,
    }

    impl App for Window {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let layout = Layout::new(ui, Rect::new(0., 40., 640., 300.), &self.settings);
            ui.column().fill().gap(0.).children(|ui| {
                ui.column().h(40.).children(|_| {});
                ui.column().fill().children(|ui| {
                    self.pane
                        .ui(
                            ui,
                            layout,
                            &self.settings,
                            true,
                            self.interactive,
                            &mut String::new(),
                        )
                        .unwrap();
                });
            });
        }
        fn paint(&mut self, tag: u32, frame: &mut cpui::Frame<'_>, rect: Rect) {
            if tag == self.pane.id() {
                self.pane.paint(frame, rect);
            }
        }
    }

    fn payload(input: &mut mpsc::Receiver<Vec<u8>>) -> Vec<u8> {
        read_frame(&mut &input.try_recv().unwrap()[..], MAX_REQUEST).unwrap()
    }

    #[test]
    fn refused_paste_keeps_the_pane_interactive_without_replaying_input() {
        let (mut terminal, tx, mut input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        tx.try_send(Event::Data(b"\x1b[?2004h".to_vec())).unwrap();
        terminal.update().unwrap();
        let mut app = Window {
            pane: Pane::new(terminal, INITIAL_SIZE),
            settings: Settings::default(),
            interactive: true,
        };
        let mut ctx = Context::new(app.settings.skin.ui());
        let mut surface = Offscreen::new(640., 340., 1.).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut app);
            let _ = input.try_recv();
        }

        // Only one slot: too large even on an empty queue, then temporarily full.
        ctx.input.text = "x".repeat(INPUT_CHUNK);
        ctx.input.text.push('\n');
        ctx.frame(&mut surface, &mut app);
        assert!(input.try_recv().is_err());
        ctx.input.text.push('a');
        ctx.frame(&mut surface, &mut app);
        ctx.input.text.push_str("refused\n");
        ctx.frame(&mut surface, &mut app);
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"a")
        );
        ctx.input.text.push_str("ok\n");
        ctx.frame(&mut surface, &mut app);
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"\x1b[200~ok\n\x1b[201~")
        );
    }

    #[test]
    fn ime_focus_and_key_bursts_reach_only_the_focused_session_in_order() {
        use cpui::{Key, Shortcut};
        let (mut terminal, tx, mut input) = participant(32);
        tx.try_send(Event::Ready(None)).unwrap();
        terminal.update().unwrap();
        let mut app = Window {
            pane: Pane::new(terminal, INITIAL_SIZE),
            settings: Settings::default(),
            interactive: true,
        };
        let mut ctx = Context::new(app.settings.skin.ui());
        let mut surface = Offscreen::new(640., 340., 1.).unwrap();
        ctx.frame(&mut surface, &mut app);
        let _ = input.try_recv(); // initial resize
        tx.try_send(Event::Data(b"\x1b[?1004hready".to_vec()))
            .unwrap();
        app.pane.update().unwrap();
        ctx.input.preedit = "nihao".into();
        ctx.input.push_shortcut(Shortcut::new(Key::Left));
        ctx.frame(&mut surface, &mut app);
        assert!(input.try_recv().is_err());

        ctx.set_window_focused(false);
        ctx.input.preedit.clear();
        ctx.input.text.push_str("ignored");
        ctx.frame(&mut surface, &mut app);
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"\x1b[O")
        );
        ctx.input.push_shortcut(Shortcut::new(Key::F7));
        ctx.frame(&mut surface, &mut app);
        assert!(input.try_recv().is_err());

        ctx.set_window_focused(true);
        ctx.frame(&mut surface, &mut app);
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"\x1b[I")
        );
        ctx.input.text.push_str("你好");
        ctx.frame(&mut surface, &mut app);
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes("你好".as_bytes())
        );
        for i in 0..8 {
            tx.try_send(Event::Data(format!("\rprogress {i}").into_bytes()))
                .unwrap();
            app.pane.update().unwrap();
            for _ in 0..16 {
                ctx.input.push_shortcut(Shortcut::new(Key::F7));
            }
            ctx.frame(&mut surface, &mut app);
            assert_eq!(
                Input::decode(&payload(&mut input)).unwrap(),
                Input::Bytes(&b"\x1b[18~".repeat(16))
            );
        }
        ctx.frame(&mut surface, &mut app);
        assert!(input.try_recv().is_err());
    }

    #[test]
    fn typing_without_echo_redraws_only_the_input_row_and_keeps_pixels_intact() {
        let (mut terminal, tx, mut input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        terminal.update().unwrap();
        let mut app = Window {
            pane: Pane::new(terminal, INITIAL_SIZE),
            settings: Settings::default(),
            interactive: true,
        };
        let mut ctx = Context::new(app.settings.skin.ui());
        let mut surface = Offscreen::new(640., 340., 1.5).unwrap().with_buffers(3);
        ctx.frame(&mut surface, &mut app);
        let _ = input.try_recv(); // initial grid
        for cursor in ["\x1b[?25h", "\x1b[?25l"] {
            let text = format!("{cursor}\x1b[2J\x1b[4;1H\x1b[44m中文 e\u{301}\x1b[m $ ");
            tx.try_send(Event::Data(text.into_bytes())).unwrap();
            app.pane.update().unwrap();
            ctx.frame(&mut surface, &mut app);
            let before = surface.snapshot().pixels.clone();
            for key in ['a', '界', 'c', 'd'] {
                ctx.input.text.push(key);
                let frame = ctx.frame(&mut surface, &mut app);
                assert!(
                    frame.damaged > 0. && frame.damaged < 640. * 40.,
                    "{}",
                    frame.damaged
                );
                assert_eq!(
                    Input::decode(&payload(&mut input)).unwrap(),
                    Input::Bytes(key.to_string().as_bytes())
                );
                assert!(input.try_recv().is_err());
                assert!(
                    surface.snapshot().pixels == before,
                    "local echo or stale buffer"
                );
            }
            assert_eq!(ctx.frame(&mut surface, &mut app).damaged, 0.);
            tx.try_send(Event::Data(b"\r\nacknowledged".to_vec()))
                .unwrap();
            app.pane.update().unwrap();
            ctx.frame(&mut surface, &mut app);
            let after = surface.snapshot().pixels.clone();
            assert!(after != before);
            surface.invalidate();
            ctx.frame(&mut surface, &mut app);
            assert!(surface.snapshot().pixels == after);
        }
    }

    #[test]
    fn backlogged_pane_requests_another_turn_without_waiting_for_a_new_packet() {
        let (mut terminal, tx, _input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        // Split a UTF-8 glyph at the batch boundary: yielding must neither
        // drop bytes nor reset the decoder. The sender will not wake us again.
        let mut head = vec![0; Batch::LIMIT];
        head[Batch::LIMIT - 1] = 0xe7;
        tx.try_send(Event::Data(head)).unwrap();
        tx.try_send(Event::Data(vec![0x95, 0x8c, b'!'])).unwrap();
        assert_eq!(terminal.update().unwrap(), Some(std::time::Duration::ZERO));
        assert_eq!(terminal.screen.line(0).text, "");
        assert_eq!(terminal.update().unwrap(), None);
        assert_eq!(terminal.screen.line(0).text, "界!");
    }

    #[test]
    fn stalled_input_preserves_vt_replies_and_only_the_latest_grid() {
        let (mut terminal, tx, mut input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        terminal.update().unwrap();
        terminal.input(&mut b"first".to_vec()).unwrap();
        let mid = Size {
            cols: 11,
            ..INITIAL_SIZE
        };
        let last = Size {
            cols: 12,
            ..INITIAL_SIZE
        };
        terminal.resize(mid, INITIAL_SIZE).unwrap();
        tx.try_send(Event::Data(b"hi\x1b[6n".to_vec())).unwrap();
        terminal.update().unwrap();
        terminal.resize(last, mid).unwrap();
        assert_eq!(terminal.screen.line(0).text, "hi");
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"first")
        );
        // A later keystroke cannot jump ahead of an unsent reply.
        assert_eq!(
            terminal.input(&mut b"x".to_vec()).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        terminal.update().unwrap();
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Bytes(b"\x1b[1;3R")
        );
        terminal.update().unwrap();
        assert_eq!(
            Input::decode(&payload(&mut input)).unwrap(),
            Input::Resize(12, 2)
        );
        terminal.update().unwrap();
        assert!(input.try_recv().is_err());
        drop(input);
        assert_eq!(
            terminal.input(&mut b"x".to_vec()).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn replies_larger_than_the_queue_resume_at_the_first_unsent_byte() {
        let (mut terminal, tx, mut input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        let count = INPUT_CHUNK / 6 + 1;
        tx.try_send(Event::Data(b"\x1b[6n".repeat(count))).unwrap();
        terminal.update().unwrap();
        let first = payload(&mut input);
        terminal.update().unwrap();
        let second = payload(&mut input);
        assert_eq!(
            [&first[1..], &second[1..]].concat(),
            b"\x1b[1;1R".repeat(count)
        );
        terminal.update().unwrap();
        assert!(input.try_recv().is_err());
    }

    #[test]
    fn a_file_drop_targets_only_the_unobstructed_writable_pane() {
        for read_only in [false, true] {
            let (mut terminal, tx, mut input) = participant_mode(0, read_only);
            let settings = Settings::default();
            let mut ctx = Context::new(settings.skin.ui());
            let mut surface = Offscreen::new(640., 340., 1.).unwrap();
            tx.try_send(Event::Ready(None)).unwrap();
            tx.try_send(Event::Data(b"\x1b[?2004h".to_vec())).unwrap();
            terminal.update().unwrap();
            let mut app = Window {
                pane: Pane::new(terminal, INITIAL_SIZE),
                settings,
                interactive: true,
            };
            for _ in 0..3 {
                ctx.frame(&mut surface, &mut app);
                let _ = input.try_recv(); // initial grid
            }
            // Explorer, not the terminal, may still own keyboard focus.
            ctx.set_window_focused(false);
            ctx.input.pointer = Some((150., 110.));
            ctx.frame(&mut surface, &mut app);
            let before = surface.snapshot().pixels.clone();
            ctx.input.file_hover = true;
            ctx.frame(&mut surface, &mut app);
            let hover = &surface.snapshot().pixels;
            assert_eq!(before[..40 * 640], hover[..40 * 640]);
            assert_eq!(
                before[160 * 640..220 * 640] != hover[160 * 640..220 * 640],
                !read_only
            );
            ctx.input.file_hover = false;
            for (interactive, y, accepted) in
                [(true, 10., false), (false, 110., false), (true, 110., true)]
            {
                app.interactive = interactive;
                ctx.input.pointer = Some((150., y));
                ctx.input.dropped = vec![r"C:\folder name\报告.txt".into(), r"D:\test".into()];
                ctx.frame(&mut surface, &mut app);
                if accepted && !read_only {
                    let sent = input.try_recv().unwrap();
                    let data = read_frame(&mut &sent[..], MAX_REQUEST).unwrap();
                    assert_eq!(
                        Input::decode(&data).unwrap(),
                        Input::Bytes(
                            "\x1b[200~\"C:\\folder name\\报告.txt\" D:\\test\x1b[201~".as_bytes()
                        )
                    );
                }
                ctx.frame(&mut surface, &mut app);
                assert!(input.try_recv().is_err(), "unexpected or repeated input");
            }
        }
    }

    #[test]
    fn raw_and_activity_only_first_reads_use_the_configured_fallback() {
        for (activity, rows) in [(false, 2), (true, 3), (true, 0)] {
            let (mut terminal, tx, _input) = participant(rows);
            let data = b"0\r\n1\r\n2\r\n3\r\n4\r\n5";
            let mut bytes = Vec::new();
            let caps = if activity {
                let done = Activity {
                    kind: ActivityKind::Success,
                    value: 0,
                };
                Record::Activity(done, true)
                    .append_frame(&mut bytes)
                    .unwrap();
                Record::Bytes(data).append_frame(&mut bytes).unwrap();
                Capabilities::negotiate(&json!({"activity":1})).unwrap()
            } else {
                bytes.extend_from_slice(data);
                Capabilities::default()
            };
            let (ack, server) = attached(&caps);
            assert!(server.is_none());
            tx.try_send(ack).unwrap();
            tx.try_send(Event::Data(bytes)).unwrap();
            terminal.update().unwrap();
            assert_eq!(terminal.activity.kind == ActivityKind::Success, activity);
            assert!(!terminal.notify);
            assert_eq!(terminal.screen.line(1).text, "5");
            terminal.screen.scroll(i32::MAX);
            assert_eq!(terminal.screen.offset, rows as usize);
            assert_eq!(terminal.screen.line(0).text, (4 - rows).to_string());
        }
    }

    #[tokio::test]
    async fn remote_updates_publish_only_on_commit_and_page_without_duplicate_rows() {
        let caps = Capabilities::negotiate(&json!({
            "scrollback":{"version":1,"session_id":"0123456789abcdef0123456789abcdef"},
            "activity":1
        }))
        .unwrap();
        let mark = Boundary {
            generation: 3,
            sequence: 8,
            first: 300,
            next: 500,
        };
        for history in ["previous", "restored"] {
            let (mut terminal, tx, mut input) = participant(10_000);
            let (ack, server) = attached(&caps);
            let mut server = server.unwrap();
            let mut bytes = Vec::new();
            Record::Bytes(b"past\r\none\r\ntwo\x1b[6n")
                .append_frame(&mut bytes)
                .unwrap();
            Record::Commit(mark).append_frame(&mut bytes).unwrap();
            let tail = bytes.split_off(bytes.len() - 1);
            tx.try_send(ack).unwrap();
            tx.try_send(Event::Data(bytes)).unwrap();
            terminal.update().unwrap();
            assert_eq!(terminal.screen.range(), 0..2);
            assert_eq!(terminal.screen.line(0).text, "");
            // VT replies are live even when the display commit is fragmented.
            let response = input.try_recv().unwrap();
            let payload = read_frame(&mut &response[..], MAX_REQUEST).unwrap();
            assert_eq!(Input::decode(&payload).unwrap(), Input::Bytes(b"\x1b[2;4R"));
            tx.try_send(Event::Data(tail)).unwrap();
            terminal.update().unwrap();
            assert_eq!(terminal.screen.range(), 300..502);
            assert_eq!(terminal.screen.line(0).text, "one");
            assert_eq!(terminal.screen.loaded(), 500..502);
            terminal.screen.scroll(1);
            terminal.update().unwrap();
            assert_eq!(terminal.screen.line(0).text, "");
            let request = tokio::select! {
                biased;
                req = server.next() => req.unwrap(),
                _ = std::future::ready(()) => panic!("missing viewport request"),
            };
            assert_eq!(
                (request.generation, request.before, request.rows),
                (3, 500, 128)
            );
            assert!(server.reply(Ok(HistoryPage {
                boundary: mark,
                lines: vec![HistoryLine {
                    line_id: 499,
                    text: history.into(),
                    runs: vec![],
                    wrapped: false,
                }],
            })));
            terminal.update().unwrap();
            assert_eq!(terminal.screen.loaded(), 499..502);
            assert_eq!(terminal.screen.line(0).text, history);
            assert_eq!(terminal.screen.line(1).text, "one");
            tx.try_send(Event::Closed(Ok(()))).unwrap();
            terminal.update().unwrap();
            assert_eq!(terminal.screen.range(), 0..2);
            assert_eq!(terminal.screen.line(0).text, "one");
            assert!(server.next().await.is_none());
        }
    }

    #[test]
    fn osc8_uses_the_real_destination_and_never_opens_a_remote_local_file_label() {
        use crate::text::{
            Point,
            links::{Target, at},
        };
        let (mut terminal, tx, _input) = participant(0);
        tx.try_send(Event::Ready(None)).unwrap();
        tx.try_send(Event::Data(
            b"\x1b]8;;https://example.org/docs\x1b\\A\x1b[1mBC\x1b]8;;\x1b\\ \x1b]8;;file:///C:/doc.txt\x1b\\DEF\x1b]8;;\x1b\\".to_vec()
        )).unwrap();
        terminal.update().unwrap();
        let hit = at(&terminal.screen, Point { row: 0, col: 1 }).unwrap();
        assert_eq!(hit.target, Target::Web("https://example.org/docs".into()));
        assert_eq!(hit.span.columns(0, 8), 0..3);
        assert!(at(&terminal.screen, Point { row: 0, col: 4 }).is_none());
    }

    #[test]
    fn a_truncated_remote_frame_is_not_a_clean_detach() {
        let (mut terminal, tx, _input) = participant(5);
        let caps = Capabilities::negotiate(&json!({"activity":1})).unwrap();
        tx.try_send(attached(&caps).0).unwrap();
        tx.try_send(Event::Data(vec![2, 0, 0, 0, b'a'])).unwrap();
        tx.try_send(Event::Closed(Ok(()))).unwrap();
        assert_eq!(
            terminal.update().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn new_sessions_request_service_limits_with_a_legacy_safe_byte_budget() {
        let profile = start_request(Launch::Profile {
            alias: "serial".into(),
            location: Location::Serial("COM3".into()),
        });
        assert_eq!(
            profile,
            json!({
                "op":"profile.start","alias":"serial","port":"COM3","history_default":true,"history":"0MiB"
            })
        );
        let command = start_request(Launch::Command {
            command: vec!["sh".into()],
            cwd: "/home".into(),
        });
        assert_eq!(
            command,
            json!({
                "op":"start","command":["sh"],"cwd":"/home","history_default":true,"history":"0MiB"
            })
        );
    }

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

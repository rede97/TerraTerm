// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Pool, Prompt};
use crate::{
    remote::{Target, exec::Exec},
    ssh::{Host, Prompt as Question},
};
use cpui::Waker;
use reconsole_platform_windows::credential::generate_key;
use reconsole_protocol::{hello, write_frame};
use russh::{
    Channel, ChannelId, ChannelMsg, MethodKind,
    keys::{PrivateKey, known_hosts, ssh_key::private::Ed25519Keypair},
    server::{self, Server as _, Session},
};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::timeout,
};

const DEADLINE: Duration = Duration::from_secs(10);
const SAMPLE: &[u8] =
    br#"{"op":"hello","protocol":{"major":2,"minor":0},"capabilities":[],"client":{"name":"desktop-test","platform":"windows","app":"terraterm"}}"#;
const STDERR: &str = "untrusted diagnostic\x1b[31m";
// The listeners bind only to 127.0.0.1. Only a jump can reach a peer by this address.
const BEHIND_JUMP: &str = "127.0.0.2";

#[derive(Debug, PartialEq)]
enum Event {
    Login,
    Forward,
    Exec,
    AfterRefusal(bool),
    Closed,
    Disconnected,
}

#[derive(Clone)]
struct Server {
    events: mpsc::UnboundedSender<Event>,
    forward_port: Option<u16>,
}

fn frame(value: Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &serde_json::to_vec(&value).unwrap()).unwrap();
    bytes
}

async fn receive(input: &mut (impl tokio::io::AsyncRead + Unpin), max: usize) -> Value {
    let n = input.read_u32_le().await.unwrap() as usize;
    assert!(n <= max);
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

impl server::Server for Server {
    type Handler = Self;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Self {
        self.clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Disconnected);
    }
}

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> Result<server::Auth, Self::Error> {
        // Synthetic credentials: each test user answers with its own name.
        if password != user {
            return Ok(server::Auth::reject());
        }
        Ok(server::Auth::Accept)
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        _: &russh::keys::PublicKey,
    ) -> Result<server::Auth, Self::Error> {
        Ok(if user == "alice" {
            server::Auth::Accept
        } else {
            server::Auth::reject()
        })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<server::Auth, Self::Error> {
        Ok(match response {
            None => server::Auth::Partial {
                name: Cow::Borrowed("login"),
                instructions: Cow::Borrowed(""),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Code: "), false)]),
            },
            Some(mut answers) => {
                if answers.next().as_deref() == Some(user.as_bytes()) {
                    server::Auth::Accept
                } else {
                    server::Auth::reject()
                }
            }
        })
    }

    async fn auth_succeeded(&mut self, _: &mut Session) -> Result<(), Self::Error> {
        let _ = self.events.send(Event::Login);
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<server::Msg>,
        host: &str,
        requested_port: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        let _ = self.events.send(Event::Forward);
        // Dropping the reply rejects any request outside this one fixed tunnel.
        if let Some(port) = self.forward_port
            && host == BEHIND_JUMP
            && requested_port == u32::from(port)
        {
            let mut tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
            reply.accept().await;
            tokio::spawn(async move {
                let _ = copy_bidirectional(&mut channel.into_stream(), &mut tcp).await;
            });
        }
        Ok(())
    }

    async fn channel_open_session(
        &mut self,
        mut channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.forward_port.is_some() {
            return Ok(());
        }
        reply.accept().await;
        let handle = session.handle();
        let events = self.events.clone();
        tokio::spawn(async move {
            let id = channel.id();
            // Exec must be the first request: no PTY, shell or agent forwarding.
            let status = match channel.wait().await {
                Some(ChannelMsg::Exec { command, .. })
                    if command == b"reconsole bridge desktop" =>
                {
                    0
                }
                Some(ChannelMsg::Exec { command, .. }) if command == b"reconsole bridge broken" => {
                    17
                }
                Some(ChannelMsg::Exec { command, .. })
                    if matches!(
                        command.as_slice(),
                        b"reconsole bridge status"
                            | b"reconsole bridge malformed"
                            | b"reconsole bridge oversize"
                            | b"reconsole bridge eof"
                            | b"reconsole bridge crossed"
                    ) =>
                {
                    handle.channel_success(id).await.unwrap();
                    let mut reader = channel.make_reader();
                    let greeting = receive(&mut reader, hello::MAX_HELLO).await;
                    let offer = hello::offer(&greeting).unwrap();
                    handle
                        .data(id, frame(offer.reply("0.2.0", "linux")))
                        .await
                        .unwrap();
                    assert_eq!(
                        receive(&mut reader, reconsole_protocol::MAX_REQUEST).await,
                        json!({"op":"status.watch"})
                    );
                    handle.data(id, frame(json!({"ok":true}))).await.unwrap();
                    match command.as_slice() {
                        b"reconsole bridge eof" => handle.eof(id).await.unwrap(),
                        b"reconsole bridge oversize" => {
                            let n = (reconsole_protocol::status::MAX_FRAME + 1) as u32;
                            handle.data(id, n.to_le_bytes().to_vec()).await.unwrap();
                        }
                        b"reconsole bridge malformed" => handle
                            .data(id, frame(json!({"error":"private failure"})))
                            .await
                            .unwrap(),
                        _ => {
                            handle.data(id,frame(json!({
                                "event":"status","sampled_at_ms":5000,"cpu":{"usage_percent":17.5},
                                "memory":{"used_bytes":1024,"total_bytes":4096},"gpus":[],
                                "manager":{"namespace":"status","version":"0.2.0","pid":3,"uptime_seconds":12}
                            }))).await.unwrap();
                        }
                    }
                    // The lease must close even when the worker is waiting for the next sample.
                    let _ = reader.read_u8().await;
                    return;
                }
                Some(ChannelMsg::Exec { command, .. })
                    if matches!(
                        command.as_slice(),
                        b"reconsole bridge identity"
                            | b"reconsole bridge basic"
                            | b"reconsole bridge legacy"
                            | b"reconsole bridge old"
                            | b"reconsole bridge future"
                            | b"reconsole bridge limited"
                    ) =>
                {
                    handle.channel_success(id).await.unwrap();
                    let mut reader = channel.make_reader();
                    let greeting = receive(&mut reader, hello::MAX_HELLO).await;
                    let client = hello::offer(&greeting).unwrap();
                    assert_eq!(client.protocol, hello::CURRENT);
                    assert!(greeting.get("command").is_none());
                    let mut reply = client.reply("8.5.4", "windows");
                    match command.as_slice() {
                        b"reconsole bridge legacy" => reply = json!({"error":"missing field"}),
                        b"reconsole bridge old" => {
                            reply = json!({"code":"protocol_mismatch", "error":"sensitive", "protocol":{"major":1,"minor":9}})
                        }
                        b"reconsole bridge future" => reply["ok"]["protocol"]["major"] = 3.into(),
                        b"reconsole bridge basic" | b"reconsole bridge limited" => {
                            reply["ok"]["protocol"]["minor"] = 7.into();
                            reply["ok"]["capabilities"] = json!(["future_extension"]);
                        }
                        _ => {}
                    }
                    handle.data(id, frame(reply)).await.unwrap();
                    let result = match command.as_slice() {
                        b"reconsole bridge identity" => {
                            assert_eq!(
                                receive(&mut reader, reconsole_protocol::MAX_REQUEST).await,
                                json!({"op":"list","accept_zstd":true})
                            );
                            json!({"ok":greeting["client"]})
                        }
                        b"reconsole bridge basic" => {
                            assert_eq!(
                                receive(&mut reader, reconsole_protocol::MAX_REQUEST).await,
                                json!({"op":"attach_for","name":"work","pid":123,"cols":81,"rows":23})
                            );
                            json!({"ok":true})
                        }
                        _ => {
                            let sent = reader.read_u8().await.is_ok();
                            let _ = events.send(Event::AfterRefusal(sent));
                            return;
                        }
                    };
                    handle.data(id, frame(result)).await.unwrap();
                    handle.exit_status_request(id, 0).await.unwrap();
                    handle.eof(id).await.unwrap();
                    handle.close(id).await.unwrap();
                    return;
                }
                Some(ChannelMsg::Exec { command, .. })
                    if command == b"reconsole bridge transfer" =>
                {
                    use std::io::Write;
                    handle.channel_success(id).await.unwrap();
                    let mut reader = channel.make_reader();
                    let hello = receive(&mut reader, hello::MAX_HELLO).await;
                    let offer = hello::offer(&hello).unwrap();
                    handle
                        .data(id, frame(offer.reply("0.2.0", "linux")))
                        .await
                        .unwrap();
                    let request = receive(&mut reader, reconsole_protocol::MAX_REQUEST).await;
                    assert_eq!(request["op"], "attach_for");
                    assert_eq!(request["pid"], 42);
                    let mut payload = if request.get("compression").is_some() {
                        assert_eq!(request["compression"], "zstd");
                        let mut encoder = zstd::Encoder::new(Vec::new(), 1).unwrap();
                        encoder.include_checksum(true).unwrap();
                        encoder.write_all("输出".as_bytes()).unwrap();
                        let mut data = frame(json!({"ok":{"compression":"zstd"}}));
                        data.extend(encoder.finish().unwrap());
                        data
                    } else {
                        let mut data = frame(json!({"ok":true}));
                        data.extend("输出".as_bytes());
                        data
                    };
                    // The ACK and the beginning of the first packet share an SSH message.
                    let tail = payload.split_off(payload.len() - 2);
                    handle.data(id, payload).await.unwrap();
                    handle.data(id, tail).await.unwrap();
                    handle.exit_status_request(id, 0).await.unwrap();
                    handle.eof(id).await.unwrap();
                    handle.close(id).await.unwrap();
                    return;
                }
                Some(ChannelMsg::Exec { command, .. }) if command == b"reconsole bridge early" => {
                    handle.channel_success(id).await.unwrap();
                    handle.exit_status_request(id, 0).await.unwrap();
                    handle.eof(id).await.unwrap();
                    handle.close(id).await.unwrap();
                    return;
                }
                _ => {
                    let _ = handle.channel_failure(id).await;
                    return;
                }
            };
            let _ = events.send(Event::Exec);
            handle.channel_success(id).await.unwrap();
            // Exercise a binary frame in both directions. A cancelled channel
            // can close while the server is still waiting for the first frame.
            let mut hello = [0; 4 + SAMPLE.len()];
            if channel.make_reader().read_exact(&mut hello).await.is_err() {
                return;
            }
            assert_eq!(hello[..4], (SAMPLE.len() as u32).to_le_bytes());
            assert_eq!(&hello[4..], SAMPLE);
            handle
                .extended_data(id, 1, STDERR.as_bytes())
                .await
                .unwrap();
            let mut frame = Vec::new();
            write_frame(&mut frame, &[0xff; 32]).unwrap();
            handle.data(id, frame).await.unwrap();
            handle.eof(id).await.unwrap();
            handle.exit_status_request(id, status).await.unwrap();
            handle.close(id).await.unwrap();
        });
        Ok(())
    }

    async fn channel_close(&mut self, _: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
        let _ = self.events.send(Event::Closed);
        Ok(())
    }
}

fn host_key() -> PrivateKey {
    Ed25519Keypair::from_seed(&generate_key().unwrap()).into()
}

struct Fixture {
    target: Target,
    dir: PathBuf,
    events: mpsc::UnboundedReceiver<Event>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    async fn start() -> Self {
        Self::with_method(MethodKind::Password).await
    }

    async fn with_method(method: MethodKind) -> Self {
        Self::listen(method, None, false).await
    }

    async fn jump(user: &str, next: &Fixture) -> Self {
        let mut jump = Self::listen(MethodKind::Password, Some(next.target.host.port), false).await;
        jump.target.host.user = user.into();
        jump.target.host.alias = user.into();
        jump
    }

    async fn listen(method: MethodKind, forward_port: Option<u16>, ssh_compressed: bool) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut config = server::Config {
            keys: vec![host_key()],
            // Never probe the developer's agent or default key files.
            methods: [method].as_slice().into(),
            auth_rejection_time: Duration::ZERO,
            nodelay: true,
            ..Default::default()
        };
        if ssh_compressed {
            config.preferred.compression = Cow::Borrowed(&[russh::compression::ZLIB_LEGACY]);
        }
        let (tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            Server {
                events: tx,
                forward_port,
            }
            .run_on_socket(config.into(), &listener)
            .await
            .unwrap();
        });
        let dir = std::env::temp_dir().join(format!(
            "terraterm-ssh-{}-{}",
            std::process::id(),
            addr.port()
        ));
        fs::create_dir(&dir).unwrap();
        let target = Target {
            host: Host {
                hostname: addr.ip().to_string(),
                port: addr.port(),
                user: "alice".into(),
                alias: "loopback".into(),
                identity_file: String::new(),
                forwards: Vec::new(),
            },
            jumps: Default::default(),
            service: "desktop".into(),
            compression: Default::default(),
        };
        Self {
            target,
            dir,
            events,
        }
    }

    fn known(&self) -> PathBuf {
        self.dir.join("known_hosts")
    }
}

enum Answer<'a> {
    Trust(&'a Host),
    DeclineTrust,
    Password(&'a Host),
    WrongPassword(&'a str),
    Code(&'a str),
    CancelPassword,
}

async fn answering<T>(
    prompts: &mut mpsc::UnboundedReceiver<Prompt>,
    answers: &[Answer<'_>],
    operation: impl Future<Output = T>,
) -> T {
    tokio::pin!(operation);
    let mut answers = answers.iter();
    loop {
        tokio::select! {
            result = &mut operation => {
                assert!(answers.next().is_none(), "missing SSH prompt");
                return result;
            }
            prompt = prompts.recv() => {
                let prompt = prompt.unwrap();
                let mut q = prompt.question;
                match (q.kind, answers.next()) {
                    (Question::Trust(fingerprint), Some(Answer::Trust(host))) => {
                        assert_eq!(prompt.endpoint, host.endpoint());
                        assert!(fingerprint.contains("SHA256:"));
                    }
                    (Question::Password, Some(Answer::Password(host))) => {
                        assert_eq!(prompt.endpoint, host.endpoint());
                        q.answer.push_str(&host.user);
                    }
                    (Question::Password, Some(Answer::WrongPassword(value))) => q.answer.push_str(value),
                    (Question::Challenge(label), Some(Answer::Code(value))) if label == "Code: " => q.answer.push_str(value),
                    (Question::Trust(_), Some(Answer::DeclineTrust)) |
                    (Question::Password, Some(Answer::CancelPassword)) => continue,
                    _ => panic!("unexpected SSH prompt"),
                }
                assert!(q.reply.send(q.answer).is_ok());
            }
        }
    }
}

async fn exchange(mut exec: Exec) -> std::io::Result<()> {
    let mut frame = Vec::new();
    write_frame(&mut frame, SAMPLE).unwrap();
    exec.input.data_bytes(frame).await.unwrap();
    assert_eq!(exec.output.read_u32_le().await.unwrap(), 32);
    let mut nonce = [0; 32];
    exec.output.read_exact(&mut nonce).await.unwrap();
    assert_eq!(nonce, [0xff; 32]);
    exec.finish().await
}

#[tokio::test]
async fn each_channel_negotiates_with_the_current_client_identity() {
    timeout(DEADLINE, async {
        let mut fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-first");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &mut fixture.target;
        target.service = "identity".into();
        target.compression = crate::remote::Compression::Auto;
        let identify =
            || crate::remote::Bridge::call(&client, target, serde_json::json!({"op":"list"}));
        let first = answering(
            &mut prompts,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            identify(),
        )
        .await
        .unwrap();
        assert_eq!(
            first,
            serde_json::json!({"name":"desktop-first","platform":"windows","app":"terraterm"})
        );
        pool.set_name("desktop-next");
        let next = answering(&mut prompts, &[], identify()).await.unwrap();
        assert_eq!(next["name"], "desktop-next");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn auto_respects_negotiated_ssh_compression_and_each_new_channel_policy() {
    use crate::remote::{Bridge, Compression, download::Download};
    timeout(DEADLINE, async {
        for ssh in [false, true] {
            let mut fixture = Fixture::listen(MethodKind::Password, None, ssh).await;
            let pool = Pool::new(fixture.known(), "desktop-test");
            let (client, mut prompts) = pool.client(Waker::new(|| {}));
            let t = &mut fixture.target;
            t.service = "transfer".into();
            for (policy, expected) in [
                (Compression::Auto, !ssh),
                (Compression::Off, false),
                (Compression::On, true),
            ] {
                t.compression = policy;
                let questions = [Answer::Trust(&t.host), Answer::Password(&t.host)];
                let (mut bridge, caps) = answering(
                    &mut prompts,
                    if policy == Compression::Auto {
                        &questions
                    } else {
                        &[]
                    },
                    Bridge::attach(&client, t, "test", 42, 80, 24),
                )
                .await
                .unwrap();
                assert_eq!(bridge.io.ssh_compressed, ssh);
                assert_eq!(bridge.terminal_zstd(), expected);
                assert!(!caps.activity() && caps.session_id().is_none());
                let mut stream = Download::new(&mut bridge.io.output, expected)
                    .await
                    .unwrap();
                let mut text = Vec::new();
                while let Some(bytes) = stream.next().await.unwrap() {
                    text.extend(bytes);
                }
                assert_eq!(text, "输出".as_bytes());
                bridge.finish().await.unwrap();
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn incompatible_services_never_receive_the_operation_even_on_a_pooled_login() {
    use crate::remote::Bridge;
    timeout(DEADLINE, async {
        let mut fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &mut fixture.target;
        target.service = "basic".into();
        let (bridge, caps) = answering(
            &mut prompts,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            Bridge::attach(&client, target, "work", 123, 81, 23),
        )
        .await
        .unwrap();
        assert!(caps.session_id().is_none() && !caps.activity());
        bridge.finish().await.unwrap();
        for (service, expected) in [
            ("legacy", "v2.0"),
            ("old", "v1.9"),
            ("future", "v3.0"),
            ("limited", ""),
            ("limited", "status"),
        ] {
            target.service = service.into();
            let req = if expected == "status" {
                reconsole_protocol::status::request()
            } else if service == "limited" {
                json!({"op":"history.set","rows":1000})
            } else {
                json!({"op":"start","command":["private-argument"]})
            };
            let error = Bridge::call(&client, target, req).await.unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
            let text = error.to_string();
            assert!(!text.contains("sensitive"));
            if expected == "status" {
                assert!(text.contains(crate::i18n::tr("Host status")));
            } else if !expected.is_empty() {
                assert!(text.contains(expected) && text.contains("v2.0"), "{text}");
            }
            loop {
                if let Event::AfterRefusal(sent) = fixture.events.recv().await.unwrap() {
                    assert!(!sent, "sent work to {service}");
                    break;
                }
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn status_cancel_errors_and_stream_limits_leave_pooled_login_intact() {
    use crate::remote::{Bridge, status::Subscription};
    use std::{io::ErrorKind, sync::Arc};
    timeout(DEADLINE, async {
        let mut fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let ready = Arc::new(tokio::sync::Notify::new());
        let notify = ready.clone();
        let (client, mut prompts) = pool.client(Waker::new(move || notify.notify_one()));
        let target = &mut fixture.target;
        for (service, expected) in [
            ("status", None),
            ("oversize", Some(ErrorKind::InvalidData)),
            ("malformed", Some(ErrorKind::InvalidData)),
            ("crossed", Some(ErrorKind::InvalidData)),
            ("eof", Some(ErrorKind::NotConnected)),
        ] {
            target.service = service.into();
            let subscription = Subscription::open(target, &client).unwrap();
            let answers = [Answer::Trust(&target.host), Answer::Password(&target.host)];
            let sample = answering(
                &mut prompts,
                if service == "status" { &answers } else { &[] },
                async {
                    loop {
                        if let Some(sample) = subscription.take() {
                            break sample;
                        }
                        ready.notified().await;
                    }
                },
            )
            .await;
            if let Some(kind) = expected {
                let error = sample.unwrap_err();
                assert_eq!(error.kind(), kind);
                assert!(!error.to_string().contains("private"));
            } else {
                let (protocol, sample) = sample.unwrap();
                assert_eq!(protocol, hello::CURRENT);
                assert_eq!(sample.cpu.usage_percent, Some(17.5));
                assert_eq!(sample.manager.pid, 3);
            }
            drop(subscription);
            while fixture.events.recv().await.unwrap() != Event::Closed {}
        }
        target.service = "identity".into();
        let id = answering(
            &mut prompts,
            &[],
            Bridge::call(&client, target, json!({"op":"list"})),
        )
        .await
        .unwrap();
        assert_eq!(id["name"], "desktop-test");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_bridges_share_login_but_cancel_independently_then_expire() {
    timeout(DEADLINE, async {
        let mut fixture = Fixture::start().await;
        let pool =
            Pool::with_idle_timeout(fixture.known(), "desktop-test", Duration::from_millis(100));
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &fixture.target;
        let second = client.clone();
        let (cancelled, survivor) = answering(
            &mut prompts,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            async { tokio::try_join!(Exec::open(target, &client), Exec::open(target, &second)) },
        )
        .await
        .unwrap();
        let events = &mut fixture.events;
        for event in [Event::Login, Event::Exec, Event::Exec] {
            assert_eq!(events.recv().await, Some(event));
        }
        drop(cancelled);
        assert_eq!(events.recv().await, Some(Event::Closed));
        exchange(survivor).await.unwrap();
        // Observe the TCP session ending, not a guessed delay after drop.
        let mut event = events.recv().await;
        if event == Some(Event::Closed) {
            event = events.recv().await;
        }
        assert_eq!(event, Some(Event::Disconnected));
        let fresh = answering(
            &mut prompts,
            &[Answer::Password(&target.host)],
            Exec::open(target, &client),
        )
        .await
        .unwrap();
        assert_eq!(events.recv().await, Some(Event::Login));
        exchange(fresh).await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_bridges_share_one_login_and_tunnel_per_jump() {
    timeout(DEADLINE, async {
        let mut desktop = Fixture::start().await;
        let mut inner = Fixture::jump("inner", &desktop).await;
        let mut outer = Fixture::jump("outer", &inner).await;
        let pool = Pool::new(desktop.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &mut desktop.target;
        inner.target.host.hostname = BEHIND_JUMP.into();
        target.host.hostname = BEHIND_JUMP.into();
        target.jumps = [outer.target.host.clone(), inner.target.host.clone()].into();
        let (a, b) = answering(
            &mut prompts,
            &[
                Answer::Trust(&outer.target.host),
                Answer::Password(&outer.target.host),
                Answer::Trust(&inner.target.host),
                Answer::Password(&inner.target.host),
                Answer::Trust(&target.host),
                Answer::Password(&target.host),
            ],
            async { tokio::try_join!(Exec::open(target, &client), Exec::open(target, &client)) },
        )
        .await
        .unwrap();
        for jump in [&mut outer, &mut inner] {
            assert_eq!(jump.events.recv().await, Some(Event::Login));
            assert_eq!(jump.events.recv().await, Some(Event::Forward));
            assert!(jump.events.is_empty());
        }
        for event in [Event::Login, Event::Exec, Event::Exec] {
            assert_eq!(desktop.events.recv().await, Some(event));
        }
        tokio::try_join!(exchange(a), exchange(b)).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn refused_jump_never_reuses_or_falls_back_to_a_live_direct_login() {
    timeout(DEADLINE, async {
        let mut desktop = Fixture::start().await;
        let mut proxy = Fixture::start().await; // No forwarding allowed.
        let pool = Pool::new(desktop.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &desktop.target;
        let direct = answering(
            &mut prompts,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            Exec::open(target, &client),
        )
        .await
        .unwrap();
        let mut routed = target.clone();
        let hop = &proxy.target.host;
        routed.jumps = [hop.clone()].into();
        assert!(
            answering(
                &mut prompts,
                &[Answer::Trust(hop), Answer::Password(hop)],
                Exec::open(&routed, &client),
            )
            .await
            .is_err()
        );
        assert_eq!(proxy.events.recv().await, Some(Event::Login));
        assert_eq!(proxy.events.recv().await, Some(Event::Forward));
        assert_eq!(desktop.events.recv().await, Some(Event::Login));
        assert_eq!(desktop.events.recv().await, Some(Event::Exec));
        assert!(desktop.events.is_empty());
        exchange(direct).await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn windows_share_transports_but_users_and_exit_statuses_are_isolated() {
    timeout(DEADLINE, async {
        let fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let (other, mut questions) = pool.client(Waker::new(|| {}));
        let target = &fixture.target;
        let first = answering(
            &mut prompts,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            Exec::open(target, &client),
        )
        .await
        .unwrap();
        let mut broken = target.clone();
        broken.service = "broken".into();
        let failing = answering(&mut questions, &[], Exec::open(&broken, &other))
            .await
            .unwrap();
        let error = exchange(failing).await.unwrap_err();
        assert!(!error.to_string().contains("untrusted diagnostic"));
        broken.service = "refused".into();
        assert!(Exec::open(&broken, &other).await.is_err());
        broken.service = "early".into();
        Exec::open(&broken, &other)
            .await
            .unwrap()
            .finish()
            .await
            .unwrap();
        let mut bob = target.clone();
        bob.host.user = "bob".into();
        let distinct = answering(
            &mut questions,
            &[Answer::Password(&bob.host)],
            Exec::open(&bob, &other),
        )
        .await
        .unwrap();
        exchange(distinct).await.unwrap();
        exchange(first).await.unwrap();
        // After the last channel finishes, an immediate new operation can
        // still use the original user's idle connection from another window.
        let next = answering(&mut questions, &[], Exec::open(target, &other))
            .await
            .unwrap();
        exchange(next).await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn declined_trust_and_failed_credentials_do_not_poison_future_logins() {
    timeout(DEADLINE, async {
        let fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let target = &fixture.target;
        let open = || Exec::open(target, &client);
        assert!(
            answering(&mut prompts, &[Answer::DeclineTrust], open())
                .await
                .is_err()
        );
        assert!(
            answering(
                &mut prompts,
                &[Answer::Trust(&target.host), Answer::CancelPassword],
                open()
            )
            .await
            .is_err()
        );
        let wrong = "rejected-test-answer";
        let denied = answering(&mut prompts, &[Answer::WrongPassword(wrong)], open())
            .await
            .err()
            .unwrap();
        assert!(!denied.to_string().contains(wrong));
        let exec = answering(&mut prompts, &[Answer::Password(&target.host)], open())
            .await
            .unwrap();
        exchange(exec).await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn dropping_the_originating_window_transfers_the_pending_prompt() {
    timeout(DEADLINE, async {
        let mut fixture = Fixture::start().await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (first, mut inbox) = pool.client(Waker::new(|| {}));
        let (other, mut questions) = pool.client(Waker::new(|| {}));
        let target = &fixture.target;
        let mut owner = Box::pin(Exec::open(target, &first));
        let mut prompt = tokio::select! {
            _ = &mut owner => panic!("unknown host must prompt"),
            p = inbox.recv() => p.unwrap(),
        };
        let survivor = Exec::open(target, &other);
        tokio::pin!(survivor);
        // Poll once to enqueue the second request before cancelling the first.
        tokio::select! { biased;
            _ = &mut survivor => panic!("still waiting for trust"),
            _ = std::future::ready(()) => {}
        }
        drop(owner);
        prompt.question.reply.closed().await;
        let exec = answering(
            &mut questions,
            &[Answer::Trust(&target.host), Answer::Password(&target.host)],
            survivor,
        )
        .await
        .unwrap();
        exchange(exec).await.unwrap();
        assert_eq!(fixture.events.recv().await, Some(Event::Login));
        assert_eq!(fixture.events.recv().await, Some(Event::Exec));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn identity_changes_require_a_new_login_and_challenges_reach_the_user() {
    timeout(DEADLINE, async {
        let fixture = Fixture::with_method(MethodKind::PublicKey).await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let mut target = fixture.target.clone();
        let key = fixture.dir.join("test-key");
        let pem = host_key()
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap();
        fs::write(&key, pem.as_bytes()).unwrap();
        target.host.identity_file = key.to_str().unwrap().to_owned();
        let exec = answering(
            &mut prompts,
            &[Answer::Trust(&target.host)],
            Exec::open(&target, &client),
        )
        .await
        .unwrap();
        target.host.identity_file.push_str(".missing");
        assert!(Exec::open(&target, &client).await.is_err());
        exchange(exec).await.unwrap();

        let fixture = Fixture::with_method(MethodKind::KeyboardInteractive).await;
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        let exec = answering(
            &mut prompts,
            &[
                Answer::Trust(&fixture.target.host),
                Answer::Code(&fixture.target.host.user),
            ],
            Exec::open(&fixture.target, &client),
        )
        .await
        .unwrap();
        exchange(exec).await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn changed_host_key_is_refused_without_trust_or_credentials() {
    timeout(DEADLINE, async {
        let fixture = Fixture::start().await;
        let host = &fixture.target.host;
        known_hosts::learn_known_hosts_path(
            &host.hostname,
            host.port,
            host_key().public_key(),
            fixture.known(),
        )
        .unwrap();
        let original = fs::read(fixture.known()).unwrap();
        let pool = Pool::new(fixture.known(), "desktop-test");
        let (client, mut prompts) = pool.client(Waker::new(|| {}));
        assert!(
            answering(&mut prompts, &[], Exec::open(&fixture.target, &client))
                .await
                .is_err()
        );
        assert_eq!(fs::read(fixture.known()).unwrap(), original);
    })
    .await
    .unwrap();
}

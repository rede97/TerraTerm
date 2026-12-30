// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use russh::{Channel, ChannelId, keys::ssh_key::private::Ed25519Keypair, server};
use tokio::{io::duplex, sync::Notify};

fn connection() -> (Connection, mpsc::Receiver<Command>, Output, Arc<Notify>) {
    let (commands, input) = mpsc::channel(2);
    let (tx, events) = mpsc::channel(16);
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    let output = Output {
        tx,
        wake: Waker::new(move || signal.notify_one()),
        pending: Default::default(),
    };
    let connection = Connection {
        commands,
        events,
        pending: output.pending.clone(),
        _cancel: oneshot::channel().0,
        endpoint: "test.invalid".into(),
        started: std::time::Instant::now(),
        destination: Arc::new(Host::default()),
        question: None,
        rules: Vec::new(),
        busy: false,
        error: None,
        ready: true,
    };
    (connection, input, output, wake)
}

#[tokio::test]
async fn a_burst_wakes_once_and_output_after_a_drain_wakes_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut connection, _commands, mut output, _) = connection();
    let count = Arc::new(AtomicUsize::new(0));
    let wakes = count.clone();
    output.wake = Waker::new(move || {
        wakes.fetch_add(1, Ordering::Relaxed);
    });
    for chunk in [b"one\xe7".as_slice(), b"\x95", b"\x8ctwo"] {
        output
            .send(Event::Data(Bytes::from_static(chunk)))
            .await
            .unwrap();
    }
    assert_eq!(count.load(Ordering::Relaxed), 1);
    let mut received = Vec::new();
    connection
        .drain(|data| received.extend_from_slice(data))
        .unwrap();
    assert_eq!(received, "one界two".as_bytes());
    output
        .send(Event::Data(Bytes::from_static(b"last")))
        .await
        .unwrap();
    output.send(Event::Closed(None)).await.unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 2);
    let batch = connection
        .drain(|data| received.extend_from_slice(data))
        .unwrap();
    assert!(batch.closed);
    assert_eq!(received, "one界twolast".as_bytes());
}

#[tokio::test]
async fn one_wake_across_a_batch_boundary_preserves_sync_cursor_and_history() {
    use crate::{
        shared::Batch,
        terminal::{Screen, Terminal},
    };
    use winc_pty::protocol::Size;
    let (connection, _input, output, wake) = connection();
    let size = Size {
        cols: 16,
        rows: 3,
        width: 160,
        height: 60,
    };
    let mut live = Terminal::embedded(connection, size, 32);
    let mut expected = Screen::with_history(size, false, 32);
    let text = "\x1b[?2026hfirst\r\nsecond\r\nthird\r\n\x1b[44m界e\u{301}\x1b[m\x1b[?2026l";
    let split = text.find('界').unwrap() + 1;
    let mut first = vec![0; Batch::LIMIT - split];
    first.extend_from_slice(&text.as_bytes()[..split]);
    output.send(Event::Data(first.into())).await.unwrap();
    output
        .send(Event::Data(Bytes::from_static(&text.as_bytes()[split..])))
        .await
        .unwrap();
    wake.notified().await;
    assert_eq!(live.update().unwrap(), Some(Duration::ZERO));
    assert_eq!(live.screen.line(0).text, "");
    assert_eq!(live.update().unwrap(), None);
    expected.feed_frame(text.as_bytes());
    assert_eq!(live.screen.cursor, expected.cursor);
    assert_eq!(live.screen.range(), expected.range());
    for scroll in [0, i32::MAX, i32::MIN] {
        live.screen.scroll(scroll);
        expected.scroll(scroll);
        assert_eq!(live.screen.first_visible(), expected.first_visible());
        for row in 0..usize::from(size.rows) {
            assert_eq!(live.screen.line(row), expected.line(row));
        }
    }
}

#[tokio::test]
async fn silent_server_times_out_before_identification_for_both_logins() {
    let (_, _, output, _) = connection();
    let routes = Routes::default();
    let (questions, _answers) = mpsc::unbounded_channel();
    let host = Host::default();
    for login in [
        Login::Terminal(&output, &routes),
        Login::Remote(questions, Default::default()),
    ] {
        let (stream, _silent_peer) = duplex(1024);
        let result = timeout(
            Duration::from_secs(1),
            negotiate(&host, Path::new(""), &login, stream, Duration::ZERO),
        )
        .await
        .expect("waiting for the SSH identification must be bounded");
        assert!(matches!(result, Err(russh::Error::ConnectionTimeout)));
    }
}

struct Echo {
    channel: Option<oneshot::Sender<Channel<server::Msg>>>,
    resume: Option<oneshot::Receiver<()>>,
}

impl server::Handler for Echo {
    type Error = russh::Error;

    async fn auth_none(&mut self, _: &str) -> Result<server::Auth, Self::Error> {
        Ok(server::Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        self.channel.take().unwrap().send(channel).unwrap();
        Ok(())
    }

    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        if let Some(resume) = self.resume.take() {
            resume.await.unwrap();
        }
        session.extended_data(id, 1, Bytes::copy_from_slice(data))
    }
}

#[tokio::test]
async fn blocked_paste_keeps_reading_and_resumes_in_order() {
    timeout(Duration::from_secs(5), async {
        let (mut connection, commands, output, wake) = connection();
        let routes = Routes::default();
        let host = Host {
            hostname: connection.endpoint.clone(),
            ..Host::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let known = dir.path().join("known_hosts");
        let login = Login::Terminal(&output, &routes);
        let (client, server) = duplex(8192);
        let (tx, peer) = oneshot::channel();
        let (resume, paused) = oneshot::channel();
        let echo = Echo {
            channel: Some(tx),
            resume: Some(paused),
        };
        let config = server::Config {
            keys: vec![Ed25519Keypair::from_seed(&[7; 32]).into()],
            window_size: 64,
            channel_buffer_size: 1,
            ..Default::default()
        };
        let (server, handle, ()) = tokio::join!(
            server::run_stream(config.into(), server, echo),
            negotiate(&host, &known, &login, client, TIMEOUT),
            async {
                wake.notified().await;
                let Some(Event::Ask(question)) = connection.events.recv().await else {
                    panic!("expected a host key prompt");
                };
                assert!(matches!(question.kind, Prompt::Trust(_)));
                question.reply.send(Zeroizing::default()).unwrap();
            }
        );
        let _server = server.unwrap();
        let mut handle = handle.unwrap();
        assert!(handle.authenticate_none("test").await.unwrap().success());
        let channel = handle.channel_open_session().await.unwrap();
        let mut peer = peer.await.unwrap();
        let paste: Vec<u8> = (0..=255).collect();
        connection.input(&paste).unwrap();
        connection.input(b"end").unwrap();
        let full = connection.resize(100, 40).unwrap_err();
        assert_eq!(full.kind(), io::ErrorKind::WouldBlock);

        let drive = pump(
            channel,
            Arc::new(handle),
            Forwards::new(routes),
            commands,
            &output,
        );
        let (result, ()) = tokio::join!(drive, async {
            // The UI must be woken by freed capacity, not by server output.
            wake.notified().await;
            connection.resize(100, 40).unwrap();
            resume.send(()).unwrap();
            // Leave the server's one-packet queue full until the first echo
            // arrives. No further window updates can finish this paste yet.
            let Some(Event::Data(first)) = connection.events.recv().await else {
                panic!("expected output before unblocking the paste");
            };
            assert!(!first.is_empty() && paste.starts_with(&first));
            let full = connection.input(b"overflow").unwrap_err();
            assert_eq!(full.kind(), io::ErrorKind::WouldBlock);

            let mut received = Vec::new();
            loop {
                match peer.wait().await.unwrap() {
                    ChannelMsg::Data { data } => received.extend_from_slice(&data),
                    ChannelMsg::WindowChange {
                        col_width: 100,
                        row_height: 40,
                        ..
                    } => break,
                    other => panic!("unexpected channel message: {other:?}"),
                }
            }
            assert_eq!(&received[..paste.len()], paste);
            assert_eq!(&received[paste.len()..], b"end");
            peer.eof().await.unwrap();
        });
        result.unwrap();
        let closed = connection.input(b"late").unwrap_err();
        assert_eq!(closed.kind(), io::ErrorKind::BrokenPipe);
    })
    .await
    .expect("the two SSH directions must not wait for each other");
}

#[cfg(terra_perf)]
#[test]
fn embedded_output_counts_bytes_across_chunks() {
    use crate::terminal::Terminal;
    use winc_pty::protocol::Size;

    let (connection, _commands, output, _) = connection();
    let size = Size {
        cols: 8,
        rows: 2,
        width: 80,
        height: 32,
    };
    let mut terminal = Terminal::embedded(connection, size, 32);
    for data in [b"ab".as_slice(), b"cde"] {
        output
            .tx
            .try_send(Event::Data(Bytes::from_static(data)))
            .unwrap();
    }
    let before = crate::perf::output_bytes();
    terminal.update().unwrap();
    assert_eq!(crate::perf::output_bytes() - before, 5);
}

// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn resize_coalescing_never_crosses_an_input_or_reply() {
    let mut q = Queue::default();
    q.resize(80, 24).unwrap();
    q.resize(90, 25).unwrap();
    q.data(&mut b"typed".to_vec(), false).unwrap();
    q.resize(100, 26).unwrap();
    q.data(&mut b"\x1b[1;2R".to_vec(), true).unwrap();
    q.resize(110, 27).unwrap();
    q.resize(120, 28).unwrap();
    assert!(matches!(q.next().unwrap().op, Write::Resize(90, 25)));
    assert!(matches!(q.next().unwrap().op, Write::Input(data) if data == b"typed"));
    assert!(matches!(q.next().unwrap().op, Write::Resize(100, 26)));
    assert!(matches!(q.next().unwrap().op, Write::Reply(data) if data == b"\x1b[1;2R"));
    assert!(matches!(q.next().unwrap().op, Write::Resize(120, 28)));
    assert!(q.next().is_none());
}

#[test]
fn refusing_a_paste_never_sends_a_prefix_or_loses_a_deferred_reply() {
    let mut q = Queue::default();
    for _ in 0..MAX_WRITES {
        q.data(&mut vec![b'a'], false).unwrap();
    }
    let mut paste = b"\x1b[200~danger\r\x1b[201~".to_vec();
    let mut reply = b"\x1b[0n".to_vec();
    assert_eq!(
        q.data(&mut paste, false).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(
        q.data(&mut reply, true).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert!(matches!(q.next().unwrap().op, Write::Input(data) if data == b"a"));
    q.data(&mut reply, true).unwrap();
    for _ in 1..MAX_WRITES {
        assert!(matches!(q.next().unwrap().op, Write::Input(data) if data == b"a"));
    }
    assert!(matches!(q.next().unwrap().op, Write::Reply(data) if data == b"\x1b[0n"));
    assert!(q.next().is_none());
    let mut large = vec![b'x'; QUEUED_BYTES + 1];
    q.data(&mut large, false).unwrap();
    assert_eq!(
        q.data(&mut paste, false).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert!(matches!(q.next().unwrap().op, Write::Input(data) if data.len() == QUEUED_BYTES + 1));
    q.data(&mut paste, false).unwrap();
    assert!(
        matches!(q.next().unwrap().op, Write::Input(data) if data == b"\x1b[200~danger\r\x1b[201~")
    );
}

#[test]
#[ignore = "requires RECONSOLE_TEST_HOST pointing to the persistent OpenConsole.exe"]
fn accepted_input_and_resize_reach_the_same_process_after_immediate_detach() -> io::Result<()> {
    use crate::terminal::Terminal;
    use reconsole::{Runtime, Status, windows::WindowsBackend};
    use std::{
        fs,
        path::PathBuf,
        thread,
        time::{Duration, Instant},
    };
    use winc_pty::protocol::Size;

    let host = PathBuf::from(std::env::var_os("RECONSOLE_TEST_HOST").unwrap());
    let ns = format!("terra-writes-{}", std::process::id());
    let runtime = Runtime::from_backend(WindowsBackend::with_host_directory(
        &ns,
        host.parent().unwrap(),
    )?)?;
    let dir = tempfile::tempdir()?;
    let session = runtime
        .launch()
        .remember(false)
        .cwd(dir.path())
        .start("cmd.exe", &["/d", "/q"])?;
    let pid = session.info()?.host.unwrap().pid;
    struct Guard(reconsole::Session, u32);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.terminate_for(self.1);
        }
    }
    let guard = Guard(session, pid);
    let pool = WriterPool::with_limit(1)?;
    // Occupy the only worker until the UI has closed the pane. No timing
    // threshold or artificial delay inside the production IPC path.
    let (release, held) = mpsc::channel();
    let (started, ready) = mpsc::channel();
    pool.runtime.spawn_blocking(move || {
        started.send(()).unwrap();
        let _ = held.recv_timeout(Duration::from_secs(10));
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let thread = thread::current();
    let wake = Waker::new(move || thread.unpark());
    let size = Size {
        cols: 80,
        rows: 24,
        width: 800,
        height: 480,
    };
    let mut term = Terminal::open(
        guard.0.attach_view_for(pid, size.cols, size.rows)?,
        size,
        wake,
        100,
        &pool,
    )?;
    term.input(&mut b"echo first>proof.txt\r".to_vec())?;
    term.resize(
        Size {
            cols: 96,
            rows: 30,
            ..size
        },
        size,
    )?;
    term.input(&mut b"echo second>>proof.txt\r".to_vec())?;
    drop(term);
    let proof = dir.path().join("proof.txt");
    assert!(!pool.idle() && !proof.exists());
    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if pool.idle() && fs::read_to_string(&proof).is_ok_and(|s| s == "first\r\nsecond\r\n") {
            let info = guard.0.info()?;
            if info.status == Status::Detached {
                let host = info.host.unwrap();
                assert_eq!((host.pid, host.cols, host.rows), (pid, 96, 30));
                return Ok(());
            }
        }
        assert!(
            Instant::now() < until,
            "the accepted commands did not complete before detach"
        );
        thread::park_timeout(Duration::from_millis(15));
    }
}

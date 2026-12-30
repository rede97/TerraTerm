// SPDX-License-Identifier: GPL-3.0-or-later
//! One hello and one operation on the same authenticated SSH exec channel.
use super::{Client, Compression, Target, bad_reply, download, exec::Exec, invalid};
use crate::{i18n::tr, pages::Request};
use reconsole::{Capabilities, HistoryPage};
use reconsole_protocol::{
    MAX_REPLY, MAX_REQUEST, ZSTD_FRAME_FLAG, ZSTD_FRAME_MIN,
    hello::{self, Negotiated},
    status, supports_zstd_frame, valid_name,
};
use serde_json::{Value, json};
use std::{
    io::{self, ErrorKind},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    time::timeout,
};

const CONNECT: Duration = Duration::from_secs(20);
const HEARTBEAT: Duration = Duration::from_secs(45);
// Native v1 page JSON plus the service's {"ok":...} envelope.
const PAGE_REPLY: usize = (4 << 20) + 7;

impl Target {
    pub(crate) fn validate(&self) -> io::Result<()> {
        if !valid_name(&self.service) || self.service.starts_with('-') {
            return Err(invalid("Invalid ReConsole service name"));
        }
        for jump in self.jumps.iter() {
            jump.validate()?;
        }
        self.host.validate()
    }
}

pub(super) fn disconnected() -> io::Error {
    io::Error::new(
        ErrorKind::NotConnected,
        tr(
            "ReConsole bridge disconnected. Check SSH authentication, known hosts and the remote service.",
        ),
    )
}

pub(super) fn timed_out(_: tokio::time::error::Elapsed) -> io::Error {
    io::Error::new(ErrorKind::TimedOut, tr("ReConsole bridge timed out"))
}

// Never render arbitrary server text, which could include terminal controls.
fn service_error(reply: &Value, op: Option<&str>) -> io::Error {
    match (reply["error"].as_str(), op) {
        _ if reply["code"] == "session_exited" => {
            io::Error::new(ErrorKind::NotConnected, tr("The remote session exited"))
        }
        (Some("profile name already exists"), _) => io::Error::new(
            ErrorKind::AlreadyExists,
            tr("A profile with this name already exists."),
        ),
        (Some("profile changed; refresh and retry" | "profile not found"), _) => io::Error::new(
            ErrorKind::NotFound,
            tr("This profile has changed. Reopen it and try again."),
        ),
        (Some("history settings changed"), Some("history.set")) => io::Error::other(tr(
            "The service or its settings changed. Refresh and review it again.",
        )),
        // Older managers look for a session name before dispatching unknown ops.
        (Some("missing field"), Some("history.get" | "history.set"))
        | (Some("unknown operation"), _) => io::Error::new(
            ErrorKind::Unsupported,
            tr("Update ReConsole on the remote host to use this operation"),
        ),
        _ => io::Error::other(tr("The remote ReConsole service rejected the request")),
    }
}

async fn read_frame(
    input: &mut (impl AsyncRead + Unpin),
    limit: usize,
    accept_zstd: bool,
) -> io::Result<Vec<u8>> {
    let prefix = input.read_u32_le().await.map_err(|_| disconnected())?;
    let len = (prefix & !ZSTD_FRAME_FLAG) as usize;
    if prefix & ZSTD_FRAME_FLAG != 0 {
        if !accept_zstd || len <= 4 || len >= limit {
            return Err(bad_reply());
        }
        let decoded = input.read_u32_le().await.map_err(|_| disconnected())? as usize;
        if !(ZSTD_FRAME_MIN..=limit).contains(&decoded) || len >= decoded {
            return Err(bad_reply());
        }
        return download::frame(input, len - 4, decoded).await;
    }
    if len > limit {
        return Err(bad_reply());
    }
    let mut frame = vec![0; len];
    input
        .read_exact(&mut frame)
        .await
        .map_err(|_| disconnected())?;
    Ok(frame)
}

fn decode(bytes: &[u8], op: Option<&str>) -> io::Result<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| bad_reply())?;
    if value.get("error").is_some() {
        return Err(service_error(&value, op));
    }
    if op == Some("attach_for") && value.get("compression").is_some() {
        return Err(bad_reply());
    }
    Ok(value)
}

fn handshake_error(error: hello::Error) -> io::Error {
    let local = hello::CURRENT;
    match error {
        hello::Error::Incompatible(remote) => {
            let advice = if remote.major < local.major {
                tr("Upgrade ReConsole on the remote host.")
            } else {
                tr("Upgrade TerraTerm on this device.")
            };
            io::Error::new(
                ErrorKind::Unsupported,
                format!(
                    "{}: {} {local} · {} {remote}. {advice}",
                    tr("Incompatible ReConsole protocol"),
                    tr("Client"),
                    tr("Service"),
                ),
            )
        }
        hello::Error::Legacy => io::Error::new(
            ErrorKind::Unsupported,
            format!(
                "{} {local}. {}",
                tr("This service did not complete the required ReConsole handshake"),
                tr("Upgrade ReConsole on the remote host."),
            ),
        ),
        hello::Error::Invalid => io::Error::new(
            ErrorKind::InvalidData,
            tr("Invalid ReConsole handshake. Check the bridge and service versions."),
        ),
        hello::Error::ManagerUnavailable => io::Error::new(
            ErrorKind::NotConnected,
            tr(
                "SSH connected, but the ReConsole manager is unavailable. Check service status, permissions and the installed bridge.",
            ),
        ),
    }
}

fn frame(value: &Value) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; 4];
    serde_json::to_writer(&mut bytes, value)?;
    let len = bytes.len() - 4;
    if len > MAX_REQUEST {
        return Err(invalid("ReConsole request is too large"));
    }
    bytes[..4].copy_from_slice(&(len as u32).to_le_bytes());
    Ok(bytes)
}

async fn handshake(io: &mut Exec, client: &Client) -> io::Result<Negotiated> {
    let greeting = hello::request(json!({
        "name": client.name(), "app": "terraterm", "platform": "windows",
    }))
    .map_err(|_| invalid("Check the client name in Settings → General."))?;
    io.input
        .data_bytes(frame(&greeting)?)
        .await
        .map_err(|_| disconnected())?;
    let bytes = read_frame(&mut io.output, hello::MAX_HELLO, false).await.map_err(|e| {
        if e.kind() == ErrorKind::NotConnected {
            io::Error::new(e.kind(), tr("No ReConsole handshake after SSH login. Check the service name and SSH PATH, or upgrade the remote bridge and service."))
        } else {
            handshake_error(hello::Error::Invalid)
        }
    })?;
    let reply =
        serde_json::from_slice(&bytes).map_err(|_| handshake_error(hello::Error::Invalid))?;
    let mut peer = hello::negotiate(&reply).map_err(handshake_error)?;
    peer.capabilities.observe &= peer.platform == "windows";
    Ok(peer)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Plain,
    Terminal,
    Reply,
    Events,
}

fn prepare(
    request: &mut Value,
    peer: &Negotiated,
    policy: Compression,
    ssh_compressed: bool,
) -> io::Result<Encoding> {
    // Refuse before creating a new process when the service is known not to
    // support the required format. The attach channel negotiates again.
    if policy == Compression::On
        && !peer.capabilities.zstd
        && matches!(
            request["op"].as_str(),
            Some("attach_for" | "start" | "profile.start" | "recent.start")
        )
    {
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            tr(
                "This service does not support Zstd. Update ReConsole or set transfer compression to Auto.",
            ),
        ));
    }
    let enabled = match policy {
        Compression::Off => false,
        Compression::Auto => !ssh_compressed,
        Compression::On => true,
    };
    let mut encoding = Encoding::Plain;
    if enabled && request["op"] == "attach_for" && peer.capabilities.zstd {
        request["compression"] = "zstd".into();
        encoding = Encoding::Terminal;
    } else if enabled
        && peer.capabilities.zstd_frames
        && let Some(op) = request["op"].as_str().filter(|op| supports_zstd_frame(op))
    {
        // Subscriptions always start with a plain ACK, even if events can be compressed.
        encoding = if matches!(op, "watch" | "observe") {
            Encoding::Events
        } else {
            Encoding::Reply
        };
        request["accept_zstd"] = true.into();
    }
    // The raw interactive seat is part of the base protocol. Never retry
    // a failed attach or weaken its PID guard to select this mode.
    if request["op"] == "attach_for" && !peer.capabilities.scrollback {
        request.as_object_mut().unwrap().remove("view");
    }
    if let Some(feature) = peer.capabilities.missing(request) {
        let what = match feature {
            "scrollback" => tr("Scrollback history"),
            "observe" => tr("Read-only viewing"),
            "recent" => tr("Launch history"),
            "install_key" => tr("Install SSH public key"),
            "status" => tr("Host status"),
            _ => tr("Remote"),
        };
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            format!("{}: {what}", tr("Unavailable on this service")),
        ));
    }
    Ok(encoding)
}

fn view_capabilities(reply: &Value, view: bool, zstd: bool) -> io::Result<Capabilities> {
    match (zstd, reply.get("compression")) {
        (true, Some(Value::String(codec))) if codec == "zstd" => {}
        (false, None) => {}
        _ => return Err(bad_reply()),
    }
    if reply == true {
        return Ok(Capabilities::default());
    }
    let caps = Capabilities::negotiate(reply).map_err(|_| bad_reply())?;
    let framed = caps.session_id().is_some() || caps.activity();
    if (framed && !view) || (!framed && !zstd) {
        return Err(bad_reply());
    }
    Ok(caps)
}

pub(super) struct Bridge {
    pub(super) io: Exec,
    encoding: Encoding,
}

impl Bridge {
    pub(super) fn terminal_zstd(&self) -> bool {
        self.encoding == Encoding::Terminal
    }

    async fn request(
        client: &Client,
        target: &Target,
        mut request: Value,
        limit: usize,
    ) -> io::Result<(Self, Value, Negotiated)> {
        // The pooled login can outlive both a manager restart and an upgrade.
        // Negotiate on this exact channel before exposing an operation to it.
        let mut io = Exec::open(target, client).await?;
        timeout(CONNECT, async {
            let peer = handshake(&mut io, client).await?;
            let encoding = prepare(&mut request, &peer, target.compression, io.ssh_compressed)?;
            io.input
                .data_bytes(frame(&request)?)
                .await
                .map_err(|_| disconnected())?;
            let bytes = read_frame(&mut io.output, limit, encoding == Encoding::Reply).await?;
            let mut response = decode(&bytes, request["op"].as_str())?;
            let result = response.get_mut("ok").ok_or_else(bad_reply)?.take();
            Ok((Self { io, encoding }, result, peer))
        })
        .await
        .map_err(timed_out)?
    }

    pub(super) async fn call(
        client: &Client,
        target: &Target,
        request: Value,
    ) -> io::Result<Value> {
        let (bridge, reply, _) = Self::request(client, target, request, MAX_REPLY).await?;
        bridge.finish().await?;
        Ok(reply)
    }

    pub(super) async fn attach(
        client: &Client,
        target: &Target,
        name: &str,
        pid: u32,
        cols: u16,
        rows: u16,
    ) -> io::Result<(Self, Capabilities)> {
        // Never downgrade to ordinary attach: old managers may ignore its PID.
        let request = json!({
            "op":"attach_for", "name":name, "pid":pid, "cols":cols, "rows":rows, "view":1
        });
        let (bridge, reply, peer) = Self::request(client, target, request, MAX_REQUEST).await?;
        let caps = view_capabilities(&reply, peer.capabilities.scrollback, bridge.terminal_zstd())?;
        Ok((bridge, caps))
    }

    pub(super) async fn history_page(
        client: &Client,
        target: &Target,
        name: &str,
        pid: u32,
        session_id: &str,
        Request {
            generation,
            before,
            rows,
        }: Request,
    ) -> io::Result<HistoryPage> {
        let request = json!({
            "op":"history.page", "name":name, "pid":pid, "session_id":session_id,
            "generation":generation, "before":before, "rows":rows
        });
        let (bridge, reply, _) = Self::request(client, target, request, PAGE_REPLY).await?;
        bridge.finish().await?;
        reconsole::decode_history_page(reply, session_id, generation, before, rows)
    }

    pub(super) async fn stream(
        client: &Client,
        target: &Target,
        request: Value,
    ) -> io::Result<(Self, Negotiated)> {
        let limit = if request["op"] == "status.watch" {
            status::MAX_FRAME
        } else {
            MAX_REPLY
        };
        let (bridge, reply, peer) = Self::request(client, target, request, limit).await?;
        if reply != true {
            return Err(bad_reply());
        }
        Ok((bridge, peer))
    }

    pub(super) async fn status_event(&mut self) -> io::Result<status::HostStatus> {
        // Unlike session watch, every status frame must contain a full sample.
        let bytes = timeout(
            Duration::from_secs(6),
            read_frame(&mut self.io.output, status::MAX_FRAME, false),
        )
        .await
        .map_err(timed_out)??;
        status::parse(&bytes).map_err(|_| bad_reply())
    }

    pub(super) async fn event(&mut self) -> io::Result<Value> {
        loop {
            let frame = timeout(
                HEARTBEAT,
                read_frame(
                    &mut self.io.output,
                    MAX_REPLY,
                    self.encoding == Encoding::Events,
                ),
            )
            .await
            .map_err(timed_out)??;
            if !frame.is_empty() {
                return decode(&frame, None);
            }
        }
    }

    pub(super) async fn finish(self) -> io::Result<()> {
        self.io.finish().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::Host;

    fn target() -> Target {
        Target {
            host: Host {
                alias: "work".into(),
                hostname: "example.invalid".into(),
                user: "dev".into(),
                port: 2222,
                forwards: vec![Default::default()],
                ..Host::default()
            },
            jumps: Default::default(),
            service: "desktop".into(),
            compression: Compression::Auto,
        }
    }

    #[test]
    fn every_resolved_endpoint_and_service_must_be_valid_before_dialing() {
        let mut t = target();
        t.validate().unwrap();
        t.service = "name&whoami".into();
        assert!(t.validate().is_err());
        t.service = "desktop".into();
        let mut jump = t.host.clone();
        jump.port = 0;
        t.jumps = [jump].into();
        assert!(t.validate().is_err());
        t.jumps = Default::default();
        t.host.hostname = "-oProxyCommand=program".into();
        assert!(t.validate().is_err());
    }

    #[test]
    fn only_a_legacy_true_ack_selects_raw_vt() {
        let caps = view_capabilities(&json!(true), false, false).unwrap();
        assert!(!caps.activity() && caps.session_id().is_none());
        let caps = view_capabilities(&json!({"activity":1}), true, false).unwrap();
        assert!(caps.activity() && caps.session_id().is_none());
        let id = "abcd0123456789abcdef0123456789ab";
        let caps = view_capabilities(
            &json!({"scrollback":{"version":1,"session_id":id}}),
            true,
            false,
        )
        .unwrap();
        assert_eq!(caps.session_id(), Some(id));
        assert!(!caps.activity());
        for reply in [
            json!(false),
            json!({}),
            json!({"activity":2}),
            json!({"activity":1,"scrollback":{"version":2,"session_id":id}}),
            json!({"scrollback":{"version":1,"session_id":"bad"}}),
        ] {
            assert_eq!(
                view_capabilities(&reply, true, false).unwrap_err().kind(),
                ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn compression_requires_an_exact_ack_and_does_not_imply_view_framing() {
        let raw = json!({"compression":"zstd"});
        let caps = view_capabilities(&raw, false, true).unwrap();
        assert!(caps.session_id().is_none() && !caps.activity());
        let framed = json!({"compression":"zstd","activity":1});
        assert!(view_capabilities(&framed, true, true).unwrap().activity());
        assert!(view_capabilities(&framed, false, true).is_err());
        assert!(view_capabilities(&raw, true, false).is_err());
        for ack in [
            json!(true),
            json!({"activity":1}),
            json!({"compression":"gzip"}),
            json!({"compression":null}),
        ] {
            assert!(view_capabilities(&ack, true, true).is_err());
        }
    }

    #[test]
    fn compression_is_per_attachment_not_a_global_ssh_setting() {
        use Compression::*;
        let mut peer = hello::negotiate(&json!({"ok":{"protocol":{"major":2,"minor":0},
            "platform":"linux","version":"0.2.0","capabilities":["zstd"]}}))
        .unwrap();
        for (policy, ssh, selected) in [
            (Off, false, false),
            (Auto, false, true),
            (Auto, true, false),
            (On, true, true),
        ] {
            let mut request = json!({"op":"attach_for","view":1,"pid":7});
            let encoding = prepare(&mut request, &peer, policy, ssh).unwrap();
            assert_eq!(
                encoding,
                if selected {
                    Encoding::Terminal
                } else {
                    Encoding::Plain
                }
            );
            assert_eq!(
                request.get("compression").and_then(Value::as_str),
                selected.then_some("zstd")
            );
            assert_eq!(request["pid"], 7);
            assert!(request.get("view").is_none());
        }
        peer.capabilities.zstd = false;
        let mut attach = json!({"op":"attach_for"});
        assert_eq!(
            prepare(&mut attach, &peer, Auto, false).unwrap(),
            Encoding::Plain
        );
        assert_eq!(attach, json!({"op":"attach_for"}));
        for op in ["attach_for", "start", "profile.start", "recent.start"] {
            assert_eq!(
                prepare(&mut json!({"op":op}), &peer, On, false)
                    .unwrap_err()
                    .kind(),
                ErrorKind::Unsupported
            );
        }
        for op in ["list", "watch", "profile.list"] {
            let mut request = json!({"op":op});
            assert_eq!(
                prepare(&mut request, &peer, On, false).unwrap(),
                Encoding::Plain
            );
            assert_eq!(request, json!({"op":op}));
        }
    }

    #[test]
    fn bulk_downloads_are_optional_and_independent_of_terminal_compression() {
        let mut peer = hello::negotiate(&json!({"ok":{"protocol":{"major":2,"minor":0},
            "platform":"windows","version":"0.2.0",
            "capabilities":["scrollback","observe","status","zstd_frames"]}}))
        .unwrap();
        for (op, kind) in [
            ("history.page", Encoding::Reply),
            ("list", Encoding::Reply),
            ("snapshot", Encoding::Reply),
            ("observe", Encoding::Events),
            ("watch", Encoding::Events),
        ] {
            for (mode, ssh, selected) in [
                (Compression::Off, false, false),
                (Compression::Auto, false, true),
                (Compression::Auto, true, false),
                (Compression::On, true, true),
            ] {
                let mut req = json!({"op":op});
                let encoding = prepare(&mut req, &peer, mode, ssh).unwrap();
                assert_eq!(encoding, if selected { kind } else { Encoding::Plain });
                assert_eq!(
                    req.get("accept_zstd"),
                    selected.then_some(&Value::Bool(true))
                );
                assert!(req.get("compression").is_none());
            }
        }
        for op in [
            "attach_for",
            "status.watch",
            "history.get",
            "kill_for",
            "info",
        ] {
            let mut req = json!({"op":op});
            assert_eq!(
                prepare(&mut req, &peer, Compression::Auto, false).unwrap(),
                Encoding::Plain
            );
            assert_eq!(req, json!({"op":op}));
        }
        peer.capabilities.zstd_frames = false;
        let mut page = json!({"op":"history.page","pid":42});
        assert_eq!(
            prepare(&mut page, &peer, Compression::On, false).unwrap(),
            Encoding::Plain
        );
        assert_eq!(page, json!({"op":"history.page","pid":42}));
    }

    fn compressed_frame(data: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut encoder = zstd::Encoder::new(vec![0; 8], 1).unwrap();
        encoder.window_log(20).unwrap();
        encoder.include_checksum(true).unwrap();
        encoder.write_all(data).unwrap();
        let mut frame = encoder.finish().unwrap();
        let body = (frame.len() - 4) as u32;
        frame[..4].copy_from_slice(&(body | ZSTD_FRAME_FLAG).to_le_bytes());
        frame[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
        frame
    }

    #[tokio::test]
    async fn compressed_events_stop_before_heartbeats_and_plain_replacements() {
        use std::fmt::Write;
        use tokio::io::AsyncWriteExt;
        let mut page = String::new();
        for i in 0..45_000 {
            write!(page, "{i}:中文 e\u{301} 终端输出\r\n").unwrap();
        }
        let mut wire = compressed_frame(page.as_bytes());
        reconsole_protocol::write_frame(&mut wire, &[]).unwrap();
        reconsole_protocol::write_frame(&mut wire, b"small").unwrap();
        let (mut tx, mut rx) = tokio::io::duplex(457);
        let send = async { tx.write_all(&wire).await.unwrap() };
        let receive = async {
            assert_eq!(
                read_frame(&mut rx, PAGE_REPLY, true).await.unwrap(),
                page.as_bytes()
            );
            assert!(
                read_frame(&mut rx, MAX_REPLY, true)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                read_frame(&mut rx, MAX_REPLY, true).await.unwrap(),
                b"small"
            );
        };
        // Do not wait for EOF on a live subscription.
        timeout(Duration::from_secs(3), async {
            tokio::join!(send, receive)
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn corrupt_or_unsolicited_compressed_replies_never_become_json() {
        let valid = compressed_frame(&[b'x'; 2048]);
        let reject = async |wire: &[u8], allowed| {
            assert!(
                read_frame(&mut &wire[..], PAGE_REPLY, allowed)
                    .await
                    .is_err()
            );
        };
        reject(&valid, false).await;
        for end in 0..valid.len() {
            reject(&valid[..end], true).await;
        }
        for len in [1023, 2047, 2049, PAGE_REPLY + 1] {
            let mut wrong = valid.clone();
            wrong[4..8].copy_from_slice(&(len as u32).to_le_bytes());
            reject(&wrong, true).await;
        }
        let mut corrupt = valid.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        reject(&corrupt, true).await;
        let mut extra = valid.clone();
        extra.extend_from_slice(&valid[8..]);
        let body = (extra.len() - 4) as u32;
        extra[..4].copy_from_slice(&(body | ZSTD_FRAME_FLAG).to_le_bytes());
        reject(&extra, true).await;
        for body in [0, 4, PAGE_REPLY as u32] {
            let header = (body | ZSTD_FRAME_FLAG).to_le_bytes();
            assert_eq!(
                read_frame(&mut &header[..], PAGE_REPLY, true)
                    .await
                    .unwrap_err()
                    .kind(),
                ErrorKind::InvalidData
            );
        }
    }

    #[tokio::test]
    async fn oversized_history_reply_is_rejected_before_reading_its_body() {
        let prefix = ((PAGE_REPLY + 1) as u32).to_le_bytes();
        let err = read_frame(&mut &prefix[..], PAGE_REPLY, true)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn old_managers_require_an_upgrade_only_for_unnamed_history_settings() {
        let missing = br#"{"error":"missing field"}"#;
        for op in ["history.get", "history.set"] {
            assert_eq!(
                decode(missing, Some(op)).unwrap_err().kind(),
                ErrorKind::Unsupported
            );
        }
        assert_eq!(
            decode(missing, Some("history.page")).unwrap_err().kind(),
            ErrorKind::Other
        );
        let conflict = decode(
            br#"{"error":"history settings changed"}"#,
            Some("history.set"),
        )
        .unwrap_err();
        assert_eq!(
            conflict.to_string(),
            tr("The service or its settings changed. Refresh and review it again.")
        );
    }

    #[test]
    fn remote_errors_do_not_echo_server_text_or_hide_unsupported_operations() {
        let err = decode(br#"{"error":"secret\u001b"}"#, None)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("secret") && !err.contains(char::is_control));
        assert_eq!(
            decode(br#"{"error":"unknown operation"}"#, None)
                .unwrap_err()
                .kind(),
            ErrorKind::Unsupported
        );
    }
}

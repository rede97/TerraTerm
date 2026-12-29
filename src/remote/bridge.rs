// SPDX-License-Identifier: GPL-3.0-or-later
//! One hello and one operation on the same authenticated SSH exec channel.
use super::{Client, Target, bad_reply, exec::Exec, invalid};
use crate::{i18n::tr, pages::Request};
use reconsole::{Capabilities, HistoryPage};
use reconsole_protocol::{
    MAX_REPLY, MAX_REQUEST,
    hello::{self, Negotiated},
    status, valid_name,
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

async fn read_frame(input: &mut (impl AsyncRead + Unpin), limit: usize) -> io::Result<Vec<u8>> {
    let len = input.read_u32_le().await.map_err(|_| disconnected())? as usize;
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
    let bytes = read_frame(&mut io.output, hello::MAX_HELLO).await.map_err(|e| {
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

fn prepare(request: &mut Value, peer: &Negotiated) -> io::Result<()> {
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
    Ok(())
}

fn view_capabilities(reply: &Value) -> io::Result<Capabilities> {
    if reply.as_bool() == Some(true) {
        return Ok(Capabilities::default());
    }
    let caps = Capabilities::negotiate(reply).map_err(|_| bad_reply())?;
    if caps.session_id().is_none() && !caps.activity() {
        return Err(bad_reply());
    }
    Ok(caps)
}

pub(super) struct Bridge {
    pub(super) io: Exec,
}

impl Bridge {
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
            prepare(&mut request, &peer)?;
            io.input
                .data_bytes(frame(&request)?)
                .await
                .map_err(|_| disconnected())?;
            let bytes = read_frame(&mut io.output, limit).await?;
            let mut response = decode(&bytes, request["op"].as_str())?;
            let result = response.get_mut("ok").ok_or_else(bad_reply)?.take();
            Ok((Self { io }, result, peer))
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
        let (bridge, reply, peer) = Self::request(client, target, request, MAX_REPLY).await?;
        if !peer.capabilities.scrollback && reply != true {
            return Err(bad_reply());
        }
        Ok((bridge, view_capabilities(&reply)?))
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
            read_frame(&mut self.io.output, status::MAX_FRAME),
        )
        .await
        .map_err(timed_out)??;
        status::parse(&bytes).map_err(|_| bad_reply())
    }

    pub(super) async fn event(&mut self) -> io::Result<Value> {
        loop {
            let frame = timeout(HEARTBEAT, read_frame(&mut self.io.output, MAX_REPLY))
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
        let caps = view_capabilities(&json!(true)).unwrap();
        assert!(!caps.activity() && caps.session_id().is_none());
        let caps = view_capabilities(&json!({"activity":1})).unwrap();
        assert!(caps.activity() && caps.session_id().is_none());
        let id = "abcd0123456789abcdef0123456789ab";
        let caps = view_capabilities(&json!({"scrollback":{"version":1,"session_id":id}})).unwrap();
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
                view_capabilities(&reply).unwrap_err().kind(),
                ErrorKind::InvalidData
            );
        }
    }

    #[tokio::test]
    async fn oversized_history_reply_is_rejected_before_reading_its_body() {
        let prefix = ((PAGE_REPLY + 1) as u32).to_le_bytes();
        let err = read_frame(&mut &prefix[..], PAGE_REPLY).await.unwrap_err();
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

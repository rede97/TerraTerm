// SPDX-License-Identifier: GPL-3.0-or-later
//! One identified request per authenticated SSH exec. No separate pairing.
use super::{Client, Target, bad_reply, exec::Exec, invalid};
use crate::i18n::tr;
use reconsole_protocol::{MAX_REPLY, MAX_REQUEST, valid_name};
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
fn service_error(reply: &Value) -> io::Error {
    match reply["error"].as_str() {
        _ if reply["code"] == "session_exited" => {
            io::Error::new(ErrorKind::NotConnected, tr("The remote session exited"))
        }
        Some("profile name already exists") => io::Error::new(
            ErrorKind::AlreadyExists,
            tr("A profile with this name already exists."),
        ),
        Some("profile changed; refresh and retry" | "profile not found") => io::Error::new(
            ErrorKind::NotFound,
            tr("This profile has changed. Reopen it and try again."),
        ),
        Some("unknown operation") => io::Error::new(
            ErrorKind::Unsupported,
            tr("Update ReConsole on the remote host to use this operation"),
        ),
        _ => io::Error::other(tr("The remote ReConsole service rejected the request")),
    }
}

async fn read_frame(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let len = input.read_u32_le().await.map_err(|_| disconnected())? as usize;
    if len > MAX_REPLY {
        return Err(bad_reply());
    }
    let mut frame = vec![0; len];
    input
        .read_exact(&mut frame)
        .await
        .map_err(|_| disconnected())?;
    Ok(frame)
}

fn decode(bytes: &[u8]) -> io::Result<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| bad_reply())?;
    if value.get("error").is_some() {
        return Err(service_error(&value));
    }
    Ok(value)
}

pub(super) struct Bridge {
    pub(super) io: Exec,
}

impl Bridge {
    async fn request(
        client: &Client,
        target: &Target,
        mut request: Value,
    ) -> io::Result<(Self, Value)> {
        request["client"] = json!({
            "name": client.name(),
            "app": "terraterm",
            "platform": "windows",
        });
        reconsole_protocol::ssh_client(&request)
            .map_err(|_| invalid("Check the client name in Settings → General."))?;
        let mut frame = vec![0; 4];
        serde_json::to_writer(&mut frame, &request)?;
        let len = frame.len() - 4;
        if len > MAX_REQUEST {
            return Err(invalid("ReConsole request is too large"));
        }
        frame[..4].copy_from_slice(&(len as u32).to_le_bytes());
        // User input at SSH login doesn't consume the service's reply deadline.
        let mut io = Exec::open(target, client).await?;
        timeout(CONNECT, async {
            io.input.data_bytes(frame).await.map_err(|_|disconnected())?;
            let bytes = read_frame(&mut io.output).await.map_err(|e| {
                if e.kind() == ErrorKind::NotConnected {
                    io::Error::new(e.kind(),tr("SSH connected, but ReConsole did not reply. Check its version, SSH PATH and service name."))
                } else {e}
            })?;
            let mut response = decode(&bytes)?;
            let result = response.get_mut("ok").ok_or_else(bad_reply)?.take();
            Ok((Self {io},result))
        }).await.map_err(timed_out)?
    }

    pub(super) async fn call(
        client: &Client,
        target: &Target,
        request: Value,
    ) -> io::Result<Value> {
        let (bridge, reply) = Self::request(client, target, request).await?;
        bridge.finish().await?;
        Ok(reply)
    }

    pub(super) async fn stream(
        client: &Client,
        target: &Target,
        request: Value,
    ) -> io::Result<Self> {
        let (bridge, reply) = Self::request(client, target, request).await?;
        if reply != true {
            return Err(bad_reply());
        }
        Ok(bridge)
    }

    pub(super) async fn event(&mut self) -> io::Result<Value> {
        loop {
            let frame = timeout(HEARTBEAT, read_frame(&mut self.io.output))
                .await
                .map_err(timed_out)??;
            if !frame.is_empty() {
                return decode(&frame);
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
    fn remote_errors_do_not_echo_server_text_or_hide_unsupported_operations() {
        let err = decode(br#"{"error":"secret\u001b"}"#)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("secret") && !err.contains(char::is_control));
        assert_eq!(
            decode(br#"{"error":"unknown operation"}"#)
                .unwrap_err()
                .kind(),
            ErrorKind::Unsupported
        );
    }
}

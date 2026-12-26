// SPDX-License-Identifier: GPL-3.0-or-later
//! One authenticated RPC per OpenSSH process. Only the fixed bridge entry
//! point and service identifier ever reach the remote command line.
use super::{Target, bad_reply, invalid};
use crate::{i18n::tr, profiles};
use reconsole_platform_windows::device::Identity;
use reconsole_protocol::{MAX_REPLY, MAX_REQUEST, device, valid_name};
use serde::Serialize;
use serde_json::Value;
use std::{
    io::{self, ErrorKind},
    net::Ipv6Addr,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use zeroize::Zeroizing;

const CONNECT: Duration = Duration::from_secs(20);
const HEARTBEAT: Duration = Duration::from_secs(45);

impl Target {
    pub(crate) fn validate(&self) -> io::Result<()> {
        if !valid_name(&self.service) || self.service.starts_with('-') {
            return Err(invalid("Invalid ReConsole service name"));
        }
        if !profiles::local_path(&self.key) {
            return Err(invalid("Use a local path for the ReConsole device key"));
        }
        if self.imported {
            let alias = &self.host.alias;
            if alias.is_empty()
                || alias.starts_with('-')
                || !(alias
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    || alias.parse::<Ipv6Addr>().is_ok())
            {
                return Err(invalid("Invalid OpenSSH alias"));
            }
        } else {
            self.host.validate()?;
        }
        Ok(())
    }

    // Callers validate before launching a worker. Imported hosts retain their
    // native ProxyJump, agent and known-hosts settings, but never forward ports.
    fn command(&self) -> io::Result<Command> {
        let mut ssh = Command::new(profiles::system_directory()?.join(r"OpenSSH\ssh.exe"));
        ssh.creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .args([
                "-T",
                "-a",
                "-x",
                "-e",
                "none",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oVerifyHostKeyDNS=no",
                "-oClearAllForwardings=yes",
                "-oTunnel=no",
                "-oPermitLocalCommand=no",
                "-oControlPath=none",
                "-oConnectTimeout=10",
                "-oServerAliveInterval=15",
                "-oServerAliveCountMax=3",
            ]);
        let host = &self.host;
        let destination = if self.imported {
            // Use the same profile and file that supplied this saved alias.
            let home = profiles::directory_var("USERPROFILE")
                .ok_or_else(|| invalid("Invalid OpenSSH alias"))?;
            ssh.arg("-F").arg(home.join(".ssh/config"));
            &host.alias
        } else {
            ssh.args(["-F", "none", "-l", &host.user, "-p"])
                .arg(host.port.to_string());
            if !host.identity_file.is_empty() {
                ssh.arg("-i").arg(host.key_path()?);
            }
            &host.hostname
        };
        ssh.args(["--", destination, "reconsole", "bridge", &self.service]);
        Ok(ssh)
    }
}

fn disconnected() -> io::Error {
    io::Error::new(
        ErrorKind::NotConnected,
        tr(
            "ReConsole bridge disconnected. Check OpenSSH authentication, known hosts and the remote service.",
        ),
    )
}

fn timed_out(_: tokio::time::error::Elapsed) -> io::Error {
    io::Error::new(ErrorKind::TimedOut, tr("ReConsole bridge timed out"))
}

// Never render stderr, malformed JSON, or arbitrary error text: a server can
// echo an invitation, command arguments, or terminal controls in any of them.
fn service_error(reply: &Value) -> io::Error {
    match reply["error"].as_str() {
        Some("device access denied" | "device access revoked") => io::Error::new(
            ErrorKind::PermissionDenied,
            tr("ReConsole device access denied. Check pairing, approval and permissions."),
        ),
        _ if reply["code"] == "session_exited" => {
            io::Error::new(ErrorKind::NotConnected, tr("The remote session exited"))
        }
        Some("unknown operation") => io::Error::new(
            ErrorKind::Unsupported,
            tr("Update ReConsole on the remote host to use this operation"),
        ),
        _ => io::Error::other(tr("The remote ReConsole service rejected the request")),
    }
}

fn challenge(bytes: &[u8]) -> io::Result<&[u8; 32]> {
    // A JSON denial can itself be exactly the length of a v1 nonce.
    if bytes.first() == Some(&b'{')
        && let Ok(reply) = serde_json::from_slice::<Value>(bytes)
        && reply.get("error").is_some()
    {
        return Err(service_error(&reply));
    }
    bytes.try_into().map_err(|_| bad_reply())
}

// Async equivalents of protocol read_frame/write_frame for the child pipes.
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

async fn write_frame(out: &mut ChildStdin, data: &[u8]) -> io::Result<()> {
    out.write_u32_le(data.len() as u32).await?;
    out.write_all(data).await?;
    out.flush().await
}

fn decode(bytes: &[u8]) -> io::Result<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| bad_reply())?;
    if value.get("error").is_some() {
        return Err(service_error(&value));
    }
    Ok(value)
}

pub(super) struct Bridge {
    child: Child,
    pub(super) input: ChildStdin,
    pub(super) output: ChildStdout,
}

impl Bridge {
    async fn begin(
        target: &Target,
        key: &Identity,
        request: &[u8],
    ) -> io::Result<(Self, Value, Zeroizing<Vec<u8>>)> {
        if request.len() > MAX_REQUEST {
            return Err(invalid("ReConsole request is too large"));
        }
        let mut child = target
            .command()?
            .spawn()
            .map_err(|e| io::Error::new(e.kind(), tr("Cannot start Windows OpenSSH")))?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let service = &target.service;
        timeout(CONNECT, async {
            write_frame(&mut input, device::HELLO).await?;
            let mut nonce = read_frame(&mut output).await?;
            if let Some(wake) = nonce.strip_prefix(device::WAKE) {
                let proof = Zeroizing::new(key.sign(
                    &device::wake_scope(service),
                    challenge(wake)?,
                    request,
                ));
                write_frame(&mut input, &proof).await?;
                nonce = read_frame(&mut output).await?;
            }
            let proof = Zeroizing::new(key.sign(service, challenge(&nonce)?, request));
            write_frame(&mut input, &proof).await?;
            let mut response = decode(&read_frame(&mut output).await?)?;
            let result = response.get_mut("ok").ok_or_else(bad_reply)?.take();
            Ok((
                Self {
                    child,
                    input,
                    output,
                },
                result,
                proof,
            ))
        })
        .await
        .map_err(timed_out)?
    }

    async fn request(target: &Target, request: Value) -> io::Result<(Self, Value)> {
        let key = Identity::open(&target.key, &target.service, false).map_err(|e| {
            io::Error::new(
                e.kind(),
                tr("Cannot open the ReConsole device key. Check pairing and service name."),
            )
        })?;
        let (bridge, reply, _) = Self::begin(target, &key, &serde_json::to_vec(&request)?).await?;
        Ok((bridge, reply))
    }

    pub(super) async fn call(target: &Target, request: Value) -> io::Result<Value> {
        let (bridge, reply) = Self::request(target, request).await?;
        bridge.finish().await?;
        Ok(reply)
    }

    pub(super) async fn stream(target: &Target, request: Value) -> io::Result<Self> {
        let (bridge, reply) = Self::request(target, request).await?;
        if reply != true {
            return Err(bad_reply());
        }
        Ok(bridge)
    }

    pub(super) async fn event(&mut self) -> io::Result<Value> {
        loop {
            let frame = timeout(HEARTBEAT, read_frame(&mut self.output))
                .await
                .map_err(timed_out)??;
            if !frame.is_empty() {
                return decode(&frame);
            }
        }
    }

    pub(super) async fn finish(mut self) -> io::Result<()> {
        drop(self.input);
        drop(self.output);
        let status = timeout(Duration::from_secs(5), self.child.wait())
            .await
            .map_err(timed_out)??;
        if !status.success() {
            return Err(disconnected());
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Enrollment<'a> {
    op: &'static str,
    name: &'a str,
    invite: &'a str,
}

pub struct Pairing {
    pub message: String,
    pub session: Option<String>,
    pub manage: bool,
    pub confirmation: String,
}

/// Called off the UI thread. The pending DPAPI file rolls back on any failure.
pub fn pair(target: &Target, device: &str, invite: &str) -> io::Result<Pairing> {
    target.validate()?;
    let mut target = target.clone();
    target.service.make_ascii_lowercase();
    let invite = invite.trim();
    let code = invite.len() == 8 && invite.bytes().all(|c| c.is_ascii_digit());
    let qr = invite
        .strip_prefix("reconsole:pair:v1:")
        .and_then(|s| s.split_once(':'))
        .is_some_and(|(service, token)| {
            service == target.service
                && token.len() == 32
                && token.bytes().all(|c| c.is_ascii_hexdigit())
        });
    if !valid_name(device) || !(code || qr) {
        return Err(invalid(
            "Enter a valid ReConsole device name and pairing code",
        ));
    }
    let name = device.to_ascii_lowercase();
    let request = Enrollment {
        op: "pair.submit",
        name: &name,
        invite,
    };
    let mut bytes = Zeroizing::new(Vec::with_capacity(256));
    serde_json::to_writer(&mut *bytes, &request)?;
    let key = Identity::open(&target.key, &target.service, true).map_err(|e| {
        io::Error::new(
            e.kind(),
            tr("Cannot create the device key. Choose a new file in a local folder."),
        )
    })?;
    let runtime = super::runtime()?;
    let (confirmation, fingerprint, session, manage) = runtime.block_on(async {
        let (bridge, reply, packet) = Bridge::begin(&target, &key, &bytes).await?;
        if reply["pending"] != name {
            return Err(bad_reply());
        }
        bridge.finish().await?;
        // Only our locally signed live-manager packet determines these values.
        let public = packet[..32].try_into().unwrap();
        let session = match &reply["session"] {
            Value::Null => None,
            Value::String(name) if valid_name(name) => Some(name.to_ascii_lowercase()),
            _ => return Err(bad_reply()),
        };
        Ok((
            device::confirmation(&packet),
            device::fingerprint(public),
            session,
            reply["role"] == "manage",
        ))
    })?;
    key.persist()?;
    let separator = if name.starts_with('-') { "-- " } else { "" };
    let message = format!(
        "{} {fingerprint}\n{}\nreconsole --service {} devices approve {separator}{name} {confirmation}",
        tr("Fingerprint:"),
        tr("Verify the fingerprint and approve on the remote host:"),
        target.service
    );
    Ok(Pairing {
        message,
        session,
        manage,
        confirmation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::Host;

    fn target(imported: bool) -> Target {
        Target {
            host: Host {
                alias: "work".into(),
                hostname: "example.invalid".into(),
                user: "dev".into(),
                port: 2222,
                forwards: vec![Default::default()],
                ..Host::default()
            },
            imported,
            service: "desktop".into(),
            key: r"C:\private\device.key".into(),
        }
    }

    #[test]
    fn native_alias_and_owned_host_use_distinct_strict_routes_without_tunnels() {
        for imported in [false, true] {
            let t = target(imported);
            t.validate().unwrap();
            let command = t.command().unwrap();
            let args: Vec<_> = command
                .as_std()
                .get_args()
                .map(|a| a.to_str().unwrap())
                .collect();
            let destination = if imported { "work" } else { "example.invalid" };
            assert!(args.ends_with(&["--", destination, "reconsole", "bridge", "desktop"]));
            assert!(args.contains(&"-oStrictHostKeyChecking=yes"));
            assert!(args.contains(&"-oClearAllForwardings=yes"));
            assert!(!args.iter().any(|arg| matches!(*arg, "-L" | "-R")));
            let config = args[args.iter().position(|a| *a == "-F").unwrap() + 1];
            if imported {
                assert!(std::path::Path::new(config).ends_with(".ssh/config"));
            } else {
                assert_eq!(config, "none");
            }
            assert_eq!(args.contains(&"2222"), !imported);
        }
        let mut t = target(true);
        t.service = "name&whoami".into();
        assert!(t.validate().is_err());
        t.service = "desktop".into();
        t.host.alias = "-oProxyCommand=program".into();
        assert!(t.validate().is_err());
    }

    #[test]
    fn nonce_sized_denial_is_never_signed_or_echoed() {
        let mut message = [b' '; 32];
        let error = br#"{"error":"secret\u001b"}"#;
        message[..error.len()].copy_from_slice(error);
        let err = challenge(&message).unwrap_err().to_string();
        assert!(!err.contains("secret") && !err.contains(char::is_control));
        assert_eq!(
            decode(br#"{"error":"device access denied"}"#)
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
    }
}

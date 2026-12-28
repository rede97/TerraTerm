// SPDX-License-Identifier: GPL-3.0-or-later
//! TerraTerm-owned SSH profiles. No credential or mutable OpenSSH config here.
mod client;
mod forward;
use crate::{
    i18n::tr,
    profiles::{self, Profile, SshHost},
    settings,
};
pub use client::{Connection, Prompt};
pub(crate) use client::{Question, RemoteHandle, connect_remote};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, tr(message))
}

fn valid_address(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok()
        || (!host.is_empty()
            && !host.starts_with('-')
            && host
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')))
}

fn address(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Local,
    Remote,
}

fn loopback() -> String {
    "127.0.0.1".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Forward {
    pub kind: Direction,
    #[serde(default = "loopback")]
    pub listen_host: String,
    pub listen_port: u16,
    pub target_host: String,
    pub target_port: u16,
}

impl Default for Forward {
    fn default() -> Self {
        Self {
            kind: Direction::Local,
            listen_host: loopback(),
            listen_port: 8080,
            target_host: loopback(),
            target_port: 80,
        }
    }
}

impl Forward {
    pub fn validate(&self) -> io::Result<()> {
        if self.listen_port == 0
            || self.target_port == 0
            || !valid_address(&self.target_host)
            || !self
                .listen_host
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        {
            return Err(invalid(
                "Use a loopback listen address, valid target and ports 1–65535.",
            ));
        }
        Ok(())
    }

    pub fn conflicts(&self, other: &Self) -> bool {
        self.listen_port == other.listen_port && self.kind == other.kind
    }

    pub fn flag(&self) -> &'static str {
        match self.kind {
            Direction::Local => "-L",
            Direction::Remote => "-R",
        }
    }

    pub fn spec(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            address(&self.listen_host),
            self.listen_port,
            address(&self.target_host),
            self.target_port
        )
    }
}

fn default_port() -> u16 {
    22
}
fn default_user() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Host {
    pub alias: String,
    pub hostname: String,
    #[serde(default = "default_user")]
    pub user: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub identity_file: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<Forward>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            alias: String::new(),
            hostname: String::new(),
            user: default_user(),
            port: 22,
            identity_file: String::new(),
            forwards: Vec::new(),
        }
    }
}

impl Host {
    pub fn validate(&self) -> io::Result<()> {
        if self.alias.trim().is_empty()
            || self.alias.contains(char::is_control)
            || self.port == 0
            || !valid_address(&self.hostname)
            || self.user.is_empty()
            || self.user.starts_with('-')
            || self
                .user
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '@' | ':'))
        {
            return Err(invalid("Enter an alias, hostname, user and port 1–65535."));
        }
        if !self.identity_file.is_empty() {
            self.key_path()?;
        }
        for (i, rule) in self.forwards.iter().enumerate() {
            rule.validate()?;
            if self.forwards[..i].iter().any(|other| rule.conflicts(other)) {
                return Err(invalid("This listening port is already assigned."));
            }
        }
        Ok(())
    }

    pub fn key_path(&self) -> io::Result<PathBuf> {
        let path = Path::new(&self.identity_file);
        let path = if let Ok(suffix) = path.strip_prefix("~") {
            profiles::directory_var("USERPROFILE")
                .ok_or_else(|| invalid("No user directory"))?
                .join(suffix)
        } else {
            path.to_owned()
        };
        if !profiles::local_path(&path) || self.identity_file.contains(char::is_control) {
            return Err(invalid("Use an absolute local key path or ~/.ssh/key."));
        }
        Ok(path)
    }

    pub fn endpoint(&self) -> String {
        let host = address(&self.hostname);
        if self.user.is_empty() {
            format!("{host}:{}", self.port)
        } else {
            format!("{}@{host}:{}", self.user, self.port)
        }
    }

    pub fn openssh(&self) -> io::Result<Profile> {
        self.validate()?;
        // Own profiles must not accidentally inherit a Host/Match block by name.
        let mut profile = profiles::ssh(&self.hostname)?;
        let args = &mut profile.command;
        args.truncate(1);
        args.extend([
            "-F".into(),
            "none".into(),
            "-p".into(),
            self.port.to_string(),
            "-l".into(),
            self.user.clone(),
        ]);
        if !self.identity_file.is_empty() {
            args.extend(["-i".into(), self.key_path()?.to_string_lossy().into_owned()]);
        }
        if !self.forwards.is_empty() {
            args.extend(["-o".into(), "ExitOnForwardFailure=yes".into()]);
            for rule in &self.forwards {
                args.extend([rule.flag().into(), rule.spec()]);
            }
        }
        args.extend(["--".into(), self.hostname.clone()]);
        profile.name.clone_from(&self.alias);
        Ok(profile)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    hosts: Vec<Host>,
}

fn read(path: &Path) -> io::Result<File> {
    let file: File = settings::load(path)?;
    let mut aliases = HashSet::new();
    for host in &file.hosts {
        host.validate()?;
        if !aliases.insert(host.alias.to_lowercase()) {
            return Err(invalid("SSH aliases must be unique."));
        }
    }
    Ok(file)
}

pub fn catalog(path: &Path) -> (Vec<SshHost>, Option<String>) {
    let mut hosts = profiles::ssh_hosts();
    match read(path) {
        Ok(book) => {
            let mut saved: Vec<_> = book
                .hosts
                .into_iter()
                .map(|spec| SshHost::new(spec, false))
                .collect();
            saved.append(&mut hosts);
            (saved, None)
        }
        Err(e) => (hosts, Some(format!("ssh.json: {e}"))),
    }
}

/// Re-read under the per-file writer lock. An editor never overwrites a
/// changed record, unknown fields, or a malformed manually edited file.
pub fn edit(path: &Path, original: Option<&Host>, replacement: Option<&Host>) -> io::Result<()> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let mut book = read(path)?;
    let index = if let Some(original) = original {
        let index = book
            .hosts
            .iter()
            .position(|h| h == original)
            .ok_or_else(|| invalid("This profile has changed. Reopen it and try again."))?;
        book.hosts.remove(index);
        index
    } else {
        book.hosts.len()
    };
    if let Some(host) = replacement {
        host.validate()?;
        if book
            .hosts
            .iter()
            .any(|h| h.alias.to_lowercase() == host.alias.to_lowercase())
        {
            return Err(invalid("SSH aliases must be unique."));
        }
        book.hosts.insert(index, host.clone());
    }
    settings::save(path, &book)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_profiles_preserve_manual_changes_and_map_both_forward_directions() {
        let dir = std::env::temp_dir().join(format!("terra-ssh-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("ssh.json");
        let host = Host {
            alias: "router".into(),
            hostname: "2001:db8::1".into(),
            user: "dev".into(),
            port: 2222,
            forwards: vec![
                Forward::default(),
                Forward {
                    kind: Direction::Remote,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        edit(&file, None, Some(&host)).unwrap();
        assert_eq!(read(&file).unwrap().hosts, [host.clone()]);
        assert_eq!(
            host.openssh().unwrap().command[1..],
            [
                "-F",
                "none",
                "-p",
                "2222",
                "-l",
                "dev",
                "-o",
                "ExitOnForwardFailure=yes",
                "-L",
                "127.0.0.1:8080:127.0.0.1:80",
                "-R",
                "127.0.0.1:8080:127.0.0.1:80",
                "--",
                "2001:db8::1"
            ]
        );
        let catalog = [SshHost::new(host.clone(), false)];
        let overridden = profiles::embedded_host("admin@router:2223", &catalog).unwrap();
        assert_eq!(overridden.hostname, host.hostname);
        assert_eq!(overridden.user, "admin");
        assert_eq!(overridden.port, 2223);
        assert_eq!(overridden.forwards, host.forwards);
        assert!(
            Forward {
                listen_host: "0.0.0.0".into(),
                ..Forward::default()
            }
            .validate()
            .is_err()
        );
        let newer = Host {
            port: 2201,
            ..host.clone()
        };
        edit(&file, Some(&host), Some(&newer)).unwrap();
        assert!(edit(&file, Some(&host), None).is_err());
        assert_eq!(read(&file).unwrap().hosts, [newer]);
        let bad =
            br#"{"hosts":[{"alias":"x","hostname":"lab","user":"a","password":"not allowed"}]}"#;
        fs::write(&file, bad).unwrap();
        assert!(edit(&file, None, Some(&host)).is_err());
        assert_eq!(fs::read(&file).unwrap(), bad);
        fs::remove_dir_all(dir).unwrap();
    }
}

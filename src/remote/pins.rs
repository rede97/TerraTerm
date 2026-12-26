// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins refer to saved SSH entries. A missing or retargeted alias must never
//! turn into a direct network destination, even if its name resembles one.
use super::{Target, pairing_code, pairing_service};
use crate::{
    i18n::tr,
    profiles::SshHost,
    settings::{self, Settings},
};
use reconsole_platform_windows::device::Identity;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub alias: String,
    pub imported: bool,
    pub endpoint: String,
}

pub(crate) enum Access<'a> {
    Existing(&'a str),
    Pair(&'a str),
}

impl Source {
    pub fn from_host(h: &SshHost) -> Self {
        Self {
            alias: h.spec.alias.clone(),
            imported: h.imported,
            endpoint: h.endpoint.clone(),
        }
    }
    pub fn resolve<'a>(&self, settings: &'a Settings, hosts: &'a [SshHost]) -> Option<&'a SshHost> {
        let mut matches = settings.disabled.hosts(hosts).filter(|(_, h)| {
            self.imported == h.imported && self.alias == h.spec.alias && self.endpoint == h.endpoint
        });
        let (_, host) = matches.next()?;
        matches.next().is_none().then_some(host)
    }
    pub fn prepare<'a>(
        &self,
        settings: &Settings,
        hosts: &[SshHost],
        saved: impl Iterator<Item = &'a Pin>,
        path: &Path,
        service: &str,
        access: Access<'_>,
    ) -> io::Result<(Pin, Target)> {
        let service = match access {
            Access::Pair(value) if !pairing_code(value.trim()) => pairing_service(value.trim())
                .ok_or_else(|| io::Error::other(tr("Enter a valid pairing key or 8-digit code.")))?
                .to_owned(),
            _ => service.trim().to_ascii_lowercase(),
        };
        let key = match access {
            Access::Existing(key) => PathBuf::from(key.trim()),
            Access::Pair(_) => {
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(io::Error::other)?
                    .as_nanos();
                path.with_file_name(format!("device-{stamp:x}.rckey"))
            }
        };
        let pin = Pin {
            source: self.clone(),
            service,
            key,
            session: None,
            manage: matches!(access, Access::Pair(_)).then_some(true),
        };
        let target = pin.target(settings, hosts)?;
        pin.ensure_new(saved)?;
        if matches!(access, Access::Existing(_)) {
            Identity::open(&target.key, &target.service, false).map_err(|_| {
                io::Error::other(tr("Cannot open this device key for this service"))
            })?;
        }
        Ok((pin, target))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    pub source: Source,
    pub service: String,
    pub key: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    // A non-authoritative UI hint. ReConsole authorizes every operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manage: Option<bool>,
}

fn missing_profile() -> io::Error {
    io::Error::other(tr("SSH profile missing, changed or disabled"))
}

impl Pin {
    pub fn target(&self, settings: &Settings, hosts: &[SshHost]) -> io::Result<Target> {
        let h = self
            .source
            .resolve(settings, hosts)
            .ok_or_else(missing_profile)?;
        let target = Target {
            host: h.spec.clone(),
            imported: h.imported,
            service: self.service.clone(),
            key: self.key.clone(),
        };
        target.validate()?;
        Ok(target)
    }
    pub fn check_target(
        &self,
        settings: &Settings,
        hosts: &[SshHost],
        target: &Target,
    ) -> io::Result<()> {
        self.source
            .resolve(settings, hosts)
            .filter(|h| h.spec == target.host)
            .map(|_| ())
            .ok_or_else(missing_profile)
    }
    fn ensure_new<'a>(&self, mut saved: impl Iterator<Item = &'a Pin>) -> io::Result<()> {
        if saved.any(|p| p.source == self.source && p.service.eq_ignore_ascii_case(&self.service)) {
            return Err(io::Error::other(tr(
                "This host and service are already pinned",
            )));
        }
        Ok(())
    }
    pub fn save(self, path: &Path) -> io::Result<Vec<Pin>> {
        edit(path, |pins| {
            self.ensure_new(pins.iter())?;
            pins.push(self);
            Ok(())
        })
    }
    pub fn remove(&self, path: &Path) -> io::Result<Vec<Pin>> {
        edit(path, |pins| {
            pins.retain(|p| p != self);
            Ok(())
        })
    }
}

pub(crate) fn load(path: &Path) -> io::Result<Vec<Pin>> {
    settings::load(path)
}

fn edit(path: &Path, update: impl FnOnce(&mut Vec<Pin>) -> io::Result<()>) -> io::Result<Vec<Pin>> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let mut pins = load(path)?;
    update(&mut pins)?;
    settings::save(path, &pins)?;
    Ok(pins)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_requires_same_saved_profile_source_and_destination() {
        let mut hosts = Vec::new();
        let mut settings = Settings::default();
        let host = SshHost::new(
            crate::ssh::Host {
                alias: "lab".into(),
                hostname: "workbox".into(),
                ..Default::default()
            },
            false,
        );
        let pin = Source::from_host(&host);
        assert!(pin.resolve(&settings, &hosts).is_none());
        hosts.push(host);
        assert!(pin.resolve(&settings, &hosts).is_some());
        hosts[0].imported = true;
        assert!(pin.resolve(&settings, &hosts).is_none());
        hosts[0].imported = false;
        settings.disabled.ssh.insert("lab".into());
        assert!(pin.resolve(&settings, &hosts).is_none());
        settings.disabled.ssh.clear();
        hosts[0].endpoint = "other:22".into();
        assert!(pin.resolve(&settings, &hosts).is_none());
    }
}

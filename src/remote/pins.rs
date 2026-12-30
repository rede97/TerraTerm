// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins refer to saved SSH entries. A missing or retargeted alias must never
//! turn into a direct network destination, even if its name resembles one.
use super::{Compression, Target};
use crate::{
    i18n::tr,
    profiles::SshHost,
    settings::{self, Settings},
};
use serde::{Deserialize, Serialize, de::IgnoredAny};
use std::{fs::File, io, path::Path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub alias: String,
    pub imported: bool,
    pub endpoint: String,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedPin")]
pub(crate) struct Pin {
    pub source: Source,
    pub service: String,
    #[serde(skip_serializing_if = "is_auto")]
    pub compression: Compression,
}

fn is_auto(mode: &Compression) -> bool {
    *mode == Compression::Auto
}

// Accept only the known legacy fields. Never open their paths or carry them
// into an active connection or a subsequent save.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedPin {
    source: Source,
    service: String,
    #[serde(default)]
    compression: Compression,
    #[serde(rename = "key")]
    _key: Option<IgnoredAny>,
    #[serde(rename = "session")]
    _session: Option<IgnoredAny>,
    #[serde(rename = "manage")]
    _manage: Option<IgnoredAny>,
}

impl From<SavedPin> for Pin {
    fn from(saved: SavedPin) -> Self {
        Self {
            source: saved.source,
            service: saved.service,
            compression: saved.compression,
        }
    }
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
            jumps: h.jumps()?.into(),
            service: self.service.clone(),
            compression: self.compression,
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
        let h = self
            .source
            .resolve(settings, hosts)
            .ok_or_else(missing_profile)?;
        if self.service != target.service
            || h.spec != target.host
            || h.jumps()? != target.jumps.as_ref()
        {
            return Err(missing_profile());
        }
        Ok(())
    }
    pub fn matches_service(&self, source: &Source, service: &str) -> bool {
        self.source == *source && self.service.eq_ignore_ascii_case(service)
    }

    /// A local policy change needs no SSH profile. Validate new destinations
    /// before replacing a pin, but only connect as part of an explicit add.
    pub fn save(
        mut self,
        path: &Path,
        original: Option<&Pin>,
        settings: &Settings,
        hosts: &[SshHost],
    ) -> io::Result<(Vec<Pin>, Option<Target>)> {
        let connect = match original {
            None => Some(self.target(settings, hosts)?),
            Some(old) if old.matches_service(&self.source, &self.service) => {
                self.service.clone_from(&old.service);
                None
            }
            Some(_) => {
                self.target(settings, hosts)?;
                None
            }
        };
        let pins = edit(path, |pins| {
            if pins
                .iter()
                .any(|p| Some(p) != original && p.matches_service(&self.source, &self.service))
            {
                return Err(io::Error::other(tr(
                    "This host and service are already pinned",
                )));
            }
            if let Some(old) = original {
                let slot = pins.iter_mut().find(|p| *p == old).ok_or_else(|| {
                    io::Error::other(tr("This profile has changed. Reopen it and try again."))
                })?;
                *slot = self;
            } else {
                pins.push(self);
            }
            Ok(())
        })?;
        Ok((pins, connect))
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
    fn legacy_pins_keep_only_the_saved_destination() {
        let mut saved = serde_json::json!({
            "source": {"alias": "build", "imported": true, "endpoint": "dev@build:22"},
            "service": "lab",
            "key": "missing.rckey",
            "session": "old",
            "manage": false,
        });
        let pin: Pin = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(pin.compression, Compression::Auto);
        let clean = serde_json::to_value(&pin).unwrap();
        assert_eq!(
            clean,
            serde_json::json!({
                "source": saved["source"], "service": "lab"
            })
        );
        assert_eq!(serde_json::from_value::<Pin>(clean).unwrap(), pin);
        saved["unknown"] = true.into();
        assert!(serde_json::from_value::<Pin>(saved).is_err());
    }

    #[test]
    fn imported_pin_uses_resolved_login_and_rejects_later_identity_changes() {
        let mut settings = Settings::default();
        let mut hosts = [SshHost::new(
            crate::ssh::Host {
                alias: "build".into(),
                hostname: "build.example.org".into(),
                port: 2222,
                user: "builder".into(),
                identity_file: r"C:\keys\build".into(),
                ..Default::default()
            },
            true,
        )];
        let pin = Pin {
            source: Source::from_host(&hosts[0]),
            service: "lab".into(),
            compression: Compression::Auto,
        };
        let active = pin.target(&settings, &hosts).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pins.json");
        let other = Pin {
            service: "other".into(),
            ..pin.clone()
        };
        settings::save(&path, &vec![pin.clone(), other.clone()]).unwrap();
        let mut replacement = pin.clone();
        replacement.compression = Compression::On;
        let (_, connect) = replacement.save(&path, Some(&pin), &settings, &[]).unwrap();
        assert!(connect.is_none());
        let saved = load(&path).unwrap();
        let next = saved[0].target(&settings, &hosts).unwrap();
        assert_eq!(next.compression, Compression::On);
        assert_eq!(
            next, active,
            "compression must not change the active seat identity"
        );
        assert_eq!(saved[1], other);
        let mut replacement = pin.clone();
        replacement.compression = Compression::Off;
        assert!(
            replacement
                .clone()
                .save(&path, Some(&pin), &settings, &hosts)
                .is_err()
        );
        assert_eq!(load(&path).unwrap(), saved);
        replacement
            .save(&path, Some(&saved[0]), &settings, &hosts)
            .unwrap();
        assert_eq!(load(&path).unwrap()[0].compression, Compression::Off);
        assert_eq!(active.host.endpoint(), "builder@build.example.org:2222");
        assert_eq!(active.host.identity_file, r"C:\keys\build");
        hosts[0].spec.identity_file = r"C:\keys\other".into();
        assert!(pin.check_target(&settings, &hosts, &active).is_err());
        hosts[0].spec.identity_file = r"\\server\share\key".into();
        assert!(pin.target(&settings, &hosts).is_err());
        hosts[0].spec.identity_file.clear();
        settings.disabled.openssh.insert("build".into());
        assert!(pin.target(&settings, &hosts).is_err());
    }

    #[test]
    fn editing_a_remote_validates_the_destination_and_preserves_other_services() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pins.json");
        let settings = Settings::default();
        let hosts = ["build", "test"].map(|name| {
            SshHost::new(
                crate::ssh::Host {
                    alias: name.into(),
                    hostname: name.into(),
                    user: "dev".into(),
                    ..Default::default()
                },
                false,
            )
        });
        let old = Pin {
            source: Source::from_host(&hosts[0]),
            service: "lab".into(),
            compression: Compression::Off,
        };
        let (_, connect) = old.clone().save(&path, None, &settings, &hosts).unwrap();
        assert_eq!(connect.unwrap().compression, Compression::Off);
        let other = Pin {
            service: "stable".into(),
            ..old.clone()
        };
        other.clone().save(&path, None, &settings, &hosts).unwrap();
        let replace = |pin: Pin| pin.save(&path, Some(&old), &settings, &hosts);
        for name in ["STABLE", "-invalid"] {
            assert!(
                replace(Pin {
                    service: name.into(),
                    ..old.clone()
                })
                .is_err()
            );
        }
        let mut changed = Pin {
            source: Source::from_host(&hosts[1]),
            service: "ci".into(),
            compression: Compression::On,
        };
        changed.source.endpoint = "dev@changed:22".into();
        assert!(replace(changed.clone()).is_err());
        assert_eq!(load(&path).unwrap(), [old.clone(), other.clone()]);
        changed.source = Source::from_host(&hosts[1]);
        let (_, connect) = replace(changed.clone()).unwrap();
        assert!(connect.is_none());
        assert_eq!(load(&path).unwrap(), [changed, other]);
    }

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
        hosts.push(SshHost::new(hosts[0].spec.clone(), false));
        assert!(pin.resolve(&settings, &hosts).is_none());
        hosts.pop();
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

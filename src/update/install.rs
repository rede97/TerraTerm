// SPDX-License-Identifier: GPL-3.0-or-later
//! In-place updates are for the current user's registered Inno installation only.
use super::release::{self, Release};
use crate::{VERSION, profiles};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::null_mut,
};
use windows_sys::{
    Win32::{
        Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            SECURITY_ANONYMOUS,
        },
        System::{
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW},
            Threading::CREATE_NO_WINDOW,
        },
    },
    w,
};

fn registration(name: windows_sys::core::PCWSTR) -> Option<OsString> {
    let mut data = [0u16; 1024];
    let mut size = size_of_val(&data) as u32;
    // SAFETY: the key and value names are terminated; size is in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TerraTerm_is1"),
            name,
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let value = data.get(..size as usize / 2)?.strip_suffix(&[0])?;
    (!value.is_empty() && !value.contains(&0)).then(|| OsString::from_wide(value))
}

pub(crate) fn matches_directory(dir: &Path) -> bool {
    profiles::local_path(dir)
        && [w!("InstallLocation"), w!("Inno Setup: App Path")]
            .into_iter()
            .all(|name| registration(name).is_some_and(|path| Path::new(&path) == dir))
}

fn installed() -> bool {
    let Some(location) = registration(w!("InstallLocation")) else {
        return false;
    };
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    profiles::local_path(&exe)
        && exe == Path::new(&location).join("terraterm.exe")
        && registration(w!("DisplayVersion")).is_some_and(|v| v == VERSION)
}

#[derive(Clone)]
pub(super) struct Cache(PathBuf);

impl Cache {
    pub fn for_install(data: &Path) -> Option<Self> {
        if !installed() || !profiles::local_path(data) {
            return None;
        }
        let cache = Self(data.join("updates"));
        // Never remove unrelated files or a newer process's staged update.
        if cache.is_directory()
            && let Ok(entries) = fs::read_dir(&cache.0)
        {
            let current = super::current_version();
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(source) = name
                    .to_str()
                    .and_then(|s| s.strip_prefix("setup-from-"))
                    .and_then(|s| s.strip_suffix(".exe"))
                    .and_then(|s| Version::parse(s).ok())
                else {
                    continue;
                };
                if source < current {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Some(cache)
    }

    fn is_directory(&self) -> bool {
        self.0
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    }

    fn path(&self) -> PathBuf {
        self.0
            .join(concat!("setup-from-", env!("CARGO_PKG_VERSION"), ".exe"))
    }

    pub fn stage(
        &self,
        release: &Release,
        progress: impl FnMut(u8) -> io::Result<()>,
    ) -> io::Result<Prepared> {
        if !installed() || release.version <= super::current_version() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        fs::create_dir_all(&self.0)?;
        if !self.is_directory() {
            return Err(ErrorKind::InvalidInput.into());
        }
        // Serialize downloads across processes. A crash leaves only an untrusted
        // partial file; no path or checksum on disk authorizes execution.
        let _guard = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.0.join("download.lock"))?;
        let path = self.path();
        if path.exists() {
            match Prepared::verify(&path, release) {
                Ok(ready) => return Ok(ready),
                Err(e) if e.kind() == ErrorKind::InvalidData => fs::remove_file(&path)?,
                Err(e) => return Err(e),
            }
        }
        let partial = path.with_extension("part");
        if partial.try_exists()? {
            fs::remove_file(&partial)?;
        }
        let transfer = || {
            let mut file = File::options()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .open(&partial)?;
            release::download(release, &mut file, progress)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&partial, &path)
        };
        if let Err(e) = transfer() {
            let _ = fs::remove_file(partial);
            return Err(e);
        }
        Prepared::verify(&path, release)
    }
}

pub(crate) struct Prepared {
    path: PathBuf,
    // Deny writes and renames from the final hash through CreateProcessW.
    _image: File,
}

impl Prepared {
    fn verify(path: &Path, release: &Release) -> io::Result<Self> {
        let mut image = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .security_qos_flags(SECURITY_ANONYMOUS)
            .open(path)?;
        let meta = image.metadata()?;
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || !(1..=release::MAX_SETUP).contains(&meta.len())
        {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut hash = Sha256::new();
        let mut buf = [0; 64 * 1024];
        loop {
            let count = image.read(&mut buf)?;
            if count == 0 {
                break;
            }
            hash.update(&buf[..count]);
        }
        if hash.finalize()[..] != release.sha256 {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Self {
            path: path.to_owned(),
            _image: image,
        })
    }

    pub fn handoff(self) -> io::Result<()> {
        if !installed() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        // Setup checks the registration/version again after waiting for this
        // process. Do not inherit a terminal's working directory or handles.
        Command::new(&self.path)
            .current_dir(profiles::system_directory()?)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/NOCLOSEAPPLICATIONS",
                "/NORESTARTAPPLICATIONS",
                concat!("/TERRAUPDATE=", env!("CARGO_PKG_VERSION")),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_installer_must_match_fresh_digest_and_remain_immutable() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!("terra-verify-{}.exe", std::process::id()));
        let release = Release {
            version: Version::new(1, 2, 3),
            sha256: Sha256::digest(b"good").into(),
        };
        fs::write(&path, b"evil")?;
        assert!(
            matches!(Prepared::verify(&path, &release), Err(e) if e.kind()==ErrorKind::InvalidData)
        );
        fs::write(&path, b"good")?;
        let locked = Prepared::verify(&path, &release)?;
        assert!(File::create(&path).is_err());
        assert!(fs::remove_file(&path).is_err());
        drop(locked);
        fs::remove_file(path)
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! Only official Windows x64 installers are eligible. Stable never follows Beta.
mod http;

use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, ErrorKind::InvalidData, Read, Write},
};

const SETUP: &str = "terraterm-setup-x64.exe";
pub(super) const MAX_SETUP: u64 = 128 * 1024 * 1024;

pub(super) struct Release {
    pub version: Version,
    pub sha256: [u8; 32],
}

fn setup_path(version: &Version) -> String {
    format!("/rede97/TerraTerm/releases/download/v{version}/{SETUP}")
}

pub(super) fn latest(current: &Version) -> io::Result<Version> {
    let stable = stable_tag(&http::latest_location()?)?;
    select(current, stable, http::release_feed)
}

fn tag_version(location: &str) -> io::Result<Version> {
    let tag = location
        .strip_prefix(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/tag/v"))
        .ok_or(InvalidData)?;
    let version = Version::parse(tag).map_err(|_| InvalidData)?;
    if !version.build.is_empty()
        || version.major.max(version.minor).max(version.patch) > u16::MAX as u64
    {
        return Err(InvalidData.into());
    }
    Ok(version)
}

fn stable_tag(location: &str) -> io::Result<Version> {
    let version = tag_version(location)?;
    if !version.pre.is_empty() {
        return Err(InvalidData.into());
    }
    Ok(version)
}

fn beta(version: &Version) -> bool {
    version
        .pre
        .strip_prefix("beta.")
        .and_then(|n| n.parse::<u16>().ok())
        .is_some_and(|n| n > 0)
}

// Once a stable build catches up, exit the preview cycle even if the next
// cycle already has a beta. Stable clients never need the Atom feed.
fn select(
    current: &Version,
    mut best: Version,
    feed: impl FnOnce() -> io::Result<String>,
) -> io::Result<Version> {
    if !beta(current) || best > *current {
        return Ok(best);
    }

    use quick_xml::{Reader, events::Event};
    let xml = feed()?;
    let mut reader = Reader::from_str(&xml);
    let mut entry = false;
    loop {
        match reader.read_event().map_err(|_| InvalidData)? {
            Event::Start(e) if e.name().as_ref() == b"entry" => entry = true,
            Event::End(e) if e.name().as_ref() == b"entry" => entry = false,
            Event::Empty(e) | Event::Start(e) if entry && e.name().as_ref() == b"link" => {
                if let Some(href) = e.try_get_attribute("href").map_err(|_| InvalidData)?
                    && let Ok(url) = std::str::from_utf8(&href.value)
                    && let Ok(version) = tag_version(url)
                    && beta(&version)
                    && version > best
                {
                    best = version;
                }
            }
            Event::Eof if !entry => return Ok(best),
            Event::Eof => return Err(InvalidData.into()),
            _ => {}
        }
    }
}

// Pin both fetches to the same version, even if a new release appears
// during the transfer. The checksum file must name exactly our installer.
pub(super) fn installer(version: Version) -> io::Result<Release> {
    let (body, size) = http::asset(&format!("{}.sha256", setup_path(&version)))?;
    if !(1..=128).contains(&size) {
        return Err(InvalidData.into());
    }
    let mut text = String::with_capacity(size as usize);
    body.take(size + 1).read_to_string(&mut text)?;
    if text.len() as u64 != size {
        return Err(InvalidData.into());
    }
    Ok(Release {
        version,
        sha256: checksum(&text)?,
    })
}

fn checksum(text: &str) -> io::Result<[u8; 32]> {
    let line = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    let (hex, filename) = line.split_at_checked(64).ok_or(InvalidData)?;
    if filename
        .strip_prefix(" *")
        .or_else(|| filename.strip_prefix("  "))
        != Some(SETUP)
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(InvalidData.into());
    }
    let mut sha256 = [0; 32];
    for (byte, pair) in sha256.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
        *byte =
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).map_err(|_| InvalidData)?;
    }
    Ok(sha256)
}

pub(super) fn download(
    release: &Release,
    out: &mut File,
    mut progress: impl FnMut(u8) -> io::Result<()>,
) -> io::Result<()> {
    let (body, size) = http::asset(&setup_path(&release.version))?;
    write_verified(release, size, body, out, |n| {
        progress((n * 100 / size) as u8)
    })
}

fn write_verified(
    release: &Release,
    size: u64,
    mut body: impl Read,
    out: &mut impl Write,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    if !(1..=MAX_SETUP).contains(&size) {
        return Err(InvalidData.into());
    }
    let mut hash = Sha256::new();
    let mut written = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = body.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > size {
            return Err(InvalidData.into());
        }
        out.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        progress(written)?;
    }
    if written != size || hash.finalize()[..] != release.sha256 {
        return Err(InvalidData.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn accepts_only_the_official_stable_release_redirect() {
        let base = "https://github.com/rede97/TerraTerm/releases/tag/";
        assert_eq!(
            stable_tag(&format!("{base}v2.4.65535")).unwrap(),
            Version::new(2, 4, 65535)
        );
        for tag in [
            "1.0.0",
            "v1.2",
            "v1.02.3",
            "v1.0.0-rc.1",
            "v1.0.0-beta.1",
            "v1.0.0+build",
            "v65536.0.0",
            "v1.0.0/other",
        ] {
            assert!(stable_tag(&format!("{base}{tag}")).is_err(), "{tag}");
        }
        assert!(stable_tag("https://github.com/someone/TerraTerm/releases/tag/v1.2.3").is_err());
    }

    #[test]
    fn installed_version_controls_the_channel_and_graduates_to_stable() {
        let current = Version::parse("0.2.0-beta.2").unwrap();
        let older = Version::new(0, 1, 0);
        let stable = Version::new(0, 2, 0);
        let no_feed = || panic!("stable upgrades must not consult prereleases");
        assert_eq!(select(&older, older.clone(), no_feed).unwrap(), older);
        assert_eq!(select(&current, stable.clone(), no_feed).unwrap(), stable);
        assert_eq!(
            select(&current, Version::new(1, 0, 0), no_feed).unwrap(),
            Version::new(1, 0, 0)
        );

        let feed = r#"<feed>
            <link href="https://github.com/rede97/TerraTerm/releases/tag/v4.0.0-beta.1"/>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v0.2.0-beta.10"/></entry>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v0.2.0-beta.3"/></entry>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v9.0.0-rc.1"/></entry>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v9.0.0-beta.65536"/></entry>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v9.0.0-beta.0"/></entry>
            <entry><link href="https://github.com/rede97/TerraTerm/releases/tag/v9.0.0"/></entry>
            <entry><link href="https://github.com/other/TerraTerm/releases/tag/v9.0.0-beta.1"/></entry>
        </feed>"#;
        let next = select(&current, older.clone(), || Ok(feed.to_owned())).unwrap();
        assert_eq!(next, Version::parse("0.2.0-beta.10").unwrap());
        assert_eq!(
            setup_path(&next),
            "/rede97/TerraTerm/releases/download/v0.2.0-beta.10/terraterm-setup-x64.exe"
        );
        assert!(select(&current, older, || Ok("<feed><entry>".to_owned())).is_err());
    }

    #[test]
    fn verify_only_the_named_installer_in_a_single_checksum_record() {
        for suffix in [
            " *terraterm-setup-x64.exe\r\n",
            "  terraterm-setup-x64.exe\n",
        ] {
            assert_eq!(
                checksum(&format!("{HASH}{suffix}")).unwrap(),
                Sha256::digest(b"abc")[..]
            );
        }
        for record in [
            format!("{HASH}  wrong.exe"),
            format!("{HASH}  {SETUP}\n{HASH}  {SETUP}"),
            format!("+{} *{SETUP}", &HASH[1..]),
            format!("00 *{SETUP}"),
        ] {
            assert!(checksum(&record).is_err());
        }
    }

    #[test]
    fn verifies_all_bytes_and_reports_cumulative_writes() {
        let release = Release {
            version: Version::new(1, 0, 0),
            sha256: Sha256::digest(b"abc").into(),
        };
        for size in [0, MAX_SETUP + 1] {
            assert!(
                write_verified(&release, size, &b"abc"[..], &mut Vec::new(), |_| Ok(())).is_err()
            );
        }
        let mut output = Vec::new();
        let mut progress = Vec::new();
        let body = (&b"a"[..]).chain(&b"bc"[..]);
        write_verified(&release, 3, body, &mut output, |n| {
            progress.push(n);
            Ok(())
        })
        .unwrap();
        assert_eq!(output, b"abc");
        assert_eq!(progress, [1, 3]);
        let mut cancelled = Vec::new();
        let err = write_verified(
            &release,
            3,
            (&b"a"[..]).chain(&b"bc"[..]),
            &mut cancelled,
            |_| Err(io::ErrorKind::Interrupted.into()),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(cancelled, b"a");
        for body in [&b"abd"[..], b"ab", b"abcd"] {
            output.clear();
            let err = write_verified(&release, 3, body, &mut output, |_| Ok(())).unwrap_err();
            assert_eq!(err.kind(), InvalidData);
            assert!(output.len() <= 3);
        }
    }

    #[test]
    #[ignore = "downloads the current public installer from GitHub; never executes it"]
    fn live_github_setup() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

        let stable = latest(&Version::new(0, 0, 0))?;
        assert!(stable.pre.is_empty());
        let candidate = latest(&super::super::current_version())?;
        assert!(candidate >= stable);
        let release = installer(candidate)?;
        let path = std::env::temp_dir().join(format!("terraterm-check-{}.tmp", std::process::id()));
        let mut out = File::options()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(path)?;
        download(&release, &mut out, |_| Ok(()))?;
        assert!((1..=MAX_SETUP).contains(&out.metadata()?.len()));
        Ok(())
    }
}

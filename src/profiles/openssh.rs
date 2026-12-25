use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::net::Ipv6Addr;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use super::{Profile, directory_var, invalid, system_directory};

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn ssh(destination: &str) -> io::Result<Profile> {
    let bad = || invalid("Expected [user@]host[:port] or ssh://[user@]host[:port]");
    if destination.contains(char::is_control) {
        return Err(bad());
    }
    let s = destination.trim();
    let url = s
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ssh://"));
    let authority = if url {
        s[6..].strip_suffix('/').unwrap_or(&s[6..])
    } else {
        s
    };
    let (user, address) = match authority.split_once('@') {
        Some((user, address)) if identifier(user) => (Some(user), address),
        Some(_) => return Err(invalid("Enter only an SSH username, never a password")),
        None => (None, authority),
    };
    let (host, port) = if let Some(ip) = address.strip_prefix('[') {
        let (ip, suffix) = ip.split_once(']').ok_or_else(bad)?;
        ip.parse::<Ipv6Addr>().map_err(|_| bad())?;
        (
            ip,
            if suffix.is_empty() {
                None
            } else {
                Some(suffix.strip_prefix(':').ok_or_else(bad)?)
            },
        )
    } else if !url && address.parse::<Ipv6Addr>().is_ok() {
        (address, None)
    } else {
        let (host, port) = address
            .split_once(':')
            .map_or((address, None), |(h, p)| (h, Some(p)));
        if !identifier(host) {
            return Err(bad());
        }
        (host, port)
    };
    let exe = system_directory()?.join(r"OpenSSH\ssh.exe");
    let mut command = Vec::with_capacity(if port.is_some() { 5 } else { 3 });
    command.push(exe.to_string_lossy().into_owned());
    if let Some(port) = port {
        let number = port
            .parse::<u16>()
            .ok()
            .filter(|&n| n != 0 && !port.starts_with('+'))
            .ok_or_else(|| invalid("SSH port must be between 1 and 65535"))?;
        command.extend(["-p".into(), number.to_string()]);
    }
    command.push("--".into());
    command.push(match user {
        Some(user) => format!("{user}@{host}"),
        None => host.into(),
    });
    Ok(Profile {
        name: s.into(),
        command,
        cwd: None,
    })
}

// Only inspect Host and Include. All option evaluation, authentication, and
// conditional Match processing belong to OpenSSH, never to profile discovery.
fn directive(line: &str) -> Option<(bool, Vec<&str>)> {
    let line = line.trim_start();
    let (key, rest) = line.split_at(line.find([' ', '\t', '='])?);
    let is_host = key.eq_ignore_ascii_case("Host");
    if !is_host && !key.eq_ignore_ascii_case("Include") {
        return None;
    }
    let rest = rest.trim_start();
    let mut rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    let mut words = Vec::new();
    while !rest.is_empty() && !rest.starts_with('#') {
        let (word, tail) = match rest.as_bytes()[0] {
            q @ (b'"' | b'\'') => rest[1..].split_once(q as char)?,
            _ => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        words.push(word);
        rest = tail.trim_start();
    }
    Some((is_host, words))
}

// OpenSSH's common '*' and '?' patterns, without filesystem traversal.
fn matches(pattern: &str, text: &str) -> bool {
    let (mut pattern, mut text) = (pattern.chars(), text.chars());
    let mut star = None;
    loop {
        let p = pattern.next();
        if p == Some('*') {
            star = Some((pattern.clone(), text.clone()));
            continue;
        }
        let Some(c) = text.next() else {
            return p.is_none();
        };
        if p == Some('?') || p.is_some_and(|a| a.eq_ignore_ascii_case(&c)) {
            continue;
        }
        let Some((suffix, mut retry)) = star.take() else {
            return false;
        };
        if retry.next().is_none() {
            return false;
        }
        pattern = suffix.clone();
        text = retry.clone();
        star = Some((suffix, retry));
    }
}

fn literal_hosts<'a>(words: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    words.iter().copied().filter(move |host| {
        (identifier(host) || host.parse::<Ipv6Addr>().is_ok())
            && !words
                .iter()
                .filter_map(|p| p.strip_prefix('!'))
                .any(|p| matches(p, host))
    })
}

// Relative includes are always based at ~/.ssh, even in an included file.
// Support local user files and filename globs, not UNC paths, drive-relative
// paths, parent traversal, device names, streams, or wildcards in directories.
fn include_path(home: &Path, spec: &str) -> Option<PathBuf> {
    let path = Path::new(spec);
    let candidate = if let Ok(suffix) = path.strip_prefix("~") {
        home.join(suffix)
    } else if path.is_absolute() {
        path.to_owned()
    } else {
        home.join(".ssh").join(path)
    };
    let relative = candidate.strip_prefix(home).ok()?;
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return None;
        };
        let name = name.to_str()?;
        let stem = name.split('.').next()?.trim_end();
        if ["aux", "con", "prn", "nul", "conin$", "conout$"]
            .iter()
            .any(|s| stem.eq_ignore_ascii_case(s))
            || (stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()
                && (stem[..3].eq_ignore_ascii_case("com") || stem[..3].eq_ignore_ascii_case("lpt")))
            || name.contains([':', '\0'])
            || name.ends_with([' ', '.'])
            || (parts.peek().is_some() && name.contains(['*', '?']))
        {
            return None;
        }
    }
    candidate.file_name()?;
    Some(candidate)
}

#[derive(Default)]
struct Catalog {
    hosts: Vec<String>,
    seen: HashSet<String>,
    visited: HashSet<PathBuf>,
    bytes: usize,
}

impl Catalog {
    fn include(&mut self, home: &Path, spec: &str, depth: usize) {
        if depth > 16 || self.visited.len() >= 256 {
            return;
        }
        let Some(path) = include_path(home, spec) else {
            return;
        };
        let Some(parent) = path.parent() else { return };
        // Don't follow an included path through a symlink or junction to a
        // share. Check each component starting at the trusted user directory.
        let mut dir = home.to_owned();
        let Ok(relative) = parent.strip_prefix(home) else {
            return;
        };
        for part in relative.components() {
            dir.push(part);
            if !regular(&dir, true) {
                return;
            }
        }
        let Some(pattern) = path.file_name().and_then(|s| s.to_str()) else {
            return;
        };
        if !pattern.contains(['*', '?']) {
            self.read(home, path, depth);
            return;
        }
        let Ok(entries) = fs::read_dir(parent) else {
            return;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_name().to_str().is_some_and(|s| matches(pattern, s)))
            .map(|e| e.path())
            .collect();
        files.sort();
        for file in files {
            self.read(home, file, depth);
        }
    }

    fn read(&mut self, home: &Path, path: PathBuf, depth: usize) {
        const LIMIT: usize = 4 * 1024 * 1024;
        if self.bytes >= LIMIT || self.visited.len() >= 256 || !regular(&path, false) {
            return;
        }
        if !self.visited.insert(path.clone()) {
            return;
        }
        let Ok(file) = fs::File::open(path) else {
            return;
        };
        let mut text = String::new();
        if file
            .take((LIMIT - self.bytes + 1) as u64)
            .read_to_string(&mut text)
            .is_err()
        {
            return;
        }
        self.bytes += text.len();
        if self.bytes > LIMIT {
            return;
        }
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((host, words)) = directive(line) else {
                continue;
            };
            if host {
                for alias in literal_hosts(&words) {
                    if self.seen.insert(alias.to_lowercase()) {
                        self.hosts.push(alias.into());
                    }
                }
            } else {
                for spec in words {
                    self.include(home, spec, depth + 1);
                }
            }
        }
    }
}

fn regular(path: &Path, directory: bool) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && if directory { m.is_dir() } else { m.is_file() }
    })
}

pub fn ssh_hosts() -> Vec<String> {
    let mut catalog = Catalog::default();
    if let Some(home) = directory_var("USERPROFILE") {
        catalog.include(&home, "config", 0);
    }
    catalog.hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_uses_one_destination_and_a_separate_numeric_port() {
        let profile = ssh("alice@lab").unwrap();
        let exe = Path::new(&profile.command[0]);
        assert!(exe.is_absolute() && exe.ends_with(r"OpenSSH\ssh.exe"));
        assert_eq!(profile.command[1..], ["--", "alice@lab"]);
        assert_eq!(
            ssh("ssh://bob@[2001:db8::1]:2222/").unwrap().command[1..],
            ["-p", "2222", "--", "bob@2001:db8::1"]
        );
        assert_eq!(
            ssh("host:22").unwrap().command[1..],
            ["-p", "22", "--", "host"]
        );
        assert_eq!(ssh("::1").unwrap().command[1..], ["--", "::1"]);
    }

    #[test]
    fn rejects_options_credentials_commands_and_bad_ports() {
        for bad in [
            "",
            "-V",
            "-oProxyCommand=foo",
            "user@-F",
            "-v@host",
            "a@b@c",
            "ssh://u:p@h",
            "u%3Ap@host",
            "ssh://host/path",
            "host -J jump",
            "host\ncmd",
            "a;b",
            "host:0",
            "host:+1",
            "host:65536",
            "host:",
            "[host]:2222",
            "ssh://[::1]cmd",
        ] {
            assert!(ssh(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn enumerates_only_concrete_non_excluded_aliases() {
        let (host, words) =
            directive("  HoSt = lab \"office\" *.corp !la? prod* backup -v # note").unwrap();
        assert!(host);
        assert_eq!(
            literal_hosts(&words).collect::<Vec<_>>(),
            ["office", "backup"]
        );
        assert!(directive("HostName production").is_none());
        assert!(directive("# Host ignored").is_none());
    }

    #[test]
    fn resolves_local_includes_without_escaping_the_user_directory() {
        let home = Path::new(r"C:\Users\user");
        let (_, paths) = directive(r#"Include "work config/*.conf" ~/.ssh/test # ignore"#).unwrap();
        assert_eq!(
            include_path(home, paths[0]).unwrap(),
            home.join(r".ssh\work config\*.conf")
        );
        assert_eq!(
            include_path(home, paths[1]).unwrap(),
            home.join(r".ssh\test")
        );
        for p in [
            r"..\other",
            r"\\server\share\*",
            r"C:\Windows\*",
            "a:b",
            "*/test",
        ] {
            assert!(include_path(home, p).is_none(), "accepted {p:?}");
        }
        assert!(matches("*.conf", "work.CONF"));
        assert!(!matches("*.conf", "work.conf.bak"));
    }
}

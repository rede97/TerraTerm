use crate::ssh::Host;
use std::collections::{HashMap, HashSet};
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

fn parse(destination: &str) -> io::Result<(Option<&str>, &str, Option<u16>)> {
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
    let port = port
        .map(|port| {
            port.parse::<u16>()
                .ok()
                .filter(|&n| n != 0 && !port.starts_with('+'))
                .ok_or_else(|| invalid("SSH port must be between 1 and 65535"))
        })
        .transpose()?;
    Ok((user, host, port))
}

/// None is a non-SSH command. For an unrecognized invocation show just
/// “OpenSSH”, never a key filename, option value or remote command.
pub(crate) fn openssh_host(command: &[String]) -> Option<&str> {
    let (program, args) = command.split_first()?;
    let exe = Path::new(program).file_name()?.to_str()?;
    if !exe.eq_ignore_ascii_case("ssh.exe") && !exe.eq_ignore_ascii_case("ssh") {
        return None;
    }
    let mut args = args.iter().map(String::as_str);
    let destination = loop {
        match args.next() {
            Some("--") => break args.next(),
            Some("-F" | "-p" | "-l" | "-i" | "-o" | "-L" | "-R" | "-D" | "-J") => {
                args.next();
            }
            Some("-4" | "-6" | "-A" | "-a" | "-C" | "-t" | "-T" | "-v") => {}
            Some(s) if !s.starts_with('-') => break Some(s),
            _ => break None,
        }
    };
    Some(
        destination
            .and_then(|d| parse(d).ok())
            .map_or("", |(_, host, _)| host),
    )
}

pub fn embedded_host(destination: &str, hosts: &[SshHost]) -> io::Result<Host> {
    if let Some(saved) = hosts
        .iter()
        .find(|h| !h.imported && h.spec.alias.eq_ignore_ascii_case(destination.trim()))
    {
        return Ok(saved.spec.clone());
    }
    let (user, name, port) = parse(destination)?;
    let mut host = hosts
        .iter()
        .find(|h| h.spec.alias.eq_ignore_ascii_case(name))
        .map(|h| h.spec.clone())
        .unwrap_or_else(|| Host {
            alias: name.into(),
            hostname: name.into(),
            ..Host::default()
        });
    if let Some(user) = user {
        host.user = user.into();
    }
    if let Some(port) = port {
        host.port = port;
    }
    host.validate()?;
    Ok(host)
}

pub fn ssh(destination: &str) -> io::Result<Profile> {
    let (user, host, port) = parse(destination)?;
    let exe = system_directory()?.join(r"OpenSSH\ssh.exe");
    let mut command = Vec::with_capacity(if port.is_some() { 5 } else { 3 });
    command.push(exe.to_string_lossy().into_owned());
    if let Some(number) = port {
        command.extend(["-p".into(), number.to_string()]);
    }
    command.push("--".into());
    command.push(match user {
        Some(user) => format!("{user}@{host}"),
        None => host.into(),
    });
    Ok(Profile {
        name: destination.trim().into(),
        command,
        cwd: None,
    })
}

#[derive(Debug, PartialEq)]
pub struct SshHost {
    pub spec: Host,
    pub endpoint: String,
    pub imported: bool,
    route: Result<Vec<Host>, &'static str>,
}

impl SshHost {
    pub fn new(spec: Host, imported: bool) -> Self {
        Self {
            endpoint: spec.endpoint(),
            spec,
            imported,
            route: Ok(Vec::new()),
        }
    }

    pub fn jumps(&self) -> io::Result<&[Host]> {
        let jumps = self.route.as_deref().map_err(|&message| invalid(message))?;
        self.spec.validate()?;
        for hop in jumps {
            hop.validate()?;
        }
        Ok(jumps)
    }

    pub fn openssh(&self) -> io::Result<Profile> {
        // Native tabs still pass the original alias to OpenSSH.
        if self.imported {
            ssh(&self.spec.alias)
        } else {
            self.spec.openssh()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Directive {
    Host,
    Include,
    Match,
    HostName,
    User,
    Port,
    IdentityFile,
    ProxyJump,
    ProxyCommand,
}

fn directive(line: &str) -> Option<(Directive, Vec<&str>)> {
    let line = line.trim_start();
    let (key, rest) = line.split_at(line.find([' ', '\t', '=']).unwrap_or(line.len()));
    let kind = if key.eq_ignore_ascii_case("Host") {
        Directive::Host
    } else if key.eq_ignore_ascii_case("Include") {
        Directive::Include
    } else if key.eq_ignore_ascii_case("Match") {
        Directive::Match
    } else if key.eq_ignore_ascii_case("HostName") {
        Directive::HostName
    } else if key.eq_ignore_ascii_case("User") {
        Directive::User
    } else if key.eq_ignore_ascii_case("Port") {
        Directive::Port
    } else if key.eq_ignore_ascii_case("IdentityFile") {
        Directive::IdentityFile
    } else if key.eq_ignore_ascii_case("ProxyJump") {
        Directive::ProxyJump
    } else if key.eq_ignore_ascii_case("ProxyCommand") {
        Directive::ProxyCommand
    } else {
        return None;
    };
    let rest = rest.trim_start();
    let mut rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    let mut words = Vec::new();
    while !rest.is_empty() && !rest.starts_with('#') {
        let (word, tail) = match rest.as_bytes()[0] {
            q @ (b'"' | b'\'') => {
                let Some(pair) = rest[1..].split_once(q as char) else {
                    // A malformed proxy must not be mistaken for an absent proxy.
                    return Some((kind, Vec::new()));
                };
                pair
            }
            _ => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        words.push(word);
        rest = tail.trim_start();
    }
    Some((kind, words))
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

const MAX_JUMPS: usize = 16;
const INVALID_JUMP: &str = "Invalid or cyclic SSH ProxyJump route (maximum 16 hops).";
const UNRESOLVED: &str =
    "Remote cannot resolve conditional SSH options or unsupported Include files.";

#[derive(Clone, Copy, Default)]
struct Endpoint<'a> {
    user: Option<&'a str>,
    hostname: Option<&'a str>,
    port: Option<u16>,
    identity: Option<&'a str>,
    proxy: Option<Result<&'a str, &'static str>>,
    error: Option<&'static str>,
}

impl<'a> Endpoint<'a> {
    fn apply(&mut self, kind: Directive, value: Option<&'a str>) {
        // First value wins. ProxyJump and ProxyCommand occupy the same slot.
        // A conditional value cannot be used, but it can shadow a later default.
        match kind {
            Directive::User if self.user.is_some() => return,
            Directive::IdentityFile if self.identity.is_some() => return,
            Directive::HostName if self.hostname.is_some() => return,
            Directive::Port if self.port.is_some() => return,
            Directive::ProxyCommand | Directive::ProxyJump if self.proxy.is_some() => return,
            _ => {}
        }
        let Some(value) = value else {
            self.error = Some(UNRESOLVED);
            return;
        };
        match kind {
            Directive::User => self.user = Some(value),
            Directive::IdentityFile if value.is_empty() => {
                self.error = Some("Use an absolute local key path or ~/.ssh/key.");
            }
            Directive::IdentityFile => self.identity = Some(value),
            Directive::HostName => self.hostname = Some(value),
            Directive::Port => {
                // Preserve an invalid first Port for validation, never default to 22.
                self.port = Some(if value.starts_with('+') {
                    0
                } else {
                    value.parse().unwrap_or(0)
                });
            }
            Directive::ProxyCommand if !value.eq_ignore_ascii_case("none") => {
                self.proxy = Some(Err(
                    "Remote does not support ProxyCommand. Use ProxyJump instead.",
                ));
            }
            Directive::ProxyCommand | Directive::ProxyJump => self.proxy = Some(Ok(value)),
            _ => unreachable!(),
        }
    }

    fn route(
        self,
        alias: &str,
        local_user: &str,
        lookup: impl Fn(&str) -> Self,
    ) -> Result<Vec<Host>, &'static str> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let mut hops = Vec::<Host>::new();
        let mut proxy = self.proxy;
        while let Some(value) = proxy {
            let value = value?;
            if value.eq_ignore_ascii_case("none") {
                break;
            }
            // Like -J a,b: the explicit prefix routes us to b. Only a needs
            // its own configured proxy. Walk backwards to expand it iteratively.
            for address in value.rsplit(',') {
                if hops.len() == MAX_JUMPS {
                    return Err(INVALID_JUMP);
                }
                let (user, name, port) = parse(address).map_err(|_| INVALID_JUMP)?;
                if name.eq_ignore_ascii_case("none")
                    || name.eq_ignore_ascii_case(alias)
                    || hops.iter().any(|h| h.alias.eq_ignore_ascii_case(name))
                {
                    return Err(INVALID_JUMP);
                }
                let mut options = lookup(name);
                if let Some(error) = options.error {
                    return Err(error);
                }
                proxy = options.proxy;
                options.user = user.or(options.user);
                options.port = port.or(options.port);
                hops.push(options.resolve(name.into(), local_user));
            }
        }
        hops.reverse();
        Ok(hops)
    }

    fn resolve(&self, alias: String, local_user: &str) -> Host {
        let host = self.hostname.unwrap_or(&alias);
        let hostname = host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .filter(|s| s.parse::<Ipv6Addr>().is_ok())
            .unwrap_or(host)
            .replace("%h", &alias);
        Host {
            alias,
            hostname,
            user: self.user.unwrap_or(local_user).into(),
            port: self.port.unwrap_or(22),
            identity_file: self
                .identity
                .filter(|v| !v.eq_ignore_ascii_case("none"))
                .unwrap_or_default()
                .into(),
            forwards: Vec::new(),
        }
    }
}

struct Scope {
    parent: Option<usize>,
    patterns: Vec<String>,
}

impl Scope {
    fn accepts(&self, alias: &str) -> bool {
        let mut included = false;
        for pattern in &self.patterns {
            if let Some(excluded) = pattern.strip_prefix('!') {
                if matches(excluded, alias) {
                    return false;
                }
            } else if !included {
                included = matches(pattern, alias);
            }
        }
        included
    }
}

#[derive(Default)]
struct Catalog {
    hosts: Vec<String>,
    index: HashMap<String, usize>,
    scopes: Vec<Scope>,
    // None denotes a conditional option or an Include we could not safely read.
    options: Vec<(Option<usize>, Directive, Option<String>)>,
    // Different Host blocks can include the same fragment with different scope.
    visited: HashSet<(PathBuf, Option<usize>)>,
    bytes: usize,
}

impl Catalog {
    fn include(&mut self, home: &Path, spec: &str, depth: usize, parent_scope: Option<usize>) {
        if self
            .try_include(home, spec, depth, parent_scope)
            .is_err_and(|e| e.kind() != io::ErrorKind::NotFound)
        {
            self.options.push((parent_scope, Directive::Include, None));
        }
    }

    fn try_include(
        &mut self,
        home: &Path,
        spec: &str,
        depth: usize,
        parent_scope: Option<usize>,
    ) -> io::Result<()> {
        if depth > 16
            || spec.contains(['%', '[', ']'])
            || spec.contains("${")
            || (spec.starts_with('~') && !Path::new(spec).starts_with("~"))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = include_path(home, spec).ok_or(io::ErrorKind::InvalidInput)?;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        // Don't follow an included path through a symlink or junction to a
        // share. Check each component starting at the trusted user directory.
        let mut dir = home.to_owned();
        let relative = parent
            .strip_prefix(home)
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        for part in relative.components() {
            dir.push(part);
            regular(&dir, true)?;
        }
        let pattern = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidInput)?;
        if !pattern.contains(['*', '?']) {
            return self.read(home, path, depth, parent_scope);
        }
        let mut files = Vec::new();
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_str()
                .is_some_and(|s| matches(pattern, s))
            {
                files.push(entry.path());
            }
        }
        files.sort();
        for file in files {
            // An unreadable fragment blocks Remote, not enumeration of native tabs.
            if self.read(home, file, depth, parent_scope).is_err() {
                self.options.push((parent_scope, Directive::Include, None));
            }
        }
        Ok(())
    }

    fn read(
        &mut self,
        home: &Path,
        path: PathBuf,
        depth: usize,
        parent: Option<usize>,
    ) -> io::Result<()> {
        const LIMIT: usize = 4 * 1024 * 1024;
        if self.bytes >= LIMIT || self.visited.len() >= 256 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        regular(&path, false)?;
        if !self.visited.insert((path.clone(), parent)) {
            return Ok(());
        }
        let mut text = String::new();
        fs::File::open(path)?
            .take((LIMIT - self.bytes + 1) as u64)
            .read_to_string(&mut text)?;
        self.bytes += text.len();
        if self.bytes > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.parse(home, &text, depth, parent);
        Ok(())
    }

    fn parse(&mut self, home: &Path, text: &str, depth: usize, parent: Option<usize>) {
        let mut scope = parent;
        let mut conditional = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((kind, words)) = directive(line) else {
                continue;
            };
            match kind {
                Directive::Host => {
                    conditional = false;
                    if words.is_empty() {
                        self.options.push((parent, kind, None));
                    }
                    for alias in literal_hosts(&words) {
                        if self.accepts(parent, alias)
                            && let std::collections::hash_map::Entry::Vacant(entry) =
                                self.index.entry(alias.to_lowercase())
                        {
                            entry.insert(self.hosts.len());
                            self.hosts.push(alias.into());
                        }
                    }
                    scope = Some(self.scopes.len());
                    self.scopes.push(Scope {
                        parent,
                        patterns: words.into_iter().map(str::to_lowercase).collect(),
                    });
                }
                Directive::Match => {
                    // Don't execute Match exec, run ssh -G, or make DNS queries.
                    // Only an unconditional Match all restores global defaults.
                    conditional =
                        !matches!(words.as_slice(), [word] if word.eq_ignore_ascii_case("all"));
                    scope = parent;
                }
                _ if conditional => self.options.push((scope, kind, None)),
                Directive::Include => {
                    if words.is_empty() {
                        self.options.push((scope, kind, None));
                    }
                    for spec in words {
                        self.include(home, spec, depth + 1, scope);
                    }
                }
                _ => {
                    let value = match words.as_slice() {
                        [value] if !value.contains(char::is_control) => *value,
                        _ => "",
                    };
                    self.options.push((scope, kind, Some(value.into())));
                }
            }
        }
    }

    fn accepts(&self, mut scope: Option<usize>, alias: &str) -> bool {
        while let Some(i) = scope {
            let rule = &self.scopes[i];
            if !rule.accepts(alias) {
                return false;
            }
            scope = rule.parent;
        }
        true
    }

    fn finish(mut self, local_user: &str) -> Vec<SshHost> {
        let hosts = std::mem::take(&mut self.hosts);
        let mut endpoints = vec![Endpoint::default(); hosts.len()];
        let mut defaults = Vec::new();
        for &(scope, kind, ref value) in &self.options {
            let value = value.as_deref();
            // A typical config has one literal Host per block. Avoid scanning
            // every alias for each of those blocks; only globs need a scan.
            if let Some(i) = scope
                && let [pattern] = self.scopes[i].patterns.as_slice()
                && !pattern.contains(['*', '?', '!'])
            {
                if let Some(&idx) = self.index.get(pattern)
                    && self.accepts(self.scopes[i].parent, pattern)
                {
                    endpoints[idx].apply(kind, value);
                }
            } else {
                defaults.push((scope, kind, value));
                for (alias, &idx) in &self.index {
                    if self.accepts(scope, alias) {
                        endpoints[idx].apply(kind, value);
                    }
                }
            }
        }
        let lookup = |name: &str| {
            if let Some(&idx) = self.index.get(&name.to_lowercase()) {
                return endpoints[idx];
            }
            // A jump need not have a literal Host entry.
            let mut options = Endpoint::default();
            for &(scope, kind, value) in &defaults {
                if self.accepts(scope, name) {
                    options.apply(kind, value);
                }
            }
            options
        };
        hosts
            .into_iter()
            .zip(&endpoints)
            .map(|(alias, opts)| {
                let route = opts.route(&alias, local_user, lookup);
                let mut host = SshHost::new(opts.resolve(alias, local_user), true);
                host.route = route;
                host
            })
            .collect()
    }
}

fn regular(path: &Path, directory: bool) -> io::Result<()> {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    let m = fs::symlink_metadata(path)?;
    let expected = if directory { m.is_dir() } else { m.is_file() };
    if !expected || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

pub fn ssh_hosts() -> Vec<SshHost> {
    let mut catalog = Catalog::default();
    if let Some(home) = directory_var("USERPROFILE") {
        catalog.include(&home, "config", 0, None);
    }
    catalog.finish(&std::env::var("USERNAME").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_identifies_the_ssh_host_without_exposing_options_or_remote_commands() {
        let quick = ssh("ssh://user@lab:2200").unwrap();
        assert_eq!(openssh_host(&quick.command), Some("lab"));
        let saved = Host {
            alias: "gateway".into(),
            hostname: "2001:db8::3".into(),
            user: "dev".into(),
            identity_file: r"C:\keys\private".into(),
            forwards: vec![Default::default()],
            ..Host::default()
        };
        assert_eq!(
            openssh_host(&saved.openssh().unwrap().command),
            Some("2001:db8::3")
        );
        let remote = ["SSH.EXE", "-J", "jump", "team@lab", "secret"].map(String::from);
        assert_eq!(openssh_host(&remote), Some("lab"));
        let unknown = ["ssh", "-unknown", "secret"].map(String::from);
        assert_eq!(openssh_host(&unknown), Some(""));
        assert_eq!(
            openssh_host(&["cmd.exe", "/c", "ssh"].map(String::from)),
            None
        );
    }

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
        assert_eq!(host, Directive::Host);
        assert_eq!(
            literal_hosts(&words).collect::<Vec<_>>(),
            ["office", "backup"]
        );
        assert_eq!(
            directive("HostName production").unwrap().0,
            Directive::HostName
        );
        assert!(directive("# Host ignored").is_none());
    }

    #[test]
    fn endpoints_follow_aliases_includes_and_first_matching_options() {
        let home =
            std::env::temp_dir().join(format!("terraterm-ssh-catalog-{}", std::process::id()));
        let config = home.join(".ssh");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&config).unwrap();
        fs::write(
            config.join("config"),
            "\
Host lab* !lab2
    User alice
Host lab lab2
    Include shared.conf
    Port 2022
Host lab
    HostName=192.0.2.7
    User ignored
Host LAB2
    HostName 2001:db8::1
Match exec \"must not run\"
    User ignored
Host extra
    HostName %h.example.org
 Host mirror
     Include shared.conf
 Host direct
Match all
    Port 22
",
        )
        .unwrap();
        fs::write(
            config.join("shared.conf"),
            "Port 2222\nHost lab2\n User bob\n ProxyJump lab\n",
        )
        .unwrap();
        let mut catalog = Catalog::default();
        catalog.include(&home, "config", 0, None);
        let hosts = catalog.finish("local");
        fs::remove_dir_all(home).unwrap();
        let rows: Vec<_> = hosts
            .iter()
            .map(|h| (h.spec.alias.as_str(), h.endpoint.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("lab", "alice@192.0.2.7:2222"),
                ("lab2", "bob@[2001:db8::1]:2222"),
                ("extra", "local@extra.example.org:22"),
                ("mirror", "local@mirror:2222"),
                ("direct", "local@direct:22"),
            ]
        );
        assert_eq!(hosts[0].openssh().unwrap().command[1..], ["--", "lab"]);
        assert_eq!(
            hosts[1].jumps().unwrap(),
            std::slice::from_ref(&hosts[0].spec)
        );
        assert_eq!(
            embedded_host("lab", &hosts).unwrap().endpoint(),
            "alice@192.0.2.7:2222"
        );
        assert_eq!(
            embedded_host("nina@lab:2200", &hosts).unwrap().endpoint(),
            "nina@192.0.2.7:2200"
        );
    }

    fn catalog(text: &str) -> Vec<SshHost> {
        let mut catalog = Catalog::default();
        catalog.parse(Path::new(r"C:\Users\user"), text, 0, None);
        catalog.finish("local")
    }

    #[test]
    fn resolves_jump_chains_overrides_and_wildcard_only_hops() {
        let hosts = catalog(
            "\
 Host target
     ProxyJump=alice@GW:2022,other.corp,bob@[2001:db8::1]:2222
     ProxyCommand ignored
 Host gw
     HostName gateway.example
     User gwuser
     Port 2200
     IdentityFile C:/keys/gateway
     ProxyJump edge
 Host *.corp
     HostName %h.example
     Port 2223
 Host *
     User common
     Port 2201
 ",
        );
        let hops = hosts[0].jumps().unwrap();
        assert_eq!(
            hops.iter().map(Host::endpoint).collect::<Vec<_>>(),
            [
                "common@edge:2201",
                "alice@gateway.example:2022",
                "common@other.corp.example:2223",
                "bob@[2001:db8::1]:2222",
            ]
        );
        assert_eq!(hops[1].identity_file, "C:/keys/gateway");
    }

    #[test]
    fn first_proxy_option_wins_including_none() {
        let hosts = catalog(
            "\
 Host direct
     ProxyCommand NoNe
 Host gate
     ProxyJump none
 Host target
 Host *
     ProxyJump gate
     ProxyCommand ignored
 ",
        );
        assert!(hosts[0].jumps().unwrap().is_empty());
        assert!(hosts[1].jumps().unwrap().is_empty());
        assert_eq!(
            hosts[2].jumps().unwrap(),
            std::slice::from_ref(&hosts[1].spec)
        );
    }

    #[test]
    fn remote_never_falls_back_to_direct_or_default_port() {
        for options in [
            "ProxyCommand cmd /c echo proxy\nProxyJump none",
            "ProxyJump",
            "ProxyJump \"unterminated",
            "ProxyJump a b",
            "ProxyJump a,,b",
            "ProxyJump a:0",
            "ProxyJump bad@port:hello",
            "ProxyJump %h",
            "ProxyJump gateway\nHost gateway\nProxyCommand command",
            "ProxyJump gateway\nHost gateway\nProxyJump TARGET",
            "ProxyJump gateway\nHost gateway\nPort invalid",
            "Port invalid\nPort 2222",
            "Port 65536",
            "Port",
            "Match exec \"not a command\"\nProxyJump gateway",
            "Match host target\nProxyCommand command",
            "Include ../outside",
        ] {
            let hosts = catalog(&format!("Host target\n{options}\n"));
            assert!(hosts[0].jumps().is_err(), "accepted {options:?}");
        }
        let mut config = String::from("Host target\nProxyJump gw0\n");
        for i in 0..MAX_JUMPS {
            config.push_str(&format!("Host gw{i}\nProxyJump gw{}\n", i + 1));
        }
        assert!(catalog(&config)[0].jumps().is_err());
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

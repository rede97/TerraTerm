// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve only the logical line under Ctrl+pointer. Terminal data is untrusted:
//! detection never probes files, resolves hosts or invokes an application.
mod directory;
pub(crate) use directory::Folder;

use super::{Point, Screen, Span, glyphs};
use std::{
    fmt,
    ops::Range,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Web(String),
    File(PathBuf),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Web(url) => f.write_str(url),
            Self::File(path) => path.display().fmt(f),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub span: Span,
    pub target: Target,
}

fn prefix<'a>(s: &'a str, head: &str) -> Option<&'a str> {
    s.get(..head.len())?
        .eq_ignore_ascii_case(head)
        .then(|| &s[head.len()..])
}

fn drive(s: &str) -> bool {
    matches!(
        s.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
    )
}

fn valid_path(path: &str) -> bool {
    let rest = if drive(path) { &path[2..] } else { path };
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !rest.contains([':', '<', '>', '"', '|', '?', '*'])
        && !rest.contains(crate::remote::control)
}

fn file_uri(uri: &str) -> Option<std::borrow::Cow<'_, str>> {
    let (host, path) = uri.split_once('/')?;
    if !host.is_empty()
        && !host.eq_ignore_ascii_case("localhost")
        && !host.eq_ignore_ascii_case(crate::settings::computer_name())
    {
        return None;
    }
    let path = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?;
    (drive(&path) && valid_path(&path)).then_some(path)
}

fn location(mut path: &str) -> &str {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((name, line)) = path.rsplit_once("#L")
        && line
            .split_once("-L")
            .map_or_else(|| number(line), |(a, b)| number(a) && number(b))
    {
        return name;
    }
    // File references in build logs and agents: path:line[:column] or path:first-last.
    for _ in 0..2 {
        let Some((name, line)) = path.rsplit_once(':') else {
            break;
        };
        if !line
            .split_once('-')
            .map_or_else(|| number(line), |(a, b)| number(a) && number(b))
        {
            break;
        }
        path = name;
    }
    path
}

fn target(s: &str, root: Option<&Path>) -> Option<Target> {
    if s.is_empty() || s.contains(crate::remote::control) || s.contains(['"', '<', '>']) {
        return None;
    }
    let www = prefix(s, "www.").is_some();
    if let Some(rest) = prefix(s, "https://")
        .or_else(|| prefix(s, "http://"))
        .or(www.then_some(s))
    {
        let host = rest.split(['/', '?', '#']).next()?;
        if host.is_empty()
            || host.contains('@')
            || s.contains('\\')
            || s.contains(char::is_whitespace)
        {
            return None;
        }
        return Some(Target::Web(if www {
            format!("https://{s}")
        } else {
            s.to_owned()
        }));
    }
    let root = root?;
    let decoded;
    let path = if let Some(uri) = prefix(s, "file://") {
        decoded = file_uri(location(uri))?;
        decoded.as_ref()
    } else {
        let path = location(s);
        if !valid_path(path) || !path.contains(['/', '\\', '.']) {
            return None;
        }
        path
    };
    let joined = root.join(path);
    if !crate::profiles::local_path(&joined) {
        return None;
    }
    // Windows resolves both separator styles and collapses . and .. here.
    // Do this before hit testing/preview, not just when invoking Explorer.
    let path = std::path::absolute(joined).ok()?;
    crate::profiles::local_path(&path).then_some(Target::File(path))
}

fn trim_end(mut s: &str) -> &str {
    if matches!(s.rsplit(['/', '\\']).next(), Some("." | "..")) {
        return s;
    }
    s = s.trim_end_matches([
        '.', ',', ';', ':', '!', '?', '，', '。', '；', '：', '！', '？',
    ]);
    for (left, right) in [('(', ')'), ('[', ']'), ('{', '}'), ('（', '）')] {
        if s.ends_with(right) {
            let excess = s
                .matches(right)
                .count()
                .saturating_sub(s.matches(left).count());
            for _ in 0..excess {
                let Some(shorter) = s.strip_suffix(right) else {
                    break;
                };
                s = shorter;
            }
        }
    }
    s
}

fn plain(line: &str, at: usize, root: Option<&Path>) -> Option<(Range<usize>, Target)> {
    let before = &line[..at];
    // Prefer quoted arguments so a space in a path is also a clickable cell.
    if let Some((quote, ch)) = before.rmatch_indices(['"', '\'', '`']).next() {
        let start = quote + ch.len();
        if let Some((arg, _)) = line[start..].split_once(ch)
            && at < start + arg.len()
            && let Some(dest) = target(arg, root)
        {
            return Some((start..start + arg.len(), dest));
        }
    }
    // A standalone drive path can contain spaces on either side of the hit.
    let full = line.trim();
    if root.is_some() && drive(full) && full.contains(' ') {
        let start = line.len() - line.trim_start().len();
        let range = start..start + full.len();
        if range.contains(&at)
            && let Some(dest) = target(full, root)
        {
            return Some((range, dest));
        }
    }
    let delim = |c: char| c.is_whitespace() || "\"'`<>|，。；：‘’“”《》".contains(c);
    let start = before
        .rfind(delim)
        .map_or(0, |i| i + line[i..].chars().next().unwrap().len_utf8());
    let start = before[start..].rfind("](").map_or(start, |i| start + i + 2);
    let tail = line[start..].trim_start_matches(['(', '[', '{', '（']);
    let start = line.len() - tail.len();
    let word = trim_end(tail.split(delim).next()?);
    let range = start..start + word.len();
    range.contains(&at).then_some(())?;
    Some((range, target(word, root)?))
}

pub(crate) fn at(screen: &Screen, point: Point) -> Option<Hit> {
    let first = screen.first_visible();
    let row = point.row.checked_sub(first)? as usize;
    if row >= screen.visible_rows() {
        return None;
    }
    let mut start = row;
    let mut end = row;
    while start > 0 && screen.line(start - 1).wrapped {
        start -= 1;
    }
    while end + 1 < screen.visible_rows() && screen.line(end).wrapped {
        end += 1;
    }
    let cells = || {
        (start..=end).flat_map(|i| {
            let row = first + i as u64;
            glyphs(screen.line(i)).map(move |g| (row, g))
        })
    };
    let root = screen.file_root.as_ref().map(Folder::path);
    let mut text = String::new();
    let mut offset = None;
    let mut explicit: Option<(u16, Span)> = None;
    for (row, g) in cells() {
        let cell = Point { row, col: g.start };
        let over = row == point.row && (g.start..g.end).contains(&point.col);
        if let Some((id, span)) = explicit
            && (id != g.link || g.text.is_none())
        {
            if span.start <= point && point < span.end {
                return Some(Hit {
                    span,
                    target: target(screen.links.get(&id)?, root)?,
                });
            }
            explicit = None;
        }
        if g.link != 0 && g.text.is_some() {
            let (_, span) = explicit.get_or_insert((g.link, Span::between(cell, cell)));
            span.end = Point { row, col: g.end };
            text.push('\0');
        } else {
            if over {
                g.text?;
                offset = Some(text.len());
            }
            text.push_str(g.text.unwrap_or("\0"));
        }
        if text.len() > 16 * 1024 {
            return None;
        }
    }
    if let Some((id, span)) = explicit
        && span.start <= point
        && point < span.end
    {
        return Some(Hit {
            span,
            target: target(screen.links.get(&id)?, root)?,
        });
    }
    let (range, target) = plain(&text, offset?, root)?;
    // Never launch a URL truncated at the bottom of the viewport.
    if range.end == text.len() && screen.line(end).wrapped {
        return None;
    }
    let mut span = Span::between(point, point);
    let mut byte = 0;
    for (row, g) in cells() {
        if byte == range.start {
            span.start = Point { row, col: g.start };
        }
        byte += if g.link == 0 {
            g.text.map_or(1, str::len)
        } else {
            1
        };
        if byte >= range.end {
            span.end = Point { row, col: g.end };
            return Some(Hit { span, target });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_pty::protocol::Size;

    #[test]
    fn wrapped_url_uses_cell_columns_and_trims_only_unpaired_punctuation() {
        let size = Size {
            cols: 16,
            rows: 4,
            width: 160,
            height: 80,
        };
        let screen = Screen::preview(
            size,
            Default::default(),
            "中 (https://example.org/a(b)?x=1&y=2).",
        );
        let hit = at(&screen, Point { row: 1, col: 3 }).unwrap();
        assert_eq!(
            hit.target,
            Target::Web("https://example.org/a(b)?x=1&y=2".into())
        );
        assert_eq!(hit.span.start, Point { row: 0, col: 4 });
        assert_eq!(
            super::super::selected(&screen, hit.span),
            hit.target.to_string()
        );
        assert!(at(&screen, hit.span.end).is_none());
        assert!(at(&screen, Point { row: 0, col: 1 }).is_none());
    }

    #[test]
    fn local_files_resolve_against_the_supplied_folder_not_the_desktop_process() {
        let root = Some(Path::new(r"D:\work"));
        for (line, needle, expected) in [
            (
                r#"error "C:\项目 文件\a.rs:15:7""#,
                " 文件",
                r"C:\项目 文件\a.rs",
            ),
            (
                "file:///D:/My%20Files/%E4%B8%AD.txt",
                "Files",
                "D:/My Files/中.txt",
            ),
            (r"--> src\main.rs:32:4", "main", r"D:\work\src\main.rs"),
            ("./src/lib.rs:20-35", "lib", r"D:\work\src\lib.rs"),
            ("../docs/guide.md#L4-L9", "guide", r"D:\docs\guide.md"),
            (
                r#""..\中文 目录\文档.txt""#,
                "文档",
                r"D:\中文 目录\文档.txt",
            ),
            (r".\folder\..\README.md", "README", r"D:\work\README.md"),
            (".gitignore", "git", r"D:\work\.gitignore"),
            (r"..\..", "..", r"D:\"),
            (r"src\bin\", "bin", r"D:\work\src\bin"),
            (
                r"C:\My Folder\my file.txt",
                "my file",
                r"C:\My Folder\my file.txt",
            ),
            (r"open C:\源码\", "源码", r"C:\源码\"),
        ] {
            let pos = line.find(needle).unwrap();
            assert_eq!(
                plain(line, pos, root).unwrap().1,
                Target::File(expected.into()),
                "{line}"
            );
            assert!(plain(line, pos, None).is_none(), "remote: {line}");
        }
        assert_eq!(
            plain("see [docs](https://example.org)", 15, None)
                .unwrap()
                .1,
            Target::Web("https://example.org".into())
        );
        assert_eq!(
            plain("www.example.org", 3, None).unwrap().1,
            Target::Web("https://www.example.org".into())
        );
    }

    fn local_screen() -> Screen {
        let mut screen = Screen::preview(
            Size {
                cols: 80,
                rows: 5,
                width: 800,
                height: 100,
            },
            Default::default(),
            "",
        );
        screen.file_root = Some(Folder::new(r"D:\launch".into()));
        screen
    }

    #[test]
    fn local_directory_reports_can_cross_reads_and_do_not_enable_remote_files() {
        for report in [
            "\x1b]7;file:///D:/new%20folder\x1b\\",
            "\x1b]7;file://localhost/D:/new%20folder\x07",
            "\x1b]9;9;\"D:\\new folder\"\x1b\\",
            "\x1b]9;9;D:\\new folder\x07",
        ] {
            let mut screen = local_screen();
            screen.feed_frame(b"./src/main.rs:12");
            let point = Point { row: 0, col: 4 };
            let old = screen.content_revision;
            for b in report.as_bytes() {
                screen.feed_frame(std::slice::from_ref(b));
            }
            assert_ne!(screen.content_revision, old);
            assert_eq!(
                at(&screen, point).unwrap().target,
                Target::File(r"D:\new folder\src\main.rs".into())
            );
            screen.file_root = None;
            screen.feed_frame(report.as_bytes());
            assert!(at(&screen, point).is_none());
        }
    }

    #[test]
    fn invalid_reports_and_other_osc_messages_cannot_redirect_a_relative_link() {
        let mut screen = local_screen();
        for invalid in [
            "\x1b]7;file://foreign/D:/foreign\x07",
            "\x1b]7;file:///D:/bad%00name\x07",
            "\x1b]9;9;\\\\other\\share\x07",
            "\x1b]9;9;\\\\?\\C:\\device\x07",
            "\x1b]9;9;C:relative\x07",
            "\x1b]0;D:\\title\x07",
            "\x1b]9;9;D:\\interrupted\x1b[0m",
        ] {
            screen.feed_frame(invalid.as_bytes());
        }
        screen.feed_frame(b"src/main.rs");
        let hit = at(&screen, Point { row: 0, col: 4 }).unwrap();
        assert_eq!(hit.target, Target::File(r"D:\launch\src\main.rs".into()));
    }

    #[test]
    fn standard_prompt_tracks_cd_and_survives_a_fullscreen_program() {
        for prompt in [r"PS D:\项目 根目录>", r"D:\项目 根目录>"] {
            let mut screen = local_screen();
            screen.feed_frame(prompt.as_bytes());
            screen.feed_frame(b"\x1b[?1049h\x1b[HC:\\not-a-shell>\r\n../src/lib.rs");
            let hit = at(&screen, Point { row: 1, col: 4 }).unwrap();
            assert_eq!(hit.target, Target::File(r"D:\src\lib.rs".into()));
            screen.feed_frame(b"\x1b[?1049l\r\nreadme.md");
            assert_eq!(
                at(&screen, Point { row: 1, col: 3 }).unwrap().target,
                Target::File(r"D:\项目 根目录\readme.md".into())
            );
        }
    }

    #[test]
    fn terminal_output_cannot_dispatch_shell_verbs_or_network_paths() {
        for value in [
            r"\\server\share\test.txt",
            r"\\?\C:\test.txt",
            "file://server/path",
            "file:///C:/a%00b",
            "file:///C:/a%0Ab",
            "file:///%2F%2Fserver/name",
            "http://user@another.host/",
            "https://",
            "http://site/\r\ncmd",
            "javascript:alert(1)",
            "ms-settings:windowsupdate",
            "shell:appsFolder",
            "data:text/plain,test",
            r"C:\test.txt:other",
            "https://evil.\u{202e}org",
        ] {
            assert!(
                target(value, Some(Path::new(r"D:\work"))).is_none(),
                "{value:?}"
            );
        }
    }
}

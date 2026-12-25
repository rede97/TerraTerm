// SPDX-License-Identifier: GPL-3.0-or-later
// Before ReConsole generated instance IDs, TerraTerm used the launcher PID
// and Unix microseconds in unpadded lowercase hex. Never match a prefix alone.
pub(crate) fn generated(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("terra-") else {
        return false;
    };
    let Some((pid, stamp)) = rest.strip_prefix("tmp-").unwrap_or(rest).split_once('-') else {
        return false;
    };
    !pid.is_empty()
        && !pid.starts_with('0')
        && pid.len() <= 8
        && stamp.len() == 13
        && !stamp.starts_with('0')
        && pid
            .bytes()
            .chain(stamp.bytes())
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_only_generated_legacy_names() {
        for name in ["terra-f04-663785c974a11", "terra-tmp-1234-663785c974a11"] {
            assert!(super::generated(name));
        }
        for name in [
            "terra-work",
            "terra-tmp-work",
            "terra-project-663785c974a11",
            "terra-ff-2026",
            "terra-0001-663785c974a11",
            "terra-ab-663785c974a11-dev",
        ] {
            assert!(!super::generated(name));
        }
    }
}

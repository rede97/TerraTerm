// SPDX-License-Identifier: GPL-3.0-or-later
//! English is the source language; localized catalogs fall back to it.
mod zh_cn;

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lang {
    /// The system's interface language.
    #[default]
    Auto,
    ZhCn,
    EnUs,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Auto, Lang::ZhCn, Lang::EnUs];

    /// What the language picker calls it, in the language it names.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("Follow the system"),
            Self::ZhCn => zh_cn::NAME,
            Self::EnUs => "English",
        }
    }
}

static CHINESE: AtomicBool = AtomicBool::new(false);

/// Sets the language the interface shows in.
pub fn set(lang: Lang) {
    let resolved = match lang {
        Lang::Auto => system(),
        other => other,
    };
    CHINESE.store(resolved == Lang::ZhCn, Ordering::Relaxed);
}

pub fn locale() -> cpui::Locale {
    if CHINESE.load(Ordering::Relaxed) {
        cpui::Locale::zh_cn()
    } else {
        cpui::Locale::en()
    }
}

/// The system's interface language: Chinese for a Chinese Windows, English
/// otherwise.
fn system() -> Lang {
    #[cfg(windows)]
    {
        // The low ten bits of the user's UI language are its primary language
        // id, and 0x04 is Chinese.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == 0x04 {
            return Lang::ZhCn;
        }
        return Lang::EnUs;
    }
    #[cfg(not(windows))]
    {
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_default();
        if locale.to_lowercase().starts_with("zh") {
            Lang::ZhCn
        } else {
            Lang::EnUs
        }
    }
}

pub fn tr(text: &'static str) -> &'static str {
    if CHINESE.load(Ordering::Relaxed) {
        zh_cn::translate(text)
    } else {
        text
    }
}

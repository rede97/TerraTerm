// SPDX-License-Identifier: GPL-3.0-or-later
//! TerraTerm: a CPUI workspace for ReConsole's registered, persistent sessions.
mod activity;
mod i18n;
mod pages;
mod profiles;
mod scrollback;
pub mod serial;
mod settings;
mod terminal;
mod text;
mod ui;
mod workspace;

/// The app version, shown on the welcome watermark and in Settings → General.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use ui::app::{TerraTerm, run};
pub use workspace::{Launch, Options};

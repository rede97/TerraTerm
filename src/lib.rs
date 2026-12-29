// SPDX-License-Identifier: GPL-3.0-or-later
//! TerraTerm: a CPUI workspace for ReConsole's registered, persistent sessions.
mod activity;
mod diagnostics;
mod i18n;
mod keymap;
mod pages;
#[cfg(terra_perf)]
mod perf;
mod profiles;
mod recent;
mod remote;
mod schemes;
mod scrollback;
mod serial;
mod service;
mod settings;
mod shared;
mod ssh;
mod terminal;
mod text;
mod ui;
mod update;
mod workspace;

/// The app version, shown on the welcome watermark and in Settings → General.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[doc(hidden)]
pub use service::maintenance::review_installation;
pub use ui::app::{TerraTerm, run};
pub use workspace::{Launch, Options};

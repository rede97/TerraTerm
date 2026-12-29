// SPDX-License-Identifier: GPL-3.0-or-later
//! Window actions and command routing. Keyboard and search share the same targets.
use super::{
    Tab,
    palette::Page,
    session::{Kind, Open, Session},
};
use crate::{
    keymap::Command, profiles::Profile, serial, settings::Bookmark, workspace::StopTarget,
};
use std::path::PathBuf;

#[derive(Clone)]
pub(super) enum RemoteChoice {
    Shell(usize),
    Browse(Option<usize>),
    Serial(usize),
    Edit(Option<usize>),
    Refresh,
    Enter(String),
    More(String),
    Here,
    Back,
}

#[derive(Clone)]
pub(super) enum Action {
    Show(Page),
    Flyout,
    Dashboard,
    LoadHosts,
    NewRemote(Box<crate::remote::Target>, Option<crate::remote::Location>),
    RemoteChoice(RemoteChoice),
    ConfirmClear(Option<Box<crate::remote::Target>>),
    EditRemote(Box<crate::remote::Target>, crate::remote::catalog::Edit),
    ServiceSettings,
    Inspect(Box<Session>, bool),
    Access(Box<Open>),
    Claim(String),
    OpenWith(PathBuf),
    Replay(String),
    ForgetRecent(String),
    ClearRecent,
    Settings,
    CloseTab(String),
    Default,
    ToggleResident(usize),
    Duplicate(u32),
    MoveToWindow(u32),
    EndUnmarked,
    DetachAll,
    Select(String),
    Split,
    Merge,
    Details(String),
    Detach(String),
    Start(Profile),
    StartSsh(usize),
    OpenSsh(Profile),
    Embedded(Box<crate::ssh::Host>),
    Forwards(String),
    Forward(String, crate::ssh::Forward, bool),
    Find,
    Fullscreen,
    Zen,
    NewProfile,
    NewSsh,
    OpenFolder(Option<Profile>),
    SerialPort(String),
    SerialRecipe(serial::Settings),
    SerialEdit(String),
    ConnectSerial(Option<Bookmark>, Box<serial::Draft>),
    Stop(StopTarget),
    Window,
    Close,
}

impl Action {
    pub(super) fn choose_recent(entry: &crate::recent::Entry) -> Self {
        match &entry.serial {
            Some(link) => Self::SerialRecipe(link.clone()),
            None => Self::OpenWith(entry.directory.clone()),
        }
    }

    pub fn keeps_palette(&self, sessions: bool) -> bool {
        matches!(
            self,
            Self::ForgetRecent(_)
                | Self::ClearRecent
                | Self::RemoteChoice(_)
                | Self::OpenWith(_)
                | Self::Forward(..)
        ) || sessions && matches!(self, Self::Stop(_))
    }
    pub fn keeps_dashboard(&self) -> bool {
        matches!(
            self,
            Self::Dashboard
                | Self::LoadHosts
                | Self::ConfirmClear(_)
                | Self::Inspect(..)
                | Self::Stop(_)
                | Self::ForgetRecent(_)
                | Self::EditRemote(..)
                | Self::ClearRecent
        )
    }
}

impl Command {
    pub(super) fn is_picker(self) -> bool {
        matches!(
            self,
            Self::Palette
                | Self::Sessions
                | Self::Dashboard
                | Self::Recent
                | Self::Tabs
                | Self::Choose
                | Self::Ssh
                | Self::Forwards
        )
    }

    pub(super) fn shortcut(self, tab: Option<&Tab>, recent: &[String]) -> Option<Action> {
        // Pane handles these directly so that selection and IME focus win.
        if matches!(self, Self::Find | Self::Copy | Self::SelectAll) {
            return None;
        }
        self.action(tab, recent)
    }

    pub(super) fn action(self, tab: Option<&Tab>, recent: &[String]) -> Option<Action> {
        use Action::*;
        let target = || tab.map(|tab| tab.mark.name.clone()).unwrap_or_default();
        Some(match self {
            Self::Palette => Show(Page::Commands),
            Self::Tabs => Show(Page::Tabs),
            Self::Sessions => Show(Page::Sessions),
            Self::Dashboard => Dashboard,
            Self::Recent => Show(Page::Recent),
            Self::Choose => Show(Page::Local),
            Self::OpenFolder => OpenFolder(None),
            Self::NewTab => Default,
            Self::Settings => Settings,
            Self::CloseTab => CloseTab(target()),
            Self::Detach => Detach(target()),
            Self::PreviousTab | Self::OldestTab => {
                let [older @ .., previous, _] = recent else {
                    return None;
                };
                Select(
                    if self == Self::PreviousTab {
                        previous
                    } else {
                        older.first().unwrap_or(previous)
                    }
                    .clone(),
                )
            }
            Self::NewWindow => Window,
            Self::Fullscreen => Fullscreen,
            Self::Zen => Zen,
            Self::Ssh => Show(Page::Ssh),
            Self::QuickSsh => Show(Page::QuickSsh),
            Self::Forwards if tab?.kind() == Kind::Russh => Forwards(target()),
            Self::SerialSettings if tab?.kind() == Kind::Serial => SerialEdit(target()),
            Self::Serial => Show(Page::Serial),
            Self::Details => Details(target()),
            Self::Find => Find,
            Self::Forwards | Self::SerialSettings | Self::Copy | Self::SelectAll => return None,
        })
    }
}

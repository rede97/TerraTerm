// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::{remote, shared::Connection, ui::dashboard::Open};

impl TerraTerm {
    /// Prefer the live tab, even when it is in another native window. An
    /// explicit request for input must never be satisfied by a read-only tab.
    pub(super) fn locate(&mut self, ui: &mut Ui<'_>, index: usize, open: Open) -> io::Result<()> {
        if let Some((window, name)) = self.windows.iter().find_map(|w| {
            w.tabs
                .iter()
                .find(|tab| open.matches(tab))
                .map(|t| (w.window, t.mark.name.clone()))
        }) {
            let destination = self
                .windows
                .iter_mut()
                .find(|w| w.window == window)
                .unwrap();
            destination.chrome.reset();
            destination.select(&name);
            self.focus = Some(window);
            ui.waker().wake();
            return Ok(());
        }
        let viewer = if let (Some(target), remote::Launch::Attach { name, pid }) =
            (&open.target, &open.launch)
        {
            self.windows
                .iter()
                .flat_map(|w| &w.tabs)
                .find(|tab| {
                    tab.pane.shared().is_some_and(|c| {
                        c.read_only() && c.session() == Some((Some(target), name.as_str(), *pid))
                    })
                })
                .map(|tab| tab.pane.id())
        } else {
            None
        };
        let workspace = &mut self.windows[index];
        let viewport = workspace.viewport(ui);
        let size = pane::render::Layout::new(ui, viewport, &workspace.settings).size;
        let conn = match (open.target, open.launch) {
            (None, remote::Launch::Attach { name, pid }) => {
                return workspace.send(Job::Claim(name, pid, size));
            }
            (None, remote::Launch::Observe { name, pid }) => {
                Connection::observe(&workspace.runtime, name, pid, ui.waker())?
            }
            (None, remote::Launch::Replay(_) | remote::Launch::Profile { .. }) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    tr("Choose a saved host"),
                ));
            }
            (Some(target), launch) => Connection::Remote(remote::Connection::open(
                target,
                launch,
                size.cols,
                size.rows,
                ui.waker(),
            )?),
        };
        let view = conn.read_only();
        let pane = Pane::new(Terminal::participant(conn, size), size);
        if let Some(old) = viewer {
            self.handoffs.push((old, pane.id()));
        }
        let label = if view {
            format!("{} · {}", tr("Read only"), open.label)
        } else {
            open.label
        };
        let mark = Bookmark {
            name: format!("peer:{}", pane.id()),
            label,
            pid: 0,
            session_id: None,
        };
        workspace.insert(mark, pane, false, None);
        Ok(())
    }

    // Keep the viewer live until the host acknowledges the interactive seat.
    // A busy host or a read-only key must not cost the user their view.
    pub(super) fn finish_handoffs(&mut self) {
        self.handoffs.retain(|&(old, new)| {
            let Some(Connection::Remote(client)) = self
                .windows
                .iter()
                .flat_map(|w| &w.tabs)
                .find(|tab| tab.pane.id() == new)
                .and_then(|t| t.pane.shared())
            else {
                return false;
            };
            if !client.ready {
                return true;
            }
            for w in &mut self.windows {
                if let Some(index) = w.tabs.iter().position(|t| t.pane.id() == old) {
                    w.remove(index);
                    break;
                }
            }
            false
        });
    }
}

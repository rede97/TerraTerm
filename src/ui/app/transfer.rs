// SPDX-License-Identifier: GPL-3.0-or-later
//! Window-local input, app-local ownership. Only a confirmed release queues a
//! transfer; no pane leaves its workspace while a native window is opening.
use super::{
    AppControl, BAR_H, Launch, Mode, Store, TerraTerm, Ui, Window, Workspace, chrome, io, tr,
};
use std::{num::NonZeroIsize, time::Duration};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ScreenToClient,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WindowFromPoint,
        },
    },
};

#[derive(Default)]
pub(super) struct State {
    handle: Option<NonZeroIsize>,
    scale: f32,
    hover: Option<Hover>,
    pending: Option<Request>,
    next_window: u64,
    retire: bool,
    focus: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Hover {
    window: Window,
    x: f32,
    primary: u32,
}

struct Block {
    ids: Vec<u32>,
    primary: usize,
}

enum Request {
    Open {
        tabs: Option<Block>,
        point: Option<POINT>,
    },
    Merge {
        tabs: Block,
        window: Window,
        before: Option<u32>,
    },
}

pub(super) struct Opening {
    window: Window,
    source: Window,
    store: Store,
    tabs: Option<Block>,
    point: Option<POINT>,
}

fn unavailable() -> io::Error {
    io::Error::other(tr("Could not move tabs"))
}

impl Block {
    fn selected(index: usize, selection: &[usize], pane: impl Fn(usize) -> u32) -> Self {
        match selection.binary_search(&index) {
            Ok(primary) => Self {
                ids: selection.iter().copied().map(pane).collect(),
                primary,
            },
            Err(_) => Self {
                ids: vec![pane(index)],
                primary: 0,
            },
        }
    }

    // Unrelated tabs can close during a pending worker operation. Never move a
    // replacement occupying the old index or commit only part of a selection.
    fn available<'a>(
        &self,
        mut candidates: impl Iterator<Item = (u32, &'a str)>,
        occupied: impl Fn(&str) -> bool,
    ) -> bool {
        self.ids.iter().all(|id| {
            candidates
                .find(|(pane, _)| pane == id)
                .is_some_and(|(_, name)| !occupied(name))
        })
    }
}

impl Workspace {
    pub(super) fn new_window(&mut self) {
        self.transfer.pending = Some(Request::Open {
            tabs: None,
            point: None,
        });
    }

    pub(super) fn move_to_window(&mut self, id: u32) {
        if let Some(tabs) = self.block(id) {
            self.transfer.pending = Some(Request::Open {
                tabs: Some(tabs),
                point: None,
            });
        }
    }

    fn block(&self, id: u32) -> Option<Block> {
        let index = self.tabs.iter().position(|t| t.pane.id() == id)?;
        Some(Block::selected(index, self.chrome.selection(), |i| {
            self.tabs[i].pane.id()
        }))
    }

    fn can_transfer(&self) -> bool {
        !self.close_pending
            && !self.exporting()
            && self.restoring.is_none()
            && !self.chrome.captured()
            && self.picker.is_none()
            && !self.dashboard.modal()
            && !self.palette.open()
    }

    fn open_workspace(
        &mut self,
        ui: &Ui<'_>,
        store: Store,
        tabs: Option<Block>,
    ) -> io::Result<Self> {
        let mut next = Self::empty(
            ui.window(),
            self.instance.clone(),
            self.runtime.clone(),
            store,
            self.settings.clone(),
            self.remote.pool.clone(),
            self.writer_pool.clone(),
        );
        // New windows and tear-offs can both use this immutable snapshot.
        // An empty or invalidated source still discovers on the new worker.
        next.catalog.local = self.catalog.local.clone();
        if let Some(tabs) = tabs {
            next.connect(ui)?;
            next.warm_catalog()?;
            self.move_into(&mut next, tabs, None)?;
        } else {
            next.initial = Some((Launch::New, None));
        }
        Ok(next)
    }

    fn move_into(
        &mut self,
        target: &mut Self,
        block: Block,
        before: Option<u32>,
    ) -> io::Result<()> {
        let at = match before {
            Some(id) => target
                .tabs
                .iter()
                .position(|t| t.pane.id() == id)
                .ok_or_else(unavailable)?,
            None => target.tabs.len(),
        };
        if !self.can_transfer()
            || self.busy()
            || !target.can_transfer()
            || !block.available(
                self.tabs
                    .iter()
                    .map(|t| (t.pane.id(), t.mark.name.as_str())),
                |name| target.tabs.iter().any(|t| t.mark.name == name),
            )
        {
            return Err(unavailable());
        }

        // All fallible setup precedes removal. Append backwards to keep source
        // indices valid, then insert the block at the gap with one rotation.
        let count = block.ids.len();
        let focus = at + block.primary;
        let end = target.tabs.len();
        target.tabs.reserve(count);
        let mut ids = block.ids.into_iter().rev().peekable();
        for i in (0..self.tabs.len()).rev() {
            if ids.next_if_eq(&self.tabs[i].pane.id()).is_some() {
                target.tabs.push(self.remove(i));
                if ids.peek().is_none() {
                    break;
                }
            }
        }
        target.tabs[end..].reverse();
        target.tabs[at..].rotate_right(count);
        target.groups.insert_block(at, count, focus);
        target.chrome.received(at, count, focus);
        for i in at..at + count {
            if i != focus {
                target.recent.push(target.tabs[i].mark.name.clone());
            }
        }
        target.select(&target.tabs[focus].mark.name.clone());
        target.transfer.focus = true;
        // Persistence errors are post-commit. Never discard the receiving
        // window (and its live panes) just because a layout could not be saved.
        if let Err(e) = target.persist() {
            target.message = Some(e.to_string());
        }
        if let Err(e) = self.persist() {
            self.message = Some(e.to_string());
        }
        self.transfer.retire = self.tabs.is_empty() && !self.dirty && !target.dirty;
        Ok(())
    }
}

impl TerraTerm {
    pub(super) fn prepare_window(&mut self, ui: &mut Ui<'_>) -> bool {
        let Some(opening) = self.opening.take_if(|o| o.window == ui.window()) else {
            return true;
        };
        let Some(source) = self.windows.iter_mut().find(|w| w.window == opening.source) else {
            ui.close_window();
            return false;
        };
        match source.open_workspace(ui, opening.store, opening.tabs) {
            Ok(next) => {
                if let Some(point) = opening.point {
                    place_window(ui, point);
                }
                self.windows.push(next);
                ui.waker().wake();
                true
            }
            Err(e) => {
                source.message = Some(e.to_string());
                ui.close_window();
                ui.waker().wake();
                false
            }
        }
    }

    fn hit_window(&self, source: usize, primary: u32, screen: POINT) -> Option<Hover> {
        // SAFETY: compare the topmost hit with our own handles first. Never
        // inspect another process or target a window behind an opaque window.
        let hit = unsafe { WindowFromPoint(screen) };
        let handle = NonZeroIsize::new(hit as isize)?;
        let target = self
            .windows
            .iter()
            .find(|w| w.transfer.handle == Some(handle))?;
        if target.window == self.windows[source].window || target.mode != Mode::Window {
            return None;
        }
        let mut p = screen;
        // SAFETY: matched a workspace owned by this UI thread; p is writable.
        if unsafe { ScreenToClient(hit, &mut p) } == 0 {
            return None;
        }
        let scale = target.transfer.scale;
        let y = p.y as f32 / scale;
        if p.x < 0 || y < 0. || (y >= BAR_H && !target.tabs.is_empty()) {
            return None;
        }
        Some(Hover {
            window: target.window,
            x: p.x as f32 / scale,
            primary,
        })
    }

    pub(super) fn transfer_frame(&mut self, ui: &mut Ui<'_>, index: usize) {
        let current = &mut self.windows[index];
        if ui.window() != current.window {
            return;
        }
        current.transfer.handle = chrome::handle(ui);
        current.transfer.scale = ui.scale_factor();
        let departure = current.chrome.take_departure();
        let hit = departure.and_then(|(id, point)| self.hit_window(index, id, point));
        let hover = if ui.input().released { None } else { hit };
        if self.windows[index].transfer.hover != hover {
            self.windows[index].transfer.hover = hover;
            ui.waker().wake();
        }
        if ui.input().released
            && let Some((id, point)) = departure
            && let Some(tabs) = self.windows[index].block(id)
        {
            let request = if let Some(hit) = hit {
                let target = self
                    .windows
                    .iter()
                    .find(|w| w.window == hit.window)
                    .unwrap();
                let at = target.chrome.incoming_index(hit.x, target.tabs.is_empty());
                Request::Merge {
                    tabs,
                    window: hit.window,
                    before: target.tabs.get(at).map(|t| t.pane.id()),
                }
            } else {
                Request::Open {
                    tabs: Some(tabs),
                    point: Some(point),
                }
            };
            self.windows[index].transfer.pending = Some(request);
        }
        if let Some((i, hover)) = self.windows.iter().enumerate().find_map(|(i, w)| {
            let hover = w.transfer.hover?;
            (hover.window == ui.window()).then_some((i, hover))
        }) && let Ok([source, target]) = self.windows.get_disjoint_mut([i, index])
            && target.can_transfer()
            && let Some(tab) = source.tabs.iter().find(|t| t.pane.id() == hover.primary)
        {
            target.chrome.preview_incoming(
                ui,
                hover.x,
                target.tabs.is_empty(),
                source.chrome.selection().len(),
                tab.label(),
                target.settings.skin,
            );
        }
        if let Err(e) = self.dispatch_transfer(ui, index) {
            ui.toast(e).danger();
        }
    }

    fn dispatch_transfer(&mut self, ui: &mut Ui<'_>, index: usize) -> io::Result<()> {
        let source = &mut self.windows[index];
        let Some(request) = source.transfer.pending.take() else {
            return Ok(());
        };
        if source.close_pending || ui.input().cancel || ui.take_key(cpui::Key::Escape) {
            return Ok(());
        }
        // Reconcile in-flight starts/stops and serial configuration in their
        // original workers. Either window may consume its reply first.
        let moving = !matches!(request, Request::Open { tabs: None, .. });
        if self.opening.is_some() || moving && (source.busy() || source.chrome.captured()) {
            source.transfer.pending = Some(request);
            ui.request_repaint_after(Duration::from_millis(32));
            return Ok(());
        }
        match request {
            Request::Merge {
                tabs,
                window,
                before,
            } => {
                let target = self
                    .windows
                    .iter()
                    .position(|w| w.window == window)
                    .ok_or_else(unavailable)?;
                let [source, target] = self.windows.get_disjoint_mut([index, target]).unwrap();
                if target.busy() && target.can_transfer() {
                    source.transfer.pending = Some(Request::Merge {
                        tabs,
                        window,
                        before,
                    });
                    ui.request_repaint_after(Duration::from_millis(32));
                    return Ok(());
                }
                source.move_into(target, tabs, before)?;
            }
            Request::Open { tabs, point } => {
                source.transfer.next_window += 1;
                let window =
                    Window::named(("terminal", source.window, source.transfer.next_window));
                let mut store = Store::open(&source.instance, false)?;
                if point.is_some() {
                    // An explicit tear-off takes precedence over a saved position.
                    store.startup.window = None;
                }
                let mut options = source.window_options(store.startup.window);
                if store.startup.window.is_none() {
                    if let Some(monitor) = ui.window_monitor() {
                        options.size = super::placement::default_size(monitor.work_area);
                    }
                    if point.is_some() {
                        options.centered = false;
                    } else if let Some((x, y)) = ui.window_position() {
                        options = options.position(x + 32., y + 32.);
                    }
                }
                self.opening = Some(Opening {
                    window,
                    source: source.window,
                    store,
                    tabs,
                    point,
                });
                ui.open_window(window, options);
            }
        }
        ui.waker().wake();
        Ok(())
    }

    pub(super) fn update_transfers(&mut self, app: &mut AppControl<'_>) {
        if let Some(failed) = self.opening.take_if(|o| !app.windows().contains(&o.window))
            && let Some(source) = self.windows.iter_mut().find(|w| w.window == failed.source)
        {
            source.message = Some(tr("Could not open a new window").into());
        }
        for w in &mut self.windows {
            if std::mem::take(&mut w.transfer.focus) {
                app.focus_window(w.window);
            }
            if std::mem::take(&mut w.transfer.retire)
                && w.tabs.is_empty()
                && !w.dirty
                && !w.busy()
                && !w.exporting()
                && w.picker.is_none()
                && w.profile_launch.is_none()
            {
                app.close_window(w.window);
            }
        }
    }
}

/// A screen origin cannot be scaled by the source window's DPI. Position the
/// still-hidden HWND in physical coordinates before CPUI shows its first frame.
fn place_window(ui: &Ui<'_>, point: POINT) {
    let Some(hwnd) = chrome::handle(ui) else {
        return;
    };
    // SAFETY: the window is live on this thread and the OS writes only to
    // stack-owned monitor metadata and the two DPI outputs.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let (mut dx, mut dy) = (0, 0);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) >= 0 {
            dx as f32 / 96.
        } else {
            ui.scale_factor()
        };
        let area = info.rcWork;
        let (width, height) = ui.window_size();
        let x = origin(point.x, 96., width, scale, area.left, area.right);
        let y = origin(point.y, BAR_H / 2., height, scale, area.top, area.bottom);
        SetWindowPos(
            hwnd.get() as _,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

fn origin(cursor: i32, grab: f32, size: f32, scale: f32, low: i32, high: i32) -> i32 {
    let edge = high - (size * scale).round() as i32;
    (cursor - (grab * scale).round() as i32).clamp(low, edge.max(low))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_click_only_carries_a_selection_containing_the_clicked_tab() {
        let ids = [17, 11, 13, 19];
        let block = Block::selected(2, &[0, 2, 3], |i| ids[i]);
        assert_eq!(block.ids, [17, 13, 19]);
        assert_eq!(block.primary, 1);
        let remaining = [(17, "a"), (13, "c"), (19, "d")];
        assert!(block.available(remaining.into_iter(), |_| false));
        assert!(!block.available(remaining.into_iter(), |name| name == "c"));
        let replaced = [(17, "a"), (11, "b"), (23, "c"), (19, "d")];
        assert!(!block.available(replaced.into_iter(), |_| false));
        let other = Block::selected(1, &[0, 2, 3], |i| ids[i]);
        assert_eq!(other.ids, [11]);
        assert_eq!(other.primary, 0);
    }

    #[test]
    #[ignore = "requires RECONSOLE_TEST_HOST pointing to the persistent OpenConsole.exe"]
    fn live_group_tear_off_and_merge_keep_each_seat_and_order() -> io::Result<()> {
        use crate::{settings::Bookmark, terminal::Terminal, ui::pane::Pane};
        use reconsole::{Runtime, Status, windows::WindowsBackend};
        use winc_pty::protocol::Size;

        let host = std::path::PathBuf::from(std::env::var_os("RECONSOLE_TEST_HOST").unwrap());
        let namespace = format!("terra-transfer-{}", std::process::id());
        let runtime = Runtime::from_backend(WindowsBackend::with_host_directory(
            &namespace,
            host.parent().unwrap(),
        )?)?;
        let pool = crate::remote::Pool::new(
            std::env::temp_dir().join(&namespace).join("known_hosts"),
            "desktop-test",
        );
        let writers = crate::terminal::WriterPool::new()?;
        let window = |id| -> io::Result<Workspace> {
            Ok(Workspace::empty(
                Window::named(id),
                namespace.clone(),
                runtime.clone(),
                Store::open(&namespace, false)?,
                Default::default(),
                pool.clone(),
                writers.clone(),
            ))
        };
        let mut first = window(1)?;
        let mut second = window(2)?;
        struct Hosts(Vec<reconsole::Session>);
        impl Drop for Hosts {
            fn drop(&mut self) {
                for s in &self.0 {
                    let _ = s.terminate();
                }
            }
        }
        let mut hosts = Hosts(Vec::new());
        let size = Size {
            cols: 80,
            rows: 24,
            width: 800,
            height: 480,
        };
        let wake = cpui::Waker::new({
            let thread = std::thread::current();
            move || thread.unpark()
        });
        for _ in 0..3 {
            hosts.0.push(
                runtime
                    .launch()
                    .remember(false)
                    .start("cmd.exe", &["/d", "/q"])?,
            );
            let session = hosts.0.last().unwrap();
            let pid = session.info()?.host.unwrap().pid;
            let view = session.attach_view_for(pid, size.cols, size.rows)?;
            let mark = Bookmark {
                name: session.name().to_owned(),
                label: "cmd".into(),
                pid,
                session_id: view.capabilities().session_id().map(str::to_owned),
            };
            first.insert(
                mark,
                Pane::new(
                    Terminal::open(
                        view,
                        size,
                        wake.clone(),
                        first.settings.scrollback_rows,
                        &writers,
                    )?,
                    size,
                ),
                true,
                None,
                None,
            );
        }
        let ids = |w: &Workspace| {
            w.tabs
                .iter()
                .map(|t| (t.pane.id(), t.mark.pid))
                .collect::<Vec<_>>()
        };
        let before = ids(&first);
        let selected = Block::selected(2, &[0, 2], |i| before[i].0);
        first.move_into(&mut second, selected, None)?;
        assert_eq!(ids(&first), [before[1]]);
        assert_eq!(ids(&second), [before[0], before[2]]);
        assert_eq!(second.current(), Some(1));
        let all = Block::selected(0, &[0, 1], |i| second.tabs[i].pane.id());
        second.move_into(&mut first, all, Some(before[1].0))?;
        assert!(second.transfer.retire);
        assert_eq!(ids(&first), [before[0], before[2], before[1]]);
        assert_eq!(first.current(), Some(0));
        for (session, (_, pid)) in hosts.0.iter().zip(before) {
            let info = session.info()?;
            assert_eq!(info.status, Status::Attached);
            assert_eq!(info.host.unwrap().pid, pid);
        }
        Ok(())
    }

    #[test]
    fn tear_off_respects_negative_screen_origins_and_small_work_areas() {
        assert_eq!(origin(-1700, 96., 980., 1.5, -1920, 0), -1844);
        assert_eq!(origin(-20, 96., 980., 1.5, -1920, 0), -1470);
        assert_eq!(origin(1700, 96., 980., 2., 1200, 2400), 1200);
    }
}

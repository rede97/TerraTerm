// SPDX-License-Identifier: GPL-3.0-or-later
//! Pump the foreground first, then rotate through the other live panes. A
//! budget boundary is between updates, never inside a VT record or a resize.
use super::{Workspace, activity, io, tr};
use std::time::{Duration, Instant};

const TURN_BUDGET: Duration = Duration::from_millis(4);

// The visitor removes a closed tab immediately and returns false. Keep indices
// relative to the surviving strip. Always give one background tab a turn even
// if the selected terminal consumed the entire budget.
fn sweep(
    mut count: usize,
    mut active: Option<usize>,
    mut next: usize,
    expired: impl Fn() -> bool,
    mut visit: impl FnMut(usize) -> bool,
) -> (usize, usize) {
    if let Some(i) = active
        && !visit(i)
    {
        count -= 1;
        next -= usize::from(i < next);
        active = None;
    }
    let background = count - usize::from(active.is_some());
    for remaining in (0..background).rev() {
        if next >= count {
            next = 0;
        }
        if Some(next) == active {
            next = (next + 1) % count;
        }
        if visit(next) {
            next += 1;
        } else {
            count -= 1;
            if let Some(i) = &mut active
                && *i > next
            {
                *i -= 1;
            }
        }
        if remaining != 0 && expired() {
            return (next, remaining);
        }
    }
    (next, 0)
}

impl Workspace {
    pub(super) fn update_tabs(&mut self) -> Option<Duration> {
        let mut delay: Option<Duration> = None;
        let mut notify = false;
        let count = self.tabs.len();
        let started = Instant::now();
        let (next, remaining) = sweep(
            count,
            self.current(),
            self.next_background,
            || started.elapsed() >= TURN_BUDGET,
            |index| {
                let t = &mut self.tabs[index];
                match t.pane.update() {
                    Err(e) => {
                        crate::diagnostics::error("terminal.update", e.kind());
                        self.message = Some(
                            if t.hosted() && e.kind() == io::ErrorKind::UnexpectedEof {
                                format!(
                                    "{} · {}",
                                    t.label(),
                                    tr(
                                        "Terminal output was interrupted (EOF). The program may still be running. Reconnect from the session list."
                                    )
                                )
                            } else {
                                format!("{} · {e}", t.label())
                            },
                        );
                        self.remove(index);
                        return false;
                    }
                    Ok(Some(d)) => delay = Some(delay.map_or(d, |old| old.min(d))),
                    Ok(None) => {}
                }
                if t.pane.closed() {
                    self.remove(index);
                    return false;
                }
                if t.pane.take_notify() {
                    t.unread = true;
                    notify = true;
                }
                true
            },
        );
        self.next_background = next;
        let activity = self
            .current()
            .map(|i| self.tabs[i].pane.activity())
            .unwrap_or(activity::IDLE);
        self.taskbar.set(activity, notify);
        #[cfg(terra_perf)]
        crate::perf::turn(count - remaining, remaining != 0, started.elapsed());
        if remaining != 0 {
            Some(Duration::ZERO)
        } else {
            delay
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_foreground_cannot_starve_background_terminals() {
        let mut next = 0;
        let mut visits = Vec::new();
        for _ in 0..6 {
            let (cursor, remaining) = sweep(
                4,
                Some(1),
                next,
                || true,
                |i| {
                    visits.push(i);
                    true
                },
            );
            assert_eq!(remaining, 2);
            next = cursor;
        }
        assert_eq!(visits, [1, 0, 1, 2, 1, 3, 1, 0, 1, 2, 1, 3]);
    }

    #[test]
    fn closing_tabs_during_a_pass_neither_skips_nor_revisits_a_survivor() {
        for active in [None, Some(0), Some(1), Some(3)] {
            for cursor in 0..=5 {
                for closed in 0..16 {
                    let mut tabs = vec![0, 1, 2, 3];
                    let mut order = Vec::new();
                    let (_, remaining) = sweep(
                        tabs.len(),
                        active,
                        cursor,
                        || false,
                        |i| {
                            let id = tabs[i];
                            order.push(id);
                            if closed & (1 << id) == 0 {
                                return true;
                            }
                            tabs.remove(i);
                            false
                        },
                    );
                    assert_eq!(remaining, 0);
                    if let Some(selected) = active {
                        assert_eq!(order[0], selected);
                    }
                    order.sort_unstable();
                    assert_eq!(order, [0, 1, 2, 3]);
                }
            }
        }
    }
}

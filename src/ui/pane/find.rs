use super::render::Layout;
use crate::{
    i18n::tr,
    terminal::Screen,
    text::{Search, Span},
    ui::{
        kit::{self, IconButton},
        theme::FS_LABEL,
    },
};
use cpui::{IconName, Key, Place, Response, Ui};

/// The search bar's footprint: input, two chevrons, the count and the close.
const BAR_W: f32 = 308.;
const BAR_H: f32 = 38.;

#[derive(Default)]
pub struct Find {
    query: String,
    search: Search,
    current: usize,
    content: Option<u64>,
    focus: bool,
}

impl Find {
    pub fn focus(&mut self, seed: Option<String>) {
        self.focus = true;
        if let Some(query) = seed.filter(|q| !q.is_empty() && !q.contains(['\r', '\n'])) {
            self.query = query;
            self.content = None;
        }
    }

    pub fn highlights(&self, row: u64) -> impl Iterator<Item = (Span, bool)> + '_ {
        let first = self.search.hits.partition_point(|hit| hit.end.row < row);
        self.search
            .hits
            .range(first..)
            .take_while(move |hit| hit.start.row <= row)
            .enumerate()
            .map(move |(i, hit)| (*hit, first + i == self.current))
    }

    fn refresh(&mut self, screen: &mut Screen, edited: bool) {
        if !edited && self.content == Some(screen.content_revision) {
            return;
        }
        let previous = self.search.hits.get(self.current).copied();
        let changed = edited || self.content.is_none();
        self.content = Some(screen.content_revision);
        if changed {
            self.search = Search::new(&self.query);
        }
        self.search.update(screen);
        let hits = &self.search.hits;
        // Keep the current absolute match when the live view scrolls, without
        // pulling the user away from a manually chosen scroll position.
        self.current = if changed {
            hits.len().saturating_sub(1)
        } else if let Some(old) = previous {
            hits.partition_point(|hit| hit.start < old.start)
                .min(hits.len().saturating_sub(1))
        } else {
            0
        };
        screen.invalidate();
    }

    fn reveal(&self, screen: &mut Screen, rows: u16) {
        let Some(hit) = self.search.hits.get(self.current) else {
            return;
        };
        let top = screen.top();
        if hit.start.row < top || hit.end.row >= top + u64::from(rows) {
            let target = hit
                .start
                .row
                .saturating_sub(u64::from(rows) / 2)
                .max(screen.range().start);
            screen.scroll((i128::from(top) - i128::from(target)) as i32);
        }
        screen.reveal_column(hit.start.row, hit.start.col);
    }

    // Overlay rather than a layout row: opening Find must not resize a remote TUI.
    pub fn show(
        &mut self,
        ui: &mut Ui<'_>,
        screen: &mut Screen,
        layout: Layout,
        area: &Response,
    ) -> bool {
        let composing = !ui.input().preedit.is_empty();
        if !composing && ui.take_key(Key::Escape) {
            return false;
        }
        let shift = ui.input().shift;
        let step = !composing && ui.take_key(Key::F3);
        let t = screen.skin.tokens();
        let rect = layout.viewport;
        let mut close = false;
        // On narrow columns keep the input usable without covering neighbours.
        let width = BAR_W.min(rect.w - 16.).max(1.);
        let compact = width < 225.;
        ui.overlay(Place::At(
            rect.right() - width - 8.,
            rect.bottom() - BAR_H - 8.,
        ))
        .w(width)
        .children(|ui| {
            ui.row()
                .w_fill()
                .items_center()
                .gap(4.)
                .px(8.)
                .py(4.)
                .bg(t.well)
                .border(1., t.line_strong)
                .rounded(4.)
                .children(|ui| {
                    let field = kit::editors(ui, |ui| {
                        ui.text_input(&mut self.query)
                            .mono()
                            .w_fill()
                            .placeholder(tr("Find…"))
                            .response()
                    });
                    let focus = std::mem::take(&mut self.focus);
                    if focus {
                        ui.focus(&field);
                        ui.select_text(&field, 0..self.query.len());
                    }
                    let edited = field.changed();
                    self.refresh(screen, edited);
                    let count = self.search.hits.len();
                    let current = if count == 0 { 0 } else { self.current + 1 };
                    let (prev, next) = if compact {
                        (false, false)
                    } else {
                        let disabled = count == 0;
                        let prev = kit::icon_button(
                            ui,
                            &t,
                            IconName::ChevronUp,
                            IconButton::Search,
                            tr("Previous (Shift+Enter)"),
                            disabled,
                        );
                        let next = kit::icon_button(
                            ui,
                            &t,
                            IconName::ChevronDown,
                            IconButton::Search,
                            tr("Next (Enter)"),
                            disabled,
                        );
                        ui.column().min_w(36.).items_center().children(|ui| {
                            ui.text(format_args!("{current} / {count}"))
                                .text_size(FS_LABEL)
                                .text_color(t.muted);
                        });
                        (!disabled && prev.clicked(), !disabled && next.clicked())
                    };
                    close = kit::icon_button(
                        ui,
                        &t,
                        IconName::Close,
                        IconButton::Search,
                        tr("Close (Esc)"),
                        false,
                    )
                    .clicked();
                    let navigate = !composing && (field.submitted() || step || prev || next);
                    if navigate && count > 0 {
                        let backwards = prev || (shift && !next);
                        self.current =
                            (self.current + if backwards { count - 1 } else { 1 }) % count;
                        ui.focus(&field);
                        screen.invalidate();
                    }
                    if edited || focus || navigate {
                        self.reveal(screen, layout.size.rows);
                    }
                });
        });
        !close && !(ui.input().pressed && area.pressed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_pty::protocol::Size;

    #[test]
    fn active_match_survives_eviction_without_moving_the_reader() {
        let mut screen = Screen::with_history(
            Size {
                cols: 8,
                rows: 2,
                ..Size::default()
            },
            false,
            4,
        );
        screen.feed_frame(b"hit\r\nhit\r\nhit\r\nhit\r\nhit\r\nhit");
        let mut find = Find::default();
        find.focus(Some("hit".into()));
        find.refresh(&mut screen, false);
        assert!(find.highlights(5).next().unwrap().1);
        screen.scroll(3);
        screen.feed_frame(b"\r\nhit");
        find.refresh(&mut screen, false);
        assert_eq!(screen.top(), 1);
        assert!(find.highlights(5).next().unwrap().1);
        assert!(!find.highlights(6).next().unwrap().1);
        find.reveal(&mut screen, 2);
        assert_eq!(screen.top(), 4);

        screen.feed_frame(b"\x1b[H\x1b[2K");
        find.refresh(&mut screen, false);
        assert!(find.highlights(6).next().unwrap().1);
        find.query.clear();
        find.refresh(&mut screen, true);
        assert!(find.highlights(6).next().is_none());
    }
}

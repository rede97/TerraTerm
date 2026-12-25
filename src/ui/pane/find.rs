use super::render::Layout;
use crate::{
    i18n::tr,
    terminal::Screen,
    text::{self, Span},
    ui::{
        kit::{self, CLEAR},
        theme::{FS_LABEL, Tokens},
    },
};
use cpui::{IconName, Key, Place, Response, Style, Ui};

/// The search bar's footprint: input, two chevrons, the count and the close.
const BAR_W: f32 = 308.;
const BAR_H: f32 = 38.;

#[derive(Default)]
pub struct Find {
    query: String,
    hits: Vec<Span>,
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
        let first = self.hits.partition_point(|hit| hit.end.row < row);
        self.hits[first..]
            .iter()
            .take_while(move |hit| hit.start.row <= row)
            .enumerate()
            .map(move |(i, hit)| (*hit, first + i == self.current))
    }

    fn refresh(&mut self, screen: &mut Screen, edited: bool) {
        if !edited && self.content == Some(screen.content_revision) {
            return;
        }
        let previous = self.hits.get(self.current).copied();
        let changed = edited || self.content.is_none();
        self.content = Some(screen.content_revision);
        self.hits = text::find(screen, &self.query);
        // Keep the current absolute match when the live view scrolls, without
        // pulling the user away from a manually chosen scroll position.
        self.current = if changed {
            self.hits.len().saturating_sub(1)
        } else if let Some(old) = previous {
            self.hits
                .partition_point(|hit| hit.start < old.start)
                .min(self.hits.len().saturating_sub(1))
        } else {
            0
        };
        screen.invalidate();
    }

    fn reveal(&self, screen: &mut Screen, rows: u16) {
        let Some(hit) = self.hits.get(self.current) else {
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
                    let count = self.hits.len();
                    let current = if count == 0 { 0 } else { self.current + 1 };
                    let prev = !compact
                        && button(
                            ui,
                            &t,
                            IconName::ChevronUp,
                            tr("Previous (Shift+Enter)"),
                            count == 0,
                        );
                    let next = !compact
                        && button(
                            ui,
                            &t,
                            IconName::ChevronDown,
                            tr("Next (Enter)"),
                            count == 0,
                        );
                    if !compact {
                        ui.column().min_w(36.).items_center().children(|ui| {
                            ui.text(format_args!("{current} / {count}"))
                                .text_size(FS_LABEL)
                                .text_color(t.muted);
                        });
                    }
                    close = button(ui, &t, IconName::Close, tr("Close (Esc)"), false);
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

/// `#search-bar button`: a bare 14px icon, filled by the selection color.
fn button(ui: &mut Ui<'_>, t: &Tokens, icon: IconName, tip: &str, disabled: bool) -> bool {
    let (_, hit) = kit::interactive_keyed(ui, tip, Style::row(), |ui, over| {
        let over = over && !disabled;
        ui.row()
            .absolute()
            .inset(0.)
            .rounded(t.radius_ctrl)
            .bg(if over { t.selected } else { CLEAR })
            .children(|_| {});
        ui.row().px(6.).py(2.).items_center().children(|ui| {
            ui.icon(icon).size(14.).text_color(t.text);
        });
    });
    ui.tooltip(&hit, tip);
    hit.clicked() && !disabled
}

// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::settings::Settings;
use cpui::{App, Context, Offscreen};

struct Client {
    screen: Screen,
    layout: Layout,
    controls: Controls,
    full: bool,
    rows: usize,
}

impl App for Client {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.full {
            ui.custom_area(2, Sizing::FILL, Sizing::FILL)
                .opaque()
                .revision(self.screen.revision)
                .response();
        } else {
            surface(ui, 2, self.layout, &self.screen, false);
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag & BACKGROUND != 0 || self.full {
            render::background(frame, rect, &self.screen);
        }
        if tag & BACKGROUND == 0 {
            self.rows +=
                self.layout
                    .paint_content(frame, rect, &self.screen, true, false, &self.controls);
        }
    }
}

fn fixture(scale: f32) -> (Client, Offscreen, Context) {
    let settings = Settings::default();
    let fonts = render::fonts(&settings.font_list());
    let rect = Rect::new(0., 0., 800., 480.);
    let layout = Layout::with_fonts(
        &cpui::FontSystem::new(&fonts).unwrap(),
        scale,
        cpui::Font::mono(16.),
        rect,
        settings.terminal_layout,
    );
    let text = format!(
        "\x1b[?25l{}",
        "\x1b[36mCPU ▂▃▅▇⣿⣷⣤ \x1b[33m  8%  \x1b[0mprocess 1234  memory  150 MiB\r\n".repeat(32)
    );
    let screen = Screen::preview(layout.size, settings.colors(), &text);
    let target = Offscreen::with_fonts(rect.w, rect.h, scale, &fonts).unwrap();
    (
        Client {
            screen,
            layout,
            controls: Controls::default(),
            full: false,
            rows: 0,
        },
        target,
        Context::new(settings.skin.ui()),
    )
}

#[test]
fn incremental_frames_match_full_paints_across_cursor_moves_and_buffer_rotation() {
    let (mut client, target, mut ctx) = fixture(1.5);
    let mut target = target.with_buffers(3);
    let mut reference = Offscreen::with_fonts(
        800.,
        480.,
        1.5,
        &render::fonts(&Settings::default().font_list()),
    )
    .unwrap();
    let mut full = Context::new(Skin::default().ui());
    for (n, data) in [
        "",
        "\x1b[7;1H\x1b[41m  \x1b[0m",
        "\x1b[?25h",
        "\x1b[9;9H",
        "\x1b[?25l",
        "\x1b[5;1H\x1b[K",
        "\x1b[?5h",
        "\x1b[?5l",
        "\x1b[H\x1b[2J",
    ]
    .iter()
    .enumerate()
    {
        client.screen.feed_frame(data.as_bytes());
        let result = ctx.frame(&mut target, &mut client);
        if (1..=5).contains(&n) {
            assert!(
                result.damaged > 0. && result.damaged < 800. * 480. / 2.,
                "step {n}: {}",
                result.damaged
            );
        }
        client.full = true;
        reference.invalidate();
        full.frame(&mut reference, &mut client);
        client.full = false;
        let mismatch = reference
            .snapshot()
            .pixels
            .iter()
            .zip(&target.snapshot().pixels)
            .position(|(a, b)| a != b);
        assert_eq!(mismatch, None, "first mismatched pixel after step {n}");
    }
}

#[test]
fn fractional_history_exposes_and_hits_both_edge_rows() {
    let (mut client, mut target, mut ctx) = fixture(1.);
    let layout = client.layout;
    let h = layout.cell_height();
    let grid = layout.grid;
    let last = layout.size.rows;
    client.screen.scroll_by(0.5);
    ctx.frame(&mut target, &mut client);
    assert_eq!(client.rows, usize::from(last) + 1);
    assert_eq!(
        layout.cell_at(&client.screen, grid.x, grid.y + h * 0.25),
        (0, 0)
    );
    assert_eq!(
        layout.cell_at(&client.screen, grid.x, grid.y + h * 0.75),
        (0, 1)
    );
    assert_eq!(
        layout.cell_at(&client.screen, grid.x, grid.bottom() - 1.),
        (0, last)
    );
    let p = layout.point(&client.screen, grid.x, grid.bottom() - 1.);
    assert_eq!(p.row, client.screen.range().end - 1);
}

#[test]
#[ignore = "manual sparse-update CPU comparison"]
fn sparse_terminal_redraw() {
    use std::time::Instant;
    let (mut client, mut target, mut ctx) = fixture(1.5);
    for full in [true, false] {
        client.full = full;
        for _ in 0..4 {
            ctx.frame(&mut target, &mut client);
        }
        client.rows = 0;
        let start = Instant::now();
        for i in 0..60 {
            client.screen.feed_frame(if i % 2 == 0 {
                b"\x1b[7;1Hone"
            } else {
                b"\x1b[7;1Htwo"
            });
            ctx.frame(&mut target, &mut client);
        }
        println!(
            "full={full} grid={}x{} rows={} elapsed_us={}",
            client.layout.size.cols,
            client.layout.size.rows,
            client.rows,
            start.elapsed().as_micros()
        );
    }
}

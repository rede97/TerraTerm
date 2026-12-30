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
            self.screen.prepare_rows();
            surface(ui, 2, self.layout, &self.screen, false);
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag != ROW_DAMAGE {
            render::background(frame, rect, &self.screen);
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
fn short_rows_damage_only_their_ink_and_erase_old_tails_on_every_buffer() {
    use crate::text::{Point, Span};
    for scale in [1., 1.25, 1.5] {
        let (mut client, target, mut ctx) = fixture(scale);
        let mut target = target.with_buffers(3);
        let mut reference = Offscreen::with_fonts(
            800.,
            480.,
            scale,
            &render::fonts(&Settings::default().font_list()),
        )
        .unwrap();
        let mut full = Context::new(Skin::default().ui());
        client.screen = Screen::preview(client.layout.size, Default::default(), "\x1b[?25l");
        for (step, vt) in [
            "\x1b[3;1Habc",
            "\x1b[3;1Hxyz",
            "\x1b[3;1H\x1b[2K\x1b[44mA中e\u{301}\x1b[33;1mxyz\x1b[0m",
            "\x1b[3;50H\x1b[7m Wide尾 \x1b[0m",
            "\x1b[3;1H\x1b[2Kshort",
            "\x1b[3;61H\x1b[?25h",
            "\x1b[4;58H",
            "\x1b[3;3H\x1b[2 q",
            "\x1b[?25l\x1b[3;1H\x1b[2K\x1b[4;9mHello 界\x1b[m",
            "\x1b[3;1H\x1b[2Kx",
            "\x1b[3;1H\x1b[2K",
            "\x1b[3;1H\x1b[48;2;9;20;101m         \x1b[m",
            "\x1b[3;1H\x1b[2Kz",
        ]
        .into_iter()
        .enumerate()
        {
            if step == 8 {
                client.controls.selection = Some(Span::between(
                    Point { row: 2, col: 2 },
                    Point { row: 2, col: 17 },
                ));
                client.screen.invalidate();
            }
            client.screen.feed_frame(vt.as_bytes());
            let output = ctx.frame(&mut target, &mut client);
            if step == 1 {
                assert!(
                    output.damaged > 0. && output.damaged < 200. * client.layout.cell_height(),
                    "short edit invalidated {} pixels",
                    output.damaged
                );
            }
            reference.invalidate();
            client.full = true;
            full.frame(&mut reference, &mut client);
            client.full = false;
            let diff = target
                .snapshot()
                .pixels
                .iter()
                .zip(&reference.snapshot().pixels)
                .position(|(a, b)| a != b);
            assert_eq!(diff, None, "scale={scale}, step={step}");
        }
    }
}

#[test]
fn cached_edits_match_fresh_layout_across_multiple_commits_and_scrolls() {
    let (mut live, surface, mut ctx) = fixture(1.5);
    let (mut reference, mut expected, mut reference_ctx) = fixture(1.5);
    let mut surface = surface.with_buffers(3);
    reference.full = true; // uncached geometry, entire frame repainted
    let initial = "\x1b[?25l\x1b[3;1H001 reported: \x1b[44m中文 e\u{301} and some padding          \x1b[m\
                   \x1b[10;1Hunchanged row; right edge\x1b[53G\x1b[31m最后\x1b[m\
                   \x1b[19;1H001 \x1b[7mterminal status                           \x1b[m";
    for c in [&mut live, &mut reference] {
        c.screen = Screen::preview(c.layout.size, Default::default(), initial);
    }
    let mut compare = |edits: &[&str]| {
        for text in edits {
            live.screen.feed_frame(text.as_bytes());
            reference.screen.feed_frame(text.as_bytes());
        }
        let result = ctx.frame(&mut surface, &mut live);
        expected.invalidate();
        reference_ctx.frame(&mut expected, &mut reference);
        let diff = surface
            .snapshot()
            .pixels
            .iter()
            .zip(&expected.snapshot().pixels)
            .position(|(a, b)| a != b);
        assert_eq!(diff, None, "edits: {edits:?}");
        result.damaged
    };
    compare(&[]);
    compare(&["\x1b[3;1H002\x1b[19;1H002"]);
    let small = compare(&["\x1b[3;1H003\x1b[19;1H003"]);
    assert!(
        small > 0. && small < 400. * 20.,
        "counter updates repainted the suffix: {small}"
    );
    compare(&["\x1b[3;10HX", "\x1b[3;1H004"]);
    compare(&["\x1b[3;1H005\x1b[19;1H004"]);
    compare(&["\x1b[3;1H\x1b[2Kx\x1b[?25h"]);
    compare(&["\x1b[19;1H\x1b[2K\x1b[48;2;211;33;20m\x1b[8m隐藏\x1b[m"]);
    compare(&["\x1b[?25l\x1b[3;1H\x1b[2KAB\x1b[31m中e\u{301}\x1b[0m"]);
    compare(&["\x1b[3;1HZB\x1b[31m尾e\u{301}\x1b[0m"]);
    compare(&["\x1b[999;1H\r\nnew row\r\n\x1b[7mnext\x1b[m"]);
    compare(&["\x1b[?1049h\x1b[H\x1b[33mALT\x1b[m"]);
    compare(&["\x1b[?1049l\x1b[?5h"]);
    compare(&["\x1b[?5l"]);
}

#[test]
fn half_row_is_history_not_a_twenty_first_pty_row() {
    use crate::settings::{Alignment, ImeMode, TerminalLayout};
    use crate::text::{Span, selected};

    let settings = Settings::default();
    let fonts = render::fonts(&settings.font_list());
    let system = cpui::FontSystem::new(&fonts).unwrap();
    let fit = |height, alignment, partial_history| {
        Layout::with_fonts(
            &system,
            1.,
            cpui::Font::mono(16.),
            Rect::new(0., 0., 360., height),
            TerminalLayout {
                padding: 0,
                alignment,
                partial_history,
            },
        )
    };
    let h = fit(450., Alignment::Bottom, false).cell_height();
    let spare = (h / 2.).round();
    let height = 20. * h + spare;
    let raw = fit(height, Alignment::Bottom, true);
    let old = fit(height, Alignment::Bottom, false);
    assert_eq!(raw.size, old.size);
    assert_eq!(raw.size.rows, 20);
    let mut s = Screen::preview(raw.size, settings.colors(), "first");
    let empty = raw.for_screen(&mut s);
    assert_eq!(empty.grid, old.grid);
    assert_eq!(empty.view(), old.grid);
    assert_eq!(empty.grid.bottom(), height);
    s.feed_frame(b"\r\n\x1b[41msecond\x1b[m\r\n");
    s.feed_frame("live\r\n".repeat(19).as_bytes());
    let layout = raw.for_screen(&mut s);
    assert_eq!(layout.grid.y, spare);
    assert_eq!(layout.view().y, 0.);
    assert_eq!(s.scroll_position(), 0.);
    assert_eq!(s.visible_rows(), 21);
    assert_eq!(s.line(0).text, "second");
    assert_eq!(layout.hit(1., spare + 1.), (0, 0));
    let a = layout.point(&s, 0., 1.);
    let b = layout.point(&s, layout.cell_width() * 4., spare + 1.);
    assert_eq!(selected(&s, Span::between(a, b)), "second\r\nlive");
    assert_eq!(layout.caret(&s, ImeMode::Native).bottom(), height);
    let mut client = Client {
        screen: s,
        layout,
        controls: Controls::default(),
        full: false,
        rows: 0,
    };
    let mut target = Offscreen::with_fonts(360., height, 1., &fonts).unwrap();
    let mut ctx = Context::new(settings.skin.ui());
    ctx.frame(&mut target, &mut client);
    let image = target.snapshot();
    assert_ne!(image.pixels[1], image.pixels[300]);
    let s = &mut client.screen;
    s.scroll_by(0.75);
    assert_eq!(layout.point(s, 0., 1.).row, 0);
    assert_eq!(layout.point(s, 0., height - 1.).row, 21);
    s.scroll_by(99.);
    assert_eq!(layout.point(s, 0., h - 1.).row, 0);
    assert_eq!(layout.point(s, 0., h + 1.).row, 1);
    s.bottom();
    s.feed_frame(b"\x1b[?1049h\x1b[Htui");
    let alt = raw.for_screen(s);
    assert_eq!(alt.size, old.size);
    assert_eq!(alt.grid, layout.grid);
    assert_eq!(alt.view(), layout.grid);
    assert_eq!(alt.grid.bottom(), height);
    assert_eq!(alt.hit(1., height - 1.), (0, 19));
    assert_eq!(s.line(0).text, "tui");
    assert_eq!(s.visible_rows(), 20);
    s.feed_frame(b"\x1b[?1049l");
    assert_eq!(raw.for_screen(s).grid, layout.grid);
    assert_eq!(s.line(0).text, "second");
    assert_eq!(old.for_screen(s).grid.y, spare);
    assert_eq!(s.line(0).text, "live");
    for other in [
        fit(height, Alignment::Top, true),
        fit(20. * h, Alignment::Bottom, true),
    ] {
        assert_eq!(other.for_screen(s).grid.y, 0.);
        assert_eq!(s.visible_rows(), 20);
        assert_eq!(other.size, old.size);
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

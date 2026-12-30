#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Legibility measured, not judged by eye (feedback asked for a crisper interface): the contrast
//! ratio of every kind of text and of the icon strokes against what they sit on, in both themes,
//! the pixel alignment of the ribbon's icons, and the sharpness of the drawn text. The numbers
//! are written up in `docs/UI-CRISP.md`.

use eframe::egui::Color32;
use sf_gui::app::visuals_for;
use sf_gui::crisp::contrast;
use sf_gui::theme::Look;
use sf_icons::{Palette, tone};

/// 4.5:1 for text of normal size (WCAG AA), 3:1 for disabled text and for icons.
const TEXT: f64 = 4.5;
const SOFT: f64 = 3.0;

struct Row {
    dark: bool,
    what: &'static str,
    on: &'static str,
    ratio: f64,
    min: f64,
}

fn icon_colour(dark: bool, dim: bool, tone: [u8; 4]) -> Color32 {
    let mut p = if dark {
        Palette::dark_screen()
    } else {
        Palette::light()
    };
    if dim {
        p = p.dimmed();
    }
    let c = p.apply(tone);
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn rows(dark: bool) -> Vec<Row> {
    rows_in(Look::Frost, dark)
}

/// The rows of a look (Frost is the default; Navy and Rose are held to the same).
fn rows_in(look: Look, dark: bool) -> Vec<Row> {
    let v = visuals_for(look, dark);
    let grounds: [(&str, Color32); 3] = [
        ("panel", v.panel_fill),
        ("text field", v.extreme_bg_color),
        ("window", v.window_fill),
    ];
    let mut out = Vec::new();
    let mut add = |what: &'static str, on: &'static str, fg: Color32, bg: Color32, min: f64| {
        out.push(Row {
            dark,
            what,
            on,
            ratio: contrast(fg, bg),
            min,
        });
    };
    for (name, bg) in grounds {
        add("text", name, v.text_color(), bg, TEXT);
        add(
            "weak text / hints / group captions",
            name,
            v.weak_text_color(),
            bg,
            TEXT,
        );
        add("strong text", name, v.strong_text_color(), bg, TEXT);
        add("disabled text", name, v.gray_out(v.text_color()), bg, SOFT);
        add("hyperlink", name, v.hyperlink_color, bg, TEXT);
        add("warning text", name, v.warn_fg_color, bg, TEXT);
        add("error text", name, v.error_fg_color, bg, TEXT);
    }
    add(
        "button text",
        "button",
        v.widgets.inactive.fg_stroke.color,
        v.widgets.inactive.weak_bg_fill,
        TEXT,
    );
    add(
        "button text, hovered",
        "hovered button",
        v.widgets.hovered.fg_stroke.color,
        v.widgets.hovered.bg_fill,
        TEXT,
    );
    add(
        "button text, pressed",
        "pressed button",
        v.widgets.active.fg_stroke.color,
        v.widgets.active.bg_fill,
        TEXT,
    );
    add(
        "ribbon text",
        "hovered button",
        v.text_color(),
        v.widgets.hovered.bg_fill,
        TEXT,
    );
    add(
        "ribbon text",
        "pressed button",
        v.text_color(),
        v.widgets.active.bg_fill,
        TEXT,
    );
    add(
        "ribbon text",
        "selected button",
        v.text_color(),
        v.selection.bg_fill,
        TEXT,
    );
    add(
        "ribbon disabled text",
        "panel",
        v.weak_text_color(),
        v.panel_fill,
        SOFT,
    );
    add(
        "selection text",
        "selection",
        v.selection.stroke.color,
        v.selection.bg_fill,
        TEXT,
    );
    let tones: [(&'static str, [u8; 4]); 6] = [
        ("icon stroke, line", tone::LINE),
        ("icon stroke, accent", tone::ACCENT),
        ("icon stroke, solid", tone::SOLID),
        ("icon stroke, warm", tone::WARM),
        ("icon stroke, green", tone::GREEN),
        ("icon stroke, red", tone::RED),
    ];
    for (name, t) in tones {
        add(
            name,
            "panel",
            icon_colour(dark, false, t),
            v.panel_fill,
            SOFT,
        );
        add(
            name,
            "hovered button",
            icon_colour(dark, false, t),
            v.widgets.hovered.bg_fill,
            SOFT,
        );
        add(
            name,
            "selected button",
            icon_colour(dark, false, t),
            v.selection.bg_fill,
            SOFT,
        );
    }
    // a disabled icon is grey and see-through; it only has to be told from the ground
    add(
        "icon, disabled (line)",
        "panel",
        icon_colour(dark, true, tone::LINE),
        v.panel_fill,
        2.0,
    );
    out
}

fn table() -> String {
    let mut s =
        String::from("| Theme | What | On | Ratio | Needs | |\n|---|---|---|---|---|---|\n");
    for dark in [true, false] {
        for r in rows(dark) {
            s += &format!(
                "| {} | {} | {} | {:.2} | {:.1} | {} |\n",
                if r.dark { "dark" } else { "light" },
                r.what,
                r.on,
                r.ratio,
                r.min,
                if r.ratio >= r.min { "ok" } else { "LOW" }
            );
        }
    }
    s
}

#[test]
fn every_text_and_icon_colour_has_enough_contrast_in_both_themes() {
    println!("{}", table());
    let low: Vec<String> = [true, false]
        .into_iter()
        .flat_map(rows)
        .filter(|r| r.ratio < r.min)
        .map(|r| {
            format!(
                "{} / {} on {}: {:.2} < {:.1}",
                if r.dark { "dark" } else { "light" },
                r.what,
                r.on,
                r.ratio,
                r.min
            )
        })
        .collect();
    assert!(low.is_empty(), "too little contrast:\n{}", low.join("\n"));
}

#[test]
fn the_contrast_formula_is_the_wcag_one() {
    let black = Color32::BLACK;
    let white = Color32::WHITE;
    assert!((contrast(black, white) - 21.0).abs() < 1e-9);
    assert!((contrast(white, white) - 1.0).abs() < 1e-9);
    // a half see-through white over black is mid grey (127.5 -> 128): 5.3:1 by hand
    let half = Color32::from_white_alpha(128);
    let c = contrast(half, black);
    assert!((c - 5.3).abs() < 0.1, "{c}");
    // #767676 on white is the classic 4.54:1
    let c = contrast(Color32::from_rgb(0x76, 0x76, 0x76), white);
    assert!((c - 4.54).abs() < 0.01, "{c}");
}

#[test]
fn the_text_styles_the_program_sets_are_large_enough_to_read() {
    use eframe::egui;
    use egui::TextStyle;
    use egui_kittest::Harness;
    use sf_gui::app::App;
    use sf_gui::docs::{Doc, Kind};
    use sf_gui::shell::Shell;
    let shell = Shell::new(vec![Doc::new("Doc1.sforge", Kind::Part, vec![], vec![])]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    let style = h.ctx.global_style();
    let size = |s: &TextStyle| style.text_styles[s].size;
    assert!(
        size(&TextStyle::Body) >= 13.5,
        "body {}",
        size(&TextStyle::Body)
    );
    assert!(
        size(&TextStyle::Button) >= 13.5,
        "button {}",
        size(&TextStyle::Button)
    );
    assert!(
        size(&TextStyle::Small) >= 11.0,
        "small {}",
        size(&TextStyle::Small)
    );
    assert!(size(&TextStyle::Monospace) >= 12.0);
    assert!(size(&TextStyle::Heading) > size(&TextStyle::Body));
    assert!(size(&TextStyle::Body) > size(&TextStyle::Small));
}

// ---------------------------------------------------------------- pixel alignment

/// The rectangles of the pictures painted this frame that are not text: the icons.
fn icon_rects(h: &egui_kittest::Harness<'static, sf_gui::app::App>) -> Vec<eframe::egui::Rect> {
    use eframe::egui::{Shape, TextureId};
    fn walk(s: &Shape, out: &mut Vec<eframe::egui::Rect>) {
        match s {
            // the font atlas is Managed(0); icons are textures loaded later
            Shape::Mesh(m) if m.texture_id != TextureId::Managed(0) && m.vertices.len() == 4 => {
                out.push(m.calc_bounds());
            }
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

#[test]
fn every_icon_of_the_ribbon_is_on_whole_pixels_at_100_125_and_150_percent() {
    use eframe::egui;
    use egui_kittest::Harness;
    use sf_gui::app::App;
    use sf_gui::docs::{Doc, Kind};
    use sf_gui::shell::Shell;
    for scale in [1.0_f32, 1.25, 1.5] {
        for kind in [Kind::Part, Kind::Assembly] {
            let mut shell = Shell::new(vec![Doc::new("Doc1.sforge", kind, vec![], vec![])]);
            shell.ui_scale = scale;
            let mut h = Harness::builder()
                .with_size(egui::vec2(1600.0, 900.0))
                .with_step_dt(0.05)
                .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
            h.run_steps(6);
            let ppp = h.ctx.pixels_per_point();
            assert!((ppp - scale).abs() < 1e-3, "pixels per point {ppp}");
            let rects = icon_rects(&h);
            assert!(rects.len() > 20, "{} icons seen at {scale}", rects.len());
            let whole = |v: f32| (v * ppp - (v * ppp).round()).abs() < 1e-3;
            for r in &rects {
                // the corner of every picture; the size too for an icon (square, drawn for as
                // many pixels as it covers), the wordmark only keeps its proportions
                let square = (r.width() - r.height()).abs() < 1e-3;
                assert!(
                    whole(r.min.x) && whole(r.min.y),
                    "a picture at {r:?} starts on a half pixel at {scale}"
                );
                assert!(
                    !square || (whole(r.width()) && whole(r.height())),
                    "an icon at {r:?} is of a fractional size at {scale}"
                );
            }
        }
    }
}

#[test]
fn snapping_moves_a_rectangle_to_whole_pixels_and_never_collapses_it() {
    use eframe::egui::{Rect, pos2, vec2};
    use sf_gui::icons::snap_to_pixels;
    let r = snap_to_pixels(
        1.25,
        Rect::from_min_size(pos2(10.3, 20.7), vec2(26.0, 17.0)),
    );
    for v in [r.min.x, r.min.y, r.width(), r.height()] {
        assert!((v * 1.25 - (v * 1.25).round()).abs() < 1e-4, "{v}");
    }
    // 26 points at 125 % are 32.5 pixels: the picture is made for 33 (round), and so is the rectangle
    assert!((r.width() * 1.25 - 33.0).abs() < 1e-4, "{}", r.width());
    let tiny = snap_to_pixels(2.0, Rect::from_min_size(pos2(1.0, 1.0), vec2(0.01, 0.01)));
    assert!(tiny.width() >= 0.5 - 1e-6 && tiny.height() >= 0.5 - 1e-6);
}

#[test]
fn text_lines_and_rectangles_are_rounded_to_whole_pixels_by_the_tessellator() {
    use eframe::egui;
    use egui_kittest::Harness;
    use sf_gui::app::App;
    use sf_gui::docs::Doc;
    use sf_gui::shell::Shell;
    let shell = Shell::new(vec![Doc::new("Doc1.sforge", kind(), vec![], vec![])]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // something else turned them off, as a library or a setting might
    h.ctx.tessellation_options_mut(|o| {
        o.round_text_to_pixels = false;
        o.round_rects_to_pixels = false;
        o.round_line_segments_to_pixels = false;
    });
    h.run_steps(3);
    let (t, r, l) = h.ctx.tessellation_options(|o| {
        (
            o.round_text_to_pixels,
            o.round_rects_to_pixels,
            o.round_line_segments_to_pixels,
        )
    });
    assert!(t && r && l, "text {t}, rectangles {r}, lines {l}");
}

fn kind() -> sf_gui::docs::Kind {
    sf_gui::docs::Kind::Part
}

#[test]
fn every_text_and_icon_colour_has_enough_contrast_in_the_navy_look_too() {
    low_in(Look::Navy);
}

#[test]
fn every_text_and_icon_colour_has_enough_contrast_in_the_rose_look_too() {
    low_in(Look::Rose);
}

fn low_in(look: Look) {
    let low: Vec<String> = [true, false]
        .into_iter()
        .flat_map(|dark| rows_in(look, dark))
        .filter(|r| r.ratio < r.min)
        .map(|r| {
            format!(
                "{} {} / {} on {}: {:.2} < {:.1}",
                look.key(),
                if r.dark { "dark" } else { "light" },
                r.what,
                r.on,
                r.ratio,
                r.min
            )
        })
        .collect();
    assert!(low.is_empty(), "too little contrast:\n{}", low.join("\n"));
}

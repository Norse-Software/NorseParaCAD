#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The "Norse ParaCAD" wordmark at the far left of the quick-access bar: small, the leftmost thing
//! in the bar, never over a button (the buttons have their room first, so in a window too narrow
//! for both the wordmark is left out), and readable in the dark and the light theme.
//!
//! Since the rename (1 Nov 2026) the wordmark has three colours and two pictures, one for each
//! theme, instead of one picture tinted per theme: the contrast test checks every colour of the
//! picture for the theme, and a new test checks that the pictures hold those colours (a
//! deliberate change of the old tint test).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::brand;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

const BUTTONS: [&str; 12] = [
    "New",
    "Open",
    "Save",
    "Undo",
    "Redo",
    "Fit",
    "Iso",
    "Orthographic",
    "Grid",
    "Measure",
    "Material",
    "Appearance",
];

fn window(width: f32, dark: bool) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.dark = dark;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

/// The wordmark in the bar (the Home page has one too, but is not shown with a document open).
fn wordmark(h: &Harness<'static, App>) -> Option<egui::Rect> {
    h.query_all_by_role_and_label(egui::accesskit::Role::Image, brand::WORDMARK_BAR_LABEL)
        .map(|n| n.rect())
        .find(|r| r.min.y < 60.0)
}

/// The buttons of the bar: its first row (the ribbon has "New" and so on too, lower down).
fn bar_buttons(h: &Harness<'static, App>) -> Vec<(&'static str, egui::Rect)> {
    let mut v = Vec::new();
    for name in BUTTONS {
        for n in h.query_all_by_role_and_label(egui::accesskit::Role::Button, name) {
            let r = n.rect();
            if r.min.y < 40.0 && r.height() <= 30.0 {
                v.push((name, r));
            }
        }
    }
    v
}

fn overlaps(a: egui::Rect, b: egui::Rect) -> bool {
    a.min.x < b.max.x - 0.01 && b.min.x < a.max.x - 0.01 && a.min.y < b.max.y && b.min.y < a.max.y
}

fn luminance(c: egui::Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn the_wordmark_is_the_leftmost_small_item_of_the_bar_and_touches_no_button() {
    for dark in [true, false] {
        let h = window(1400.0, dark);
        let w = wordmark(&h).expect("the wordmark is in the bar in a wide window");
        let buttons = bar_buttons(&h);
        assert_eq!(buttons.len(), BUTTONS.len(), "{buttons:?}");
        // small: about the height of the bar's buttons (24), in the proportions of the picture
        assert!(
            (w.height() - brand::WORDMARK_BAR_HEIGHT).abs() < 0.5,
            "{w:?}"
        );
        assert!(
            (w.width() - w.height() * brand::WORDMARK_ASPECT).abs() < 0.5,
            "{w:?}"
        );
        assert!(w.height() <= 24.0);
        for (name, r) in &buttons {
            assert!(
                w.max.x <= r.min.x,
                "the wordmark {w:?} is left of {name} {r:?}"
            );
            assert!(!overlaps(w, *r), "{name}");
            assert!(
                w.min.y >= r.min.y - 0.5 && w.max.y <= r.max.y + 0.5,
                "level with the bar: {w:?} {name} {r:?}"
            );
        }
        // leftmost of everything in the bar row, and at the left edge of the panel
        let ribbon = h.state().shell.ribbon_rect;
        assert!(w.min.x - ribbon.min.x < 16.0, "{w:?} in {ribbon:?}");
    }
}

#[test]
fn in_a_narrow_window_the_buttons_keep_their_room_and_the_wordmark_gives_way() {
    let wide = window(1400.0, true);
    let with: Vec<_> = bar_buttons(&wide);
    let slot = brand::WORDMARK_BAR_WIDTH + 8.0;
    let mut hidden_seen = false;
    let mut shown_seen = false;
    for width in [
        300.0, 450.0, 600.0, 700.0, 800.0, 850.0, 900.0, 1000.0, 1100.0, 1400.0,
    ] {
        let h = window(width, true);
        let buttons = bar_buttons(&h);
        let w = wordmark(&h);
        match w {
            Some(w) => {
                shown_seen = true;
                for (name, r) in &buttons {
                    assert!(!overlaps(w, *r) && w.max.x <= r.min.x, "{name} at {width}");
                    assert!(r.max.x <= width + 0.5, "{name} fits at {width}: {r:?}");
                }
            }
            None => {
                hidden_seen = true;
                // without it the buttons start at the left edge, where the wordmark would be
                let first = buttons.iter().map(|b| b.1.min.x).fold(f32::MAX, f32::min);
                let wide_first = with.iter().map(|b| b.1.min.x).fold(f32::MAX, f32::min);
                assert!(
                    (wide_first - first - slot).abs() < 1.0,
                    "{wide_first} {first} at {width}"
                );
            }
        }
    }
    assert!(shown_seen && hidden_seen, "shown wide, left out narrow");
    // the buttons are never pushed by the wordmark: where it is shown they are slot to the right of
    // where they are without it, and they were not squeezed (same widths)
    let narrow = window(300.0, true);
    for (name, r) in bar_buttons(&narrow) {
        let (_, wr) = with.iter().find(|b| b.0 == name).unwrap();
        assert!((r.width() - wr.width()).abs() < 0.5, "{name}");
    }
}

#[test]
fn the_wordmark_has_contrast_against_the_panel_in_both_themes() {
    for dark in [true, false] {
        let visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        for colour in brand::wordmark_colours(dark) {
            let c = contrast(colour, visuals.panel_fill);
            assert!(c >= 3.0, "dark {dark}: {colour:?} has contrast {c}");
        }
    }
    // each theme has its own picture
    assert_ne!(brand::wordmark_png(true).1, brand::wordmark_png(false).1);
    // "Para" is the darker orange and "CAD" the lighter, in both
    for dark in [true, false] {
        let [_, para, cad] = brand::wordmark_colours(dark);
        assert!(luminance(para) < luminance(cad), "dark {dark}");
    }
}

/// The colours the contrast test checks are the ones in the pictures: each of the three is found
/// in the fully opaque pixels of the picture for its theme, and the picture has the stated size.
#[test]
fn the_pictures_hold_the_colours_of_the_brand() {
    for dark in [true, false] {
        let (_, png) = brand::wordmark_png(dark);
        let img = eframe::icon_data::from_png_bytes(png).unwrap();
        assert_eq!([img.width, img.height], brand::WORDMARK_SIZE);
        for colour in brand::wordmark_colours(dark) {
            let found = img
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] == 255)
                .any(|p| {
                    (p[0] as i32 - colour.r() as i32).abs() <= 2
                        && (p[1] as i32 - colour.g() as i32).abs() <= 2
                        && (p[2] as i32 - colour.b() as i32).abs() <= 2
                });
            assert!(found, "dark {dark}: {colour:?} is not in the picture");
        }
    }
}

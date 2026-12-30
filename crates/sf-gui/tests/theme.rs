#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The looks (`theme`): every pair of text and ground in every look and mode has 4.5:1 and every
//! mark, edge and ring 3:1 (the WCAG formula is written out again here, not taken from the
//! program); every role of every pack has a real colour; egui's visuals are made from the tokens;
//! a real click in Settings changes the look at once (the panels, the tokens the widgets read and
//! the 3D view's ground), and the choice is written to the settings file and read back; an
//! agent's `settings.set_look` reaches the window and `settings.get` says what the window shows.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, accesskit::Role as A11y};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_gui::theme::{self, Layout, Look, Mode, Role, Tokens};
use sf_mcp::gate::WriteLevel;

const LOOKS: [Look; 3] = Look::ALL;
const MODES: [Mode; 2] = [Mode::Dark, Mode::Light];

// ------------------------------------------------------------------ contrast, by hand

fn linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.039_28 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn lum(c: Color32) -> f64 {
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

fn ratio(a: Color32, b: Color32) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The pairs to hold: (front, ground, least ratio).
fn pairs() -> Vec<(Role, Role, f64)> {
    use Role::*;
    let mut v = Vec::new();
    for text in [TextStrong, Text, TextMuted] {
        for ground in [
            Base, Surface, Raised, Overlay, Well, Hover, Pressed, Selected,
        ] {
            v.push((text, ground, 4.5));
        }
    }
    for ground in [Well, Surface, Overlay] {
        v.push((TextFaint, ground, 4.5));
    }
    v.push((TextOnAccent, Accent, 4.5));
    v.push((TextOnAccent, Accent2, 4.5));
    for status in [Success, Warning, Danger, Info] {
        for ground in [Surface, Raised, Overlay, Well] {
            v.push((status, ground, 4.5));
        }
    }
    v.push((TooltipText, TooltipBg, 4.5));
    // not text: marks, rings and edges
    for mark in [Accent, FocusRing] {
        for ground in [Surface, Raised, Overlay, Well] {
            v.push((mark, ground, 3.0));
        }
    }
    for ground in [Surface, Raised, Overlay] {
        v.push((FieldEdge, ground, 3.0));
    }
    // the slider rail, on every ground a slider sits on (run 3: egui's own was 1.05:1)
    for ground in [Surface, Raised, Overlay, Well, Hover] {
        v.push((Rail, ground, 3.0));
    }
    // a control that cannot be used is still seen (not held to WCAG)
    for ground in [Surface, Raised, Overlay] {
        v.push((TextDisabled, ground, 2.5));
    }
    v
}

#[test]
fn the_wcag_formula_here_is_the_right_one() {
    assert!((ratio(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 1e-9);
    let grey = Color32::from_rgb(0x76, 0x76, 0x76);
    assert!((ratio(grey, Color32::WHITE) - 4.54).abs() < 0.01);
}

#[test]
fn every_text_and_mark_has_enough_contrast_in_every_look_and_mode() {
    let mut low = Vec::new();
    let mut table = String::new();
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            for (f, g, need) in pairs() {
                let r = ratio(t.get(f), t.get(g));
                table += &format!("{look:?} {mode:?} {} on {}: {r:.2}\n", f.name(), g.name());
                if r < need {
                    low.push(format!(
                        "{look:?} {mode:?}: {} on {} is {r:.2}, needs {need}",
                        f.name(),
                        g.name()
                    ));
                }
            }
        }
    }
    println!("{table}");
    assert!(low.is_empty(), "too little contrast:\n{}", low.join("\n"));
}

/// The hue of a colour, in degrees.
fn hue(c: Color32) -> f64 {
    let (r, g, b) = (f64::from(c.r()), f64::from(c.g()), f64::from(c.b()));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 1.0 {
        return 0.0;
    }
    let h = if max == r {
        60.0 * ((g - b) / (max - min))
    } else if max == g {
        60.0 * ((b - r) / (max - min) + 2.0)
    } else {
        60.0 * ((r - g) / (max - min) + 4.0)
    };
    h.rem_euclid(360.0)
}

/// How far apart two hues are on the colour wheel, in degrees (0 to 180).
fn hue_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

#[test]
fn the_hue_distance_goes_round_the_wheel() {
    assert_eq!(hue_distance(50.0, 30.0), 20.0);
    assert_eq!(hue_distance(30.0, 50.0), 20.0);
    // a pink accent (331 degrees) is 68 degrees from a yellow at 39, not -292
    assert!((hue_distance(39.0, 331.0) - 68.0).abs() < 1e-9);
    assert_eq!(hue_distance(0.0, 180.0), 180.0);
}

#[test]
fn the_warning_is_yellow_never_the_orange_of_the_accent() {
    // The guard used to subtract the hues (`w - a >= 12`), which only works for an accent below
    // the warning on the wheel: a pink accent (Rose, 331 degrees) gave a negative difference and
    // failed although warning and accent are 67 to 73 degrees apart. That was a bug in this test,
    // not in a pack; the distance now goes round the wheel.
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let (w, a) = (hue(t.warning), hue(t.accent));
            assert!(
                (38.0..=62.0).contains(&w) && hue_distance(w, a) >= 12.0,
                "{look:?} {mode:?}: warning {w:.1} degrees, accent {a:.1}"
            );
        }
    }
}

#[test]
fn rose_has_a_pink_accent_and_a_true_red_far_from_it() {
    for mode in MODES {
        let t = Tokens::of(Look::Rose, mode);
        let (a, d) = (hue(t.accent), hue(t.danger));
        // pink, not the orange of the 3D selection
        assert!((315.0..=345.0).contains(&a), "{mode:?}: accent {a:.1}");
        assert!(hue_distance(a, hue(t.view_selected)) >= 40.0, "{mode:?}");
        // the danger red is a true red (not Frost's pinkish one) and stays apart from the accent
        assert!(hue_distance(d, 0.0) <= 10.0, "{mode:?}: danger {d:.1}");
        assert!(
            hue_distance(a, d) >= 25.0,
            "{mode:?}: accent {a:.1}, danger {d:.1}"
        );
        // the primary button has a gradient, as in Navy
        assert_ne!(t.accent, t.accent_2, "{mode:?}");
        // the colours with a meaning in the 3D view are the other looks'
        let f = Tokens::of(Look::Frost, mode);
        assert_eq!(
            (t.view_selected, t.view_hover, t.view_wire),
            (f.view_selected, f.view_hover, f.view_wire),
            "{mode:?}"
        );
    }
}

#[test]
fn every_role_of_every_pack_has_a_real_colour_and_the_packs_differ() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            assert_eq!((t.look, t.mode), (look, mode));
            for r in Role::ALL {
                let c = t.get(r);
                assert_ne!(c, Color32::PLACEHOLDER, "{look:?} {mode:?} {}", r.name());
                assert_ne!(c, Color32::TRANSPARENT, "{look:?} {mode:?} {}", r.name());
                if r.see_through() {
                    assert!(c.a() > 0 && c.a() < 255, "{} is see-through", r.name());
                } else {
                    assert_eq!(c.a(), 255, "{look:?} {mode:?} {} is opaque", r.name());
                }
            }
            // depth by lightness: in the dark mode the well is darkest and the hover lightest
            if mode == Mode::Dark {
                assert!(lum(t.well) <= lum(t.surface) && lum(t.surface) < lum(t.raised));
                assert!(lum(t.raised) < lum(t.hover));
            } else {
                assert!(lum(t.well) < lum(t.surface) && lum(t.surface) < lum(t.raised));
            }
        }
        let (d, l) = (Tokens::of(look, Mode::Dark), Tokens::of(look, Mode::Light));
        assert!(lum(d.surface) < 0.05 && lum(l.surface) > 0.8, "{look:?}");
    }
    let (f, n) = (
        Tokens::of(Look::Frost, Mode::Dark),
        Tokens::of(Look::Navy, Mode::Dark),
    );
    assert_ne!(f.surface, n.surface);
    // navy is blue: its dark surface has more blue than red, by more than Frost's slate
    let blue = |c: Color32| i32::from(c.b()) - i32::from(c.r());
    assert!(blue(n.surface) > blue(f.surface) + 8);
    // the scales are the family's
    assert_eq!(theme::space::ALL, [2.0, 4.0, 8.0, 12.0, 16.0, 24.0, 32.0]);
    assert_eq!(
        [
            theme::radius::MD,
            theme::radius::LG,
            theme::radius::XL,
            theme::radius::XXL
        ],
        [8.0, 10.0, 14.0, 18.0]
    );
    // (that body text stays at 13.5 or more is held by `ui_crisp`)
    const _: () = assert!(theme::text::BODY >= 13.5);
}

#[test]
fn egui_is_dressed_in_the_tokens() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let v = theme::visuals(&t);
            assert_eq!(v.dark_mode, mode == Mode::Dark);
            assert_eq!(v.panel_fill, t.surface);
            assert_eq!(v.window_fill, t.overlay);
            assert_eq!(v.extreme_bg_color, t.well);
            assert_eq!(v.text_color(), t.text);
            assert_eq!(v.weak_text_color(), t.text_muted);
            assert_eq!(v.strong_text_color(), t.text_strong);
            assert_eq!(v.selection.bg_fill, t.selected);
            assert_eq!(v.widgets.inactive.weak_bg_fill, t.raised);
            assert_eq!(v.widgets.hovered.bg_fill, t.hover);
            assert_eq!(v.widgets.active.bg_stroke.color, t.focus_ring);
            assert_eq!(v.hyperlink_color, t.info);
            assert_eq!(v.warn_fg_color, t.warning);
            assert_eq!(v.error_fg_color, t.danger);
            assert_eq!(v.window_corner_radius.nw, 18);
            assert_eq!(v.menu_corner_radius.nw, 14);
            assert_eq!(v.widgets.inactive.corner_radius.nw, 8);
        }
    }
    let mut s = egui::Style::default();
    theme::style_into(&Tokens::of(Look::Frost, Mode::Dark), &mut s, true);
    assert_eq!(s.spacing.interact_size.y, theme::size::CONTROL);
    assert_eq!(
        s.text_styles[&egui::TextStyle::Heading].family,
        egui::FontFamily::Name(sf_gui::fonts::MEDIUM.into())
    );
    assert_eq!(
        s.text_styles[&egui::TextStyle::Name(theme::styles::CAPTION.into())].family,
        egui::FontFamily::Name(sf_gui::fonts::SEMIBOLD.into())
    );
}

#[test]
fn the_weights_have_their_own_letters_and_fall_back_for_the_rest() {
    let ctx = egui::Context::default();
    sf_gui::fonts::install(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let width = |family: egui::FontFamily, text: &str| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(
                text.to_owned(),
                egui::FontId::new(18.0, family),
                Color32::WHITE,
            )
            .size()
            .x
        })
    };
    let medium = egui::FontFamily::Name(sf_gui::fonts::MEDIUM.into());
    let regular = egui::FontFamily::Proportional;
    // Medium is wider than Regular: it is really another font
    let words = "Mould block and runner";
    assert!(
        width(medium.clone(), words) > width(regular.clone(), words) + 0.5,
        "{} {}",
        width(medium.clone(), words),
        width(regular.clone(), words)
    );
    // a letter the cut-down Medium does not have comes from Regular, not a box
    let greek = "\u{3a9}\u{3b1}";
    assert!((width(medium, greek) - width(regular, greek)).abs() < 0.01);
}

#[test]
fn the_view_takes_the_look() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let bg = t.view_background();
            assert_eq!(bg, [t.view_bg.r(), t.view_bg.g(), t.view_bg.b()]);
            let c = t.view_colours();
            let f = |c: Color32| [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0);
            assert_eq!(c.selected, f(t.view_selected));
            assert_eq!(c.edge, f(t.view_edge));
        }
    }
    // Frost draws the edges and marks as the view always did
    let frost = Tokens::of(Look::Frost, Mode::Dark).view_colours();
    let old = sf_viewport::ViewColours::default();
    for (a, b) in [
        (frost.edge, old.edge),
        (frost.selected, old.selected),
        (frost.hover, old.hover),
        (frost.wire, old.wire),
    ] {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 0.003, "{a:?} {b:?}");
        }
    }
}

#[test]
fn old_colours_map_to_roles() {
    let t = Tokens::of(Look::Navy, Mode::Light);
    let red = Color32::from_rgb(220, 80, 70);
    assert_eq!(theme::legacy::role_of(red), Some(Role::Danger));
    assert_eq!(theme::legacy::replace(red, &t), t.danger);
}

// ------------------------------------------------------------------ no colour literals left

/// The ways to write a colour by its numbers in egui. `Color32::WHITE` and the like are not
/// counted: they are names, and the files that still use them for an interface colour are found
/// by the contrast sweep.
const LITERALS: [&str; 7] = [
    "Color32::from_rgb(",
    "Color32::from_gray(",
    "Color32::from_rgba_unmultiplied(",
    "Color32::from_rgba_premultiplied(",
    "Color32::from_black_alpha(",
    "Color32::from_white_alpha(",
    // a function named, not called: `let c = Color32::from_rgb;`
    "Color32::from_rgb;",
];

/// The files of `src/` (outside `theme/` and the view cube) that may still write colours by
/// number, how many, and why: each is a colour the picture owns, not one of the interface.
const PICTURE_COLOURS: &[(&str, usize, &str)] = &[
    ("analysisui.rs", 2, "the analysis colour scale on the model"),
    ("brand.rs", 1, "the wordmark's own colours (docs/BRAND.md)"),
    ("camui.rs", 1, "the stock in the tool path picture"),
    (
        "crisp.rs",
        1,
        "a colour computed from two others (blending)",
    ),
    ("drawingui.rs", 1, "a layer colour read from the drawing"),
    (
        "frequencyui.rs",
        1,
        "the movement colour scale of a mode shape on the model",
    ),
    ("icon_tex.rs", 7, "the icon ink fallback of the icon study"),
    (
        "inspectui.rs",
        6,
        "zebra stripes, curvature and draft colours on the model",
    ),
    (
        "machineui.rs",
        2,
        "the height map of the machine simulation",
    ),
    (
        "materialui.rs",
        2,
        "a material's own colour and its pattern shades in the swatch",
    ),
    (
        "printbrush.rs",
        3,
        "the filament colour painted on the model",
    ),
    (
        "printtools.rs",
        4,
        "the X, Y, Z handle colours of the gizmo",
    ),
    ("printui.rs", 1, "a filament colour read from its hex value"),
    (
        "sculptview.rs",
        7,
        "the sculpt body, its thin and overhang marks",
    ),
    (
        "sketchimage.rs",
        1,
        "the see-through tint of a placed picture",
    ),
    (
        "sketchui.rs",
        4,
        "the free-geometry and over-constrained colours of the sketch canvas",
    ),
    ("surfaceui.rs", 1, "a body's own colour as a swatch"),
    // (tools3d.rs is off the list since 16594e5: the Measure markers are drawn in the colours of
    // the look, `crate::measureui`, so it writes no colour by its numbers)
];

fn literals_in(text: &str) -> usize {
    text.lines()
        // what follows `//` is a comment (no string in src holds these words)
        .map(|l| l.split("//").next().unwrap_or(""))
        .map(|l| LITERALS.iter().map(|p| l.matches(p).count()).sum::<usize>())
        .sum()
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn the_counter_of_colour_literals_counts_every_way_of_writing_one() {
    let text = "let a = Color32::from_rgb(1, 2, 3);\n\
                let b = egui::Color32::from_gray(9); let c = Color32::from_white_alpha(3);\n\
                // Color32::from_rgb(4, 5, 6) in a comment\n\
                let d = Color32::from_rgba_unmultiplied(1, 2, 3, 4);\n\
                let e = Color32::from_rgba_premultiplied(1, 2, 3, 4);\n\
                let f = Color32::from_black_alpha(1); let g = Color32::WHITE;\n\
                let h = Color32::from_rgb;\n";
    assert_eq!(literals_in(text), 7);
}

#[test]
fn no_interface_colour_is_written_by_its_numbers_outside_the_theme() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    files.sort();
    assert!(
        files.len() > 50,
        "{} files under {}",
        files.len(),
        src.display()
    );
    let mut wrong = Vec::new();
    let mut seen = Vec::new();
    for p in &files {
        let rel = p
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // the looks themselves, and the view cube's skins (pictures)
        if rel.starts_with("theme/") || rel.starts_with("viewcube/") || rel == "viewcube.rs" {
            continue;
        }
        let n = literals_in(&std::fs::read_to_string(p).unwrap());
        let allowed = PICTURE_COLOURS.iter().find(|(f, _, _)| *f == rel);
        seen.extend(allowed.map(|a| a.0));
        let most = allowed.map_or(0, |a| a.1);
        if n > most {
            wrong.push(format!(
                "{rel}: {n} colours by number, {most} allowed: use theme::tokens (a picture's own colour goes in PICTURE_COLOURS with its reason)"
            ));
        } else if n < most {
            wrong.push(format!(
                "{rel}: {n} colours by number, the list allows {most}: lower it to {n}"
            ));
        }
    }
    for (f, _, _) in PICTURE_COLOURS {
        if !seen.contains(f) {
            wrong.push(format!("{f} is in PICTURE_COLOURS but not in src/"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// How often `needle` stands in the code of `text` (comments left out).
fn code_count(text: &str, needle: &str) -> usize {
    text.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .map(|l| l.matches(needle).count())
        .sum()
}

#[test]
fn every_slider_and_every_check_box_is_drawn_by_the_theme() {
    // egui's slider rail is the ground's own shade and its check box is round (run 3): the
    // theme's `paint::slider` and `paint::checkbox` / `check_enabled` draw them right, so no
    // other way of adding one may come back
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut wrong = Vec::new();
    let (mut sliders, mut checks) = (0, 0);
    for p in &files {
        let rel = p
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "theme/paint.rs" {
            continue;
        }
        let text = std::fs::read_to_string(p).unwrap();
        let made = code_count(&text, "Slider::new(");
        let drawn = code_count(&text, "paint::slider(");
        sliders += made;
        if made > drawn {
            wrong.push(format!(
                "{rel}: {made} sliders, {drawn} through theme::paint::slider"
            ));
        }
        let raw = code_count(&text, ".checkbox(") + code_count(&text, "toggle_value(");
        let made =
            code_count(&text, "Checkbox::new(") + code_count(&text, "Checkbox::without_text(");
        let drawn = code_count(&text, "paint::check_enabled(");
        checks += made + code_count(&text, "paint::checkbox(");
        if raw > 0 {
            wrong.push(format!(
                "{rel}: {raw} egui check boxes: use theme::paint::checkbox"
            ));
        }
        if made > drawn {
            wrong.push(format!(
                "{rel}: {made} egui::Checkbox, {drawn} through theme::paint::check_enabled"
            ));
        }
    }
    assert!(
        sliders >= 15 && checks >= 60,
        "{sliders} sliders, {checks} check boxes found"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ------------------------------------------------------------------ the window

fn window(settings_path: Option<std::path::PathBuf>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.settings_open = true;
    shell.settings_path = settings_path;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(6);
    h
}

/// A real press and release of the left button on the radio button `name`.
fn press(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_role_and_label(A11y::RadioButton, name)
        .scroll_to_me();
    h.run_steps(4);
    let at = h
        .get_by_role_and_label(A11y::RadioButton, name)
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-theme-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("gui.json")
}

#[test]
fn a_click_in_settings_changes_the_look_at_once_and_it_is_kept_for_the_next_time() {
    let path = scratch("click");
    let mut h = window(Some(path.clone()));
    // new: Frost, dark
    assert_eq!(h.state().shell.look, Look::Frost);
    assert!(h.state().shell.dark);
    let frost = Tokens::of(Look::Frost, Mode::Dark);
    assert_eq!(h.ctx.global_style().visuals.panel_fill, frost.surface);
    // Rose first: its segment is there and takes the window at once
    press(&mut h, "Rose look setting");
    let rose = Tokens::of(Look::Rose, Mode::Dark);
    assert_eq!(h.state().shell.look, Look::Rose);
    assert_eq!(h.ctx.global_style().visuals.panel_fill, rose.surface);
    assert_eq!(theme::tokens(&h.ctx), rose);
    assert_eq!(h.state().shell.view_background(), rose.view_background());
    h.run_steps(2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"look\": \"rose\""), "{text}");
    press(&mut h, "Navy look setting");
    let navy = Tokens::of(Look::Navy, Mode::Dark);
    assert_eq!(h.state().shell.look, Look::Navy);
    assert_eq!(h.ctx.global_style().visuals.panel_fill, navy.surface);
    assert_eq!(
        theme::tokens(&h.ctx),
        navy,
        "the widgets read the navy tokens"
    );
    assert_eq!(
        h.state().shell.view_background(),
        navy.view_background(),
        "the 3D view takes the navy ground"
    );
    press(&mut h, "Light theme setting");
    let light = Tokens::of(Look::Navy, Mode::Light);
    assert!(!h.state().shell.dark);
    assert_eq!(h.ctx.global_style().visuals.panel_fill, light.surface);
    assert_eq!(theme::tokens(&h.ctx), light);
    // the window wrote the choice; a new start reads it back
    h.run_steps(2);
    let saved = Settings::load(&path);
    assert_eq!((saved.look, saved.dark), (Look::Navy, false));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"look\": \"navy\""), "{text}");
    let mut shell = Shell::new(vec![Doc::new("Part1.sforge", Kind::Part, vec![], vec![])]);
    shell.apply_settings(&saved);
    let mut again = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    again.run_steps(3);
    assert_eq!(again.ctx.global_style().visuals.panel_fill, light.surface);
    // and back to Frost
    press(&mut h, "Frost look setting");
    assert_eq!(
        h.ctx.global_style().visuals.panel_fill,
        Tokens::of(Look::Frost, Mode::Light).surface
    );
}

#[test]
fn the_look_and_mode_choices_have_a_short_tip_and_the_wheel_shows_the_long_one() {
    let mut h = window(None);
    for (name, key) in [
        ("Navy look setting", "settings:Look"),
        ("Rose look setting", "settings:Look"),
        ("Light theme setting", "settings:Mode"),
    ] {
        let (short, long) = sf_gui::tips::tip(key).unwrap();
        h.get_by_role_and_label(A11y::RadioButton, name)
            .scroll_to_me();
        h.run_steps(4);
        let at = h
            .get_by_role_and_label(A11y::RadioButton, name)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        h.get_by_label(short);
        assert!(
            h.query_by_label(long).is_none(),
            "{key}: waits for the wheel"
        );
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(4);
        h.get_by_label(long);
        // the wheel chose nothing
        assert_eq!(h.state().shell.look, Look::Frost, "{key}");
        assert!(h.state().shell.dark, "{key}");
        h.hover_at(egui::pos2(5.0, 890.0));
        h.run_steps(3);
    }
}

fn wait(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn an_agent_reads_and_sets_the_look_as_settings_does() {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.settings_open = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    let call = |h: &Harness<'static, App>, name: &str, args: serde_json::Value| {
        h.state()
            .shell
            .live
            .as_ref()
            .unwrap()
            .host
            .call_as("test", name, args)
    };
    // the window has given the session its link and says what it shows
    let t = Instant::now();
    loop {
        let got = call(&h, "settings.get", json!({}));
        if got["result"]["window"] == json!(true) {
            assert_eq!(got["result"]["look"], "frost");
            assert_eq!(got["result"]["mode"], "dark");
            assert_eq!(got["result"]["layout"], "classic");
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "{got}");
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    let set = call(
        &h,
        "settings.set_look",
        json!({"look": "navy", "mode": "light"}),
    );
    assert_eq!(set["ok"], json!(true), "{set}");
    wait(&mut h, "the agent's look", |a| {
        a.shell.look == Look::Navy && !a.shell.dark
    });
    h.run_steps(2);
    assert_eq!(
        h.ctx.global_style().visuals.panel_fill,
        Tokens::of(Look::Navy, Mode::Light).surface
    );
    assert_eq!(h.state().shell.settings().look, Look::Navy);
    // the window's own choice is what the agent reads next
    press(&mut h, "Frost look setting");
    h.run_steps(2);
    let got = call(&h, "settings.get", json!({}));
    assert_eq!(got["result"]["look"], "frost", "{got}");
    assert_eq!(got["result"]["mode"], "light", "{got}");
    // the floating layout is taken (phase 7): no warning, the window shows it (the top bar has
    // the command search) and remembers it
    let set = call(&h, "settings.set_look", json!({"layout": "floating"}));
    assert_eq!(set["ok"], json!(true), "{set}");
    assert!(!set.to_string().contains("not made yet"), "{set}");
    wait(&mut h, "the layout", |a| a.shell.layout == Layout::Floating);
    h.run_steps(3);
    assert!(
        h.query_all_by_role_and_label(egui::accesskit::Role::TextInput, sf_gui::cmdsearch::FIELD)
            .next()
            .is_some(),
        "the floating layout's top bar is shown"
    );
    assert_eq!(h.state().shell.settings().layout, Layout::Floating);
    // a word that is none of the looks is refused
    let bad = call(&h, "settings.set_look", json!({"look": "plaid"}));
    assert_eq!(bad["ok"], json!(false));
}

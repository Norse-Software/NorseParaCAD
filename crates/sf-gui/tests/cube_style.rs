#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The styles of the navigation cube: the faces, an edge and a corner still turn the view when
//! pressed with the mouse, the choice is kept in the settings file, and no colour of a style is
//! bright (not in the list of colours, and not in what is really painted) on a dark screen. The
//! default style takes the interface's colours: a light cube in the light modes, not a black block.

use eframe::egui::{self, Color32};
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_gui::theme::{Look, Tokens};
use sf_gui::viewcube::{self, CubeStyle};
use sf_nav::cube::Kind as FacetKind;
use sf_nav::nav::{Hover, Nav};
use sf_viewport::OrbitCamera;

fn window(saved: Option<&Settings>) -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    if let Some(s) = saved {
        shell.apply_settings(s);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

fn view_rect(h: &Harness<'static, App>) -> egui::Rect {
    h.state().shell.viewport_rects[&0]
}

/// A point of the cube (in the picture's own pixels) whose facet satisfies `want`.
fn find_on_cube(
    h: &Harness<'static, App>,
    want: impl Fn(&sf_nav::cube::Facet) -> bool,
) -> (egui::Pos2, [i8; 3]) {
    let rect = view_rect(h);
    let w = f64::from(rect.width());
    let cam = h.state().shell.docs[0].camera;
    let nav = Nav::default();
    for yy in 0..170 {
        for xx in 0..170 {
            let (x, y) = (w - 170.0 + f64::from(xx), f64::from(yy));
            if let Some(f) = nav.hover(&cam, w, x, y).facet
                && want(&nav.facets[f])
                && nav.hover(&cam, w, x, y).button.is_none()
            {
                let at = egui::pos2(rect.left() + x as f32, rect.top() + y as f32);
                return (at, nav.facets[f].dir);
            }
        }
    }
    panic!("no such facet in sight");
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(60);
}

fn looks_from(h: &Harness<'static, App>, dir: [i8; 3]) {
    let n = dir.map(f64::from);
    let len = n.iter().map(|c| c * c).sum::<f64>().sqrt();
    let t = h.state().shell.docs[0].camera.towards;
    for (a, b) in t.iter().zip(n) {
        assert!((a - b / len).abs() < 1e-9, "{dir:?}: {t:?}");
    }
}

#[test]
fn the_faces_an_edge_and_a_corner_of_the_styled_cube_turn_the_view() {
    assert_eq!(window(None).state().shell.cube_style, CubeStyle::MatchLook);
    // the same presses give the same views whatever the cube looks like
    for style in CubeStyle::ALL {
        let mut h = window(None);
        h.state_mut().shell.cube_style = style;
        h.run_steps(3);
        for label in ["TOP", "FRONT", "RIGHT"] {
            h.state_mut().shell.docs[0].camera = OrbitCamera::default();
            h.run_steps(3);
            let (at, dir) = find_on_cube(&h, |f| f.label == Some(label));
            click_at(&mut h, at);
            looks_from(&h, dir);
        }
        for kind in [FacetKind::Edge, FacetKind::Corner] {
            h.state_mut().shell.docs[0].camera = OrbitCamera::default();
            h.run_steps(3);
            let (at, dir) = find_on_cube(&h, |f| f.kind == kind);
            click_at(&mut h, at);
            looks_from(&h, dir);
        }
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-cubestyle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("gui.json")
}

#[test]
fn the_cube_style_is_written_read_back_and_an_old_file_gets_the_default() {
    let path = scratch("keep");
    for (style, word) in [
        (CubeStyle::MatchLook, "match_look"),
        (CubeStyle::ObsidianIce, "obsidian_ice"),
        (CubeStyle::GreyCement, "grey_cement"),
        (CubeStyle::DarkTimber, "dark_timber"),
    ] {
        let s = Settings {
            cube_style: style,
            ..Settings::default()
        };
        assert!(s.save(&path));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(&format!("\"cube_style\": \"{word}\"")),
            "{text}"
        );
        let saved = Settings::load(&path);
        assert_eq!(saved.cube_style, style);
        // a new start with what was saved has the style in the window, and the window gives it back
        let h = window(Some(&saved));
        assert_eq!(h.state().shell.cube_style, style);
        assert_eq!(h.state().shell.settings().cube_style, style);
    }
    // a file from before the setting, and one with a style that is not known
    std::fs::write(&path, r#"{"dark": false}"#).unwrap();
    assert_eq!(Settings::load(&path).cube_style, CubeStyle::default());
    std::fs::write(&path, r#"{"cube_style": "no such style"}"#).unwrap();
    assert_eq!(Settings::load(&path).cube_style, CubeStyle::default());
    assert_eq!(CubeStyle::default(), CubeStyle::MatchLook);
}

#[test]
fn choosing_grey_cement_in_the_settings_window_by_mouse_changes_and_keeps_the_style() {
    use egui_kittest::kittest::Queryable;
    let mut h = window(None);
    h.state_mut().shell.settings_open_window();
    h.run_steps(5);
    assert_eq!(h.state().shell.cube_style, CubeStyle::MatchLook);
    h.get_by_label("Navigation cube style").click();
    h.run_steps(5);
    h.get_by_label("Grey cement").click();
    h.run_steps(5);
    assert_eq!(h.state().shell.cube_style, CubeStyle::GreyCement);
    // what the window hands to the settings file, and a new start with it
    let path = scratch("mouse");
    let now = h.state().shell.settings();
    assert!(now.save(&path));
    let saved = Settings::load(&path);
    assert_eq!(saved.cube_style, CubeStyle::GreyCement);
    let again = window(Some(&saved));
    assert_eq!(again.state().shell.cube_style, CubeStyle::GreyCement);
}

#[test]
fn the_settings_window_has_the_list_of_cube_styles() {
    use egui_kittest::kittest::Queryable;
    let mut h = window(None);
    h.state_mut().shell.settings_open_window();
    h.run_steps(5);
    h.get_by_label("Navigation cube");
    h.get_by_label("Navigation cube style");
    assert_eq!(CubeStyle::ALL.len(), 4);
    assert_eq!(CubeStyle::MatchLook.name(), "Match the look");
    assert_eq!(CubeStyle::GreyCement.name(), "Grey cement");
    assert!(CubeStyle::ALL.iter().all(|s| !s.name().is_empty()));
}

#[test]
fn the_keys_of_the_styles_are_all_different_and_find_their_style_again() {
    let mut seen = std::collections::HashSet::new();
    for s in CubeStyle::ALL {
        assert!(seen.insert(s.key()), "{} twice", s.key());
        assert_eq!(CubeStyle::from_key(s.key()), Some(s));
    }
}

const CAP: u8 = 0xD0;

fn too_bright(c: Color32) -> bool {
    c.r() > CAP || c.g() > CAP || c.b() > CAP
}

/// Every set of interface colours: every look (`Look::ALL`), dark and light.
fn all_tokens() -> Vec<Tokens> {
    let mut v = Vec::new();
    for look in Look::ALL {
        for dark in [true, false] {
            v.push(Tokens::of_dark(look, dark));
        }
    }
    v
}

/// Whether a style painted with `t` is held to the cap on bright colours: every style on a
/// dark screen, and the styles with colours of their own on a light one too (they stay dark
/// glass, cement or wood there).
fn capped(s: CubeStyle, t: &Tokens) -> bool {
    t.dark() || !s.follows_the_look()
}

#[test]
fn no_colour_in_the_list_of_a_style_is_bright_or_white() {
    for t in all_tokens() {
        for s in CubeStyle::ALL {
            let p = s.palette(&t);
            assert!(p.len() >= 10, "{}: a list of colours", s.name());
            if !capped(s, &t) {
                continue;
            }
            for c in p {
                assert!(
                    !too_bright(c),
                    "{} ({:?} {:?}): {c:?} is too bright",
                    s.name(),
                    t.look,
                    t.mode
                );
                assert!(c != Color32::WHITE);
            }
        }
    }
}

fn collect(shape: &egui::Shape, out: &mut Vec<Color32>) {
    use egui::Shape;
    let stroke = |s: &egui::epaint::PathStroke, out: &mut Vec<Color32>| {
        if let egui::epaint::ColorMode::Solid(c) = s.color {
            out.push(c);
        }
    };
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        Shape::Mesh(m) => out.extend(m.vertices.iter().map(|v| v.color)),
        Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        Shape::LineSegment { stroke, .. } => out.push(stroke.color),
        Shape::Path(p) => {
            out.push(p.fill);
            stroke(&p.stroke, out);
        }
        Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        _ => {}
    }
}

/// Paint the cube with its buttons and the triad, with the pointer over `hover`, and give back
/// every colour that went into a shape.
fn painted(style: CubeStyle, hover: Hover, down: Option<sf_nav::overlay::Button>) -> Vec<Color32> {
    painted_in(&Tokens::of_dark(Look::Frost, true), style, hover, down)
}

/// The same, in a context dressed in the interface colours `t`.
fn painted_in(
    t: &Tokens,
    style: CubeStyle,
    hover: Hover,
    down: Option<sf_nav::overlay::Button>,
) -> Vec<Color32> {
    let ctx = egui::Context::default();
    let nav = Nav::default();
    let cam = OrbitCamera::default();
    let view = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
    let raw = egui::RawInput {
        screen_rect: Some(view),
        ..Default::default()
    };
    let mut colours = Vec::new();
    // two passes: the first one loads the fonts
    for _ in 0..2 {
        colours.clear();
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            sf_gui::theme::install(ui.ctx(), t, false);
            viewcube::paint_nav(
                ui,
                &viewcube::NavLook {
                    view,
                    cam: &cam,
                    nav: &nav,
                    hover,
                    down,
                    style,
                },
            );
            viewcube::triad(ui, view, &cam, style);
        });
        out.textures_delta.clear();
        for cs in &out.shapes {
            collect(&cs.shape, &mut colours);
        }
    }
    colours
}

#[test]
fn nothing_painted_by_a_style_is_bright_in_any_state() {
    let nav = Nav::default();
    let cam = OrbitCamera::default();
    let w = 800.0;
    let on_face = nav.hover(&cam, w, w - 85.0, 85.0);
    assert!(on_face.facet.is_some());
    let idle = Hover {
        facet: None,
        button: None,
    };
    for t in all_tokens() {
        for s in CubeStyle::ALL {
            if !capped(s, &t) {
                continue;
            }
            let mut all = painted_in(&t, s, idle, None);
            // the face under the pointer (the hot colours), and every button pressed in turn
            all.extend(painted_in(&t, s, on_face, None));
            for b in sf_nav::overlay::BUTTONS {
                all.extend(painted_in(&t, s, idle, Some(b)));
            }
            assert!(all.len() > 200, "{}: the cube was painted", s.name());
            for c in all {
                assert!(
                    !too_bright(c),
                    "{} ({:?} {:?}): painted {c:?}",
                    s.name(),
                    t.look,
                    t.mode
                );
            }
        }
    }
}

#[test]
fn the_cement_is_speckled_the_same_way_every_time_and_not_too_many_shapes() {
    let nav = Nav::default();
    let cam = OrbitCamera::default();
    let on_face = nav.hover(&cam, 800.0, 715.0, 85.0);
    let idle = Hover {
        facet: None,
        button: None,
    };
    for hover in [idle, on_face] {
        let a = painted(CubeStyle::GreyCement, hover, None);
        let b = painted(CubeStyle::GreyCement, hover, None);
        assert_eq!(
            a, b,
            "the speckle must not change from one frame to the next"
        );
    }
    let cement = painted(CubeStyle::GreyCement, idle, None);
    let glass = painted(CubeStyle::ObsidianIce, idle, None);
    // three faces with an aggregate of small marks each: far more than the plain glass has,
    // and still a bounded number (at most 150 marks of 4 corners on each of the three faces in sight)
    assert!(
        cement.len() > glass.len() + 1000,
        "{} {}",
        cement.len(),
        glass.len()
    );
    assert!(
        cement.len() < glass.len() + 3 * 150 * 4 + 600,
        "{}",
        cement.len()
    );
}

/// The relative luminance of an sRGB colour (WCAG 2).
fn luminance(c: Color32) -> f64 {
    let f = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn ratio(a: Color32, b: Color32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn engraved_words_and_arrows_can_be_read_in_every_style() {
    // (the words need 3:1 as large graphic text, the arrows 4.5:1 on their button; every
    // offender is collected and told at once)
    let mut bad = Vec::new();
    for t in all_tokens() {
        for s in CubeStyle::ALL {
            let pairs = s.contrast_pairs(&t);
            assert!(pairs.len() >= 6, "{}: pairs to measure", s.name());
            for (what, ink, ground, need) in pairs {
                let r = ratio(ink, ground);
                if r < need {
                    bad.push(format!(
                        "{} ({:?} {:?}): {what} {ink:?} on {ground:?} is {r:.2}:1, needs {need}:1",
                        s.name(),
                        t.look,
                        t.mode
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "low contrast:\n{}", bad.join("\n"));
}

#[test]
fn the_third_style_is_chosen_in_the_settings_window_by_mouse_and_the_cube_still_turns_the_view() {
    use egui_kittest::kittest::Queryable;
    assert_eq!(CubeStyle::DarkTimber.name(), "Dark timber");
    assert_eq!(
        CubeStyle::from_key("dark_timber"),
        Some(CubeStyle::DarkTimber)
    );
    let mut h = window(None);
    h.state_mut().shell.settings_open_window();
    h.run_steps(5);
    h.get_by_label("Navigation cube style").click();
    h.run_steps(5);
    h.get_by_label("Dark timber").click();
    h.run_steps(5);
    assert_eq!(h.state().shell.cube_style, CubeStyle::DarkTimber);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    // a face of the timber cube still turns the view when it is pressed
    let (at, dir) = find_on_cube(&h, |f| f.label == Some("FRONT"));
    click_at(&mut h, at);
    h.run_steps(40);
    looks_from(&h, dir);
}

/// The mean relative luminance of what was painted (the opaque colours only).
fn mean_luminance(colours: &[Color32]) -> f64 {
    let solid: Vec<f64> = colours
        .iter()
        .filter(|c| c.a() == 255)
        .map(|c| luminance(*c))
        .collect();
    solid.iter().sum::<f64>() / solid.len().max(1) as f64
}

#[test]
fn in_the_light_modes_the_default_cube_is_light_and_in_the_dark_modes_it_is_dark() {
    let idle = Hover {
        facet: None,
        button: None,
    };
    for t in all_tokens() {
        let cube = painted_in(&t, CubeStyle::MatchLook, idle, None);
        let glass = painted_in(&t, CubeStyle::ObsidianIce, idle, None);
        let (m, g) = (mean_luminance(&cube), mean_luminance(&glass));
        if t.dark() {
            // no brighter than the interface's raised buttons are on their dark ground, by far
            assert!(m < 0.25, "{:?} dark: mean luminance {m:.3}", t.look);
        } else {
            // a pale cube, far from the black glass (the run 4 finding: a solid black block)
            assert!(m > 0.55, "{:?} light: mean luminance {m:.3}", t.look);
            assert!(g < 0.1, "the glass is dark: {g:.3}");
        }
    }
}

#[test]
fn the_default_cube_changes_with_the_mode_in_the_window() {
    let mut h = window(None);
    h.state_mut().shell.dark = false;
    h.run_steps(4);
    let t = sf_gui::theme::tokens(&h.ctx);
    assert!(!t.dark(), "the window is in the light mode");
    let light = viewcube::LookColours::of(&t);
    h.state_mut().shell.dark = true;
    h.run_steps(4);
    let t = sf_gui::theme::tokens(&h.ctx);
    assert!(t.dark());
    let dark = viewcube::LookColours::of(&t);
    assert!(luminance(light.face_lit.0) > 0.6, "{:?}", light.face_lit);
    assert!(luminance(dark.face_lit.0) < 0.1, "{:?}", dark.face_lit);
    assert!(ratio(light.ink, light.face_dark.1) >= 4.5);
}

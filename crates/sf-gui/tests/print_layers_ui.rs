#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The layer preview in the window (recommended: slide up and down through the layers with a ghost of
//! the model). Real pointer, key and wheel events on a box 40 x 30 x 20 at (128, 128): the
//! switch in the sidebar, the vertical slider at the right edge of the 3D view (a drag to a
//! pointer position picks `1 + round(fraction * (count - 1))` of the track, worked out here), the
//! arrow keys, Home and End, the wheel over the slider, the layer height fields and Apply (the
//! count changes by `1 + ceil((H - first) / h)`, the layer stays at its height, only the two
//! heights are stored in the recipe), refused numbers, and the label `Layer N  Z mm`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printlayers::{SLIDER_BOTTOM, SLIDER_RIGHT, SLIDER_TOP};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-layers-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [128, 128]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off
    h.get_by_role_and_label(Role::CheckBox, "Show Print (preview)")
        .click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    h.state_mut().shell.print_focus("Layers", None);
    h.run_steps(4);
    h
}

fn layers_on(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(Role::CheckBox, "Layer preview")
        .click();
    settle(h, "the layer table", |a| {
        a.shell.print_layers().is_some_and(|l| l.count() > 0)
    });
    h.run_steps(5);
}

fn state(h: &Harness<'static, App>) -> sf_gui::printlayers::LayersState {
    h.state().shell.print_layers().unwrap().clone()
}

/// The track of the slider in the 3D view, worked out here from the view and the constants.
fn geometry(h: &Harness<'static, App>) -> (f32, f32, f32) {
    let r = h.state().shell.viewport_rects[&0];
    (
        r.right() - SLIDER_RIGHT,
        r.top() + SLIDER_TOP,
        r.bottom() - SLIDER_BOTTOM,
    )
}

/// The layer a pointer at `y` picks, from the number of layers: the bottom of the track is layer
/// 1, the top is the last, the others evenly between (rounded to the nearest).
fn picked(y: f32, top: f32, bottom: f32, count: usize) -> usize {
    let frac = f64::from((bottom - y) / (bottom - top)).clamp(0.0, 1.0);
    1 + (frac * (count as f64 - 1.0)).round() as usize
}

fn drag(h: &mut Harness<'static, App>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    // in a few moves, as a hand does
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        h.event(egui::Event::PointerMoved(from + (to - from) * f));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.run_steps(3);
}

fn key(h: &mut Harness<'static, App>, k: egui::Key) {
    h.key_press(k);
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    // (the Layers section is in the scrolled sidebar: bring the field into view first)
    reach(h, Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

#[test]
fn the_slider_keys_and_wheel_pick_the_layer_and_apply_changes_the_count_by_the_formula() {
    let mut h = window();
    // off: no slider, nothing cut
    assert!(
        h.query_by_role_and_label(Role::Slider, "Layer slider")
            .is_none()
    );
    layers_on(&mut h);
    let s = state(&h);
    // 40 x 30 x 20 at 0.2 mm: 100 layers, the top one in front
    assert_eq!(s.count(), 100);
    assert_eq!(s.layer, 100);
    assert_eq!(s.label(), "Layer 100  20.00 mm");
    assert!(
        h.query_by_role_and_label(Role::Slider, "Layer slider")
            .is_some()
    );
    assert!(h.state().shell.docs[0].plate.layer_view.is_some());

    // ---- a drag of the handle to a pointer position ------------------------------------
    let (x, top, bottom) = geometry(&h);
    for frac in [0.5f32, 0.2, 0.9, 0.0, 1.0, 0.333] {
        let y = bottom - frac * (bottom - top);
        let want = picked(y, top, bottom, 100);
        // from where the handle stands now
        let now = state(&h).layer;
        let from_y = bottom - (now - 1) as f32 / 99.0 * (bottom - top);
        drag(&mut h, Pos2::new(x, from_y), Pos2::new(x, y));
        assert_eq!(state(&h).layer, want, "frac {frac}: the layer for y {y}");
    }
    // a drag beyond the ends stays on the first and last layer
    drag(&mut h, Pos2::new(x, top), Pos2::new(x, bottom + 80.0));
    assert_eq!(state(&h).layer, 1);
    drag(&mut h, Pos2::new(x, bottom), Pos2::new(x, top - 60.0));
    assert_eq!(state(&h).layer, 100);
    // the label follows: layer 50 ends at 10.00 mm
    drag(
        &mut h,
        Pos2::new(x, top),
        Pos2::new(x, bottom - 49.0 / 99.0 * (bottom - top)),
    );
    assert_eq!(state(&h).layer, 50);
    assert_eq!(state(&h).label(), "Layer 50  10.00 mm");
    let cut = h.state().shell.docs[0].plate.layer_view.unwrap();
    assert!(
        (cut.top - 10.0).abs() < 1e-9
            && (cut.mid - 9.9).abs() < 1e-9
            && (cut.bottom - 9.8).abs() < 1e-9
    );

    // ---- the keys, with the pointer over the 3D view ----------------------------------------
    let view = h.state().shell.viewport_rects[&0];
    h.hover_at(view.center());
    h.step();
    key(&mut h, egui::Key::ArrowUp);
    assert_eq!(state(&h).layer, 51);
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(state(&h).layer, 49);
    key(&mut h, egui::Key::Home);
    assert_eq!(state(&h).layer, 1);
    key(&mut h, egui::Key::ArrowDown);
    assert_eq!(state(&h).layer, 1, "not below the first layer");
    key(&mut h, egui::Key::End);
    assert_eq!(state(&h).layer, 100);
    key(&mut h, egui::Key::ArrowUp);
    assert_eq!(state(&h).layer, 100, "not above the last layer");

    // ---- the wheel over the slider: one layer a notch ------------------------------------------
    let y60 = bottom - 59.0 / 99.0 * (bottom - top);
    drag(&mut h, Pos2::new(x, y60), Pos2::new(x, y60));
    assert_eq!(state(&h).layer, 60);
    let on_slider = Pos2::new(x, y60);
    h.hover_at(on_slider);
    h.step();
    for (delta, want) in [(1.0, 61), (1.0, 62), (-1.0, 61), (-1.0, 60), (-1.0, 59)] {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(0.0, delta),
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
        h.run_steps(2);
        assert_eq!(state(&h).layer, want, "wheel {delta}");
    }
    // the wheel off the slider is the camera's, not the layer's
    let before = h.state().shell.docs[0].camera;
    h.hover_at(view.center());
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        phase: egui::TouchPhase::Move,
        delta: egui::vec2(0.0, 1.0),
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.run_steps(2);
    assert_eq!(state(&h).layer, 59);
    assert_ne!(h.state().shell.docs[0].camera, before, "the view zoomed");

    // ---- layer height and first layer: Apply ----------------------------------------------------
    // layer 59 ends at 11.8
    let top_before = state(&h).top().unwrap();
    assert!((top_before - 11.8).abs() < 1e-9);
    type_in(&mut h, "Layer height", "0.1");
    type_in(&mut h, "First layer", "0.3");
    // typing alone sends nothing
    assert_eq!(state(&h).count(), 100);
    reach(&mut h, Role::Button, "Apply layers").click();
    settle(&mut h, "the new table", |a| {
        a.shell.print_layers().is_some_and(|l| l.count() != 100)
    });
    h.run_steps(5);
    let s = state(&h);
    let want = 1 + ((20.0f64 - 0.3) / 0.1 - 1e-6).ceil() as usize;
    assert_eq!(s.count(), want);
    assert!((s.tops[0] - 0.3).abs() < 1e-9 && (s.tops[1] - 0.4).abs() < 1e-9);
    // the layer in front is still at about the same height (the first top at or over 11.8)
    let t = s.top().unwrap();
    assert!((11.8 - 1e-6..11.8 + 0.1).contains(&t), "still at {t}");
    // the recipe holds the two heights and nothing else changed in it
    let l = call(&h, "print.layers", json!({}));
    assert_eq!(l["result"]["stored"], json!(true));
    assert_eq!(l["result"]["layer_height"], json!(0.1));
    assert_eq!(l["result"]["first_layer_height"], json!(0.3));
    let got = call(&h, "print.get", json!({}));
    assert!(got["result"]["bodies"][0]["at"] == json!([128.0, 128.0]));

    // ---- numbers the engine refuses are said, and change nothing ----------------------------------
    type_in(&mut h, "Layer height", "0.01");
    reach(&mut h, Role::Button, "Apply layers").click();
    settle(&mut h, "the refusal", |a| {
        a.shell.print_layers().is_some_and(|l| l.error.is_some())
    });
    assert!(
        state(&h).error.unwrap().contains("0.05"),
        "the message names the range"
    );
    assert_eq!(state(&h).count(), want);
    type_in(&mut h, "Layer height", "abc");
    reach(&mut h, Role::Button, "Apply layers").click();
    h.run_steps(3);
    assert!(state(&h).error.unwrap().contains("numbers"));

    // ---- off again: whole model, no slider -----------------------------------------------------------
    h.get_by_role_and_label(Role::CheckBox, "Layer preview")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].plate.layer_view.is_none());
    assert!(
        h.query_by_role_and_label(Role::Slider, "Layer slider")
            .is_none()
    );
}

/// The boxes round the cube's arrows and round buttons, on the screen.
fn nav_boxes(view: egui::Rect) -> Vec<(&'static str, egui::Rect)> {
    let dx = view.width() as f64 - sf_nav::cube::CORNER_OFFSET - sf_nav::overlay::SIZE / 2.0;
    let dy = sf_nav::cube::CORNER_OFFSET - sf_nav::overlay::SIZE / 2.0;
    sf_nav::overlay::OUTLINES
        .iter()
        .map(|(name, pts)| {
            let mut r = egui::Rect::NOTHING;
            for p in pts.iter() {
                r.extend_with(Pos2::new(
                    view.left() + (p[0] + dx) as f32,
                    view.top() + (p[1] + dy) as f32,
                ));
            }
            (*name, r)
        })
        .collect()
}

#[test]
fn the_slider_and_its_label_stay_clear_of_the_view_cube_and_its_buttons() {
    let mut h = window();
    layers_on(&mut h);
    let view = h.state().shell.viewport_rects[&0];
    let (x, top, bottom) = geometry(&h);
    let boxes = nav_boxes(view);
    // the layer in front is the top one, where the label stands highest; then the bottom one
    for (what, y) in [("top layer", top - 40.0), ("bottom layer", bottom + 40.0)] {
        drag(&mut h, Pos2::new(x, top), Pos2::new(x, y));
        let label = h
            .state()
            .shell
            .print_layers()
            .unwrap()
            .label_at
            .lock()
            .unwrap()
            .expect("the label was drawn");
        let rail = egui::Rect::from_min_max(
            Pos2::new(x - 8.0, top - 30.0),
            Pos2::new(x + 8.0, bottom + 30.0),
        );
        for (name, b) in &boxes {
            assert!(
                !label.intersects(*b),
                "{what}: the label {label:?} lies over {name} {b:?}"
            );
            assert!(
                !rail.intersects(*b),
                "{what}: the slider {rail:?} lies over {name} {b:?}"
            );
        }
        assert!(
            view.contains_rect(label),
            "{what}: the label {label:?} is in the view"
        );
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The slider "Size of the interface" in Settings: while its handle is dragged the chosen value is
//! shown but the zoom of the interface stays as it was (a zoom that changes under the pointer
//! makes the window and the handle jump); the zoom is set once, when the handle is let go.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

fn window() -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.settings_open = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn slider<'a>(h: &'a Harness<'static, App>) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::accesskit::Role::Slider, "Size of the interface")
}

fn shown_value(h: &Harness<'static, App>) -> f64 {
    slider(h)
        .accesskit_node()
        .numeric_value()
        .expect("a number")
}

#[test]
fn dragging_the_size_slider_shows_the_value_but_sets_the_zoom_once_at_release() {
    let mut h = window();
    assert!((h.ctx.zoom_factor() - 1.0).abs() < 1e-4);
    let rail = slider(&h).rect();
    let window_title = h.get_by_label("Settings").rect();
    let y = rail.center().y;
    // press on the handle (at the left end: 100 %), then move through the whole rail
    let start = egui::pos2(rail.left() + 2.0, y);
    h.hover_at(start);
    h.step();
    h.drag_at(start);
    h.step();
    let mut seen = vec![shown_value(&h)];
    let mut at_150 = None;
    let mut zoom_changes = 0;
    let mut last_zoom = h.ctx.zoom_factor();
    let steps = 24;
    for i in 1..=steps {
        let x = rail.left() + 2.0 + (rail.width() - 4.0) * i as f32 / steps as f32;
        h.hover_at(egui::pos2(x, y));
        h.step();
        h.step();
        seen.push(shown_value(&h));
        if *seen.last().unwrap() == 150.0 && at_150.is_none() {
            at_150 = Some(x);
        }
        // nothing moves under the pointer
        let now = slider(&h).rect();
        assert!(
            now.min == rail.min && now.max.y == rail.max.y,
            "the slider stays in place at step {i}: {now:?} was {rail:?}"
        );
        assert_eq!(
            h.get_by_label("Settings").rect(),
            window_title,
            "the window stays in place at step {i}"
        );
        if (h.ctx.zoom_factor() - last_zoom).abs() > 1e-6 {
            zoom_changes += 1;
            last_zoom = h.ctx.zoom_factor();
        }
    }
    assert_eq!(zoom_changes, 0, "no zoom while the handle is held");
    assert!(
        (h.ctx.zoom_factor() - 1.0).abs() < 1e-6 && (h.state().shell.ui_scale - 1.0).abs() < 1e-6,
        "the scale is as it was during the drag"
    );
    // the value follows the pointer: never back, and it reaches the other end in steps of 10
    assert!(
        seen.windows(2).all(|w| w[1] >= w[0]),
        "the value follows the pointer without jumping back: {seen:?}"
    );
    assert!(
        seen.iter().all(|v| (v / 10.0).fract().abs() < 1e-6),
        "{seen:?}"
    );
    assert!(
        seen.windows(2).all(|w| w[1] - w[0] <= 20.0),
        "no jump of more than a step or two between two moves: {seen:?}"
    );
    assert!(*seen.last().unwrap() > 190.0, "{seen:?} {rail:?}");
    // back to the middle, and let go there
    let mid = egui::pos2(at_150.expect("150 % was passed"), y);
    h.hover_at(mid);
    h.step();
    h.step();
    let chosen = shown_value(&h);
    assert_eq!(chosen, 150.0);
    h.drop_at(mid);
    h.run_steps(4);
    let want = (chosen / 100.0) as f32;
    assert!(
        (h.state().shell.ui_scale - want).abs() < 1e-4 && (h.ctx.zoom_factor() - want).abs() < 1e-4,
        "set to the dragged value at release: {} / {}, want {want}",
        h.state().shell.ui_scale,
        h.ctx.zoom_factor()
    );
}

#[test]
fn the_size_slider_is_set_by_the_keyboard_at_once_and_once() {
    let mut h = window();
    slider(&h).focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    assert!(
        h.state().shell.ui_scale > 1.0,
        "{}",
        h.state().shell.ui_scale
    );
}

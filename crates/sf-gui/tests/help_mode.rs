#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The "What is this?" mode, with the mouse: the button at the right of the status bar is
//! pressed, a click on the Undo button shows its long tip and does not press it, a click on a
//! control with no tip says so, and Esc, the button and Shift+F1 leave the mode.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::tips::{HELP_KEY, help_mode, help_shown, tip};

fn window() -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let shell = Shell::new(vec![d]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(5);
    h
}

fn centre(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect()
        .center()
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
    }
    h.run_steps(3);
}

#[test]
fn the_button_turns_the_mode_on_and_a_click_on_a_control_explains_it_without_pressing_it() {
    let mut h = window();
    assert!(!help_mode(&h.ctx));
    // the real click on the status bar button
    h.get_by_role_and_label(egui::accesskit::Role::Button, HELP_KEY)
        .click();
    h.run_steps(3);
    assert!(help_mode(&h.ctx), "the mode is on");
    assert!(help_shown(&h.ctx).is_none());
    // a click on Orthographic would switch the camera; in the mode it explains the button and
    // switches nothing
    let persp = h.state().shell.docs[0].camera.perspective;
    let at = centre(&h, "Orthographic");
    click_at(&mut h, at);
    assert_eq!(help_shown(&h.ctx).as_deref(), Some("Orthographic"));
    assert_eq!(
        h.state().shell.docs[0].camera.perspective,
        persp,
        "the click did not press Orthographic"
    );
    assert!(help_mode(&h.ctx), "the mode stays on for the next control");
    // the explanation on the screen is the long tip of the table
    let (_, long) = tip("Orthographic").unwrap();
    let first = long.split(". ").next().unwrap().trim_end_matches('.');
    assert!(
        h.query_by_label_contains(first).is_some(),
        "the long tip is on the screen: {first}"
    );
    // another control: the explanation moves to it
    let at = centre(&h, "Undo");
    click_at(&mut h, at);
    assert_eq!(help_shown(&h.ctx).as_deref(), Some("Undo"));
    // a click on empty ground puts the explanation away, the mode stays
    click_at(&mut h, egui::pos2(700.0, 450.0));
    assert!(help_shown(&h.ctx).is_none());
    assert!(help_mode(&h.ctx));
    // the button leaves the mode
    let at = centre(&h, HELP_KEY);
    click_at(&mut h, at);
    assert!(!help_mode(&h.ctx), "the button leaves the mode");
    // and the controls work again: Orthographic switches the camera
    let at = centre(&h, "Orthographic");
    click_at(&mut h, at);
    assert_eq!(
        h.state().shell.docs[0].camera.perspective,
        !persp,
        "Orthographic works outside the mode"
    );
}

fn shift_f1(h: &mut Harness<'static, App>) {
    h.event_modifiers(
        egui::Event::Key {
            key: egui::Key::F1,
            physical_key: Some(egui::Key::F1),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        },
        egui::Modifiers::SHIFT,
    );
    h.run_steps(3);
}

#[test]
fn escape_and_shift_f1_leave_and_enter_the_mode() {
    let mut h = window();
    shift_f1(&mut h);
    assert!(help_mode(&h.ctx), "Shift+F1 turns it on");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!help_mode(&h.ctx), "Esc leaves it");
    shift_f1(&mut h);
    shift_f1(&mut h);
    assert!(!help_mode(&h.ctx), "Shift+F1 again leaves it");
}

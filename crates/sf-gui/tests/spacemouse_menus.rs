#![allow(clippy::unwrap_used, clippy::expect_used)]
//! BUG-33 (the File tab that did not open, tester reports of 2026-12-07 and -09, the tester has a
//! SpaceMouse): the window is used while a simulated 3D mouse sends motion and buttons in every
//! frame. Ribbon tabs open, a menu stays open, and the SpaceMouse settings are found in the File
//! tab (and in Settings, and in the View tab).

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_spacemouse::service::Message;

fn window(size: egui::Vec2) -> Harness<'static, App> {
    let doc = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![doc]);
    shell.home = false;
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    h
}

/// A step with what a 3D mouse that is touched sends: motion, and now and then a button.
fn step_with_puck(h: &mut Harness<'static, App>, k: usize) {
    let s = &mut h.state_mut().shell;
    s.handle_spacemouse(Message::Moved([0.02, -0.01, 0.03, 0.0, 0.01, -0.02]));
    if k % 7 == 3 {
        s.handle_spacemouse(Message::Button(0));
    }
    if k.is_multiple_of(5) {
        s.handle_spacemouse(Message::Status("12 via spacenavd (peak 0.30)".into()));
    }
    h.step();
}

#[test]
fn the_file_tab_opens_and_stays_while_a_3d_mouse_sends_motion_and_buttons() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    h.state_mut()
        .shell
        .handle_spacemouse(Message::Connected("SpaceMouse Wireless".into()));
    for k in 0..6 {
        step_with_puck(&mut h, k);
    }
    h.get_by_label("File").click();
    for k in 0..30 {
        step_with_puck(&mut h, k);
    }
    assert_eq!(h.state().shell.ribbon_tab, 0, "the File tab is in front");
    h.get_by_role_and_label(Role::Button, "Save As");
    // the settings of the 3D mouse are in the File tab too
    h.get_by_role_and_label(Role::Button, "SpaceMouse").click();
    for k in 0..6 {
        step_with_puck(&mut h, k);
    }
    assert!(h.state().shell.sm.open, "the SpaceMouse window opened");
    h.get_by_label("Use the SpaceMouse to navigate");
}

#[test]
fn a_menu_stays_open_while_a_3d_mouse_sends_motion() {
    let mut h = window(egui::vec2(900.0, 700.0));
    for k in 0..4 {
        step_with_puck(&mut h, k);
    }
    h.get_by_role_and_label(Role::Button, "More buttons")
        .click();
    for k in 0..40 {
        step_with_puck(&mut h, k);
        assert!(egui::Popup::is_any_open(&h.ctx), "closed in step {k}");
    }
}

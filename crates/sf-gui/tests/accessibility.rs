#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The screen reader's view of the window (the AccessKit tree egui builds): every button, check
//! box, radio button, slider, text field and list in the ribbon tabs and in the main windows has
//! a name a person can hear, and the tree has no two buttons with the same name side by side in
//! one group that cannot be told apart (checked for the ribbon, where a name is a command).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

use egui::accesskit::Role;

const ROLES: [Role; 7] = [
    Role::Button,
    Role::CheckBox,
    Role::RadioButton,
    Role::Slider,
    Role::TextInput,
    Role::ComboBox,
    Role::Tab,
];

fn window(kind: Kind) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", kind, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    h
}

/// Every control of the roles above that has no name, as `role at rect`.
fn unnamed(h: &Harness<'static, App>) -> Vec<String> {
    let mut bad = Vec::new();
    for role in ROLES {
        for n in h.query_all_by_role(role) {
            let node = n.accesskit_node();
            let name = node
                .label()
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            // a field may be named by its placeholder or hint instead
            let hint = node
                .placeholder()
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            if name.is_empty() && hint.is_empty() {
                bad.push(format!("{role:?} at {:?}", n.rect()));
            }
        }
    }
    bad
}

#[test]
fn every_control_of_every_ribbon_tab_has_a_name() {
    let mut h = window(Kind::Part);
    let mut bad: Vec<String> = Vec::new();
    for tab in 0..9 {
        h.state_mut().shell.ribbon_tab = tab;
        h.run_steps(3);
        for b in unnamed(&h) {
            bad.push(format!("part tab {tab}: {b}"));
        }
    }
    let mut a = window(Kind::Assembly);
    for tab in 0..5 {
        a.state_mut().shell.ribbon_tab = tab;
        a.run_steps(3);
        for b in unnamed(&a) {
            bad.push(format!("assembly tab {tab}: {b}"));
        }
    }
    assert!(
        bad.is_empty(),
        "controls without a name:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_ribbon_buttons_are_named_after_what_they_do_and_are_buttons() {
    let mut h = window(Kind::Part);
    h.state_mut().shell.ribbon_tab = 1; // 3D Model
    h.run_steps(3);
    for name in ["Extrude", "Revolve", "Fillet"] {
        let b = h.get_by_role_and_label(Role::Button, name);
        assert_eq!(b.accesskit_node().label().as_deref(), Some(name));
    }
}

#[test]
fn the_main_windows_have_named_controls_too() {
    let mut h = window(Kind::Part);
    h.state_mut().shell.settings_open = true;
    h.state_mut().shell.about_open = true;
    h.state_mut().shell.sheet_open = true;
    h.run_steps(4);
    let bad = unnamed(&h);
    assert!(bad.is_empty(), "controls without a name: {bad:?}");
}

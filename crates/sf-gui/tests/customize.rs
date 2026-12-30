#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Customizing the keys and the ribbon: what is chosen is kept and restored, a hidden command
//! leaves its tab, the Quick access group is at the left of the tabs, any command of the ribbon
//! can be given a key, and all of it is done with the mouse in the Customize window.

mod dialog_reach;

use std::sync::Mutex;

use eframe::egui::{self, Key, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::ribboncustom::{self, MAX_QUICK, QUICK_GROUP, RibbonCustom};
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_gui::shortcuts::{Combo, Keys};
use sf_mcp::gate::WriteLevel;

/// The ribbon's choice is one for the whole process: the tests that draw a window take turns.
static TURN: Mutex<()> = Mutex::new(());

fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

fn reach(h: &mut Harness<'static, App>, role: Role, label: &str) {
    dialog_reach::reach_in(h, egui::Id::new("Customize"), Some(role), label);
}

fn click(h: &mut Harness<'static, App>, role: Role, label: &str) {
    reach(h, role, label);
    h.get_by_role_and_label(role, label).click();
    h.run_steps(4);
}

fn names(tab: &str) -> Vec<&'static str> {
    ribbon::edition_groups(tab, ribbon::Edition::Full)
        .iter()
        .flat_map(|g| g.items.iter().map(|i| i.label))
        .collect()
}

#[test]
fn a_command_is_hidden_or_put_in_quick_access_and_what_cannot_be_is_refused() {
    let mut c = RibbonCustom::default();
    assert!(c.is_default());
    assert!(c.hide("Coil").is_ok() && c.is_hidden("Coil"));
    // the way back to the settings stays, and what is no command is refused
    assert!(c.hide("Settings").is_err() && !c.is_hidden("Settings"));
    assert!(c.hide("No such command").is_err());
    assert!(c.add_quick("Fillet").is_ok());
    assert!(c.add_quick("Fillet").is_err(), "once is enough");
    assert!(c.add_quick("No such command").is_err());
    assert!(c.add_quick("Extrude").is_ok());
    c.move_quick("Extrude", -1);
    assert_eq!(c.quick(), ["Extrude", "Fillet"]);
    c.move_quick("Extrude", -1);
    assert_eq!(c.quick(), ["Extrude", "Fillet"], "the first stays first");
    c.remove_quick("Extrude");
    assert_eq!(c.quick(), ["Fillet"]);
    // the group is full at MAX_QUICK
    let mut full = RibbonCustom::default();
    for cmd in ribboncustom::commands().iter().take(MAX_QUICK) {
        full.add_quick(cmd.label).unwrap();
    }
    let one_more = ribboncustom::commands()[MAX_QUICK].label;
    assert!(full.add_quick(one_more).is_err());
    // show brings it back, reset brings back everything
    c.show("Coil");
    assert!(!c.is_hidden("Coil"));
    c.hide("Coil").unwrap();
    c.reset();
    assert!(c.is_default());
}

#[test]
fn the_choice_is_written_read_with_care_and_the_groups_follow_it() {
    let mut c = RibbonCustom::default();
    c.hide("Coil").unwrap();
    c.add_quick("Fillet").unwrap();
    let mut back = RibbonCustom::default();
    back.load_from(&c.to_json());
    assert_eq!(back, c);
    // a file with names that are no command, the protected one, a repeat and a wrong kind
    let mut odd = RibbonCustom::default();
    odd.load_from(&json!({
        "hidden": ["Coil", "Settings", "Nothing", 4],
        "quick": ["Fillet", "Fillet", "Nothing"]
    }));
    assert_eq!(odd, c);
    odd.load_from(&json!("damaged"));
    assert!(
        odd.is_default(),
        "a damaged entry means the ribbon as it came"
    );

    let plain = ribbon::edition_groups_plain("3D Model", ribbon::Edition::Full);
    let before: usize = plain.iter().map(|g| g.items.len()).sum();
    let groups = ribboncustom::apply("3D Model", plain, &c);
    assert_eq!(groups[0].name, QUICK_GROUP);
    assert_eq!(groups[0].items[0].label, "Fillet");
    assert!(groups.iter().skip(1).all(|g| g.name != QUICK_GROUP));
    let after: usize = groups.iter().skip(1).map(|g| g.items.len()).sum();
    assert_eq!(after, before - 1, "only Coil went");
    assert!(
        groups
            .iter()
            .skip(1)
            .all(|g| g.items.iter().all(|i| i.label != "Coil"))
    );
    // a group with nothing left is not drawn; the Sketch tab is left as it is
    let mut all = RibbonCustom::default();
    let first = ribbon::edition_groups_plain("3D Model", ribbon::Edition::Full).remove(0);
    for i in &first.items {
        let _ = all.hide(i.label);
    }
    let kept = ribboncustom::apply(
        "3D Model",
        ribbon::edition_groups_plain("3D Model", ribbon::Edition::Full),
        &all,
    );
    assert!(kept.iter().all(|g| g.name != first.name));
    let sketch = ribbon::edition_groups_plain("Sketch", ribbon::Edition::Full);
    let n = sketch.len();
    assert_eq!(ribboncustom::apply("Sketch", sketch, &c).len(), n);
}

#[test]
fn any_command_of_the_ribbon_can_have_a_key_and_the_file_keeps_it() {
    let mut k = Keys::default();
    let g = Combo::new(true, true, Key::G);
    assert_eq!(k.set("Coil", g), Ok(()));
    assert_eq!(k.get("Coil"), Some(g));
    assert!(k.in_order().iter().any(|(a, c)| *a == "Coil" && *c == g));
    // a key an action has is refused both ways round, and a made-up name is no action
    assert_eq!(k.set("Torus", g), Err("Coil"));
    assert_eq!(k.set("Torus", Combo::new(true, false, Key::S)), Err("Save"));
    assert_eq!(k.set("Save", g), Err("Coil"));
    assert!(
        k.set("No such command", Combo::new(false, false, Key::J))
            .is_err()
    );
    assert_eq!(k.to_json(), json!({"Coil": "Ctrl+Shift+G"}));
    let mut back = Keys::default();
    back.load_from(&k.to_json());
    assert_eq!(back, k);
    k.reset("Coil");
    assert!(k.get("Coil").is_none() && k.to_json() == json!({}));
    // the settings file carries the ribbon too
    let mut s = Settings::default();
    s.ribbon.hide("Coil").unwrap();
    s.ribbon.add_quick("Fillet").unwrap();
    let mut other = Settings::default();
    other.load_from(&s.to_json());
    assert_eq!(other.ribbon, s.ribbon);
}

#[test]
fn the_ribbon_is_changed_with_the_mouse_in_the_customize_window_and_restored() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    assert!(names("3D Model").contains(&"Coil"));
    // Settings > Customize keys and ribbon...
    h.state_mut().shell.run_command("Settings");
    h.run_steps(3);
    dialog_reach::reach_in(
        &mut h,
        egui::Id::new("Settings"),
        Some(Role::Button),
        "Customize keys and ribbon...",
    );
    h.get_by_role_and_label(Role::Button, "Customize keys and ribbon...")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.customize.open);
    h.run_steps(10);
    h.get_by_label("Ribbon").click();
    h.run_steps(2);
    h.run_steps(4);
    // the words in the find box are replaced by the new ones
    let find = |h: &mut Harness<'static, App>, text: &str| {
        reach(h, Role::TextInput, "Find a command");
        h.get_by_role_and_label(Role::TextInput, "Find a command")
            .click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, "Find a command")
            .type_text(text);
        h.run_steps(4);
    };
    find(&mut h, "Coil");
    // untick Coil: it leaves its tab, and the command search still has it
    click(&mut h, Role::CheckBox, "Coil");
    assert!(h.state().shell.ribbon_custom.is_hidden("Coil"));
    h.run_steps(3);
    assert!(!names("3D Model").contains(&"Coil"));
    assert!(
        h.state()
            .shell
            .search_list()
            .iter()
            .any(|e| e.label == "Coil"),
        "a hidden command is still found by the search"
    );
    // Add Fillet to Quick access: a group at the left of the tab
    find(&mut h, "Fillet");
    click(&mut h, Role::Button, "Add Fillet to Quick access");
    assert_eq!(h.state().shell.ribbon_custom.quick(), ["Fillet"]);
    h.run_steps(3);
    assert_eq!(
        ribbon::edition_groups("View", ribbon::Edition::Full)[0].name,
        QUICK_GROUP
    );
    // the caption of the group is in the ribbon (the window has its heading of the same name)
    assert!(h.get_all_by_label(QUICK_GROUP).count() >= 2);
    // the protected command has a box that cannot be unticked
    find(&mut h, "Settings");
    reach(&mut h, Role::CheckBox, "Settings");
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Settings")
            .accesskit_node()
            .is_disabled()
    );
    // what is chosen goes to the settings and back into another window
    let saved = h.state().shell.settings();
    let mut other = Shell::new(vec![]);
    other.apply_settings(&saved);
    assert_eq!(other.ribbon_custom, h.state().shell.ribbon_custom);
    // Restore the ribbon
    click(&mut h, Role::Button, "Restore the ribbon");
    h.run_steps(3);
    assert!(h.state().shell.ribbon_custom.is_default());
    assert!(names("3D Model").contains(&"Coil"));
    assert_ne!(
        ribbon::edition_groups("View", ribbon::Edition::Full)[0].name,
        QUICK_GROUP
    );
    // Esc closes the window
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.customize.open);
}

#[test]
fn a_key_is_given_to_a_command_in_the_customize_window_and_pressing_it_runs_the_command() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    h.state_mut().shell.run_command("Customize");
    h.run_steps(4);
    assert!(h.state().shell.customize.open);
    // the action keys are listed here too, with their own reset
    click(&mut h, Role::Button, "Key for Fit the model in the view");
    assert_eq!(h.state().shell.capturing, Some("Fit"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    // find a command and give it a key
    reach(&mut h, Role::TextInput, "Find a command");
    h.get_by_role_and_label(Role::TextInput, "Find a command")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Find a command")
        .type_text("Coil");
    h.run_steps(4);
    click(&mut h, Role::Button, "Key for Coil");
    assert_eq!(h.state().shell.capturing, Some("Coil"));
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::G);
    h.run_steps(3);
    let g = Combo::new(true, true, Key::G);
    assert_eq!(h.state().shell.keys.get("Coil"), Some(g));
    h.get_by_label("Coil is now Ctrl+Shift+G");
    // a key another action has is refused, and the note says which
    click(&mut h, Role::Button, "Key for Coil");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::S);
    h.run_steps(3);
    h.get_by_label("Ctrl+S is used by Save");
    assert_eq!(h.state().shell.keys.get("Coil"), Some(g));
    // the key runs the command (outside the window)
    h.state_mut().shell.customize.open = false;
    h.run_steps(3);
    h.state_mut().shell.status.clear();
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::G);
    h.run_steps(3);
    assert!(
        !h.state().shell.status.is_empty(),
        "the command ran and said something"
    );
    // it is in the keyboard list and goes to the settings and back
    let saved = h.state().shell.settings();
    assert_eq!(saved.keys.get("Coil"), Some(g));
    // Reset all keys takes it away again
    h.state_mut().shell.customize.open = true;
    h.run_steps(3);
    click(&mut h, Role::Button, "Reset all keys");
    assert!(h.state().shell.keys.get("Coil").is_none());
}

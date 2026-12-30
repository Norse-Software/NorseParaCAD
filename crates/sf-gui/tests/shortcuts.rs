#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The keys and the settings window: the defaults are the keys the program has always had, a key
//! is changed by pressing the new one, two actions cannot share a key, what is changed is kept,
//! and the About window carries the credit line.

mod dialog_reach;

use eframe::egui::{self, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_gui::shortcuts::{ACTIONS, Combo, Keys, default_for};
use sf_mcp::gate::WriteLevel;

#[test]
fn the_defaults_are_the_keys_the_program_had_and_a_key_reads_and_writes_as_text() {
    let want = [
        ("New", "Ctrl+N"),
        ("Open", "Ctrl+O"),
        ("Save", "Ctrl+S"),
        ("Save As", "Ctrl+Shift+S"),
        ("Undo", "Ctrl+Z"),
        ("Redo", "Ctrl+Shift+Z"),
        ("Theme", "Ctrl+T"),
        ("Fit", "F"),
        ("Front", "1"),
        ("Top", "2"),
        ("Right", "3"),
        ("Iso", "4"),
        ("Wireframe", "Z"),
        ("Quit", "Ctrl+Q"),
    ];
    assert_eq!(want.len(), ACTIONS.len());
    for (a, text) in want {
        assert_eq!(default_for(a).unwrap().text(), text, "{a}");
        assert_eq!(Combo::parse(text), default_for(a), "{text}");
    }
    assert_eq!(
        Combo::parse("Ctrl+Alt+Shift+K").unwrap().text(),
        "Ctrl+Alt+Shift+K"
    );
    assert!(
        Combo::parse("Super+K").is_none()
            && Combo::parse("Ctrl+").is_none()
            && Combo::parse("").is_none()
    );
}

#[test]
fn two_actions_cannot_share_a_key_a_change_back_to_the_default_is_no_change_and_the_file_is_read_with_care()
 {
    let mut k = Keys::default();
    let g = Combo::new(false, false, Key::G);
    assert_eq!(k.set("Fit", g), Ok(()));
    assert_eq!(k.get("Fit"), Some(g));
    assert!(!k.is_default("Fit"));
    // G is Fit's now; Open cannot have it, and Ctrl+N is New's
    assert_eq!(k.set("Open", g), Err("Fit"));
    assert_eq!(k.set("Open", default_for("New").unwrap()), Err("New"));
    // the key Fit gave up is free
    assert_eq!(k.set("Top", default_for("Fit").unwrap()), Ok(()));
    // back to the default: nothing is kept
    assert_eq!(k.set("Fit", default_for("Fit").unwrap()), Err("Top"));
    k.reset("Top");
    assert_eq!(k.set("Fit", default_for("Fit").unwrap()), Ok(()));
    assert!(k.is_default("Fit") && k.to_json() == json!({}));
    // the order asks Ctrl+Shift+S before Ctrl+S
    let order: Vec<&str> = k.in_order().iter().map(|(a, _)| *a).collect();
    let (s, sa) = (
        order.iter().position(|a| *a == "Save").unwrap(),
        order.iter().position(|a| *a == "Save As").unwrap(),
    );
    assert!(sa < s);
    // from a file: unknown actions, words that are no key, and a key already taken are left out
    let mut k = Keys::default();
    k.load_from(&json!({"Fit": "G", "Nothing": "H", "Top": "Hyper+X", "Open": "Ctrl+N", "Iso": 7}));
    assert_eq!(k.to_json(), json!({"Fit": "G"}));
    // and the settings file keeps them
    let s = Settings {
        keys: k,
        ..Settings::default()
    };
    let mut back = Settings::default();
    back.load_from(&s.to_json());
    assert_eq!(back.keys, s.keys);
}

/// The Settings window scrolls its body (it is kept between the ribbon and the status bar, and
/// holds the look, the Sketch section and the keys): a control is scrolled into sight first, as
/// a person would, before it is clicked.
/// (egui leaves a control scrolled wholly out of sight out of the accessibility tree: the wheel
/// is turned over the window until it is there.)
fn into_sight(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    dialog_reach::reach_in(h, egui::Id::new("Settings"), Some(role), label);
}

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

#[test]
fn a_key_does_its_action_and_a_changed_key_does_it_instead_of_the_old_one() {
    let mut h = window();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::N);
    h.run_steps(3);
    assert!(h.state().shell.new_open, "Ctrl+N asks what to make");
    h.state_mut().shell.new_open = false;
    // Settings: the key of New is changed by pressing the new one
    h.state_mut().shell.run_command("Settings");
    h.run_steps(3);
    // the list of keys is a section of its own, closed at first: its header opens it
    dialog_reach::reach_in(&mut h, egui::Id::new("Settings"), None, "Keys");
    h.get_by_label("Keys").click();
    h.run_steps(5);
    into_sight(
        &mut h,
        egui::accesskit::Role::Button,
        "Key for New document",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Key for New document")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.capturing, Some("New"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::B);
    h.run_steps(3);
    h.get_by_label("New document is now Ctrl+B");
    assert_eq!(
        h.state().shell.keys.get("New"),
        Some(Combo::new(true, false, Key::B))
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::N);
    h.run_steps(3);
    assert!(!h.state().shell.new_open, "the old key does nothing now");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::B);
    h.run_steps(3);
    assert!(h.state().shell.new_open, "the new one does");
    h.state_mut().shell.new_open = false;
    // a key another action has is refused in words, and Escape leaves it as it is
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Key for Open a file")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::B);
    h.run_steps(3);
    h.get_by_label("Ctrl+B is used by New document");
    assert_eq!(h.state().shell.keys.get("Open"), default_for("Open"));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Key for Open a file")
        .click();
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("The key was not changed");
    assert!(h.state().shell.capturing.is_none());
    // the key that is changed has its own reset; all of them go back with the other button
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Reset the key for New document",
    )
    .click();
    h.run_steps(3);
    assert!(h.state().shell.keys.is_default("New"));
    h.state_mut()
        .shell
        .keys
        .set("Fit", Combo::new(false, false, Key::G))
        .unwrap();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset all keys")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.keys.is_default("Fit"));
    // the shell hands them to the settings, and takes them back
    h.state_mut()
        .shell
        .keys
        .set("Iso", Combo::new(false, false, Key::I))
        .unwrap();
    let saved = h.state().shell.settings();
    assert_eq!(
        saved.keys.get("Iso"),
        Some(Combo::new(false, false, Key::I))
    );
    let mut other = Shell::new(vec![]);
    other.apply_settings(&saved);
    assert_eq!(
        other.keys.get("Iso"),
        Some(Combo::new(false, false, Key::I))
    );
}

#[test]
fn a_letter_typed_in_a_box_is_a_letter_and_not_the_key_of_an_action() {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rules")
        .click();
    h.run_steps(5);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New rule")
        .click();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(15));
        h.step();
        if h.state()
            .shell
            .rules
            .as_ref()
            .is_some_and(|w| w.sel.is_some())
        {
            break;
        }
    }
    h.run_steps(3);
    h.state_mut().shell.status = "before".into();
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Rule name")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Rule name")
        .type_text("f");
    h.key_press(Key::F);
    h.run_steps(3);
    assert_ne!(h.state().shell.status, "Fit", "F in a box is an F");
}

#[test]
fn the_settings_window_changes_the_look_and_the_about_window_has_the_credit_line() {
    let mut h = window();
    h.state_mut().shell.run_command("Settings");
    h.run_steps(3);
    assert!(h.state().shell.dark);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Light theme setting")
        .click();
    h.run_steps(3);
    assert!(!h.state().shell.dark);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Everyday tools only")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.edition, sf_gui::ribbon::Edition::Basic);
    h.get_by_role_and_label(
        egui::accesskit::Role::CheckBox,
        "Draw the edges of the model",
    )
    .click();
    h.run_steps(3);
    assert!(!h.state().shell.show_edges);
    h.state_mut().shell.set_scale(1.5);
    h.run_steps(3);
    assert!((h.state().shell.settings().ui_scale - 1.5).abs() < 1e-6);
    into_sight(&mut h, egui::accesskit::Role::Button, "SpaceMouse settings");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "SpaceMouse settings")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.sm.open);
    // About
    h.state_mut().shell.run_command("About");
    h.run_steps(3);
    h.get_by_label("Norse ParaCAD");
    h.get_by_label(sf_core::credits::ORIGIN_CREDIT);
    h.get_by_label_contains("Version ");
}

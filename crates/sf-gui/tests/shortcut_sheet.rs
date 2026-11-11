#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Help > Keyboard shortcuts: the window opens from the ribbon button and from F1, lists every key
//! by area, closes with Esc, and the list is made from the key maps so that it cannot drift: every
//! key of `shortcuts::ACTIONS` (as now bound, also when the person changed one) and every tool
//! key of the Print tab is in it. Real pointer and key events.

use eframe::egui::{self, Key};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::printtools::TOOLS;
use sf_gui::shell::Shell;
use sf_gui::shortcuts::{ACTIONS, Combo, Keys};
use sf_gui::shortcutsheet::{FIXED, sheet};

fn window() -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut App| app.draw(ui),
            App::new(Shell::new(vec![d])),
        );
    h.run_steps(3);
    h
}

fn all_keys(keys: &Keys) -> Vec<String> {
    sheet(keys)
        .into_iter()
        .flat_map(|a| a.rows.into_iter().map(|r| r.keys))
        .collect()
}

#[test]
fn every_mapped_key_is_in_the_list_also_after_a_change_and_the_tool_keys_too() {
    let mut keys = Keys::default();
    let have = all_keys(&keys);
    for (action, _) in ACTIONS {
        let text = keys.get(action).unwrap().text();
        assert!(have.contains(&text), "{action}: {text} is not in the list");
    }
    for t in &TOOLS {
        if let Some(k) = t.key {
            assert!(
                have.contains(&k.name().to_owned()),
                "{}: {}",
                t.name,
                k.name()
            );
        }
    }
    for (_, k, _) in FIXED {
        assert!(have.contains(&k.to_owned()), "{k}");
    }
    // a key the person has changed shows as the new key, and the old one is gone
    keys.set("Fit", Combo::new(false, false, Key::G)).unwrap();
    let have = all_keys(&keys);
    assert!(have.contains(&"G".to_owned()));
    assert!(
        !have.contains(&"F".to_owned()),
        "the old key of Fit is not listed any more"
    );
    // every area has a name and rows with text
    for a in sheet(&keys) {
        assert!(!a.name.is_empty() && !a.rows.is_empty());
        for r in a.rows {
            assert!(!r.keys.is_empty() && !r.what.is_empty(), "{}", a.name);
        }
    }
}

#[test]
fn the_window_opens_from_the_ribbon_and_from_f1_shows_the_areas_and_closes_with_esc() {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 4;
    h.run_steps(3);
    assert!(h.query_by_label("Keyboard shortcuts").is_some());
    let at = h
        .get_by_role_and_label(Role::Button, "Keyboard shortcuts")
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
    assert!(h.state().shell.sheet_open);
    for area in ["Everywhere", "File", "Edit", "View", "Print tab"] {
        assert!(h.query_all_by_label(area).next().is_some(), "{area}");
    }
    // (the first four rows of the Print tab area are its tools)
    h.get_by_label("Print tab, toolbar: Rotate");
    for key in ["Ctrl+N", "Ctrl+Shift+Z", "M", "R", "L", "N", "C", "Esc"] {
        assert!(h.query_all_by_label(key).next().is_some(), "{key} is shown");
    }
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.sheet_open, "Esc closes it");
    h.key_press(Key::F1);
    h.run_steps(3);
    assert!(h.state().shell.sheet_open, "F1 opens it");
    h.key_press(Key::F1);
    h.run_steps(3);
    assert!(!h.state().shell.sheet_open, "F1 again closes it");
}

#[test]
fn the_window_opens_inside_a_small_screen_below_the_ribbon() {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .build_ui_state(
            |ui, app: &mut App| app.draw(ui),
            App::new(Shell::new(vec![d])),
        );
    h.run_steps(3);
    h.key_press(Key::F1);
    h.run_steps(4);
    assert!(h.state().shell.sheet_open);
    let ribbon = h.state().shell.ribbon_rect;
    assert!(ribbon.bottom() > 20.0, "the ribbon was measured");
    let win = h
        .get_by_role_and_label(Role::Window, "Keyboard shortcuts")
        .rect();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    assert!(screen.contains_rect(win), "{win:?} is inside {screen:?}");
    assert!(
        win.top() >= ribbon.bottom(),
        "{win:?} starts below the ribbon ({})",
        ribbon.bottom()
    );
    let mid = (win.center().x - 640.0).abs();
    assert!(mid < 40.0, "centred sideways, off by {mid}");
}

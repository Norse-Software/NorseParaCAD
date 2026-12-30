#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tree of a part the session holds: its features in the order they are built, with what is
//! suppressed or does not build, and what the person can do to a feature from the tree: suppress,
//! rename, delete, move, roll the part back to look at it as it was. Every effect is measured on
//! the part in the session, not on the tree.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-tree-{}-{n}", std::process::id()));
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
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn volume(h: &Harness<'static, App>) -> f64 {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", "part.measure", json!({}));
    r["result"]["bodies"][0]["volume"].as_f64().unwrap_or(0.0)
}

fn features(h: &Harness<'static, App>) -> Vec<(String, bool)> {
    let r = call(h, "document.info", json!({}));
    r["result"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap().to_owned(),
                f["suppressed"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// A box 40 x 30 x 20 and a cylinder through it, with a work plane between.
fn make_part(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    call(
        h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    );
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 50}),
    );
    settle(h, "three features", |a| a.shell.docs[0].features.len() == 3);
    h.run_steps(3);
}

/// The row of the tree with this label (the ribbon has buttons with the same names, up in the
/// ribbon: the tree is the one lowest on the left).
fn row<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap_or_else(|| panic!("no row {label} in the tree"))
}

fn menu(h: &mut Harness<'static, App>, label: &str, item: &str) {
    row(h, label).click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, item)
        .click();
    h.run_steps(3);
}

#[test]
fn the_tree_lists_the_features_in_build_order_between_the_origin_and_the_end_of_the_part() {
    let mut h = window();
    make_part(&mut h);
    for label in [
        "Origin",
        "XY Plane (hidden)",
        "Box",
        "Work Plane",
        "Cylinder",
        "End of Part",
    ] {
        row(&h, label);
    }
    let y = |h: &Harness<'static, App>, l: &str| row(h, l).rect().top();
    assert!(
        y(&h, "Box") < y(&h, "Work Plane")
            && y(&h, "Work Plane") < y(&h, "Cylinder")
            && y(&h, "Cylinder") < y(&h, "End of Part")
    );
}

#[test]
fn a_feature_that_does_not_build_says_why_in_the_tree() {
    let mut h = window();
    call(&h, "feature.add_primitive", json!({"kind": "box"}));
    let bad = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        json!({"kind": "sphere", "a": -5}),
    );
    assert_eq!(bad["ok"], json!(true), "added though it does not build");
    settle(&mut h, "the error", |a| {
        a.shell.docs[0].features.iter().any(|f| f.error.is_some())
    });
    h.run_steps(3);
    h.get_by_label_contains("Sphere, does not build: sphere radius must be positive");
}

#[test]
fn suppress_leaves_a_feature_out_of_the_build_and_unsuppress_puts_it_back() {
    let mut h = window();
    make_part(&mut h);
    let full = volume(&h);
    let box_only = 40.0 * 30.0 * 20.0;
    assert!(full > box_only, "the cylinder sticks out and joins: {full}");
    menu(&mut h, "Cylinder", "Suppress");
    settle(&mut h, "the suppression", |a| {
        a.shell.docs[0].features[2].suppressed
    });
    h.run_steps(3);
    assert_eq!(features(&h)[2], ("Cylinder".to_owned(), true));
    assert!((volume(&h) - box_only).abs() < 1e-6);
    h.get_by_label("Cylinder (suppressed)");
    menu(&mut h, "Cylinder (suppressed)", "Unsuppress");
    settle(&mut h, "the return", |a| {
        !a.shell.docs[0].features[2].suppressed
    });
    assert!((volume(&h) - full).abs() < 1e-6);
}

#[test]
fn rename_changes_the_name_in_the_part_and_escape_leaves_it() {
    let mut h = window();
    make_part(&mut h);
    menu(&mut h, "Cylinder", "Rename");
    // the box starts with the old name in it: select it all, and type over it
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("New name").type_text("Pin");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the new name", |a| {
        a.shell.docs[0].features[2].name == "Pin"
    });
    assert_eq!(features(&h)[2].0, "Pin");
    h.run_steps(3);
    // escape leaves the name as it was
    menu(&mut h, "Pin", "Rename");
    h.get_by_label("New name").type_text("Nope");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(features(&h)[2].0, "Pin");
    assert!(
        h.query_by_label("New name").is_none(),
        "the edit box is gone"
    );
}

#[test]
fn delete_removes_the_feature_and_undo_brings_it_back() {
    let mut h = window();
    make_part(&mut h);
    menu(&mut h, "Cylinder", "Delete");
    settle(&mut h, "the removal", |a| {
        a.shell.docs[0].features.len() == 2
    });
    assert_eq!(features(&h).len(), 2);
    assert!((volume(&h) - 24000.0).abs() < 1e-6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| a.shell.docs[0].features.len() == 3);
}

#[test]
fn move_up_and_down_change_the_order_features_are_built_in() {
    let mut h = window();
    make_part(&mut h);
    menu(&mut h, "Work Plane", "Move down");
    settle(&mut h, "the move", |a| {
        a.shell.docs[0].features[1].name == "Cylinder"
    });
    assert_eq!(
        features(&h)
            .iter()
            .map(|f| f.0.as_str())
            .collect::<Vec<_>>(),
        ["Box", "Cylinder", "Work Plane"]
    );
    h.run_steps(3);
    menu(&mut h, "Work Plane", "Move up");
    settle(&mut h, "the move back", |a| {
        a.shell.docs[0].features[1].name == "Work Plane"
    });
    // the first cannot go up and the last cannot go down
    h.run_steps(3);
    row(&h, "Box").click_secondary();
    h.run_steps(3);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Move up")
            .accesskit_node()
            .is_disabled()
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
}

#[test]
fn roll_back_shows_the_part_as_it_was_and_the_end_mark_rolls_it_forward() {
    let mut h = window();
    make_part(&mut h);
    let full = volume(&h);
    menu(&mut h, "Box", "Roll back to here");
    settle(&mut h, "the roll back", |a| {
        a.shell.docs[0].rollback == Some(1)
    });
    h.run_steps(3);
    assert!((volume(&h) - 24000.0).abs() < 1e-6, "only the box is built");
    h.get_by_label("Rolled back to here");
    h.get_by_label("Cylinder (rolled back)");
    // the mark rolls it forward
    h.get_by_label("Rolled back to here").click();
    settle(&mut h, "the roll forward", |a| {
        a.shell.docs[0].rollback.is_none()
    });
    h.run_steps(3);
    assert!((volume(&h) - full).abs() < 1e-6);
    h.get_by_label("End of Part");
    // rolling back to the last feature is no roll back at all
    menu(&mut h, "Cylinder", "Roll back to here");
    h.run_steps(5);
    assert!(h.state().shell.docs[0].rollback.is_none());
}

#[test]
fn what_a_person_does_in_the_tree_is_one_undo_step_each() {
    let mut h = window();
    make_part(&mut h);
    menu(&mut h, "Cylinder", "Suppress");
    settle(&mut h, "the suppression", |a| {
        a.shell.docs[0].features[2].suppressed
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| {
        !a.shell.docs[0].features[2].suppressed
    });
    assert_eq!(
        features(&h).len(),
        3,
        "the undo took back the suppression only"
    );
}

#[test]
fn the_sculpts_of_the_part_are_listed_in_the_tree_and_a_click_picks_one() {
    let mut h = window();
    make_part(&mut h);
    for name in ["Ridge", "Dome"] {
        call(
            &h,
            "sculpt.create",
            json!({"name": name, "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 6}),
        );
    }
    settle(&mut h, "the sculpts in the window", |a| {
        a.shell.docs[0].sculpts.len() == 2
    });
    h.run_steps(4);
    // a group with a row for each, after the features
    let group = row(&h, "Sculpts").rect().top();
    let ridge = row(&h, "Ridge").rect().top();
    let dome = row(&h, "Dome").rect().top();
    let end = row(&h, "End of Part").rect().top();
    assert!(
        end < group && group < ridge && ridge < dome,
        "{end} {group} {ridge} {dome}"
    );
    // the pointer picks one: it becomes the sculpt worked on
    row(&h, "Dome").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.sculpt.current.as_deref(), Some("Dome"));
    row(&h, "Ridge").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.sculpt.current.as_deref(), Some("Ridge"));
}

#[test]
fn an_agent_naming_the_part_renames_its_tab() {
    let mut h = window();
    make_part(&mut h);
    assert_eq!(h.state().shell.docs[0].title, "Part1");
    call(&h, "part.set_title", json!({"title": "Cover Plate"}));
    settle(&mut h, "the new title", |a| {
        a.shell.docs[0].title == "Cover Plate"
    });
    // the title is kept with the part, and a second naming replaces the first
    let listed = call(&h, "part.property_list", json!({}));
    assert!(
        listed["result"]["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == "Title" && p["value"] == "Cover Plate"),
        "{listed}"
    );
    call(&h, "part.set_title", json!({"title": "Lid"}));
    settle(&mut h, "the second title", |a| {
        a.shell.docs[0].title == "Lid"
    });
    // an empty name is refused, and the name stays
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "part.set_title",
        json!({"title": "  "}),
    );
    assert_eq!(r["ok"], json!(false), "{r}");
    assert_eq!(h.state().shell.docs[0].title, "Lid");
}

/// Wish 6.12 (2026-12-09): F2 renames the feature selected in the tree.
#[test]
fn f2_renames_the_selected_feature_and_says_what_to_do_when_none_is_selected() {
    let mut h = window();
    make_part(&mut h);
    h.key_press(egui::Key::F2);
    h.run_steps(3);
    assert!(h.query_by_label("New name").is_none(), "nothing selected");
    assert!(
        h.state().shell.status.contains("F2"),
        "{}",
        h.state().shell.status
    );
    row(&h, "Cylinder").click();
    h.run_steps(3);
    h.key_press(egui::Key::F2);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("New name").type_text("Pin");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the new name", |a| {
        a.shell.docs[0].features[2].name == "Pin"
    });
    assert_eq!(features(&h)[2].0, "Pin");
}

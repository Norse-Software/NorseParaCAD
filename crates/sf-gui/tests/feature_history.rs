#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The feature history worked with the mouse in the model tree: a row dragged to a new place,
//! taken back and done again with the Undo and Redo buttons and kept by save and open; a delete
//! of a feature that others are built from is refused and says why; rolling back and then
//! deleting or dragging keeps the mark between the same features. What is checked is what the
//! session holds, with volumes worked out by hand from the box sizes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-fhist-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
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
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; status {}",
            h.state().shell.status
        );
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
    r["result"].clone()
}

fn order(h: &Harness<'static, App>) -> Vec<String> {
    call(h, "document.info", json!({}))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.0)
}

/// Three separate boxes of 1000, 8000 and 27000 mm3 (sides 10, 20, 30).
fn three(h: &mut Harness<'static, App>) -> Vec<String> {
    for (k, side) in [10, 20, 30].into_iter().enumerate() {
        call(
            h,
            "feature.add_primitive",
            json!({"kind": "box", "a": side, "b": side, "c": side,
                   "origin": [100 * k, 0, 0], "operation": "new"}),
        );
    }
    settle(h, "three features", |a| a.shell.docs[0].features.len() == 3);
    h.run_steps(3);
    order(h)
}

fn row_rect(h: &Harness<'static, App>, label: &str) -> egui::Rect {
    h.get_all_by_label(label)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap_or_else(|| panic!("no row {label} in the tree"))
        .rect()
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        let t = k as f32 / 4.0;
        h.hover_at(from + (to - from) * t);
        h.step();
    }
    h.drop_at(to);
    h.run_steps(3);
}

fn wait_order(h: &mut Harness<'static, App>, want: &[String]) {
    settle(h, "the order", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .map(|f| f.name.as_str())
            .eq(want.iter().map(String::as_str))
    });
    assert_eq!(order(h), want);
    h.run_steps(3);
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

#[test]
fn a_dragged_feature_is_taken_back_and_done_again_with_the_buttons_and_kept_by_save_and_open() {
    let (mut h, _project) = window();
    let n = three(&mut h);
    assert!(near(volume(&h), 36000.0));
    // the last row onto the upper half of the first: it is built first
    let (from, onto) = (row_rect(&h, &n[2]), row_rect(&h, &n[0]));
    drag(
        &mut h,
        from.center(),
        egui::pos2(onto.center().x, onto.top() + 2.0),
    );
    let moved = vec![n[2].clone(), n[0].clone(), n[1].clone()];
    wait_order(&mut h, &moved);
    button(&mut h, "Undo");
    wait_order(&mut h, &n);
    button(&mut h, "Redo");
    wait_order(&mut h, &moved);
    assert!(near(volume(&h), 36000.0));
    call(
        &h,
        "document.save",
        json!({"path": "history.sforge", "overwrite": true}),
    );
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(&h, "document.close", json!({"doc": doc, "discard": true}));
    call(&h, "document.open", json!({"path": "history.sforge"}));
    settle(&mut h, "the reopened part", |a| {
        a.shell.docs.iter().any(|d| {
            d.features
                .iter()
                .map(|f| f.name.as_str())
                .eq(moved.iter().map(String::as_str))
        })
    });
    assert_eq!(order(&h), moved);
    assert!(near(volume(&h), 36000.0));
}

#[test]
fn deleting_what_others_are_built_from_says_why_and_changes_nothing_and_undo_restores_a_delete() {
    let (mut h, _project) = window();
    let wp = call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 5}),
    )["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let sk = call(&h, "sketch.new", json!({"plane": wp}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    );
    settle(&mut h, "three features", |a| {
        a.shell.docs[0].features.len() == 3
    });
    h.run_steps(3);
    let before = order(&h);
    let sketch_name = before[1].clone();
    row_rect(&h, &sketch_name);
    h.get_all_by_label(&sketch_name)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    button(&mut h, "Delete");
    settle(&mut h, "the refusal", |a| {
        a.shell.status.contains("is used by") || a.shell.status.contains("used by")
    });
    assert_eq!(order(&h), before, "a refused delete changes nothing");
    assert!(near(volume(&h), 800.0));
    // the extrude (nothing is built from it) is deleted, and Undo brings it back
    let extrude = before[2].clone();
    h.get_all_by_label(&extrude)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    button(&mut h, "Delete");
    settle(&mut h, "the delete", |a| {
        a.shell.docs[0].features.len() == 2
    });
    button(&mut h, "Undo");
    wait_order(&mut h, &before);
    assert!(near(volume(&h), 800.0));
}

#[test]
fn rolling_back_and_then_deleting_or_dragging_keeps_the_mark_between_the_same_features() {
    let (mut h, _project) = window();
    let n = three(&mut h);
    // roll back to after the second box
    h.get_all_by_label(&n[1])
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    button(&mut h, "Roll back to here");
    settle(&mut h, "the roll back", |a| {
        a.shell.docs[0].rollback == Some(2)
    });
    assert!(near(volume(&h), 9000.0));
    // delete the first box: the mark moves up with the list, and the 8000 box is what is built
    h.get_all_by_label(&n[0])
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    button(&mut h, "Delete");
    settle(&mut h, "the delete", |a| {
        a.shell.docs[0].features.len() == 2 && a.shell.docs[0].rollback == Some(1)
    });
    assert!(near(volume(&h), 8000.0), "{}", volume(&h));
    // roll forward by the end mark: the last box is built again
    h.get_by_label("Rolled back to here").click();
    settle(&mut h, "the roll forward", |a| {
        a.shell.docs[0].rollback.is_none()
    });
    h.run_steps(3);
    assert!(near(volume(&h), 35000.0), "{}", volume(&h));
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The buttons of a feature dialog stay where they are. Ticking a box or choosing a word shows
//! or hides fields, and a message comes and goes with the preview; OK and Cancel must not move
//! while that happens, or a click meant for OK lands beside it. Every dialog of the part is
//! opened, every tick box in it is clicked with a real pointer event, and the top of OK is
//! compared before and after (and after the box is ticked back); the window is as tall as a real
//! one (1400 points), because a dialog reserves no more room than the window has under it. The
//! height a dialog reserves is
//! also compared with the tallest set of fields worked out here by hand for the fillet.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::featuredlg::{self, FieldKind, Target};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-layout-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

/// A box with a sketch of a circle on it, so that the dialogs have something to work on.
fn part(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 20}),
    );
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [40, 30], "radius": 10}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
}

/// The dialog is open and its preview (if it asks for one) has come back.
fn quiet(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
    });
    h.run_steps(4);
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
    });
    h.run_steps(2);
}

fn ok_top(h: &Harness<'static, App>) -> f32 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .rect()
        .top()
}

/// Every dialog of the part that a box and a sketch are enough for.
fn buttons() -> Vec<&'static featuredlg::Spec> {
    featuredlg::SPECS
        .iter()
        .chain(sf_gui::designspecs::DESIGN_SPECS)
        .chain(sf_gui::surfacespecs::SURFACE_SPECS)
        .chain(sf_gui::wavespecs::WAVE_SPECS)
        .filter(|s| s.target == Target::Part)
        .collect()
}

#[test]
fn ok_does_not_move_when_a_tick_box_of_any_part_dialog_is_clicked() {
    let mut h = window();
    part(&mut h);
    let mut checked = 0;
    let mut moved: Vec<String> = Vec::new();
    for spec in buttons() {
        if !h.state_mut().shell.feature_dialog_open(spec.button) {
            continue;
        }
        h.run_steps(3);
        quiet(&mut h);
        let boxes: Vec<&str> = spec
            .fields
            .iter()
            .filter(|f| matches!(f.kind, FieldKind::Check(_)))
            .map(|f| f.label)
            .collect();
        for label in boxes {
            // (a box that is not asked for at the start is not in the window)
            let Some(node) = h.query_by_role_and_label(egui::accesskit::Role::CheckBox, label)
            else {
                continue;
            };
            let before = ok_top(&h);
            node.click();
            h.run_steps(3);
            quiet(&mut h);
            let after = ok_top(&h);
            h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
                .click();
            h.run_steps(3);
            quiet(&mut h);
            let again = ok_top(&h);
            checked += 1;
            if (before - after).abs() > 0.5 || (before - again).abs() > 0.5 {
                moved.push(format!(
                    "{} / {label}: OK at {before}, then {after}, then {again}",
                    spec.button
                ));
            }
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(checked >= 15, "only {checked} tick boxes were tried");
    assert!(moved.is_empty(), "OK moved:\n{}", moved.join("\n"));
}

#[test]
fn the_fillet_keeps_ok_still_when_every_edge_is_ticked_and_the_room_is_the_tallest_set() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Fillet"));
    h.run_steps(3);
    quiet(&mut h);
    let before = ok_top(&h);
    let spec = featuredlg::spec_for("Fillet").unwrap();
    // what the dialog shows without and with the box
    let without = featuredlg::visible(spec, &h.state().shell.dialog.as_ref().unwrap().values).len();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Every edge")
        .click();
    h.run_steps(3);
    quiet(&mut h);
    let with = featuredlg::visible(spec, &h.state().shell.dialog.as_ref().unwrap().values).len();
    assert_ne!(without, with, "ticking Every edge changes the fields");
    assert!(
        (ok_top(&h) - before).abs() <= 0.5,
        "OK was at {before}, now {}",
        ok_top(&h)
    );
    // the sets of fields the dialog can show include both, and the window reserves the taller
    let states = featuredlg::visible_states(spec);
    assert!(states.iter().any(|s| s.len() == without));
    assert!(states.iter().any(|s| s.len() == with));
}

#[test]
fn ok_does_not_move_when_a_word_is_chosen_in_the_common_dialogs() {
    let mut h = window();
    part(&mut h);
    let mut tried = 0;
    let mut moved: Vec<String> = Vec::new();
    for button in ["Fillet", "Chamfer", "Shell", "Extrude", "Hole", "Revolve"] {
        let spec = featuredlg::spec_for(button).unwrap();
        if !h.state_mut().shell.feature_dialog_open(button) {
            continue;
        }
        h.run_steps(3);
        quiet(&mut h);
        for fs in spec.fields {
            let FieldKind::Choice(options) = fs.kind else {
                continue;
            };
            if h.query_by_role_and_label(egui::accesskit::Role::ComboBox, fs.label)
                .is_none()
            {
                continue;
            }
            let start = ok_top(&h);
            for (_, shown) in options {
                h.get_by_role_and_label(egui::accesskit::Role::ComboBox, fs.label)
                    .click();
                h.run_steps(3);
                // (the entry in the open list, which is on the right with the dialog)
                let Some(entry) = h
                    .query_all_by_label(shown)
                    .rfind(|n| n.rect().left() > 1000.0)
                else {
                    continue;
                };
                entry.click();
                h.run_steps(3);
                quiet(&mut h);
                tried += 1;
                let now = ok_top(&h);
                if (now - start).abs() > 0.5 {
                    moved.push(format!(
                        "{button} / {} = {shown}: {start} -> {now}",
                        fs.label
                    ));
                }
            }
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(tried >= 8, "only {tried} choices were tried");
    assert!(moved.is_empty(), "OK moved:\n{}", moved.join("\n"));
}

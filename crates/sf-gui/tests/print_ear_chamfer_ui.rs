#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The "with chamfer" box of the Mouse ears switch in the Supports window, done with the mouse
//! (Tux, 26 Oct 2026): enabled only while Mouse ears is on, Suggest then makes the ears with a
//! chamfer, and a chamfer box in the selected ear's details takes it away again. The part is the
//! box 20 x 30 x 10 at (100, 100): an ear fits on each of its four corners.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::{reach, reach_label};

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!(
        "sf-print-ear-chamfer-ui-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 30, "c": 10}),
    );
    settle(&mut h, "the box", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(_, hi)| (hi[2] - 10.0).abs() < 1e-6)
    });
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [100, 100]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(&mut h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    reach(&mut h, Role::Button, "Supports").click();
    h.run_steps(3);
    settle(&mut h, "the supports window", |a| {
        a.shell.print.support.list.is_some() && a.shell.print.state.is_some()
    });
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn ears(a: &App) -> Vec<Value> {
    a.shell
        .print
        .support
        .supports()
        .into_iter()
        .filter(|s| s["type"] == json!("mouse_ear"))
        .collect()
}

/// Press Suggest supports and wait until the list has four ears of which `chamfered` says
/// whether they have the chamfer.
fn suggest(h: &mut Harness<'static, App>, chamfered: bool) {
    reach(h, Role::Button, "Suggest supports").click();
    h.run_steps(3);
    settle(h, "the suggestion", |a| {
        let e = ears(a);
        e.len() == 4 && e.iter().all(|s| s["chamfer"] == json!(chamfered))
    });
    h.run_steps(3);
}

#[test]
fn the_ear_chamfer_box_is_enabled_with_the_mouse_ears_and_suggest_makes_chamfered_ears() {
    let mut h = window();
    let chamfer = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(Role::CheckBox, "Mouse ears with chamfer")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    };
    // mouse ears are on by default, the chamfer is not
    assert!(!chamfer(&h));
    assert!(
        !h.get_by_role_and_label(Role::CheckBox, "Mouse ears with chamfer")
            .accesskit_node()
            .is_disabled()
    );
    // with the ears off the box is greyed, and clicking it changes nothing
    reach(&mut h, Role::CheckBox, "Mouse ears").click();
    h.run_steps(3);
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Mouse ears with chamfer")
            .accesskit_node()
            .is_disabled()
    );
    reach(&mut h, Role::CheckBox, "Mouse ears with chamfer").click();
    h.run_steps(3);
    assert!(!h.state().shell.print.support.ear_chamfer);
    reach(&mut h, Role::CheckBox, "Mouse ears").click();
    h.run_steps(3);
    // tick it and suggest: the ears have the chamfer
    reach(&mut h, Role::CheckBox, "Mouse ears with chamfer").click();
    h.run_steps(3);
    assert!(chamfer(&h));
    suggest(&mut h, true);
    let e = ears(h.state());
    assert_eq!(e.len(), 4, "{e:?}");
    assert!(
        e.iter()
            .all(|s| s["chamfer"] == json!(true) && s["status"] == json!("built")),
        "{e:?}"
    );
    // the selected ear's details have the box: taking it away makes that ear plain
    let id = e[0]["id"].as_u64().unwrap();
    let line = sf_gui::printsupport::support_line(&e[0]);
    // (the list of supports is in the sidebar, which scrolls)
    reach_label(&mut h, &line).click();
    h.run_steps(3);
    let before = h.state().shell.print.support.answers;
    reach(&mut h, Role::CheckBox, &format!("Chamfer of support {id}")).click();
    h.run_steps(3);
    settle(&mut h, "a plain ear", |a| {
        a.shell.print.support.answers > before
            && ears(a)
                .iter()
                .any(|s| s["id"].as_u64() == Some(id) && s["chamfer"] == json!(false))
    });
    // untick the sub-choice and suggest again: plain ears
    reach(&mut h, Role::CheckBox, "Mouse ears with chamfer").click();
    h.run_steps(3);
    suggest(&mut h, false);
    assert!(ears(h.state()).iter().all(|s| s["chamfer"] == json!(false)));
}

#[test]
fn the_chamfer_box_does_not_lie_over_the_switches_of_the_rows_round_it() {
    let h = window();
    let rect = |label: &str| h.get_by_role_and_label(Role::CheckBox, label).rect();
    let names = [
        "Show overhang",
        "Print supports",
        "Mouse ears",
        "Mouse ears with chamfer",
        "Brim round the bodies",
        "Support comb",
    ];
    for (k, a) in names.iter().enumerate() {
        for b in &names[k + 1..] {
            assert!(
                !rect(a).intersects(rect(b)),
                "{a} {:?} lies over {b} {:?}",
                rect(a),
                rect(b)
            );
        }
    }
    // the box stays under its switch, above the Brim row
    assert!(rect("Mouse ears").bottom() <= rect("Mouse ears with chamfer").top());
    assert!(rect("Mouse ears with chamfer").bottom() <= rect("Brim round the bodies").top());
}

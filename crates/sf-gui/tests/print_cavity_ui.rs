#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The three cavity switches of the pre-slicer list (checkerboard relief, infill stress
//! breakers, corrugated sidewalls) in the Supports window (F16.10k): On/Off switches labelled
//! experimental that send `print.cavity_add` / `print.cavity_set` with a real pointer click, and
//! are disabled while nothing is on the plate. The part is a box 60 x 50 x 10.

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
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-cavity-ui-{}-{n}", std::process::id()));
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
        json!({"kind": "box", "a": 60, "b": 50, "c": 10}),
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

fn cavities(h: &Harness<'static, App>) -> Value {
    call(h, "print.get", json!({}))["result"]["cavities"].clone()
}

fn wait_cavities(h: &mut Harness<'static, App>, n: usize, on: usize) {
    let t = Instant::now();
    loop {
        let c = cavities(h);
        let c = c.as_array().unwrap();
        if c.len() == n && c.iter().filter(|x| x["enabled"] == json!(true)).count() == on {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for the cavities: {c:?}"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn the_three_cavity_switches_are_experimental_on_off_switches_that_cut_the_printed_body() {
    let mut h = window();
    let names = sf_gui::printsupport::CAVITY_SWITCHES;
    assert_eq!(names.len(), 3);
    for (name, shown, _, kind) in names {
        assert!(name.ends_with("(experimental)"), "{name}");
        let n = h.get_by_role_and_label(Role::CheckBox, name);
        assert!(!n.accesskit_node().is_disabled(), "{name}");
        assert_ne!(n.accesskit_node().toggled(), Some(Toggled::True), "{name}");
        assert!(
            h.query_by_label(shown).is_some(),
            "{shown} is written next to it"
        );
        let _ = kind;
    }
    // the note says they are experimental
    assert!(h.query_all_by_label_contains("experimental").count() >= 1);
    // one click per switch: the cavity is in the recipe, on, and worked out
    for (i, (name, _, _, kind)) in names.iter().enumerate() {
        reach(&mut h, Role::CheckBox, name).click();
        wait_cavities(&mut h, i + 1, i + 1);
        let c = cavities(&h);
        assert_eq!(c[i]["type"], json!(kind));
        assert_eq!(c[i]["experimental"], json!(true));
        h.run_steps(5);
        assert_eq!(
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled(),
            Some(Toggled::True),
            "{name} shows On"
        );
    }
    let l = call(&h, "print.cavity_list", json!({}));
    let worked = &l["result"]["worked_out"][0]["cavities"];
    for k in 0..3 {
        // the 60 x 50 x 10 box takes the checkerboard and the stress breakers; the corrugated
        // grooves go in its long walls
        assert_eq!(worked[k]["applied"], json!(true), "{worked}");
    }
    // a second click switches each off again and keeps the numbers
    for (name, ..) in names {
        reach(&mut h, Role::CheckBox, name).click();
    }
    wait_cavities(&mut h, 3, 0);
    h.run_steps(5);
    for (name, ..) in names {
        assert_ne!(
            h.get_by_role_and_label(Role::CheckBox, name)
                .accesskit_node()
                .toggled(),
            Some(Toggled::True),
            "{name}"
        );
    }
    // and on again: the same options are reused, not made twice
    reach(&mut h, Role::CheckBox, names[1].0).click();
    wait_cavities(&mut h, 3, 1);
    assert!(h.state().shell.print.support.error.is_none());
}

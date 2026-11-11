#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Machining window opens with "Show the toolpath" ticked, and the toolpath is on the picture
//! at once, without touching the box. Drawn on the software Vulkan device (so the view is fitted
//! as in the program). One test in this file: two software devices in one process can crash.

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

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(2);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

#[test]
fn the_toolpath_is_on_the_picture_when_the_machining_window_opens() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-mill-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    call(
        &h,
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0}),
    );
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    call(
        &h,
        "cam.add_operation",
        json!({"kind": "contour", "sketch": "Sketch", "depth": 3}),
    );
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(5);
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Machining")
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    // as in the program: a picture is drawn only when something asked for one
    let t = Instant::now();
    while h.state().shell.machine.paths.is_empty() || h.ctx.has_requested_repaint() {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for the toolpath"
        );
        std::thread::sleep(Duration::from_millis(15));
        if h.ctx.has_requested_repaint() {
            h.step();
        }
    }
    let tick = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show the toolpath");
    assert_eq!(
        tick.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let total: usize = h
        .state()
        .shell
        .machine
        .paths
        .iter()
        .map(|(_, p)| p.len())
        .sum();
    assert!(
        h.state()
            .shell
            .machine
            .drawn_points
            .load(std::sync::atomic::Ordering::Relaxed)
            * 10
            >= total * 9,
        "the box is ticked, but only {} of {total} points are on the picture",
        h.state()
            .shell
            .machine
            .drawn_points
            .load(std::sync::atomic::Ordering::Relaxed)
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A face picked in the 3D view with a real click and added to a machining dialog with "Add
//! selected face", on a part made the way the ribbon Box button makes it (40 x 30 x 20, nothing
//! else set: the work zero at its default, the stock corner). The top is taken, a side is refused
//! as tilted 90 degrees, also on an extruded sketch, after Machine Setup was confirmed and after a
//! Mould Split.

use std::sync::Mutex;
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

/// The log is one for the whole test program and the tests run side by side: the press that writes
/// an "add selected face" line and the read of that line are made under this lock, so the line read
/// is the one this window wrote (not a later one from another test's window).
static FACE_LOG: Mutex<()> = Mutex::new(());

fn manage(h: &mut Harness<'static, App>) {
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: {} {:?}",
            h.state().shell.status,
            h.state().shell.machine.dialog.as_ref().map(|d| (
                d.values.clone(),
                d.error.clone(),
                d.sent
            ))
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

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect()
        .center();
    click_at(h, at);
}

fn entry(h: &mut Harness<'static, App>, label: &str) {
    press(h, "Machining menu");
    h.run_steps(3);
    press(h, label);
    h.run_steps(3);
    settle(h, "the dialog", |a| a.shell.machine.dialog.is_some());
}

use egui::accesskit::Role;

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

/// The window as the Box button leaves it: a new part, the Box button's command (40 x 30 x 20 at
/// the origin), nothing else: no sketch, no tool, no Machine Setup change.
fn window(extra: &[(&str, Value)]) -> Harness<'static, App> {
    window_with(true, extra)
}

fn window_with(box_first: bool, extra: &[(&str, Value)]) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-millface-ui-{}-{n}", std::process::id()));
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
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    if box_first {
        call(
            &h,
            "feature.add_primitive",
            json!({"kind": "box", "a": 40.0, "b": 30.0, "c": 20.0}),
        );
    }
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    for (name, args) in extra {
        call(&h, name, args.clone());
    }
    if box_first {
        settle(&mut h, "the box", |a| !a.shell.docs[0].features.is_empty());
        fit(&mut h);
    }
    manage(&mut h);
    h
}

/// Click at a point of the model, open the machining dialog of `op`, press Add selected face,
/// and return what the dialog says (its error, or the preview's message).
fn pick_and_add(h: &mut Harness<'static, App>, at: [f64; 3], op: &str) -> Option<String> {
    pick_and_add_logged(h, at, op).0
}

/// As `pick_and_add`, and also the "add selected face" line this press wrote to the log.
fn pick_and_add_logged(
    h: &mut Harness<'static, App>,
    at: [f64; 3],
    op: &str,
) -> (Option<String>, Option<String>) {
    let p = on_screen(h, at);
    click_at(h, p);
    assert_eq!(h.state().shell.docs[0].selected_face_points().len(), 1);
    entry(h, op);
    let line = {
        let _one_at_a_time = FACE_LOG.lock().unwrap_or_else(|e| e.into_inner());
        press(h, "Add selected face");
        sf_gui::diagnostics::recent_lines()
            .into_iter()
            .rfind(|l| l.contains("add selected face:"))
    };
    h.get_by_label("1 face picked");
    // the dialog plans a preview and shows what the planner says about the face
    let t = Instant::now();
    loop {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        let d = h.state().shell.machine.dialog.as_ref().unwrap();
        if d.error.is_some() || !h.state().shell.machine.preview.is_empty() {
            return (d.error.clone(), line);
        }
        assert!(t.elapsed() < Duration::from_secs(30), "no preview answer");
    }
}

#[test]
fn the_top_of_a_new_box_is_accepted_as_a_face_to_mill_with_the_setup_at_its_defaults() {
    for op in [
        "Adaptive Clearing",
        "Pocket",
        "Contour",
        "Trace",
        "Trochoidal Slot",
    ] {
        let mut h = window(&[]);
        let e = pick_and_add(&mut h, [20.0, 15.0, 20.0], op);
        assert_eq!(e, None, "{op}");
    }
}

#[test]
fn a_side_of_a_new_box_is_still_refused_as_tilted_90_degrees() {
    let mut h = window(&[]);
    let e = pick_and_add(&mut h, [20.0, 0.0, 10.0], "Pocket").expect("refused");
    assert!(e.contains("tilted 90"), "{e}");
}

#[test]
fn a_top_face_still_resolves_after_a_mould_split() {
    for op in ["Adaptive Clearing", "Pocket"] {
        let mut h = window(&[(
            "feature.add_mould_split",
            json!({"plane": "XY", "offset": 12, "margin": 10}),
        )]);
        let e = pick_and_add(&mut h, [20.0, 15.0, 30.0], op);
        assert_eq!(e, None, "{op}");
    }
}

#[test]
fn the_top_is_accepted_after_machine_setup_was_confirmed_at_its_defaults() {
    let mut h = window(&[]);
    entry(&mut h, "Machine Setup");
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    h.run_steps(10);
    let e = pick_and_add(&mut h, [20.0, 15.0, 20.0], "Adaptive Clearing");
    assert_eq!(e, None);
}

#[test]
fn the_top_of_an_extruded_sketch_is_accepted_and_its_side_refused() {
    let setup = || {
        let mut h = window_with(false, &[]);
        let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": [0, 0], "corner2": [50, 30]}),
        );
        call(
            &h,
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": 15}),
        );
        settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
        fit(&mut h);
        h
    };
    let mut h = setup();
    assert_eq!(pick_and_add(&mut h, [25.0, 15.0, 15.0], "Contour"), None);
    let mut h = setup();
    let e = pick_and_add(&mut h, [25.0, 0.0, 7.0], "Contour").expect("refused");
    assert!(e.contains("tilted 90"), "{e}");
}

#[test]
fn add_selected_face_writes_what_it_sent_to_the_log_for_the_next_real_run() {
    let mut h = window(&[]);
    let (top, line) = pick_and_add_logged(&mut h, [20.0, 15.0, 20.0], "Adaptive Clearing");
    assert_eq!(top, None);
    let line = line.expect("a line in the log");
    // the face number, the point, the triangle normal and the tilt (0 for the top)
    assert!(line.contains(" face "), "{line}");
    assert!(line.contains("point Some(["), "{line}");
    assert!(line.contains("triangle normal Some([0.0, 0.0, "), "{line}");
    assert!(line.contains("tilt from XY Some(0.0)"), "{line}");
}

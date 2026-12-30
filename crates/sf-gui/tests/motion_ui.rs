#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Motion window used as a person uses it: a slider and crank made of real parts, the
//! *Motion* button of the Joints group, the law and the point typed, *Run*, the *Time* slider
//! dragged with the mouse, Play, *Export CSV*, and OK keeping the pose. The slider's place is
//! worked out here from the link lengths: x = a cos t + sqrt(l^2 - (a sin t - e)^2).

use std::f64::consts::PI;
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

const SA: f64 = 20.0;
const SL: f64 = 70.0;
const SE: f64 = 5.0;

fn slider_x(theta: f64) -> f64 {
    SA * theta.cos() + (SL * SL - (SA * theta.sin() - SE).powi(2)).sqrt()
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

fn part(h: &Harness<'static, App>, name: &str, first: Value, more: &[Value]) {
    let d = call(h, "part.new", json!({}))["doc"].clone();
    let mut a = first;
    a["doc"] = d.clone();
    call(h, "feature.add_primitive", a);
    for m in more {
        let mut a = m.clone();
        a["doc"] = d.clone();
        call(h, "feature.add_primitive", a);
    }
    call(
        h,
        "document.save",
        json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": d, "discard": true}));
}

fn link(h: &Harness<'static, App>, name: &str, len: f64) {
    part(
        h,
        name,
        json!({"a": len + 12.0, "b": 12, "c": 4, "origin": [-6, -6, 0]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [0, 0, -1]}),
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [len, 0, -1]}),
        ],
    );
}

fn hole(occurrence: &str, x: f64) -> Value {
    json!({"occurrence": occurrence, "face": {"near": [x + 4.0, 0, 2]}})
}

/// A window with an offset slider and crank (crank 20, rod 70, slide line 5 off the crank's
/// pivot) built by the agent, the assembly in front.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-motion-gui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    part(
        &h,
        "frame",
        json!({"a": 200, "b": 60, "c": 5, "origin": [-40, -30, -5]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "origin": [0, 0, -5]}),
            json!({"a": 140, "b": 10, "c": 10, "origin": [30, SE - 16.0, 0]}),
        ],
    );
    link(&h, "arm", SA);
    link(&h, "rod", SL);
    part(
        &h,
        "slider",
        json!({"a": 20, "b": 12, "c": 4, "origin": [-10, -6, 0]}),
        &[json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [0, 0, -1]})],
    );
    call(&h, "assembly.new", json!({}));
    let x0 = slider_x(0.0);
    for (file, at) in [
        ("frame", [0.0, 0.0, 0.0]),
        ("arm", [0.0, 0.0, 0.0]),
        ("rod", [SA, 0.0, 4.0]),
        ("slider", [x0, SE, 0.0]),
    ] {
        call(
            &h,
            "assembly.place",
            json!({"path": format!("{file}.sforge"), "position": at}),
        );
    }
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "rod:1",
               "rotate": {"axis": [0, 0, 1], "angle_deg": SE.atan2(x0 - SA).to_degrees()}}),
    );
    for (name, a, b) in [
        (
            "Crank",
            json!({"occurrence": "frame:1", "face": {"near": [4, 0, 10]}}),
            hole("arm:1", 0.0),
        ),
        ("Knee", hole("arm:1", SA), hole("rod:1", 0.0)),
        (
            "Wrist",
            hole("rod:1", SL),
            json!({"occurrence": "slider:1", "face": {"near": [4, 0, 2]}}),
        ),
    ] {
        call(
            &h,
            "assembly.joint",
            json!({"kind": "revolute", "name": name, "a": a, "b": b}),
        );
    }
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Guide", "offset": 0,
               "a": {"occurrence": "frame:1", "face": {"near": [100, SE - 6.0, 5]}},
               "b": {"occurrence": "slider:1", "face": {"near": [0, -6, 2]}}}),
    );
    settle(&mut h, "the assembly", |a| {
        a.shell.docs.iter().any(|d| {
            d.kind == Kind::Assembly
                && d.assembly
                    .as_ref()
                    .is_some_and(|i| i.joints.len() == 3 && i.components.len() == 4)
        })
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    (h, project)
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, combo: &str, item: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, combo)
        .click();
    h.run_steps(3);
    h.get_by_label(&format!("{combo}: {item}")).click();
    h.run_steps(3);
}

fn win<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::motionui::MotionWin {
    h.state()
        .shell
        .motion
        .win
        .as_ref()
        .expect("the Motion window")
}

/// Where the slider's hole centre is drawn in the preview: the middle of its box in x.
fn preview_slider_x(h: &Harness<'static, App>) -> f64 {
    let moved = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .expect("a preview");
    let b = moved.iter().find(|b| b.name == "slider:1").unwrap();
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap();
    (lo[0] + hi[0]) / 2.0
}

fn idle(h: &mut Harness<'static, App>, what: &str) {
    settle(h, what, |a| {
        a.shell
            .motion
            .win
            .as_ref()
            .is_some_and(|w| !w.pending && w.queue.is_empty() && !w.inflight)
    });
    h.run_steps(3);
}

#[test]
fn a_slider_and_crank_is_run_scrubbed_played_exported_and_kept_from_the_motion_window() {
    let (mut h, project) = window();
    button(&mut h, "Motion");
    assert_eq!(win(&h).joint.as_deref(), Some("Crank"));
    // a quarter turn a second for two seconds, in 12 steps: 15 degrees a step
    choose(&mut h, "Law", "Constant rate");
    type_into(&mut h, "Start value", "0");
    type_into(&mut h, "Rate (per second)", "90");
    type_into(&mut h, "Duration (s)", "2");
    type_into(&mut h, "Steps", "12");
    choose(&mut h, "Component", "slider:1");
    assert_eq!(win(&h).component.as_deref(), Some("slider:1"));
    type_into(&mut h, "Point X (mm)", "0");
    type_into(&mut h, "Point Y (mm)", "0");
    type_into(&mut h, "Point Z (mm)", "2");
    button(&mut h, "Run");
    idle(&mut h, "the run");
    assert!(win(&h).error.is_none(), "{:?}", win(&h).error);
    assert_eq!(win(&h).rows(), 13);
    // which way the crank turns, from the joint's axis
    let axis = call(&h, "assembly.joints", json!({}))["joints"][0]["axis"]["direction"][2]
        .as_f64()
        .unwrap();
    let sign = axis.signum();
    let result = win(&h).result.clone().unwrap();
    for k in 0..13 {
        let theta = sign * (90.0 * 2.0 * k as f64 / 12.0).to_radians();
        let x = result["points"][0]["position"][k][0].as_f64().unwrap();
        assert!((x - slider_x(theta)).abs() < 1e-3, "{k}: {x}");
    }
    h.get_by_label("Time 0.000 s");
    // the Time slider dragged to the middle: one second, a quarter turn
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Time")
        .rect();
    let at = egui::pos2(r.left() + r.width() * 0.5, r.center().y);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    idle(&mut h, "the preview");
    assert_eq!(win(&h).row, 6);
    h.get_by_label("Time 1.000 s");
    let want = slider_x(sign * PI / 2.0);
    let shown = preview_slider_x(&h);
    assert!(
        (shown - want).abs() < 1e-2,
        "slider drawn at {shown}, want {want}"
    );
    let speed_line = format!(
        "Speed {:.3} mm/s",
        result["points"][0]["speed"][6].as_f64().unwrap()
    );
    h.get_by_label(speed_line.as_str());
    // nothing changed by looking
    let depth = h.state().shell.live.as_ref().unwrap().undo.len();
    // Play goes to the end
    button(&mut h, "Play");
    idle(&mut h, "the play");
    assert_eq!(win(&h).row, 12);
    let shown = preview_slider_x(&h);
    assert!((shown - slider_x(sign * PI)).abs() < 1e-2, "{shown}");
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), depth);
    // the table written as CSV
    type_into(&mut h, "CSV file", "stroke.csv");
    button(&mut h, "Export CSV");
    idle(&mut h, "the export");
    let text = std::fs::read_to_string(project.join("stroke.csv")).unwrap();
    assert_eq!(text.trim_end().split("\r\n").count(), 14);
    assert!(text.starts_with("time (s),Crank turn (deg)"));
    // back to the middle, and OK keeps that pose
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    idle(&mut h, "the preview");
    button(&mut h, "OK");
    settle(&mut h, "the pose kept", |a| a.shell.motion.win.is_none());
    let info = call(&h, "assembly.info", json!({}));
    let slider = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "slider:1")
        .unwrap()
        .clone();
    let x = slider["placement"]["position"][0].as_f64().unwrap();
    assert!((x - want).abs() < 1e-3, "kept at {x}, want {want}");
    let js = call(&h, "assembly.joints", json!({}));
    assert!((js["joints"][0]["value"].as_f64().unwrap() - 90.0).abs() < 1e-6);
    // the study stays in the assembly: opening the window again fills it in
    button(&mut h, "Motion");
    settle(&mut h, "the kept study", |a| {
        a.shell
            .motion
            .win
            .as_ref()
            .is_some_and(|w| w.steps == "12" && w.numbers[1] == "90")
    });
    assert_eq!(win(&h).component.as_deref(), Some("slider:1"));
    button(&mut h, "Cancel");
    assert!(h.state().shell.motion.win.is_none());
}

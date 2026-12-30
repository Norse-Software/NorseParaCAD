#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 6 as a person uses it, independent of the agents' own scenarios: a hinge driven by a
//! harmonic law in the Motion window (a different joint, law and point from the slider-crank
//! scenario), the constraint row's own controls (Left out box, offset box, Remove) rather than its
//! menu, and an adaptive part with a limit that is too small for the gap.
//!
//! Numbers worked out by hand. Hinge: the pin stands on the origin, the lever's hole is at
//! (5, 5) in the lever's own frame and the lever is placed at (-5, -5, 10), so its hole is on the
//! pin axis. The tip point (55, 5, 2.5) in the lever frame is 50 from the axis, at (50, 0) when the
//! joint stands at 0. Law: turn(t) = 40 sin(360 * 0.25 * t) degrees; in 8 steps over 4 s the rows
//! are t = 0, 0.5 .. 4 and the turns 40 sin(90 deg * t). The tip is at 50 (cos a, sin a).
//! Plate 80 x 60 x 6, block 10 cube: a mate of the block's bottom to the plate's top at offset d
//! puts the block from z = 6 + d to 16 + d.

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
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

fn press(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose_by_name(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    press(h, egui::accesskit::Role::ComboBox, list);
    h.get_by_label(&format!("{list}: {entry}")).click();
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let before: Vec<egui::Rect> = h.query_all_by_label(entry).map(|n| n.rect()).collect();
    press(h, egui::accesskit::Role::ComboBox, list);
    let at = h
        .query_all_by_label(entry)
        .map(|n| n.rect())
        .find(|r| !before.contains(r))
        .unwrap_or_else(|| panic!("{entry} is not in the list {list}"))
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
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

fn part(h: &Harness<'static, App>, name: &str, first: Value, more: &[Value], param: Option<f64>) {
    let d = call(h, "part.new", json!({}))["doc"].clone();
    if let Some(v) = param {
        call(
            h,
            "param.set",
            json!({"doc": d, "name": "len", "expression": format!("{v}")}),
        );
    }
    for g in std::iter::once(first).chain(more.iter().cloned()) {
        let mut a = g;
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

fn window(parts: impl Fn(&Harness<'static, App>)) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-wave6-gui-{}-{n}", std::process::id()));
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
    parts(&h);
    h
}

fn in_front(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == n)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .rposition(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
}

fn bounds(h: &Harness<'static, App>, name: &str) -> ([f64; 3], [f64; 3]) {
    let a = h.state().shell.active;
    let b = h.state().shell.docs[a]
        .bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"));
    sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap()
}

fn wait_z(h: &mut Harness<'static, App>, name: &str, what: &str, z: f64) {
    settle(h, what, |a| {
        a.shell.docs[a.shell.active].bodies.iter().any(|b| {
            b.name == name
                && sf_viewport::bounds_of(std::slice::from_ref(b))
                    .is_some_and(|(lo, _)| near(lo[2], z))
        })
    });
    h.run_steps(3);
}

fn constraints(h: &Harness<'static, App>) -> Vec<sf_bridge::AssemblyConstraint> {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .assembly
        .as_ref()
        .map(|i| i.constraints.clone())
        .unwrap_or_default()
}

// ---------------------------------------------------------------- the hinge in the Motion window

#[test]
fn a_hinge_is_driven_by_a_harmonic_law_and_cancel_leaves_the_assembly_alone() {
    let mut h = window(|h| {
        part(
            h,
            "pin",
            json!({"kind": "cylinder", "a": 4, "b": 40}),
            &[],
            None,
        );
        part(
            h,
            "lever",
            json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
            &[
                json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]}),
            ],
            None,
        );
    });
    call(&h, "assembly.new", json!({}));
    call(
        &h,
        "assembly.place",
        json!({"path": "pin.sforge", "grounded": true}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-5, -5, 10]}),
    );
    call(
        &h,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    in_front(&mut h, 2);
    let before = bounds(&h, "lever:1");

    press(&mut h, egui::accesskit::Role::Button, "Motion");
    choose_by_name(&mut h, "Law", "Harmonic");
    type_into(&mut h, "Centre", "0");
    type_into(&mut h, "Amplitude", "40");
    type_into(&mut h, "Frequency (Hz)", "0.25");
    type_into(&mut h, "Phase (degrees)", "0");
    type_into(&mut h, "Duration (s)", "4");
    type_into(&mut h, "Steps", "8");
    choose_by_name(&mut h, "Component", "lever:1");
    type_into(&mut h, "Point X (mm)", "55");
    type_into(&mut h, "Point Y (mm)", "5");
    type_into(&mut h, "Point Z (mm)", "2.5");
    press(&mut h, egui::accesskit::Role::Button, "Run");
    idle(&mut h, "the run");
    let w = h.state().shell.motion.win.as_ref().expect("the window");
    assert!(w.error.is_none(), "{:?}", w.error);
    assert_eq!(w.rows(), 9);
    let result = w.result.clone().unwrap();
    let axis = call(&h, "assembly.joints", json!({}))["joints"][0]["axis"]["direction"][2]
        .as_f64()
        .unwrap();
    let sign = axis.signum();
    for k in 0..9 {
        let t = 0.5 * k as f64;
        let a = (sign * 40.0 * (90.0 * t).to_radians().sin()).to_radians();
        let p = &result["points"][0]["position"][k];
        let (x, y) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
        assert!(
            (x - 50.0 * a.cos()).abs() < 1e-3 && (y - 50.0 * a.sin()).abs() < 1e-3,
            "row {k}: ({x}, {y}) want ({}, {})",
            50.0 * a.cos(),
            50.0 * a.sin()
        );
        assert!((p[2].as_f64().unwrap() - 12.5).abs() < 1e-3);
    }
    let depth = h.state().shell.live.as_ref().unwrap().undo.len();
    // the Time slider a quarter of the way: row 2, one second, the turn at its top (40 degrees)
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Time")
        .rect();
    let at = egui::pos2(r.left() + r.width() * 0.25, r.center().y);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    idle(&mut h, "the preview");
    assert_eq!(h.state().shell.motion.win.as_ref().unwrap().row, 2);
    h.get_by_label("Time 1.000 s");
    let top = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .expect("a preview")
        .iter()
        .find(|b| b.name == "lever:1")
        .cloned()
        .unwrap();
    // the lever's far end after a turn of 40: its box reaches y = 50 sin 40 + 5 cos 40 at most
    // (and the other way round for the negative sign); its extent in x runs to 55 cos 40 + 5 sin 40
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(&top)).unwrap();
    let a = 40f64.to_radians();
    let reach = 55.0 * a.cos() + 5.0 * a.sin();
    assert!(
        near(hi[0], reach) || near(hi[0], 55.0 * a.cos() + 5.0 * a.sin().abs()),
        "{lo:?} {hi:?}"
    );
    // Cancel: nothing was changed by running or looking
    press(&mut h, egui::accesskit::Role::Button, "Cancel");
    assert!(h.state().shell.motion.win.is_none());
    let after = bounds(&h, "lever:1");
    assert!((0..3).all(|k| near(before.0[k], after.0[k]) && near(before.1[k], after.1[k])));
    // Run keeps the study (one undo step, the pose is untouched); the slider and Cancel add none
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), depth);
}

// ---------------------------------------------------------------- the row's own controls

#[test]
fn a_constraint_row_is_left_out_by_its_box_changed_by_its_offset_box_and_removed_by_its_button() {
    let mut h = window(|h| {
        part(
            h,
            "plate",
            json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
            &[],
            None,
        );
        part(
            h,
            "block",
            json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
            &[],
            None,
        );
    });
    call(&h, "assembly.new", json!({}));
    call(
        &h,
        "assembly.place",
        json!({"path": "plate.sforge", "grounded": true}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "block.sforge", "position": [10, 10, 30]}),
    );
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Rest", "offset": 2,
               "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "block:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    in_front(&mut h, 2);
    wait_z(&mut h, "block:1", "block 2 above the plate", 8.0);
    // the offset box: Enter sends it
    type_into(&mut h, "Rest offset", "5");
    h.key_press(egui::Key::Enter);
    wait_z(&mut h, "block:1", "offset 5", 11.0);
    assert_eq!(constraints(&h)[0].offset, "5");
    // Left out by its box: the block is free and stays where a command puts it
    press(&mut h, egui::accesskit::Role::CheckBox, "Rest left out");
    settle(&mut h, "left out", |_| true);
    settle(&mut h, "suppressed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.iter().any(|c| c.suppressed))
    });
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [10, 10, 40]}),
    );
    wait_z(&mut h, "block:1", "free block", 40.0);
    // ticked off again: held at 6 + 5
    press(&mut h, egui::accesskit::Role::CheckBox, "Rest left out");
    wait_z(&mut h, "block:1", "held again", 11.0);
    // the Remove button takes the row away, Ctrl+Z brings it back with its offset
    press(&mut h, egui::accesskit::Role::Button, "Remove Rest");
    settle(&mut h, "removed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.is_empty())
    });
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut h, "undone", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    let c = constraints(&h);
    assert_eq!(c[0].offset, "5");
    assert!(!c[0].suppressed);
    wait_z(&mut h, "block:1", "held after undo", 11.0);
}

// ---------------------------------------------------------------- adaptive with a limit

#[test]
fn an_adaptive_beam_with_too_small_a_most_is_refused_and_a_big_enough_one_fills_the_gap() {
    let mut h = window(|h| {
        part(
            h,
            "wall",
            json!({"kind": "box", "a": 10, "b": 40, "c": 40}),
            &[],
            None,
        );
        part(
            h,
            "beam",
            json!({"kind": "box", "a": "len", "b": 20, "c": 20}),
            &[],
            Some(50.0),
        );
    });
    call(&h, "assembly.new", json!({}));
    for x in [0, 100] {
        call(
            &h,
            "assembly.place",
            json!({"path": "wall.sforge", "position": [x, 0, 0], "grounded": true}),
        );
    }
    call(
        &h,
        "assembly.place",
        json!({"path": "beam.sforge", "position": [20, 10, 10]}),
    );
    for (name, wall, at, end) in [("Left", "wall:1", 10, 0), ("Right", "wall:2", 0, 50)] {
        call(
            &h,
            "assembly.constrain",
            json!({"kind": "mate", "name": name,
                   "a": {"occurrence": wall, "face": {"near": [at, 20, 20]}},
                   "b": {"occurrence": "beam:1", "face": {"near": [end, 10, 10]}}}),
        );
    }
    in_front(&mut h, 3);
    press(&mut h, egui::accesskit::Role::Button, "Adaptive");
    choose(&mut h, "Part", "beam:1");
    type_into(&mut h, "Parameter the assembly may set", "len");
    type_into(&mut h, "Least value (blank: no limit)", "30");
    type_into(&mut h, "Most value (blank: no limit)", "70");
    settled_preview(&mut h);
    // 70 cannot span the gap of 90: the dialog says so, and OK changes nothing
    let said = h
        .state()
        .shell
        .dialog
        .as_ref()
        .and_then(|d| d.error.clone())
        .unwrap_or_default();
    assert!(said.contains("cannot be satisfied"), "{said:?}");
    press(&mut h, egui::accesskit::Role::Button, "OK");
    h.run_steps(10);
    assert!(h.state().shell.dialog.is_some(), "the dialog stays open");
    let (lo, hi) = bounds(&h, "beam:1");
    assert!(near(hi[0] - lo[0], 50.0), "{lo:?} {hi:?}");
    // most 90 does reach: the beam fills the gap from 10 to 100
    type_into(&mut h, "Most value (blank: no limit)", "90");
    settled_preview(&mut h);
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the beam fills the gap", |a| {
        a.shell.dialog.is_none()
            && a.shell.docs[a.shell.active].bodies.iter().any(|b| {
                b.name == "beam:1"
                    && sf_viewport::bounds_of(std::slice::from_ref(b))
                        .is_some_and(|(lo, hi)| near(lo[0], 10.0) && near(hi[0], 100.0))
            })
    });
    let i = h.state().shell.docs[h.state().shell.active]
        .assembly
        .clone()
        .unwrap();
    assert!(i.report.ok, "{:?}", i.report);
}

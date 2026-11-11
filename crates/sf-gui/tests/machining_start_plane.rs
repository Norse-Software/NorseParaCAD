#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The plane a pocket starts from (real-window round 32: a pocket sketched on the top face of a
//! plate was refused as "not parallel to the XY plane", and a pocket on the XY plane showed no
//! toolpath while Simulate said "Removed 0 of 30976 mm3" without a word why). A plate 60 x 40 x
//! 10 extruded from a sketch on XY; the top face is clicked in the view and Start 2D Sketch is
//! pressed, as a person does.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
    click_at(h, at);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h
        .get_by_role_and_label(Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, item: &str) {
    let combo = h.get_by_role_and_label(Role::ComboBox, list).rect();
    click_at(h, combo.center());
    // the entry in the list that opened under the box (the model tree has the same names)
    let at = h
        .get_all_by_label(item)
        .map(|n| n.rect())
        .filter(|r| {
            r.top() >= combo.bottom() - 2.0 && (r.center().x - combo.center().x).abs() < 250.0
        })
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("{item} in {list}"))
        .center();
    click_at(h, at);
}

fn tab(h: &mut Harness<'static, App>, name: &str) {
    let i = sf_gui::ribbon::tabs_now(false, h.state().shell.ribbon_before_sketch.is_some())
        .iter()
        .position(|t| *t == name)
        .unwrap();
    h.state_mut().shell.ribbon_tab = i;
    h.run_steps(4);
}

/// Where a point of the model is on the screen now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// The plate: a 60 x 40 rectangle on XY extruded 10 up, a tool and a setup at the XY plane.
fn plate() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [60, 40]}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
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
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.run_command("Iso");
    h.run_steps(6);
    h
}

/// The face of the plate that is selected now: the heights of its points.
fn selected_face_heights(h: &Harness<'static, App>) -> Option<(f64, f64)> {
    let d = &h.state().shell.docs[0];
    let (b, el) = d.selected?;
    let Some(sf_viewport::Element::Face(k)) = el else {
        return None;
    };
    let m = d.body(b)?.faces.get(k as usize)?.as_ref()?;
    let z: Vec<f64> = m.positions.chunks(3).map(|p| p[2]).collect();
    Some((
        z.iter().copied().fold(f64::MAX, f64::min),
        z.iter().copied().fold(f64::MIN, f64::max),
    ))
}

/// A 30 x 20 rectangle in the open sketch, then Finish Sketch.
fn rectangle_and_finish(h: &mut Harness<'static, App>) -> i64 {
    settle(h, "the sketch is open", |a| a.shell.sketch.is_some());
    let sid = h.state().shell.sketch.as_ref().unwrap().feature;
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": sid, "corner1": [15, 10], "corner2": [45, 30]}),
    );
    h.run_steps(4);
    press(h, "Finish Sketch");
    settle(h, "the sketch is closed", |a| a.shell.sketch.is_none());
    sid
}

fn pocket_dialog(h: &mut Harness<'static, App>, sketch: &str) {
    tab(h, "Manage");
    press(h, "Machining menu");
    press(h, "Pocket");
    settle(h, "the pocket dialog", |a| a.shell.machine.dialog.is_some());
    let names: Vec<String> = h.state().shell.docs[0]
        .features
        .iter()
        .filter(|f| f.kind == "sketch")
        .map(|f| f.name.clone())
        .collect();
    assert!(
        names.iter().any(|n| n == sketch),
        "the sketches are {names:?}"
    );
    choose(h, "Sketch", sketch);
    type_into(h, "Depth (mm)", "3");
    h.run_steps(6);
}

/// The sketch's plane faces straight up (+Z).
fn up(info: &Value) -> bool {
    let n: Vec<f64> = (0..3)
        .map(|k| info["plane"]["normal"][k].as_f64().unwrap())
        .collect();
    n[0].abs() < 1e-9 && n[1].abs() < 1e-9 && (n[2] - 1.0).abs() < 1e-9
}

fn dialog_problem(h: &Harness<'static, App>) -> Option<String> {
    h.state()
        .shell
        .machine
        .dialog
        .as_ref()
        .and_then(|d| d.error.clone())
}

#[test]
fn a_pocket_sketched_on_the_clicked_top_face_is_taken_and_cuts_from_the_top() {
    let mut h = plate();
    tab(&mut h, "3D Model");
    let at = on_screen(&h, [30.0, 20.0, 10.0]);
    click_at(&mut h, at);
    assert_eq!(
        selected_face_heights(&h),
        Some((10.0, 10.0)),
        "the top face is picked"
    );
    press(&mut h, "Start 2D Sketch");
    let sid = rectangle_and_finish(&mut h);
    let plane = call(&h, "sketch.info", json!({"sketch": sid}));
    assert!(up(&plane), "{plane}");
    assert!(
        (plane["plane"]["origin"][2].as_f64().unwrap() - 10.0).abs() < 1e-9,
        "{plane}"
    );
    pocket_dialog(&mut h, "Sketch1");
    settle(&mut h, "the preview", |a| {
        sf_gui::machineui::count_points(&a.shell.machine.preview)
            .get(&false)
            .copied()
            .unwrap_or(0)
            > 4
    });
    assert_eq!(dialog_problem(&h), None);
    assert!(h.query_by_label_contains("not parallel").is_none());
    press(&mut h, "OK");
    settle(&mut h, "the operation", |a| {
        a.shell.machine.dialog.is_none()
    });
    let p = call(&h, "cam.toolpath", json!({"detail": "moves"}));
    let zs: Vec<f64> = p["moves"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["to"][2].as_f64())
        .collect();
    let lowest = zs.iter().copied().fold(f64::MAX, f64::min);
    assert!((lowest - 7.0).abs() < 1e-9, "10 - 3 = 7, got {lowest}");
}

#[test]
fn a_selection_made_before_the_part_changed_does_not_put_the_next_sketch_on_another_face() {
    let mut h = plate();
    tab(&mut h, "3D Model");
    let at = on_screen(&h, [30.0, 20.0, 10.0]);
    click_at(&mut h, at);
    assert_eq!(selected_face_heights(&h), Some((10.0, 10.0)));
    // the part changes (a hole through it): the faces are numbered anew
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [10, 10], "radius": 3}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10, "operation": "cut"}),
    );
    settle(&mut h, "the hole", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "extrude")
            .count()
            == 2
    });
    h.run_steps(6);
    // whatever is still selected is the top face, or nothing is
    if let Some(z) = selected_face_heights(&h) {
        assert_eq!(z, (10.0, 10.0), "a selection that now names another face");
    }
    press(&mut h, "Start 2D Sketch");
    h.run_steps(4);
    if h.state().shell.sketch.is_none() {
        // nothing selected: the plane window asks
        assert!(h.state().shell.plane_open);
        return;
    }
    let sid = rectangle_and_finish(&mut h);
    let plane = call(&h, "sketch.info", json!({"sketch": sid}));
    assert!(up(&plane), "{plane}");
}

#[test]
fn a_tilted_sketch_is_refused_with_its_angle_and_one_on_the_bottom_says_how_far_below_the_top() {
    let mut h = plate();
    // a sketch on the side face y = 0 (made by the agent: the window refuses it the same way)
    let side = call(&h, "sketch.new", json!({"face": {"near": [30, 0, 5]}}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": side, "corner1": [-5, -3], "corner2": [5, 3]}),
    );
    // a sketch on XY, the bottom of the plate
    let low = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": low, "corner1": [15, 10], "corner2": [45, 30]}),
    );
    settle(&mut h, "the sketches", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "sketch")
            .count()
            == 3
    });
    let name_of = |h: &Harness<'static, App>, id: &Value| {
        let id = id.as_i64().unwrap();
        h.state().shell.docs[0]
            .features
            .iter()
            .find(|f| f.id == id)
            .unwrap()
            .name
            .clone()
    };
    let (side_name, low_name) = (name_of(&h, &side), name_of(&h, &low));
    pocket_dialog(&mut h, &side_name);
    settle(&mut h, "the refusal", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .and_then(|d| d.error.as_ref())
            .is_some()
    });
    let e = dialog_problem(&h).unwrap();
    assert!(e.contains("not parallel to the XY plane"), "{e}");
    assert!(e.contains("tilted 90°"), "the angle is named: {e}");
    h.get_by_label_contains("tilted 90°");
    // the bottom one is taken, with the words that say where it cuts
    choose(&mut h, "Sketch", &low_name);
    clear_start(&mut h);
    let want = "The sketch plane is 10 mm below the top of the part; the pocket will cut from z=0 to z=-3. Sketch on the top face, or set the start height.";
    settle(&mut h, "the warning", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .is_some_and(|d| d.warnings.iter().any(|w| w == want))
    });
    press(&mut h, "OK");
    settle(&mut h, "the operation", |a| {
        a.shell.machine.dialog.is_none()
    });
    // Simulate repeats where the operations start (in the air below the part here: what is
    // removed is only what the plunges to the sketch plane go through)
    press(&mut h, "Machining menu");
    press(&mut h, "Simulate");
    settle(&mut h, "the simulation window", |a| {
        a.shell.machine.sim_open
    });
    press(&mut h, "Run");
    settle(&mut h, "the result", |a| a.shell.machine.sim.is_some());
    h.get_by_label(&format!("Pocket 1: {want}"));
    assert!(
        h.query_by_label(sf_gui::machineui::NOTHING_REMOVED)
            .is_none()
    );
    // a program that cuts nothing at all (the pocket is off the stock): "Removed 0", and why
    call(&h, "cam.remove_operation", json!({"operation": "Pocket 1"}));
    let off = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": off, "corner1": [200, 10], "corner2": [230, 30]}),
    );
    call(
        &h,
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": off, "depth": 3, "top": 0}),
    );
    h.state_mut().shell.machine_refresh();
    h.run_steps(4);
    press(&mut h, "Run");
    settle(&mut h, "the second result", |a| {
        a.shell
            .machine
            .sim
            .as_ref()
            .is_some_and(|s| s["removed_volume"] == json!(0.0))
    });
    h.get_by_label_contains("Removed 0 of ");
    h.get_by_label(sf_gui::machineui::NOTHING_REMOVED);
}

fn clear_start(h: &mut Harness<'static, App>) {
    let at = h
        .get_by_role_and_label(Role::TextInput, "Start height (mm)")
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(3);
}

#[test]
fn the_new_simulate_line_is_plain_text_and_not_a_control() {
    // (no tooltip is needed: it is a label, not a button)
    assert!(sf_gui::machineui::NOTHING_REMOVED.ends_with('.'));
    let mut h = plate();
    tab(&mut h, "Manage");
    press(&mut h, "Machining menu");
    assert!(
        h.query_by_role_and_label(Role::Button, sf_gui::machineui::NOTHING_REMOVED)
            .is_none()
    );
}

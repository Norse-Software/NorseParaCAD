#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, wave 4, in the window with the pointer: the way into a contour and a trace chosen in
//! their dialogs (helix, ramp), and faces of the part picked in the 3D view with a real click and
//! used instead of a sketch, kept when the operation is changed and given up for a sketch again.
//! Every new field and button gives its long tip to a real press of the mouse wheel.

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

/// A window on a part: a block 60 x 50 x 10 with its top at z 0, a sketch on XY with a 40 x 30
/// rectangle from (10, 10), the work zero on the XY plane, a 6 mm flat end mill as T1, and the
/// Manage tab in front.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-mill4-ui-{}-{n}", std::process::id()));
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
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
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
    settle(&mut h, "the sketch in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "sketch")
    });
    manage(&mut h);
    (h, project)
}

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

/// The wheel pressed and let go over a place, after the pointer rested there.
fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(3);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

fn long_tip(key: &str) -> &'static str {
    sf_gui::tips::tip(key)
        .unwrap_or_else(|| panic!("a tip for {key}"))
        .1
}

/// The wheel over a field of the dialog (a text box or a list) shows the field's long tip.
fn wheel_on_field(
    h: &mut Harness<'static, App>,
    role: egui::accesskit::Role,
    label: &str,
    key: &str,
) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    middle(h, at);
    h.get_by_label(long_tip(key));
    // away again, so the tip goes
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
}

fn entry(h: &mut Harness<'static, App>, label: &str) {
    press(h, "Machining menu");
    h.run_steps(3);
    press(h, label);
    h.run_steps(3);
    settle(h, "the dialog", |a| a.shell.machine.dialog.is_some());
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, item: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect()
        .center();
    click_at(h, at);
    let at = h
        .get_all_by_label(item)
        .last()
        .unwrap_or_else(|| panic!("{item} in {list}"))
        .rect()
        .center();
    click_at(h, at);
}

fn operations(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "cam.machining", json!({}))["operations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn ok_and_wait(h: &mut Harness<'static, App>, n: usize) {
    press(h, "OK");
    settle(h, "the dialog closes", |a| a.shell.machine.dialog.is_none());
    let t = Instant::now();
    while operations(h).len() < n {
        assert!(t.elapsed() < Duration::from_secs(30));
        h.step();
    }
}

use egui::accesskit::Role;

/// Like `choose`, for a name the feature tree and the field's label show too: the entry of the
/// open list is the one hanging under the list's button.
fn choose_near(h: &mut Harness<'static, App>, list: &str, item: &str) {
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect();
    click_at(h, combo.center());
    let at = h
        .get_all_by_label(item)
        .map(|n| n.rect())
        // the open list hangs under the button (the name may be the field's own label too)
        .filter(|r| r.min.y >= combo.max.y - 1.0 && r.min.x >= combo.min.x - 20.0)
        .map(|r| r.center())
        .min_by(|a, b| {
            let (da, db) = (a.distance(combo.center()), b.distance(combo.center()));
            da.partial_cmp(&db).unwrap()
        })
        .unwrap_or_else(|| panic!("{item} in {list}"));
    click_at(h, at);
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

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

#[test]
fn a_contour_goes_in_on_a_helix_and_a_trace_on_a_ramp_chosen_in_their_dialogs() {
    let (mut h, _) = window();
    entry(&mut h, "Contour");
    type_into(&mut h, "Depth (mm)", "5");
    type_into(&mut h, "Stepdown (mm)", "0");
    choose(&mut h, "Way in", "Helix");
    type_into(&mut h, "Entry angle (degrees)", "3");
    type_into(&mut h, "Helix diameter (mm, 0: half the tool)", "3");
    // the three fields are new in this dialog: each gives its long tip to the wheel
    wheel_on_field(&mut h, Role::ComboBox, "Way in", "field:mill.entry");
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Entry angle (degrees)",
        "field:mill.entry_angle",
    );
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Helix diameter (mm, 0: half the tool)",
        "field:mill.helix_diameter",
    );
    // the preview is planned with the helix: the way in adds its turns to the loop
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    ok_and_wait(&mut h, 1);
    let op = &operations(&h)[0];
    assert_eq!(op["entry"], "helix");
    let e = &op["facts"]["entries"][0];
    assert_eq!(e["kind"], "helix", "{op}");
    assert!(near(e["radius"].as_f64().unwrap(), 1.5, 1e-12));
    // 5.5 mm down at 3 degrees round a circle of 1.5: turns = 5.5 / (tan 3 * 2 pi 1.5)
    let tan3 = 3f64.to_radians().tan();
    assert!(near(
        e["turns"].as_f64().unwrap(),
        5.5 / (tan3 * std::f64::consts::TAU * 1.5),
        1e-9
    ));
    // the loop itself: 3 mm out from the 40 x 30 rectangle
    let want = 2.0 * 70.0 + std::f64::consts::TAU * 3.0;
    assert!(near(
        op["facts"]["loop_length"].as_f64().unwrap(),
        want,
        1e-9
    ));
    // a trace on a ramp
    entry(&mut h, "Trace");
    type_into(&mut h, "Depth (mm)", "2");
    type_into(&mut h, "Stepdown (mm)", "0");
    choose(&mut h, "Way in", "Ramp along the first pass");
    type_into(&mut h, "Entry angle (degrees)", "3");
    ok_and_wait(&mut h, 2);
    let op = &operations(&h)[1];
    assert_eq!(op["kind"], "trace");
    let e = &op["facts"]["entries"][0];
    assert_eq!(e["kind"], "ramp", "{op}");
    // 0.5 above the top of the stock down to -2: 2.5 / tan 3 degrees of path
    assert!(near(e["length"].as_f64().unwrap(), 2.5 / tan3, 1e-9));
    // changing it gives the dialog its way in back
    press(&mut h, "Machining");
    press(&mut h, "Edit Trace 1");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("Trace (change)");
    let d = h.state().shell.machine.dialog.as_ref().unwrap();
    assert_eq!(d.values["entry"], "ramp");
}

#[test]
fn faces_picked_with_the_pointer_are_the_shape_of_a_pocket_kept_when_it_is_changed_and_given_up_for_a_sketch()
 {
    let (mut h, _) = window();
    fit(&mut h);
    // a real click on the top of the block selects that face
    let top = on_screen(&h, [30.0, 25.0, 0.0]);
    click_at(&mut h, top);
    assert_eq!(h.state().shell.docs[0].selected_face_points().len(), 1);
    entry(&mut h, "Pocket");
    type_into(&mut h, "Depth (mm)", "5");
    type_into(&mut h, "Stepdown (mm)", "0");
    h.get_by_label("none picked");
    // the faces row gives its long tip to the wheel, so do the two buttons
    let at = h.get_by_label("Faces").rect().center();
    middle(&mut h, at);
    h.get_by_label(long_tip("field:mill.faces"));
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
    let at = h
        .get_by_role_and_label(Role::Button, "Add selected face")
        .rect()
        .center();
    middle(&mut h, at);
    h.get_by_label(long_tip("dialog:Add selected face"));
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
    press(&mut h, "Add selected face");
    h.get_by_label("1 face picked");
    // the face's outline is the shape: the preview is planned from it
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    let at = h
        .get_by_role_and_label(Role::Button, "Clear faces")
        .rect()
        .center();
    middle(&mut h, at);
    h.get_by_label(long_tip("mill:Clear faces"));
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
    ok_and_wait(&mut h, 1);
    let op = &operations(&h)[0];
    assert!(op["sketch"].is_null(), "{op}");
    assert_eq!(op["faces"].as_array().unwrap().len(), 1);
    assert_eq!(op["status"], "ok", "{op}");
    // the whole top, 60 x 50, at the default stepover of 2.4: ten rectangles,
    // sum (220 - 8 d) for d = 3 + 2.4 k = 10 * 196 - 19.2 * 45 = 1096 mm
    assert_eq!(op["facts"]["passes"], json!([10]), "{op}");
    assert!(near(
        op["facts"]["loop_length"].as_f64().unwrap(),
        1096.0,
        1e-6
    ));
    // change it: the face stays without being picked again
    press(&mut h, "Machining");
    press(&mut h, "Edit Pocket 1");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("1 face picked");
    type_into(&mut h, "Depth (mm)", "3");
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    let t = Instant::now();
    while operations(&h)[0]["depth"] != json!(3.0) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "{}",
            operations(&h)[0]
        );
        h.step();
    }
    let op = &operations(&h)[0];
    assert_eq!(op["faces"].as_array().unwrap().len(), 1, "{op}");
    assert_eq!(op["status"], "ok");
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .map(|f| f.name.clone())
        .unwrap();
    // choosing a sketch takes the kept face away at once (the label says so); Cancel leaves the
    // operation as it was
    press(&mut h, "Edit Pocket 1");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("1 face picked");
    choose_near(&mut h, "Sketch", &name);
    h.get_by_label("none picked");
    press(&mut h, "Cancel");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    assert_eq!(operations(&h)[0]["faces"].as_array().unwrap().len(), 1);
    // forget the face: nothing is left to cut until a sketch is chosen
    press(&mut h, "Edit Pocket 1");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    press(&mut h, "Clear faces");
    h.get_by_label("none picked");
    h.get_by_label("pick a sketch, or select faces and add them");
    choose_near(&mut h, "Sketch", &name);
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    let t = Instant::now();
    while !operations(&h)[0]["faces"].as_array().unwrap().is_empty() {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "{}",
            operations(&h)[0]
        );
        h.step();
    }
    let op = &operations(&h)[0];
    assert!(op["sketch"].is_i64(), "{op}");
    // the 40 x 30 sketch at the same stepover: d = 3, 5.4 ... 12.6 (under 15): five rectangles,
    // sum (140 - 8 d) = 5 * 140 - 8 * 39 = 388 mm
    assert_eq!(op["status"], "ok");
    assert_eq!(op["facts"]["passes"], json!([5]), "{op}");
    assert!(near(
        op["facts"]["loop_length"].as_f64().unwrap(),
        388.0,
        1e-6
    ));
}

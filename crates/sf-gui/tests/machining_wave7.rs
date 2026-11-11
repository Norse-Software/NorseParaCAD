#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, wave 7, in the window with the pointer: two faces at two heights picked with real
//! clicks (the second with Ctrl) make one pocket cut at both heights, and the box "Cut down to
//! the face" ticked with a real click cuts a pocket's floor out from the top of the stock, the
//! start height and depth fields turned off. The new box gives its long tip to a real press of
//! the mouse wheel.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window on a part: a block 60 x 50 x 10 with its top at z 0 and a pocket 40 x 30 from (10, 10)
/// 5 deep, the work zero on the XY plane, 1 mm of stock on top, a 6 mm flat end mill as T1, and
/// the Manage tab in front.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-mill7-ui-{}-{n}", std::process::id()));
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
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut", "reversed": true}),
    );
    call(
        &h,
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 1}),
    );
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    settle(&mut h, "the cut in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "extrude")
    });
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    h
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

/// A press and release of the left button with modifiers held (Ctrl adds to the selection).
fn click_with(h: &mut Harness<'static, App>, at: egui::Pos2, modifiers: egui::Modifiers) {
    h.hover_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(3);
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    click_with(h, at, egui::Modifiers::NONE);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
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

fn entry(h: &mut Harness<'static, App>, label: &str) {
    press(h, "Machining menu");
    h.run_steps(3);
    press(h, label);
    h.run_steps(3);
    settle(h, "the dialog", |a| a.shell.machine.dialog.is_some());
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

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn disabled(h: &Harness<'static, App>, label: &str) -> bool {
    h.get_by_role_and_label(Role::TextInput, label)
        .accesskit_node()
        .is_disabled()
}

#[test]
fn two_faces_at_two_heights_picked_with_the_pointer_are_one_pocket_cut_at_both() {
    let mut h = window();
    // the top of the block beside the pocket, then with Ctrl the pocket's floor
    let top = on_screen(&h, [5.0, 25.0, 0.0]);
    click_at(&mut h, top);
    let floor = on_screen(&h, [30.0, 25.0, -5.0]);
    click_with(&mut h, floor, egui::Modifiers::CTRL);
    assert_eq!(h.state().shell.docs[0].selected_face_points().len(), 2);
    entry(&mut h, "Pocket");
    type_into(&mut h, "Depth (mm)", "1");
    type_into(&mut h, "Stepdown (mm)", "0");
    press(&mut h, "Add selected faces");
    h.get_by_label("2 faces picked");
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    ok_and_wait(&mut h, 1);
    let op = &operations(&h)[0];
    assert_eq!(op["status"], "ok", "{op}");
    assert_eq!(op["faces"].as_array().unwrap().len(), 2);
    // the top (a ring round the pocket) 1 deep from 0, the floor 1 deep from -5: the dialog's
    // start height (the top of the part) is one of the faces, so nothing is said about it
    assert_eq!(op["facts"]["levels"], json!([-1.0, -6.0]), "{op}");
    assert_eq!(op["facts"]["heights"].as_array().unwrap().len(), 2);
    assert!(op["warnings"].as_array().unwrap().is_empty(), "{op}");
}

#[test]
fn the_floor_of_a_pocket_is_cut_out_by_itself_with_the_box_ticked_by_the_pointer() {
    let mut h = window();
    let floor = on_screen(&h, [30.0, 25.0, -5.0]);
    click_at(&mut h, floor);
    assert_eq!(h.state().shell.docs[0].selected_face_points().len(), 1);
    entry(&mut h, "Pocket");
    type_into(&mut h, "Stepdown (mm)", "3");
    press(&mut h, "Add selected face");
    h.get_by_label("1 face picked");
    // the new box: its long tip to the wheel
    let boxed = h
        .get_by_role_and_label(Role::CheckBox, "Cut down to the face")
        .rect()
        .center();
    middle(&mut h, boxed);
    h.get_by_label(long_tip("field:mill.down_to_face"));
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
    assert!(!disabled(&h, "Depth (mm)"));
    assert!(!disabled(&h, "Start height (mm)"));
    click_at(&mut h, boxed);
    assert_eq!(
        h.state().shell.machine.dialog.as_ref().unwrap().values["down_to_face"],
        json!(true)
    );
    // where it starts and how deep come from the face now: the two fields are off
    assert!(disabled(&h, "Depth (mm)"));
    assert!(disabled(&h, "Start height (mm)"));
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    ok_and_wait(&mut h, 1);
    let op = &operations(&h)[0];
    assert_eq!(op["status"], "ok", "{op}");
    assert_eq!(op["down_to_face"], true, "{op}");
    // and the dialog did not send them
    assert!(op["depth"].is_null() && op["top"].is_null(), "{op}");
    // from the top of the stock (1) down to the floor (-5), 3 at a time
    assert_eq!(op["facts"]["levels"], json!([-2.0, -5.0]), "{op}");
    assert_eq!(op["facts"]["top"], json!(1.0));
    // changed again: the box shows as it was kept
    press(&mut h, "Machining");
    press(&mut h, "Edit Pocket 1");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    assert_eq!(
        h.state().shell.machine.dialog.as_ref().unwrap().values["down_to_face"],
        json!(true)
    );
    assert!(disabled(&h, "Depth (mm)"));
}

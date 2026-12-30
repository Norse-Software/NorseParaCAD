#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The view cube and the Saved Views window, used as a person uses them: a face, an edge and a
//! corner of the cube clicked with the pointer, the Home button, the window opened from the
//! cube's menu, a view saved under a typed name, the view turned away and restored, renamed,
//! made the home view and deleted, and a user camera made from typed numbers. Every expected
//! direction is worked out by hand (the corner (1, -1, 1) looks along (1, -1, 1) / sqrt 3).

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
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;
use sf_nav::cube::Seen;
use sf_nav::nav::Nav;
use sf_nav::overlay::Button;

static N: AtomicUsize = AtomicUsize::new(0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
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

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    click_at(h, at);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-views-gui-{}-{n}", std::process::id()));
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
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 60, "c": 40}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(5);
    h
}

fn camera(h: &Harness<'static, App>) -> sf_viewport::OrbitCamera {
    h.state().shell.docs[0].camera
}

/// Where the cube's facet `dir` is on the screen now (the middle of its shape) and the facet that
/// the cube's own pick finds there.
fn facet_point(h: &Harness<'static, App>, dir: [i8; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let width = f64::from(rect.width());
    let nav = Nav::default();
    let seen: Seen = nav.seen(&camera(h), width);
    let f = nav.facets.iter().find(|f| f.dir == dir).unwrap();
    let poly = seen.polygon(f);
    let n = poly.len() as f64;
    let (x, y) = (
        poly.iter().map(|p| p[0]).sum::<f64>() / n,
        poly.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let hit = nav
        .hover(&camera(h), width, x, y)
        .facet
        .map(|i| nav.facets[i].dir);
    assert_eq!(
        hit,
        Some(dir),
        "the pointer finds the facet {dir:?} where it is drawn"
    );
    rect.min + egui::vec2(x as f32, y as f32)
}

fn click_facet(h: &mut Harness<'static, App>, dir: [i8; 3]) {
    let at = facet_point(h, dir);
    click_at(h, at);
    // the move takes 320 ms; the harness steps 50 ms
    h.run_steps(14);
}

fn look(h: &mut Harness<'static, App>, from: [f64; 3]) {
    h.state_mut().shell.docs[0].camera = camera(h).looking_along(from);
    h.run_steps(3);
}

fn button_point(h: &Harness<'static, App>, b: Button) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let [x, y] = b.anchor(f64::from(rect.width()));
    rect.min + egui::vec2(x as f32, y as f32)
}

fn list(h: &Harness<'static, App>) -> Value {
    let id = h.state().shell.docs[0].id.clone().unwrap();
    call(h, "view.list", json!({"doc": id}))
}

fn open_window_from_the_cube_menu(h: &mut Harness<'static, App>) {
    let at = button_point(h, Button::Menu);
    click_at(h, at);
    h.run_steps(3);
    press(h, egui::accesskit::Role::Button, "Saved Views...");
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save the view");
}

#[test]
fn cube_clicks_go_to_the_standard_views() {
    let mut h = window();
    let r3 = 3f64.sqrt();
    let r2 = 2f64.sqrt();
    // from the isometric start: the TOP face (0, 0, 1) is seen; Z up becomes Y up
    click_facet(&mut h, [0, 0, 1]);
    assert!(near3(camera(&h).towards, [0.0, 0.0, 1.0]));
    assert!(near3(camera(&h).up, [0.0, 1.0, 0.0]));
    // from the top the FRONT face is an edge-on strip: look from the front, then click the
    // RIGHT face, seen from there at an angle? No: from (1, -1, 1) the RIGHT face is seen
    look(&mut h, [1.0, -1.0, 1.0]);
    click_facet(&mut h, [1, 0, 0]);
    assert!(near3(camera(&h).towards, [1.0, 0.0, 0.0]));
    assert!(near3(camera(&h).up, [0.0, 0.0, 1.0]));
    // an edge: the one between the right and the front face, (1, -1, 0) / sqrt 2
    look(&mut h, [1.0, -1.0, 1.0]);
    click_facet(&mut h, [1, -1, 0]);
    assert!(near3(camera(&h).towards, [1.0 / r2, -1.0 / r2, 0.0]));
    assert!(near3(camera(&h).up, [0.0, 0.0, 1.0]));
    // a corner: (1, 1, 1) / sqrt 3, seen from the right face side
    look(&mut h, [1.0, 0.0, 0.0]);
    click_facet(&mut h, [1, 1, 1]);
    assert!(near3(camera(&h).towards, [1.0 / r3, 1.0 / r3, 1.0 / r3]));
    // clicking a cube facet gives an orthographic standard view
    assert!(!camera(&h).perspective);
    // Home is the isometric corner (1, -1, 1) / sqrt 3
    let at = button_point(&h, Button::Home);
    click_at(&mut h, at);
    h.run_steps(14);
    assert!(near3(camera(&h).towards, [1.0 / r3, -1.0 / r3, 1.0 / r3]));
}

#[test]
fn views_are_saved_restored_renamed_made_home_and_deleted_with_the_pointer() {
    let mut h = window();
    let r3 = 3f64.sqrt();
    open_window_from_the_cube_menu(&mut h);
    // save the view as it is (the isometric one) as "Start"
    let start = camera(&h);
    type_in(&mut h, "Name of the view to save", "Start");
    press(&mut h, egui::accesskit::Role::Button, "Save the view");
    settle(&mut h, "the saved list", |a| {
        a.shell.saved_views.docs.values().any(|d| d.rows.len() == 1)
    });
    let l = list(&h);
    assert_eq!(l["views"][0]["name"], json!("Start"));
    // the camera in the file is the camera that was on the screen
    let t = &l["views"][0]["towards"];
    assert!(near(t[0].as_f64().unwrap(), start.towards[0]));
    assert!(near(t[2].as_f64().unwrap(), start.towards[2]));
    // turn the view away (the TOP face on the cube), then restore the saved one
    click_facet(&mut h, [0, 0, 1]);
    assert!(near3(camera(&h).towards, [0.0, 0.0, 1.0]));
    press(&mut h, egui::accesskit::Role::Button, "View Start");
    press(&mut h, egui::accesskit::Role::Button, "Restore Start");
    h.run_steps(14);
    assert!(near3(camera(&h).towards, start.towards));
    assert!(near3(camera(&h).up, start.up));
    // rename it
    type_in(&mut h, "New name of the view", "Corner");
    press(&mut h, egui::accesskit::Role::Button, "Rename the view");
    settle(&mut h, "the new name", |a| {
        a.shell
            .saved_views
            .docs
            .values()
            .any(|d| d.rows.first().is_some_and(|r| r.name == "Corner"))
    });
    assert_eq!(list(&h)["views"][0]["name"], json!("Corner"));
    // a user camera from typed numbers: the eye at (0, -200, 0) looking at the origin, 60 degrees
    type_in(&mut h, "Name of the camera", "Front eye");
    type_in(&mut h, "Eye X", "0");
    type_in(&mut h, "Eye Y", "-200");
    type_in(&mut h, "Eye Z", "0");
    type_in(&mut h, "Field of view", "60");
    press(&mut h, egui::accesskit::Role::Button, "Make the camera");
    settle(&mut h, "the camera", |a| {
        a.shell.saved_views.docs.values().any(|d| d.rows.len() == 2)
    });
    let l = list(&h);
    assert_eq!(l["views"][1]["user_camera"], json!(true));
    assert!(near(l["views"][1]["distance"].as_f64().unwrap(), 200.0));
    assert!(near(l["views"][1]["fov_deg"].as_f64().unwrap(), 60.0));
    // restore it: perspective, looking from -Y, 60 degrees wide
    h.run_steps(3);
    press(&mut h, egui::accesskit::Role::Button, "Restore Front eye");
    h.run_steps(14);
    let c = camera(&h);
    assert!(near3(c.towards, [0.0, -1.0, 0.0]));
    assert!(near(c.distance, 200.0) && near(c.fov_deg, 60.0) && c.perspective);
    // make the corner view the home view, turn away, press Home: it comes back to the corner
    press(&mut h, egui::accesskit::Role::Button, "View Corner");
    press(
        &mut h,
        egui::accesskit::Role::Button,
        "Make Corner the home view",
    );
    settle(&mut h, "the home view", |a| {
        a.shell.saved_views.docs.values().any(|d| d.home.is_some())
    });
    look(&mut h, [1.0, -1.0, 1.0]);
    click_facet(&mut h, [0, 0, 1]);
    // (from the top the cube's Home button is where it always is)
    let at = button_point(&h, Button::Home);
    click_at(&mut h, at);
    h.run_steps(14);
    assert!(near3(camera(&h).towards, start.towards));
    // Reset home: Home is the standard isometric view again
    press(&mut h, egui::accesskit::Role::Button, "Reset home");
    settle(&mut h, "no home", |a| {
        a.shell.saved_views.docs.values().all(|d| d.home.is_none())
    });
    click_facet(&mut h, [0, 0, 1]);
    let at = button_point(&h, Button::Home);
    click_at(&mut h, at);
    h.run_steps(14);
    assert!(near3(camera(&h).towards, [1.0 / r3, -1.0 / r3, 1.0 / r3]));
    // delete the camera
    press(&mut h, egui::accesskit::Role::Button, "View Front eye");
    press(&mut h, egui::accesskit::Role::Button, "Delete Front eye");
    settle(&mut h, "one view left", |a| {
        a.shell.saved_views.docs.values().any(|d| d.rows.len() == 1)
    });
    assert_eq!(list(&h)["views"].as_array().unwrap().len(), 1);
    // an error is said in the window: a name that is taken
    press(&mut h, egui::accesskit::Role::Button, "View Corner");
    type_in(&mut h, "Name of the view to save", "Other");
    press(&mut h, egui::accesskit::Role::Button, "Save the view");
    h.run_steps(5);
    press(&mut h, egui::accesskit::Role::Button, "View Other");
    type_in(&mut h, "New name of the view", "Corner");
    press(&mut h, egui::accesskit::Role::Button, "Rename the view");
    settle(&mut h, "the error", |a| a.shell.saved_views.error.is_some());
    h.run_steps(3);
    h.get_by_label_contains("There is a saved view `Corner` already.");
}

#[test]
fn the_controls_have_their_short_and_long_tips() {
    let mut h = window();
    open_window_from_the_cube_menu(&mut h);
    type_in(&mut h, "Name of the view to save", "A");
    press(&mut h, egui::accesskit::Role::Button, "Save the view");
    settle(&mut h, "the list", |a| {
        a.shell.saved_views.docs.values().any(|d| d.rows.len() == 1)
    });
    press(&mut h, egui::accesskit::Role::Button, "View A");
    for (label, key) in [
        ("Restore A", "views:Restore"),
        ("Save the view", "views:Save"),
        ("Make the camera", "views:Make camera"),
        ("Rename the view", "views:Rename"),
    ] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        let (short, long) = tip(key).unwrap();
        h.get_by_label(short);
        middle(&mut h, at);
        h.run_steps(4);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 990.0));
        h.run_steps(4);
    }
}

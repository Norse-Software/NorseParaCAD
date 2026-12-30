#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Look tab and window (F14.3), used with the pointer as a person uses them: the Look tab's
//! Environment button opens the window, a sky, a background and no floor are chosen and applied,
//! the Lights page applies the Studio preset, the Camera page takes the view on the screen and
//! then a saved view, and Clear Look takes it all away. After each step the document's Look is
//! read back as an agent reads it (`look.get`), and a realistic picture asked for without any
//! choices says it took them from the Look. The camera's eye is worked out by hand from the
//! orbit camera (target + distance * towards / |towards|), not read from the window.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::lookui::Page;
use sf_gui::shell::Shell;
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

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

fn look(h: &Harness<'static, App>) -> Value {
    call(h, "look.get", json!({}))["look"].clone()
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// Click the lowest control with this role and name (the window's, not the ribbon's).
fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    let at = h
        .get_all_by_role_and_label(role, label)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("{label}"))
        .rect()
        .center();
    click_at(h, at);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    press(h, Role::ComboBox, list);
    let at = h
        .get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .rect()
        .center();
    click_at(h, at);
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
    let project = std::env::temp_dir().join(format!("sf-look-gui-{}-{n}", std::process::id()));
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
        json!({"kind": "box", "a": 60, "b": 40, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    let look_tab = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Look")
        .expect("the Look tab");
    h.state_mut().shell.ribbon_tab = look_tab;
    h.run_steps(5);
    h
}

/// Wait until the window has read the document's Look again and it satisfies `ok`.
fn read_back(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) {
    settle(h, what, |a| {
        a.shell
            .look_win
            .docs
            .values()
            .next()
            .is_some_and(|k| ok(&k.look))
    });
}

#[test]
fn the_look_tab_keeps_sky_light_and_camera_in_the_document_and_pictures_use_them() {
    let mut h = window();
    press(&mut h, Role::Button, "Environment");
    assert!(h.state().shell.look_win.open);
    assert_eq!(h.state().shell.look_win.page, Page::Environment);
    read_back(&mut h, "the first read", |_| true);

    // the sky, the background and the floor
    choose(&mut h, "Sky", "Dusk");
    choose(&mut h, "Background", "White");
    press(&mut h, Role::CheckBox, "Floor");
    press(&mut h, Role::Button, "Apply environment");
    read_back(&mut h, "the environment", |l| !l["environment"].is_null());
    let l = look(&h);
    assert_eq!(
        l["environment"],
        json!({"generated": "dusk", "intensity": 1.0, "rotation_deg": 0.0})
    );
    assert_eq!(l["background"], "white");
    assert_eq!(l["ground"], json!(false));
    // the Render window says the same
    assert_eq!(h.state().shell.picture_ui.background, 1);
    assert!(!h.state().shell.picture_ui.ground);

    // the light
    press(&mut h, Role::Button, "Lights page");
    choose(&mut h, "Lighting", "Studio");
    press(&mut h, Role::Button, "Apply light");
    read_back(&mut h, "the light", |l| !l["lighting"].is_null());
    assert_eq!(look(&h)["lighting"], json!({"preset": "studio"}));

    // the camera of the screen
    press(&mut h, Role::Button, "Camera page");
    press(&mut h, Role::Button, "Use the view on the screen");
    read_back(&mut h, "the camera", |l| !l["camera"].is_null());
    let c = h.state().shell.docs[0].camera;
    let len = (c.towards[0].powi(2) + c.towards[1].powi(2) + c.towards[2].powi(2)).sqrt();
    let eye: Vec<f64> = (0..3)
        .map(|k| c.target[k] + c.distance * c.towards[k] / len)
        .collect();
    let l = look(&h);
    for k in 0..3 {
        let got = l["camera"]["eye"][k].as_f64().unwrap();
        assert!((got - eye[k]).abs() < 1e-6, "eye {k}: {got} vs {}", eye[k]);
    }
    assert_eq!(l["camera"]["fov_deg"], json!(c.fov_deg));

    // a picture asked for with no choices takes all of them from the Look
    let p = call(
        &h,
        "view.render_realistic",
        json!({"width": 24, "height": 18, "samples": 1}),
    );
    let mut used: Vec<&str> = p["look"]["used"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    used.sort_unstable();
    assert_eq!(
        used,
        ["background", "camera", "environment", "ground", "lighting"]
    );
    assert_eq!(p["view"], "look");
    assert_eq!(p["lighting"]["preset"], "studio");

    // Render... opens the Render window on the Look's camera
    press(&mut h, Role::Button, "Render...");
    assert!(h.state().shell.picture_ui.open);
    let i = h.state().shell.picture_ui.view;
    assert_eq!(sf_gui::renderui::VIEWS[i].1, "look");
}

#[test]
fn a_saved_view_becomes_the_camera_and_clear_look_takes_it_all_away() {
    let mut h = window();
    call(
        &h,
        "view.camera_create",
        json!({"name": "Corner", "eye": [300, -300, 200], "target": [0, 0, 0], "fov_deg": 30}),
    );
    press(&mut h, Role::Button, "Camera");
    assert_eq!(h.state().shell.look_win.page, Page::Camera);
    settle(&mut h, "the saved views", |a| {
        a.shell
            .look_win
            .docs
            .values()
            .any(|k| k.saved_views == ["Corner"])
    });
    choose(&mut h, "Saved view", "Corner");
    press(&mut h, Role::Button, "Use saved view");
    read_back(&mut h, "the saved view's camera", |l| {
        l["camera_name"] == json!("Corner")
    });
    let l = look(&h);
    for (k, want) in [300.0, -300.0, 200.0].iter().enumerate() {
        let got = l["camera"]["eye"][k].as_f64().unwrap();
        assert!((got - want).abs() < 1e-6, "eye {k}: {got}");
    }
    assert_eq!(l["camera"]["fov_deg"], json!(30.0));
    h.get_by_label_contains("the saved view Corner");

    press(&mut h, Role::Button, "Clear Look");
    read_back(&mut h, "no Look", |l| l == &json!({}));
    assert_eq!(look(&h), json!({}));

    // the materials page opens the windows that are there already
    press(&mut h, Role::Button, "Materials page");
    press(&mut h, Role::Button, "Material...");
    assert!(h.state().shell.material_open);
}

#[test]
fn the_look_controls_have_short_and_long_tips() {
    let mut h = window();
    press(&mut h, Role::Button, "Environment");
    read_back(&mut h, "the first read", |_| true);
    for (role, label, key) in [
        (Role::Button, "Apply environment", "look:Apply environment"),
        (Role::Button, "Camera page", "look:Camera page"),
        (Role::ComboBox, "Sky", "look:Sky"),
        (Role::CheckBox, "Floor", "look:Floor"),
    ] {
        let at = h
            .get_all_by_role_and_label(role, label)
            .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
            .unwrap()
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
    // the ribbon buttons of the tab
    for name in ["Lights", "Environment", "Camera"] {
        let at = h
            .get_all_by_role_and_label(Role::Button, name)
            .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
            .unwrap()
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        h.get_by_label(tip(name).unwrap().0);
        h.hover_at(egui::pos2(5.0, 990.0));
        h.run_steps(4);
    }
}

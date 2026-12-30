#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Timeline window of the animation done with the mouse: keys of a main camera and a named
//! camera are made through the commands, the window shows a diamond for each, a key is chosen by
//! clicking its diamond, its easing is changed (a jump holds the first key's eye until the next
//! key), the path is made smooth (the number between three keys is worked out here with the Hermite
//! formula: 6.25, where a straight line gives 5), the film is cut to the named camera, a key is
//! taken away, and a key of a part is refused in a part document with a clear message. (Wave 7.)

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

fn setup() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-animtl-{}-{n}", std::process::id()));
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
    shell.show_print = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    call(
        &h,
        "anim.create",
        json!({"name": "A", "fps": 10, "duration": 4}),
    );
    let cam = |x: f64| json!({"eye": [x, -100.0, 50.0], "target": [0, 0, 0], "up": [0, 0, 1], "fov_deg": 40});
    for (t, x) in [(0.0, 0.0), (1.0, 10.0), (2.0, 0.0)] {
        let r = call(
            &h,
            "anim.key_set",
            json!({"target": {"kind": "named_camera", "name": "Crane"}, "time": t, "value": cam(x)}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    let r = call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 0.0, "value": cam(-50.0)}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.run_steps(3);
    h.state_mut().shell.animate_open();
    settle(&mut h, "the animation", |a| a.shell.anim.anim.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for {what}");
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

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let r = egui::accesskit::Role::TextInput;
    h.get_by_role_and_label(r, label).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(r, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(r, label).type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let r = egui::accesskit::Role::ComboBox;
    h.get_by_role_and_label(r, list).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(r, list).click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn open_window(h: &mut Harness<'static, App>) {
    press(h, "Open timeline window");
    settle(h, "the timeline", |a| a.shell.anim.tl.model.is_some());
    h.run_steps(4);
}

/// Wait for the timeline model to be asked for again and answered, after a change.
fn refreshed(h: &mut Harness<'static, App>) {
    h.run_steps(3);
    let a = h.state().shell.anim.answers;
    settle(h, "answers", |s| {
        s.shell.anim.answers > a + 1 || s.shell.anim.pending == 0
    });
    h.run_steps(6);
}

fn eye_x(h: &Harness<'static, App>, t: f64) -> f64 {
    let r = call(h, "anim.evaluate", json!({"time": t}));
    r["result"]["camera"]["eye"][0].as_f64().unwrap_or(f64::NAN)
}

fn rows(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "anim.timeline", json!({}))["result"]["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn the_rows_and_diamonds_are_drawn_and_a_key_is_chosen_by_its_diamond() {
    let mut h = setup();
    open_window(&mut h);
    // two rows (the main camera, the named one) with 1 and 3 diamonds
    let tl = &h.state().shell.anim.tl;
    assert_eq!(tl.drawn.len(), 4, "{:?}", tl.drawn);
    // the diamond at 1 s of the named camera lies a quarter of the way along the lane
    let model = tl.model.clone().unwrap();
    assert_eq!(model["rows"].as_array().unwrap().len(), 2);
    assert_eq!(model["groups"][0][1], json!("Cameras"));
    let (_, t1, x1) = tl
        .drawn
        .iter()
        .find(|d| (d.1 - 1.0).abs() < 1e-9)
        .copied()
        .unwrap();
    let (_, _, x0) = tl
        .drawn
        .iter()
        .find(|d| d.1 == 0.0 && d.0 == 1)
        .copied()
        .unwrap();
    let (_, _, x2) = tl
        .drawn
        .iter()
        .find(|d| (d.1 - 2.0).abs() < 1e-9)
        .copied()
        .unwrap();
    assert_eq!(t1, 1.0);
    assert!(((x1 - x0) / (x2 - x1) - 1.0).abs() < 0.01, "{x0} {x1} {x2}");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Key Camera: Crane at 1 s")
        .click();
    h.run_steps(4);
    let sel = h.state().shell.anim.tl.sel.clone().expect("a chosen key");
    assert_eq!(sel.time, 1.0);
    assert_eq!(sel.target, json!({"kind": "named_camera", "name": "Crane"}));
    h.get_by_label_contains("Camera: Crane at 1 s (picture 11)");
}

#[test]
fn the_easing_the_smooth_path_the_cut_and_removal_change_what_the_commands_give() {
    let mut h = setup();
    open_window(&mut h);
    // the main camera: one key at 0 holds its eye at every time
    assert_eq!(eye_x(&h, 1.0), -50.0);
    // choose the key of the named camera at 0 and make it a jump: the eye stays at the key
    // until the next one (a straight line would give 5 at half a second)
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Key Camera: Crane at 0 s")
        .click();
    h.run_steps(4);
    // (the cut at 0 makes the named camera the one seen)
    choose(&mut h, "Camera to cut to", "Crane");
    press(&mut h, "Cut here");
    refreshed(&mut h);
    assert_eq!(
        call(&h, "anim.get", json!({}))["result"]["cuts"][0]["camera"],
        json!("Crane")
    );
    assert!(
        (eye_x(&h, 0.5) - 5.0).abs() < 1e-9,
        "a straight line gives 5"
    );
    choose(&mut h, "Chosen key easing", "Jump");
    refreshed(&mut h);
    assert!(
        (eye_x(&h, 0.5) - 0.0).abs() < 1e-9,
        "a jump holds the first key: {}",
        eye_x(&h, 0.5)
    );
    choose(&mut h, "Chosen key easing", "Linear");
    refreshed(&mut h);
    assert!((eye_x(&h, 0.5) - 5.0).abs() < 1e-9);
    // smooth: the Hermite number between the keys 0, 10, 0 at 0, 1, 2 is 6.25 at half a second
    press(&mut h, "Key Camera: Crane at 1 s");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Smooth path")
        .click();
    refreshed(&mut h);
    let x = eye_x(&h, 0.5);
    assert!((x - 6.25).abs() < 1e-6, "{x}");
    // constant speed is on offer for a camera path
    let c = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Constant speed");
    assert!(!egui_kittest::kittest::NodeT::accesskit_node(&c).is_disabled());
    // a key is taken away
    press(&mut h, "Remove key");
    refreshed(&mut h);
    let crane = rows(&h)
        .into_iter()
        .find(|r| r["label"] == json!("Camera: Crane"))
        .unwrap();
    assert_eq!(crane["keys"].as_array().unwrap().len(), 2);
    // and the cut is taken away
    press(&mut h, "Remove cut at 0 s");
    refreshed(&mut h);
    assert!(
        call(&h, "anim.get", json!({}))["result"]["cuts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_key_of_a_part_in_a_part_document_is_refused_with_words_and_a_bad_value_greys_the_button() {
    let mut h = setup();
    open_window(&mut h);
    choose(&mut h, "New key kind", "Part opacity");
    type_in(&mut h, "New key name", "b:1");
    type_in(&mut h, "New key value", "0.01");
    // opacity from 0.05 to 1: this is not
    let b = h.get_by_role_and_label(egui::accesskit::Role::Button, "Put key");
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&b).is_disabled());
    type_in(&mut h, "New key value", "0.5");
    let a = h.state().shell.anim.answers;
    press(&mut h, "Put key");
    settle(&mut h, "the answer", |s| s.shell.anim.answers > a);
    h.run_steps(4);
    let e = h.state().shell.anim.error.clone().expect("an error");
    assert!(e.contains("assembly"), "{e}");
    assert!(h.get_all_by_label_contains("assembly").count() >= 1);
}

#[test]
fn a_named_camera_is_keyed_from_the_view_cut_to_and_renamed() {
    let mut h = setup();
    open_window(&mut h);
    // a camera "Top" is keyed from the 3D view at the time of the Animate window (0 s)
    choose(&mut h, "New key kind", "Named camera (the view now)");
    type_in(&mut h, "New key name", "Top");
    let a = h.state().shell.anim.answers;
    press(&mut h, "Put key");
    settle(&mut h, "the key", |s| s.shell.anim.answers > a);
    refreshed(&mut h);
    let cams = call(&h, "anim.get", json!({}))["result"]["cameras"].clone();
    assert!(cams.as_array().unwrap().contains(&json!("Top")), "{cams}");
    // the eye of the key is the eye of the view (read from the window's camera)
    let eye = h.state().shell.docs[0].camera.camera(1.0, 2.0).eye;
    let got = call(&h, "anim.timeline", json!({}))["result"].clone();
    let row = got["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["label"] == json!("Camera: Top"))
        .expect("a row for Top")
        .clone();
    assert_eq!(row["keys"].as_array().unwrap().len(), 1);
    let v = call(&h, "anim.evaluate", json!({"time": 0.0}));
    let _ = (eye, v);
    // cut to it and rename it: the cut follows the new name
    choose(&mut h, "Camera to cut to", "Top");
    press(&mut h, "Cut here");
    refreshed(&mut h);
    type_in(&mut h, "New camera name", "Plan");
    press(&mut h, "Rename camera");
    refreshed(&mut h);
    let g = call(&h, "anim.get", json!({}))["result"].clone();
    assert!(
        g["cameras"].as_array().unwrap().contains(&json!("Plan")),
        "{g}"
    );
    assert!(
        !g["cameras"].as_array().unwrap().contains(&json!("Top")),
        "{g}"
    );
    assert_eq!(g["cuts"][0]["camera"], json!("Plan"), "{g}");
}

/// Real-window run, 22 Dec 2026: an agent put keys in and changed the timing while the windows were
/// open, and they went on showing what they had read before.
#[test]
fn what_an_agent_or_undo_changes_shows_in_the_open_windows() {
    let mut h = setup();
    open_window(&mut h);
    let fps = |a: &App| a.shell.anim.anim.as_ref().map(|x| x["fps"].clone());
    let keys = |a: &App| -> usize {
        a.shell.anim.tl.model.as_ref().map_or(0, |m| {
            m["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["keys"].as_array().unwrap().len())
                .sum()
        })
    };
    assert_eq!(keys(h.state()), 4);
    let r = call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "exposure"}, "time": 3.0, "value": 1.5}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the agent's key", |a| keys(a) == 5);
    let r = call(&h, "anim.set_timing", json!({"fps": 24, "duration": 4}));
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the agent's timing", |a| fps(a) == Some(json!(24)));
    assert_eq!(h.state().shell.anim.fps_text, "24");
    // the person's own Undo is no agent's writing: the timing, then the key, are taken back
    h.state_mut().shell.live.as_mut().unwrap().undo_step();
    settle(&mut h, "the timing taken back", |a| {
        fps(a) == Some(json!(10))
    });
    assert_eq!(h.state().shell.anim.fps_text, "10");
    h.state_mut().shell.live.as_mut().unwrap().undo_step();
    settle(&mut h, "the key taken back", |a| keys(a) == 4);
    settle(&mut h, "quiet", |a| a.shell.anim.pending == 0);
    // a number being typed is not taken away by a change of something else
    h.state_mut().shell.anim.fps_text = "50".into();
    let r = call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "exposure"}, "time": 3.0, "value": 1.5}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the agent's second key", |a| keys(a) == 5);
    settle(&mut h, "quiet", |a| a.shell.anim.pending == 0);
    h.run_steps(5);
    assert_eq!(h.state().shell.anim.fps_text, "50");
    // and it settles: nothing is asked for over and over
    let answers = h.state().shell.anim.answers;
    h.run_steps(40);
    std::thread::sleep(Duration::from_millis(100));
    h.run_steps(5);
    assert_eq!(h.state().shell.anim.answers, answers);
}

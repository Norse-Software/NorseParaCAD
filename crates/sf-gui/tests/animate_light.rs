#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Animated light in the Animate window, done with the mouse (F15.1b): the sun and the exposure
//! are keyed at the time that is set, the keys are listed, the values between two keys are the
//! formulas, a text that is not a number switches the button off, and the frames drawn from the
//! keys are lit by them. The numbers are worked out here from the keys, not taken from the
//! program.

use std::sync::atomic::{AtomicUsize, Ordering};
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

static N: AtomicUsize = AtomicUsize::new(0);

/// The index of the View tab among the tabs of a part.
const VIEW_TAB: usize = 4;

/// A part with a box whose length is the parameter `w` (40), 30 deep and 20 high.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-animate-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "param.set",
        json!({"name": "w", "expression": "40", "unit": ""}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    (h, project)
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

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn ribbon(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = VIEW_TAB;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// The same as `choose` for a list whose entry has the name of something else on the screen too
/// (the ribbon has a button *Exploded view* in an assembly): only the entries of the open list,
/// which are buttons, count.
fn choose_item(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, entry)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// Wait until every command of the window has been answered.
fn answered(h: &mut Harness<'static, App>) {
    settle(h, "the session to answer", |a| a.shell.anim.pending == 0);
    h.run_steps(4);
}

/// The window open with an animation made, 2 seconds at 10 frames a second.
fn with_animation() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, dir) = window();
    ribbon(&mut h, "Animate");
    answered(&mut h);
    type_in(&mut h, "New animation name", "Move");
    press(&mut h, "New animation");
    answered(&mut h);
    settle(&mut h, "the animation", |a| a.shell.anim.anim.is_some());
    type_in(&mut h, "Frames per second", "10");
    type_in(&mut h, "Length in seconds", "2");
    press(&mut h, "Set timing");
    answered(&mut h);
    (h, dir)
}

fn key(h: &mut Harness<'static, App>, time: &str, name: &str, value: &str) {
    type_in(h, "Time in seconds", time);
    // the name is picked from the drop-down when the document has things of that kind, and
    // typed when the list is empty
    if h.query_by_role_and_label(egui::accesskit::Role::ComboBox, "Key target name")
        .is_some()
    {
        choose(h, "Key target name", name);
    } else {
        type_in(h, "Key target name", name);
    }
    type_in(h, "Key value", value);
    press(h, "Add key");
    answered(h);
}

fn undo_steps(h: &Harness<'static, App>) -> usize {
    h.state().shell.live.as_ref().unwrap().undo.len()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} against {b}");
}

fn tracks(h: &Harness<'static, App>) -> Vec<Value> {
    h.state().shell.anim.anim.as_ref().unwrap()["tracks"]
        .as_array()
        .unwrap()
        .clone()
}

fn key_sun(h: &mut Harness<'static, App>, time: &str, az: &str, el: &str, st: &str) {
    type_in(h, "Time in seconds", time);
    type_in(h, "Key sun direction", az);
    type_in(h, "Key sun height", el);
    type_in(h, "Key sun strength", st);
    press(h, "Key the sun");
    answered(h);
}

fn key_exposure(h: &mut Harness<'static, App>, time: &str, x: &str) {
    type_in(h, "Time in seconds", time);
    type_in(h, "Key exposure value", x);
    press(h, "Key exposure");
    answered(h);
}

#[test]
fn the_sun_is_keyed_at_the_time_with_the_numbers_typed_and_moves_by_the_formula() {
    let (mut h, _) = with_animation();
    key_sun(&mut h, "0", "40", "10", "0.5");
    // the second key has a slow start: u^2 between this key and the next one belongs to the
    // first key, so choose the movement before the first key is made again
    choose(&mut h, "Key easing", "Slow start");
    key_sun(&mut h, "0", "40", "10", "0.5");
    key_sun(&mut h, "2", "240", "70", "2.5");
    let t = tracks(&h);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0]["target"], json!({"kind": "light_sun"}));
    let keys = t[0]["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0]["easing"], json!("ease_in"));
    assert_eq!(
        keys[1]["value"],
        json!({"azimuth_deg": 240.0, "elevation_deg": 70.0, "intensity": 2.5})
    );
    // the list names the track and writes the numbers
    h.get_by_label("Sun");
    h.get_by_label_contains("direction 240, height 70, strength 2.5");
    // the middle (1 s of 2): u = 0.5, shaped by u^2 = 0.25
    let r = call(&h, "anim.evaluate", json!({"time": 1.0}));
    let s = &r["result"]["lighting"]["sun"];
    near(s["azimuth_deg"].as_f64().unwrap(), 40.0 + 200.0 * 0.25);
    near(s["elevation_deg"].as_f64().unwrap(), 10.0 + 60.0 * 0.25);
    near(s["intensity"].as_f64().unwrap(), 0.5 + 2.0 * 0.25);
    // a key at the same time is replaced, not added
    key_sun(&mut h, "2", "180", "45", "1");
    let t = tracks(&h);
    assert_eq!(t[0]["keys"].as_array().unwrap().len(), 2);
    assert_eq!(t[0]["keys"][1]["value"]["azimuth_deg"], json!(180.0));
    // and one undo step takes the last key back
    let steps = undo_steps(&h);
    h.state().shell.live.as_ref().unwrap().undo_step();
    settle(&mut h, "the undo", |a| {
        a.shell.live.as_ref().unwrap().undo.len() < steps
    });
    let r = call(&h, "anim.get", json!({}));
    assert_eq!(
        r["result"]["tracks"][0]["keys"][1]["value"]["azimuth_deg"],
        json!(240.0)
    );
}

#[test]
fn text_that_is_not_a_number_switches_the_light_buttons_off_and_a_range_error_is_told() {
    let (mut h, _) = with_animation();
    for (field, button) in [
        ("Key sun direction", "Key the sun"),
        ("Key sun height", "Key the sun"),
        ("Key sun strength", "Key the sun"),
        ("Key exposure value", "Key exposure"),
    ] {
        type_in(&mut h, field, "abc");
        let b = h.get_by_role_and_label(egui::accesskit::Role::Button, button);
        assert!(b.accesskit_node().is_disabled(), "{field}");
        type_in(&mut h, field, "1");
        let b = h.get_by_role_and_label(egui::accesskit::Role::Button, button);
        assert!(
            !b.accesskit_node().is_disabled(),
            "{field} is a number again"
        );
    }
    assert!(tracks(&h).is_empty());
    // a number the engine does not allow gives its message and no track
    type_in(&mut h, "Key exposure value", "9");
    press(&mut h, "Key exposure");
    answered(&mut h);
    let e = h.state().shell.anim.error.clone().unwrap();
    assert!(e.contains("between -4 and 4"), "{e}");
    assert!(tracks(&h).is_empty());
    type_in(&mut h, "Key sun height", "95");
    press(&mut h, "Key the sun");
    answered(&mut h);
    let e = h.state().shell.anim.error.clone().unwrap();
    assert!(e.contains("elevation_deg"), "{e}");
    assert!(tracks(&h).is_empty());
}

fn blue_of_middle(path: &std::path::Path) -> u8 {
    let dec = png::Decoder::new(std::io::Cursor::new(std::fs::read(path).unwrap()));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let (w, h) = (info.width as usize, info.height as usize);
    buf[((h / 2) * w + w / 2) * 4 + 2]
}

#[test]
fn the_exposure_is_keyed_and_the_frames_drawn_from_the_keys_are_lit_by_it() {
    let (mut h, _) = with_animation();
    key_exposure(&mut h, "0", "0");
    key_exposure(&mut h, "2", "1");
    let t = tracks(&h);
    assert_eq!(t[0]["target"], json!({"kind": "exposure"}));
    assert_eq!(t[0]["keys"].as_array().unwrap().len(), 2);
    h.get_by_label("Exposure");
    let r = call(&h, "anim.evaluate", json!({"time": 1.0}));
    near(r["result"]["lighting"]["exposure"].as_f64().unwrap(), 0.5);
    // five frames (every fifth of 21): at 0, 0.5, 1, 1.5 and 2 s. The face of the box in the
    // middle has a blue value of the order of 40, and exposure e multiplies it by 2^e
    let r = call(
        &h,
        "anim.render",
        json!({"directory": "lit", "preview": true, "width": 160, "height": 120,
               "ground": false, "shadows": false, "view": "front", "background": "white"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let dir = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", "anim.get", json!({}));
    let _ = dir;
    let project = std::env::temp_dir();
    let _ = project;
    let files = r["result"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 5);
    let blue: Vec<f64> = files
        .iter()
        .map(|f| f64::from(blue_of_middle(std::path::Path::new(f.as_str().unwrap()))))
        .collect();
    assert!(blue[0] > 8.0 && blue[0] < 120.0, "{blue:?}");
    for (i, b) in blue.iter().enumerate() {
        let e = 0.5 * i as f64 / 2.0;
        let want = blue[0] * 2f64.powf(e);
        assert!(
            (b - want).abs() <= 2.0,
            "frame {i}: {b} against {want} ({blue:?})"
        );
    }
}

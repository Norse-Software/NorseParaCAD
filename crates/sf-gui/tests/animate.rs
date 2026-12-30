#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Animate window done with the mouse: an animation is made, given a length and a frame rate,
//! keys are put on a parameter and on the camera, the time is moved and shown (the box gets the
//! size the keys say, the 3D view the camera between the two keys), a key is taken away, a wrong
//! name gives a clear message, and the frames are drawn from the Render window into a folder.
//! The numbers are worked out here from the keys, not taken from the program. (F14.4.)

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
        .with_size(egui::vec2(1400.0, 1000.0))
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

/// Open a list and click one of its entries. Only what lies under (or over) the list itself
/// counts: an entry can have the name of something else on the screen, such as a sculpt, which
/// the model tree lists in its Sculpts group too.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect();
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().max.x > combo.min.x && n.rect().min.x < combo.max.x)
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

#[test]
fn the_window_opens_from_the_ribbon_and_an_animation_is_made_with_its_timing() {
    let (mut h, _) = window();
    ribbon(&mut h, "Animate");
    assert!(h.state().shell.anim.open);
    h.get_by_label_contains("There is no animation yet");
    answered(&mut h);
    type_in(&mut h, "New animation name", "Move");
    press(&mut h, "New animation");
    answered(&mut h);
    settle(&mut h, "the animation", |a| a.shell.anim.anim.is_some());
    assert_eq!(h.state().shell.anim.current.as_deref(), Some("Move"));
    // 30 frames a second and 5 seconds is what a new one is: 151 frames
    assert_eq!(
        h.state().shell.anim.anim.as_ref().unwrap()["frames"],
        json!(151)
    );
    type_in(&mut h, "Frames per second", "10");
    type_in(&mut h, "Length in seconds", "2");
    press(&mut h, "Set timing");
    answered(&mut h);
    // 2 seconds at 10 frames a second: frame 1 is at 0 and the last at 2 s, so 21 frames
    let a = h.state().shell.anim.anim.clone().unwrap();
    assert_eq!(a["fps"], json!(10));
    assert_eq!(a["frames"], json!(21));
    assert_eq!(a["duration"], json!(2.0));
    h.get_by_label_contains("21 frames");
    // a name that is taken is refused with words
    press(&mut h, "New animation");
    answered(&mut h);
    let e = h.state().shell.anim.error.clone().unwrap();
    assert!(e.contains("already exists"), "{e}");
}

#[test]
fn keys_on_a_parameter_move_the_box_when_the_time_is_shown() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    key(&mut h, "2", "w", "80");
    // the track and its two keys are listed
    h.get_by_label("Parameter w");
    h.get_by_label_contains("0 s   40   Linear");
    h.get_by_label_contains("2 s   80   Linear");
    assert_eq!(
        h.state().shell.anim.anim.as_ref().unwrap()["tracks"][0]["keys"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert!((volume(&h) - 40.0 * 30.0 * 20.0).abs() < 1e-6);
    // half way, w is 60: the box is 60 x 30 x 20
    type_in(&mut h, "Time in seconds", "1");
    press(&mut h, "Show this time");
    answered(&mut h);
    settle(&mut h, "the box at 1 s", |_| true);
    assert!(
        (volume(&h) - 60.0 * 30.0 * 20.0).abs() < 1e-6,
        "{}",
        volume(&h)
    );
    h.get_by_label_contains("Showing 1 s");
    // at the end it is 80, and a quarter of the way 50
    type_in(&mut h, "Time in seconds", "2");
    press(&mut h, "Show this time");
    answered(&mut h);
    assert!((volume(&h) - 80.0 * 30.0 * 20.0).abs() < 1e-6);
    type_in(&mut h, "Time in seconds", "0.5");
    press(&mut h, "Show this time");
    answered(&mut h);
    assert!((volume(&h) - 50.0 * 30.0 * 20.0).abs() < 1e-6);
    // undo takes the box back to what it was before the last Show
    assert!(h.state().shell.live.as_ref().unwrap().undo.len() >= 3);
}

#[test]
fn a_key_with_the_slow_start_choice_is_stored_with_it_and_a_key_can_be_taken_away() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    choose(&mut h, "Key easing", "Slow start");
    key(&mut h, "0", "w", "40");
    key(&mut h, "2", "w", "80");
    let keys = h.state().shell.anim.anim.as_ref().unwrap()["tracks"][0]["keys"].clone();
    assert_eq!(keys[0]["easing"], json!("ease_in"));
    h.get_by_label_contains("0 s   40   Slow start");
    // with a slow start the value at a quarter of the way is 40 + 40 x 0.25^2 (u squared)
    type_in(&mut h, "Time in seconds", "0.5");
    press(&mut h, "Show this time");
    answered(&mut h);
    assert!((volume(&h) - (40.0 + 40.0 * 0.25_f64.powi(2)) * 30.0 * 20.0).abs() < 1e-6);
    // the key at 2 s goes away: one key is left, and the box holds its value
    press(&mut h, "Remove key Parameter w at 2");
    answered(&mut h);
    let left = h.state().shell.anim.anim.as_ref().unwrap()["tracks"][0]["keys"].clone();
    assert_eq!(left.as_array().map(Vec::len), Some(1));
    assert_eq!(
        left[0]["time"],
        json!(0.0),
        "the key at 0 is the one that is left"
    );
    // the track goes too
    press(&mut h, "Remove track Parameter w");
    answered(&mut h);
    assert!(
        h.state().shell.anim.anim.as_ref().unwrap()["tracks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.get_by_label_contains("No keys yet");
}

#[test]
fn camera_keys_are_the_view_and_showing_a_time_moves_the_view_between_them() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Camera");
    let first = h.state().shell.docs[0].camera;
    type_in(&mut h, "Time in seconds", "0");
    press(&mut h, "Key the camera");
    answered(&mut h);
    // turn the view by hand and key it at the end
    h.state_mut().shell.docs[0].camera.orbit(120.0, 40.0, 0.01);
    let second = h.state().shell.docs[0].camera;
    type_in(&mut h, "Time in seconds", "2");
    press(&mut h, "Key the camera");
    answered(&mut h);
    h.get_by_label("Camera");
    // back to the first and show the middle: the eye is half way between the two eyes
    h.state_mut().shell.docs[0].camera = first;
    type_in(&mut h, "Time in seconds", "1");
    press(&mut h, "Show this time");
    answered(&mut h);
    let (e0, e1) = (first.eye(), second.eye());
    let now = h.state().shell.docs[0].camera.eye();
    for k in 0..3 {
        assert!(
            (now[k] - (e0[k] + e1[k]) / 2.0).abs() < 1e-6,
            "{k}: {now:?} {e0:?} {e1:?}"
        );
    }
    // it is a perspective view with the same angle of view as the keys said
    assert!(h.state().shell.docs[0].camera.perspective);
    assert!((h.state().shell.docs[0].camera.fov_deg - first.fov_deg).abs() < 1e-9);
    // and the target is the same in both, so it stays
    let t = h.state().shell.docs[0].camera.target;
    for (a, b) in t.iter().zip(first.target) {
        assert!((a - b).abs() < 1e-6);
    }
}

#[test]
fn the_orbit_path_box_has_a_tip_and_makes_the_camera_swing_round_the_target() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Camera");
    // a real middle press on the box opens the long tip
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Orbit path")
        .rect()
        .center();
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.hover_at(at);
    h.run_steps(4);
    let (short, long) = sf_gui::tips::tip("anim:Orbit path").unwrap();
    h.get_by_label(short);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    h.get_by_label(long);
    assert!(
        !h.state().shell.anim.orbit,
        "the wheel does not tick the box"
    );
    // tick it with the left button, key the camera, turn the view a quarter, key it at the end
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Orbit path")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.anim.orbit);
    let first = h.state().shell.docs[0].camera;
    type_in(&mut h, "Time in seconds", "0");
    press(&mut h, "Key the camera");
    answered(&mut h);
    h.state_mut().shell.docs[0].camera.orbit(150.0, 0.0, 0.01);
    let second = h.state().shell.docs[0].camera;
    type_in(&mut h, "Time in seconds", "2");
    press(&mut h, "Key the camera");
    answered(&mut h);
    h.state_mut().shell.docs[0].camera = first;
    type_in(&mut h, "Time in seconds", "1");
    press(&mut h, "Show this time");
    answered(&mut h);
    // the eye keeps its distance from the target (the straight line would cut inside)
    let now = h.state().shell.docs[0].camera.eye();
    let t = first.target;
    let dist = |e: [f64; 3]| (0..3).map(|k| (e[k] - t[k]).powi(2)).sum::<f64>().sqrt();
    let (d0, d1) = (dist(first.eye()), dist(second.eye()));
    assert!((d0 - d1).abs() < 1e-6, "{d0} {d1}");
    assert!((dist(now) - d0).abs() < 1e-4, "{} against {d0}", dist(now));
    // and it is not the straight-line half way
    let e0 = first.eye();
    let e1 = second.eye();
    let mid: Vec<f64> = (0..3).map(|k| (e0[k] + e1[k]) / 2.0).collect();
    let off: f64 = (0..3)
        .map(|k| (now[k] - mid[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!(off > 1.0, "the eye is on the chord: {off}");
}

#[test]
fn a_name_the_document_does_not_have_gives_a_clear_message_and_no_key() {
    let (mut h, _) = with_animation();
    // a parameter that is not there cannot be picked from the drop-down; the command still
    // says so
    let r = call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "parameter", "name": "Nope"}, "time": 0, "value": 10}),
    );
    let e = r["error"]["message"].as_str().unwrap();
    assert!(e.contains("no parameter called `Nope`"), "{e}");
    // a sculpt that is not there: the document has none, so the lists are empty and the boxes
    // take typed names; the window shows the message
    choose(&mut h, "Key target", "Sculpt layer weight");
    type_in(&mut h, "Time in seconds", "0");
    type_in(&mut h, "Key target name", "Nope");
    type_in(&mut h, "Key layer", "dent");
    type_in(&mut h, "Key value", "0.5");
    press(&mut h, "Add key");
    answered(&mut h);
    let e = h.state().shell.anim.error.clone().unwrap();
    assert!(e.contains("no sculpt called `Nope`"), "{e}");
    h.get_by_label_contains("no sculpt called");
    // a joint is a thing of assemblies: in a part the window does not offer it (see the test of
    // the disabled entries), and the command still says why
    let r = call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "joint", "name": "Hinge"}, "time": 0, "value": 10}),
    );
    let e = r["error"]["message"].as_str().unwrap();
    assert!(e.contains("is a part, not an assembly"), "{e}");
    assert!(
        h.state().shell.anim.anim.as_ref().unwrap()["tracks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // a value that is not a number cannot be added at all: the button is off
    type_in(&mut h, "Key value", "abc");
    let b = h.get_by_role_and_label(egui::accesskit::Role::Button, "Add key");
    assert!(b.accesskit_node().is_disabled());
}

#[test]
fn the_frames_are_drawn_from_the_render_window_into_a_folder() {
    let (mut h, dir) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    key(&mut h, "2", "w", "80");
    press(&mut h, "Close animation window");
    ribbon(&mut h, "Render");
    answered(&mut h);
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    type_in(&mut h, "Frames folder", "frames_b");
    // quick look: frames 1, 6, 11, 16 and 21 of the 21
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Quick look")
        .click();
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Render frames")
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    assert!(h.state().shell.picture_ui.sequence_busy);
    h.get_by_label("Tracing frames...");
    settle(&mut h, "the frames", |a| !a.shell.picture_ui.sequence_busy);
    h.run_steps(4);
    let (folder, n, _) = h
        .state()
        .shell
        .picture_ui
        .sequence
        .clone()
        .expect("a result");
    assert_eq!(n, 5);
    assert!(folder.ends_with("frames_b"), "{folder}");
    for k in [1, 6, 11, 16, 21] {
        assert!(
            dir.join("frames_b")
                .join(format!("frame_{k:04}.png"))
                .exists(),
            "{k}"
        );
    }
    assert!(!dir.join("frames_b").join("frame_0002.png").exists());
    h.get_by_label_contains("5 frames in");
    // what was sent is what the window says
    let a = h.state().shell.picture_ui.sequence_args.clone().unwrap();
    assert_eq!(a["width"], json!(640));
    assert_eq!(a["samples"], json!(1));
    assert_eq!(a["preview"], json!(true));
    assert_eq!(a["overwrite"], json!(false));
    assert_eq!(a["animation"], json!("Move"));
    // the frames are not written over: the same folder again says so
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Render frames")
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    settle(&mut h, "the answer", |a| !a.shell.picture_ui.sequence_busy);
    h.run_steps(4);
    let e = h.state().shell.picture_ui.sequence_error.clone().unwrap();
    assert!(e.contains("already exists"), "{e}");
    // with Replace frames ticked it goes through
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Replace frames")
        .click();
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Render frames")
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    settle(&mut h, "the frames again", |a| {
        !a.shell.picture_ui.sequence_busy
    });
    h.run_steps(4);
    assert!(h.state().shell.picture_ui.sequence_error.is_none());
    assert_eq!(h.state().shell.picture_ui.sequence.as_ref().unwrap().1, 5);
}

#[test]
fn without_an_animation_the_frames_cannot_be_drawn() {
    let (mut h, _) = window();
    ribbon(&mut h, "Render");
    answered(&mut h);
    let b = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "Render frames")
        .last()
        .unwrap();
    assert!(b.accesskit_node().is_disabled());
    h.get_by_label_contains("Make an animation in the Animate window");
}

#[test]
fn a_time_typed_beyond_the_end_is_the_end_and_the_newest_animation_is_the_one_shown() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    key(&mut h, "2", "w", "80");
    // 9 s on a 2 s animation: shown as 2 s, where w is 80
    type_in(&mut h, "Time in seconds", "9");
    press(&mut h, "Show this time");
    answered(&mut h);
    h.get_by_label_contains("Showing 2 s");
    assert!((volume(&h) - 80.0 * 30.0 * 20.0).abs() < 1e-6);
    // a second animation becomes the one in front, with its own length
    type_in(&mut h, "New animation name", "Other");
    press(&mut h, "New animation");
    answered(&mut h);
    settle(&mut h, "the second", |a| {
        a.shell.anim.current.as_deref() == Some("Other")
    });
    assert_eq!(
        h.state().shell.anim.list,
        vec!["Move".to_owned(), "Other".to_owned()]
    );
    assert_eq!(
        h.state().shell.anim.anim.as_ref().unwrap()["name"],
        json!("Other")
    );
    // the first one is picked again from the list, with its keys
    choose(&mut h, "Animation", "Move");
    answered(&mut h);
    assert_eq!(h.state().shell.anim.current.as_deref(), Some("Move"));
    h.get_by_label("Parameter w");
}

// ---------------------------------------------------------------- pickers and the timeline bar

/// A pointer press and release at a point (a real click, not a click on a node's centre).
fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn save_part(h: &Harness<'static, App>, file: &str, first: Value, more: &[Value]) {
    let d = call(h, "part.new", json!({}))["result"]["doc"].clone();
    for (n, mut p) in std::iter::once(first)
        .chain(more.iter().cloned())
        .enumerate()
    {
        p["doc"] = d.clone();
        let r = call(h, "feature.add_primitive", p);
        assert_eq!(r["ok"], json!(true), "{n}: {r}");
    }
    let r = call(
        h,
        "document.save",
        json!({"doc": d, "path": file, "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    call(h, "document.close", json!({"doc": d, "discard": true}));
}

/// An assembly in front with a pin and a lever joined by a revolute joint `Hinge` and an exploded
/// view `View1`.
fn hinge_window() -> Harness<'static, App> {
    let (mut h, _) = window();
    save_part(
        &h,
        "pin.sforge",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    save_part(
        &h,
        "lever.sforge",
        json!({"a": 60, "b": 10, "c": 5}),
        &[json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]})],
    );
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    call(
        &h,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 0]}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-3, 2, 10]}),
    );
    settle(&mut h, "the components", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == 2)
    });
    let cyl = json!({"where": {"type": "cylinder"}});
    let r = call(
        &h,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": cyl}, "b": {"occurrence": "lever:1", "face": cyl}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    for (c, a) in [
        ("explode.new", json!({"name": "View1"})),
        ("explode.auto", json!({"explosion": "View1"})),
    ] {
        let r = call(&h, c, a);
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    h.run_steps(3);
    h
}

fn a_new_animation(h: &mut Harness<'static, App>) {
    ribbon(h, "Animate");
    answered(h);
    type_in(h, "New animation name", "Swing");
    press(h, "New animation");
    answered(h);
    settle(h, "the animation", |a| a.shell.anim.anim.is_some());
    type_in(h, "Frames per second", "10");
    type_in(h, "Length in seconds", "2");
    press(h, "Set timing");
    answered(h);
}

#[test]
fn in_an_assembly_the_joints_and_exploded_views_are_picked_and_a_joint_gives_its_value() {
    let mut h = hinge_window();
    // turn the hinge to 30 degrees so the value the picker puts in the box is not the default
    let r = call(
        &h,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    a_new_animation(&mut h);
    settle(&mut h, "the lists", |a| {
        a.shell
            .anim
            .joints
            .iter()
            .any(|(n, v)| n == "Hinge" && (*v - 30.0).abs() < 1e-6)
            && a.shell.anim.views == vec!["View1".to_owned()]
    });
    // the joint: picked from the list, the box gets 30
    choose(&mut h, "Key target", "Joint");
    choose(&mut h, "Key target name", "Hinge");
    assert_eq!(h.state().shell.anim.value_text, "30");
    type_in(&mut h, "Time in seconds", "0");
    press(&mut h, "Add key");
    answered(&mut h);
    type_in(&mut h, "Time in seconds", "2");
    type_in(&mut h, "Key value", "90");
    press(&mut h, "Add key");
    answered(&mut h);
    // the exploded view: picked, with a value typed
    choose_item(&mut h, "Key target", "Exploded view");
    assert_eq!(h.state().shell.anim.target, 3);
    assert_eq!(
        h.state().shell.anim.name_text,
        "",
        "another kind of target starts with no name"
    );
    choose(&mut h, "Key target name", "View1");
    type_in(&mut h, "Time in seconds", "1");
    type_in(&mut h, "Key value", "1");
    press(&mut h, "Add key");
    answered(&mut h);
    let tracks = h.state().shell.anim.anim.as_ref().unwrap()["tracks"].clone();
    assert_eq!(tracks.as_array().map(Vec::len), Some(2), "{tracks}");
    assert_eq!(
        tracks[0]["target"],
        json!({"kind": "joint", "name": "Hinge"})
    );
    assert_eq!(tracks[0]["keys"][0]["value"], json!(30.0));
    assert_eq!(tracks[0]["keys"][0]["time"], json!(0.0));
    assert_eq!(tracks[0]["keys"][1]["value"], json!(90.0));
    assert_eq!(tracks[0]["keys"][1]["time"], json!(2.0));
    assert_eq!(
        tracks[1]["target"],
        json!({"kind": "explode", "name": "View1"})
    );
    assert_eq!(tracks[1]["keys"][0]["value"], json!(1.0));
    assert_eq!(tracks[1]["keys"][0]["time"], json!(1.0));
    h.get_by_label("Joint Hinge");
    h.get_by_label("Exploded view View1");
    // the exploded view and the joint are entries that can be used here
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Key target")
        .click();
    h.run_steps(3);
    for entry in ["Joint", "Exploded view"] {
        h.get_all_by_label(entry).last().unwrap();
    }
    assert!(h.query_by_label("Joint (assemblies only)").is_none());
}

#[test]
fn in_a_part_the_joint_and_exploded_view_entries_are_off_and_say_why() {
    let (mut h, _) = with_animation();
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Key target")
        .click();
    h.run_steps(3);
    for entry in ["Joint (assemblies only)", "Exploded view (assemblies only)"] {
        // (a click on an entry puts the list away, so it is opened again each time)
        if h.query_by_label(entry).is_none() {
            h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Key target")
                .click();
            h.run_steps(3);
        }
        let n = h.get_all_by_label(entry).last().unwrap();
        assert!(n.accesskit_node().is_disabled(), "{entry}");
        // clicking it does nothing
        n.click();
        h.run_steps(3);
        assert_eq!(h.state().shell.anim.target, 0, "{entry} was chosen");
    }
    // the ones that work here are not off
    for entry in ["Camera", "Parameter", "Sculpt layer weight"] {
        if h.query_by_label(entry).is_none() {
            h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Key target")
                .click();
            h.run_steps(3);
        }
        let n = h.get_all_by_label(entry).last().unwrap();
        assert!(!n.accesskit_node().is_disabled(), "{entry}");
    }
}

#[test]
fn parameters_are_picked_from_the_list_and_give_their_value_and_new_ones_appear() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    settle(&mut h, "the parameters", |a| {
        a.shell.anim.params == vec![("w".to_owned(), 40.0)]
    });
    // a second parameter made after the window opened shows up without closing it
    call(
        &h,
        "param.set",
        json!({"name": "depth2", "expression": "12.5", "unit": ""}),
    );
    settle(&mut h, "the second parameter", |a| {
        a.shell.anim.params.len() == 2
    });
    choose(&mut h, "Key target name", "depth2");
    assert_eq!(h.state().shell.anim.value_text, "12.5");
    choose(&mut h, "Key target name", "w");
    assert_eq!(h.state().shell.anim.value_text, "40");
    type_in(&mut h, "Time in seconds", "1");
    press(&mut h, "Add key");
    answered(&mut h);
    let t = h.state().shell.anim.anim.as_ref().unwrap()["tracks"].clone();
    assert_eq!(t[0]["target"], json!({"kind": "parameter", "name": "w"}));
    assert_eq!(t[0]["keys"][0]["value"], json!(40.0));
    assert_eq!(t[0]["keys"][0]["time"], json!(1.0));
}

#[test]
fn sculpts_and_their_layers_are_picked_and_a_layer_gives_its_weight() {
    let (mut h, _) = with_animation();
    let r = call(
        &h,
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 12}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = call(
        &h,
        "sculpt.layer_add",
        json!({"name": "dent", "weight": 0.75}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    choose(&mut h, "Key target", "Sculpt layer weight");
    settle(&mut h, "the sculpts", |a| {
        a.shell.anim.sculpts == vec![("s".to_owned(), vec![("dent".to_owned(), 0.75)])]
    });
    h.run_steps(3);
    choose(&mut h, "Key target name", "s");
    choose(&mut h, "Key layer", "dent");
    assert_eq!(h.state().shell.anim.value_text, "0.75");
    type_in(&mut h, "Time in seconds", "1");
    press(&mut h, "Add key");
    answered(&mut h);
    let t = h.state().shell.anim.anim.as_ref().unwrap()["tracks"].clone();
    assert_eq!(
        t[0]["target"],
        json!({"kind": "sculpt_layer_weight", "sculpt": "s", "layer": "dent"})
    );
    assert_eq!(t[0]["keys"][0]["value"], json!(0.75));
}

/// The bar (the time axis only: left edge 0, right edge the length), as the program draws it.
fn bar(h: &Harness<'static, App>) -> egui::Rect {
    h.get_by_label("Timeline").rect()
}

#[test]
fn the_timeline_bar_puts_the_time_where_it_is_clicked_and_markers_are_where_the_keys_are() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    key(&mut h, "0.8", "w", "50");
    key(&mut h, "2", "w", "80");
    let r = bar(&h);
    let duration = 2.0;
    // a click a quarter of the way along the bar is a quarter of the length: 0.5 s, to within
    // the time one pixel stands for
    let one_pixel = duration / f64::from(r.width());
    click_at(&mut h, egui::pos2(r.min.x + 0.25 * r.width(), r.center().y));
    let t = h.state().shell.anim.time;
    assert!((t - 0.25 * duration).abs() <= one_pixel, "{t} {one_pixel}");
    assert_eq!(h.state().shell.anim.time_text, nice_for_test(t));
    // and 90 % of the way
    click_at(&mut h, egui::pos2(r.min.x + 0.9 * r.width(), r.max.y - 2.0));
    let t = h.state().shell.anim.time;
    assert!((t - 0.9 * duration).abs() <= one_pixel, "{t}");
    // the last pixel of the bar is the end of the animation, within a pixel's worth of time
    // (on the ruler, where there are no markers: the keys at 0 and 2 s sit on the two ends)
    click_at(&mut h, egui::pos2(r.max.x - 0.25, r.min.y + 3.0));
    let t = h.state().shell.anim.time;
    assert!((t - duration).abs() <= one_pixel, "{t}");
    click_at(&mut h, egui::pos2(r.min.x + 0.25, r.min.y + 3.0));
    let t = h.state().shell.anim.time;
    assert!(t.abs() <= one_pixel, "{t}");
    click_at(&mut h, egui::pos2(r.min.x + 0.9 * r.width(), r.max.y - 2.0));
    let t = h.state().shell.anim.time;
    assert!((t - 0.9 * duration).abs() <= one_pixel, "{t}");
    // the playhead was drawn where the time says
    let want_x = r.min.x + (t / duration) as f32 * r.width();
    assert!((h.state().shell.anim.bar_drawn.0 - want_x).abs() < 0.6);
    // the markers: one for each key, at the pixel the key's time says
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert_eq!(drawn.len(), 3);
    for (k, time) in [0.0, 0.8, 2.0].into_iter().enumerate() {
        let want_x = r.min.x + (time / duration) as f32 * r.width();
        assert!(
            (drawn[k].0 - want_x).abs() < 0.6,
            "{k}: {} {want_x}",
            drawn[k].0
        );
        // the node a test (or a person with a screen reader) finds has its middle there too
        let name = format!("Key Parameter w at {}", ["0", "0.8", "2"][k]);
        let m = h.get_by_role_and_label(egui::accesskit::Role::Button, &name);
        assert!((m.rect().center().x - want_x).abs() < 0.6, "{name}");
        assert!(!drawn[k].2, "{k} is filled while the playhead is elsewhere");
    }
    // all three keys are on one track, so on one row
    assert!((drawn[0].1 - drawn[1].1).abs() < 0.01 && (drawn[1].1 - drawn[2].1).abs() < 0.01);
    // a click on a marker sets exactly the key's time, and the marker is then filled
    let m = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Key Parameter w at 0.8")
        .rect();
    click_at(&mut h, m.center());
    assert_eq!(h.state().shell.anim.time, 0.8);
    assert_eq!(h.state().shell.anim.time_text, "0.8");
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert_eq!(
        drawn.iter().map(|d| d.2).collect::<Vec<_>>(),
        vec![false, true, false]
    );
    let m = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Key Parameter w at 2")
        .rect();
    click_at(&mut h, m.center());
    assert_eq!(h.state().shell.anim.time, 2.0);
    let m = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Key Parameter w at 0")
        .rect();
    click_at(&mut h, m.center());
    assert_eq!(h.state().shell.anim.time, 0.0);
    // a second track gets a second row, lower than the first
    call(
        &h,
        "param.set",
        json!({"name": "other", "expression": "5", "unit": ""}),
    );
    settle(&mut h, "the parameter", |a| a.shell.anim.params.len() == 2);
    key(&mut h, "1", "other", "7");
    let tracks = h.state().shell.anim.anim.as_ref().unwrap()["tracks"].clone();
    assert_eq!(tracks.as_array().map(Vec::len), Some(2));
    h.run_steps(3);
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert_eq!(drawn.len(), 4);
    assert!(drawn[3].1 > drawn[0].1 + 10.0, "{drawn:?}");
}

fn nice_for_test(t: f64) -> String {
    let s = format!("{t:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[test]
fn the_arrow_keys_move_the_time_one_frame_while_the_bar_has_the_focus() {
    let (mut h, _) = with_animation();
    // 10 frames a second: a frame is 0.1 s
    let r = bar(&h);
    click_at(&mut h, egui::pos2(r.min.x + 0.25 * r.width(), r.center().y));
    // the click landed near 0.5 s; take the time to a frame so the steps are clean
    h.state_mut().shell.anim.time = 0.5;
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    assert!(
        (h.state().shell.anim.time - 0.6).abs() < 1e-9,
        "{}",
        h.state().shell.anim.time
    );
    h.key_press(egui::Key::ArrowLeft);
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(3);
    assert!(
        (h.state().shell.anim.time - 0.4).abs() < 1e-9,
        "{}",
        h.state().shell.anim.time
    );
    // at the start it stays at the start, at the end at the end
    for _ in 0..6 {
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(2);
    }
    assert_eq!(h.state().shell.anim.time, 0.0);
    h.state_mut().shell.anim.time = 1.95;
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(h.state().shell.anim.time, 2.0);
}

// ---------------------------------------------------------------- dragging keys, play, zoom

/// The animation with `w` keyed 40 at 0 s, 50 at 0.5 s (slow start) and 80 at 2 s: 10 frames a
/// second, 2 seconds.
fn with_three_keys() -> Harness<'static, App> {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    choose(&mut h, "Key easing", "Slow start");
    key(&mut h, "0.5", "w", "50");
    choose(&mut h, "Key easing", "Linear");
    key(&mut h, "2", "w", "80");
    h
}

/// The pixel of a time on the bar, when the whole animation is shown.
fn px(r: egui::Rect, t: f64) -> f32 {
    r.min.x + (t / 2.0) as f32 * r.width()
}

fn keys_now(h: &Harness<'static, App>) -> Vec<(f64, f64, String)> {
    h.state().shell.anim.anim.as_ref().unwrap()["tracks"][0]["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            (
                k["time"].as_f64().unwrap(),
                k["value"].as_f64().unwrap(),
                k["easing"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn undo_steps(h: &Harness<'static, App>) -> usize {
    h.state().shell.live.as_ref().unwrap().undo.len()
}

fn marker(h: &Harness<'static, App>, at: &str) -> egui::Pos2 {
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        &format!("Key Parameter w at {at}"),
    )
    .rect()
    .center()
}

/// Press on a point, move to another in two moves, and leave the button down.
fn grab_and_move(h: &mut Harness<'static, App>, key: &str, to: egui::Pos2) {
    let from = marker(h, key);
    grab_pos(h, from, to);
}

fn grab_pos(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(from + (to - from) * 0.5);
    h.step();
    h.hover_at(to);
    h.run_steps(2);
}

fn let_go(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.drop_at(at);
    h.run_steps(3);
    answered(h);
}

#[test]
fn a_key_dragged_in_the_bar_follows_the_pointer_on_the_frame_grid_and_moves_on_release() {
    let mut h = with_three_keys();
    let r = bar(&h);
    let undo_before = undo_steps(&h);
    let answers_before = h.state().shell.anim.answers;
    // the key at 0.5 s is taken to 1.2 s: 12 frames at 10 a second
    let y = marker(&h, "0.5").y;
    grab_and_move(&mut h, "0.5", egui::pos2(px(r, 1.2), y));
    // while the button is down the diamond is at 1.2 s, the key is still at 0.5 s, and nothing
    // has been sent
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert!((drawn[1].0 - px(r, 1.2)).abs() < 0.6, "{drawn:?}");
    assert_eq!(keys_now(&h)[1].0, 0.5);
    assert_eq!(h.state().shell.anim.answers, answers_before);
    assert!(h.state().shell.anim.drag.is_some());
    let moving = h.state().shell.anim.drag.clone().unwrap();
    assert_eq!((moving.from, moving.to), (0.5, 1.2));
    let y = marker(&h, "0.5").y;
    let_go(&mut h, egui::pos2(px(r, 1.2), y));
    // the key is at 1.2 s, with the value and the easing it had, and it was one undo step
    let k = keys_now(&h);
    assert_eq!(
        k,
        vec![
            (0.0, 40.0, "linear".to_owned()),
            (1.2, 50.0, "ease_in".to_owned()),
            (2.0, 80.0, "linear".to_owned())
        ]
    );
    assert_eq!(undo_steps(&h), undo_before + 1);
    assert!(h.state().shell.anim.drag.is_none());
    h.get_by_label_contains("Key moved");
    // the diamond sits where the new time says
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert!((drawn[1].0 - px(r, 1.2)).abs() < 0.6);
    // one undo takes the key back to 0.5 s
    call(&h, "session.undo", json!({}));
    h.state_mut().shell.anim_refresh();
    answered(&mut h);
    assert_eq!(keys_now(&h)[1].0, 0.5);
    assert_eq!(keys_now(&h)[1].1, 50.0);
}

#[test]
fn a_dragged_key_lands_on_the_nearest_frame_and_stays_between_its_neighbours() {
    let mut h = with_three_keys();
    let r = bar(&h);
    // 0.93 s is between frames 0.9 and 1.0, nearer 0.9
    let y = marker(&h, "0.5").y;
    grab_and_move(&mut h, "0.5", egui::pos2(px(r, 0.93), y));
    let moving = h.state().shell.anim.drag.clone().unwrap();
    assert_eq!(moving.to, 0.9);
    let_go(&mut h, egui::pos2(px(r, 0.93), y));
    assert_eq!(keys_now(&h)[1].0, 0.9);
    // 0.96 s is nearer 1.0
    let y = marker(&h, "0.9").y;
    grab_and_move(&mut h, "0.9", egui::pos2(px(r, 0.96), y));
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 1.0);
    let_go(&mut h, egui::pos2(px(r, 0.96), y));
    assert_eq!(keys_now(&h)[1].0, 1.0);
    // dragged far to the right the diamond stops at the next key (2 s), and far to the left at
    // the one before (0 s)
    let y = marker(&h, "1").y;
    grab_and_move(&mut h, "1", egui::pos2(r.max.x - 1.0, y));
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 2.0);
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert!((drawn[1].0 - px(r, 2.0)).abs() < 0.6);
    h.hover_at(egui::pos2(r.min.x + 0.5, y));
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 0.0);
    // and a frame between the neighbours is free: 1.9 s
    h.hover_at(egui::pos2(px(r, 1.9), y));
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 1.9);
    let_go(&mut h, egui::pos2(px(r, 1.9), y));
    assert_eq!(keys_now(&h)[1].0, 1.9);
}

#[test]
fn a_key_dropped_on_another_key_or_past_it_is_refused_with_a_message_and_nothing_changes() {
    let mut h = with_three_keys();
    let r = bar(&h);
    let before = keys_now(&h);
    let undo_before = undo_steps(&h);
    let y = marker(&h, "0.5").y;
    // dragged past the key at 2 s: the diamond stops on it, and letting go there is refused
    grab_and_move(&mut h, "0.5", egui::pos2(r.max.x - 0.5, y));
    let_go(&mut h, egui::pos2(r.max.x - 0.5, y));
    h.get_by_label_contains("There is already a key at 2 s");
    assert_eq!(keys_now(&h), before);
    assert_eq!(undo_steps(&h), undo_before);
    assert!(h.state().shell.anim.drag.is_none());
    // the same on the left, at 0 s
    grab_and_move(&mut h, "0.5", egui::pos2(r.min.x + 0.5, y));
    let_go(&mut h, egui::pos2(r.min.x + 0.5, y));
    h.get_by_label_contains("There is already a key at 0 s");
    assert_eq!(keys_now(&h), before);
    assert_eq!(undo_steps(&h), undo_before);
}

#[test]
fn esc_during_a_drag_cancels_it_and_nothing_changes() {
    let mut h = with_three_keys();
    let r = bar(&h);
    let before = keys_now(&h);
    let undo_before = undo_steps(&h);
    let y = marker(&h, "0.5").y;
    grab_and_move(&mut h, "0.5", egui::pos2(px(r, 1.2), y));
    assert!(h.state().shell.anim.drag.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.anim.drag.is_none());
    assert!(
        h.state().shell.anim.open,
        "Esc ended the drag, not the window"
    );
    // the diamond is back where the key is, even with the button still down and moving
    h.hover_at(egui::pos2(px(r, 1.5), y));
    h.run_steps(2);
    assert!(h.state().shell.anim.drag.is_none());
    let drawn = h.state().shell.anim.bar_drawn.1.clone();
    assert!((drawn[1].0 - px(r, 0.5)).abs() < 0.6, "{drawn:?}");
    let_go(&mut h, egui::pos2(px(r, 1.5), y));
    assert_eq!(keys_now(&h), before);
    assert_eq!(undo_steps(&h), undo_before);
    h.get_by_label_contains("Move cancelled");
    // a click without moving is still a click on the key: it sets the time
    let m = marker(&h, "0.5");
    click_at(&mut h, m);
    assert_eq!(h.state().shell.anim.time, 0.5);
    assert_eq!(keys_now(&h), before);
}

#[test]
fn dragging_a_key_on_a_second_track_moves_that_track_and_a_long_drag_cannot_leave_the_animation() {
    let mut h = with_three_keys();
    call(
        &h,
        "param.set",
        json!({"name": "other", "expression": "5", "unit": ""}),
    );
    settle(&mut h, "the parameter", |a| a.shell.anim.params.len() == 2);
    key(&mut h, "1", "other", "7");
    h.run_steps(3);
    let r = bar(&h);
    let m = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Key Parameter other at 1")
        .rect()
        .center();
    // dragged below the bar and far to the right: the only key of its track goes to the end
    grab_pos(&mut h, m, egui::pos2(r.max.x + 60.0, m.y + 80.0));
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 2.0);
    let_go(&mut h, egui::pos2(r.max.x + 60.0, m.y + 80.0));
    let tracks = h.state().shell.anim.anim.as_ref().unwrap()["tracks"].clone();
    assert_eq!(tracks[1]["keys"][0]["time"], json!(2.0));
    assert_eq!(tracks[1]["keys"][0]["value"], json!(7.0));
    // the first track is as before
    assert_eq!(tracks[0]["keys"].as_array().map(Vec::len), Some(3));
    assert_eq!(tracks[0]["keys"][1]["time"], json!(0.5));
}

/// The value of the parameter `w` now.
fn w_now(h: &Harness<'static, App>) -> f64 {
    call(h, "param.list", json!({}))["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "w")
        .unwrap()["value"]
        .as_f64()
        .unwrap()
}

/// `w` keyed 40 at 0 s and 80 at 2 s, and the camera keyed at both ends with a turn between;
/// the time at 0.
fn playable() -> (Harness<'static, App>, [f64; 3], [f64; 3]) {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "0", "w", "40");
    key(&mut h, "2", "w", "80");
    choose(&mut h, "Key target", "Camera");
    type_in(&mut h, "Time in seconds", "0");
    press(&mut h, "Key the camera");
    answered(&mut h);
    let e0 = h.state().shell.docs[0].camera.eye();
    h.state_mut().shell.docs[0].camera.orbit(120.0, 40.0, 0.01);
    let e1 = h.state().shell.docs[0].camera.eye();
    type_in(&mut h, "Time in seconds", "2");
    press(&mut h, "Key the camera");
    answered(&mut h);
    h.state_mut().shell.docs[0]
        .camera
        .orbit(-120.0, -40.0, 0.01);
    type_in(&mut h, "Time in seconds", "0");
    (h, e0, e1)
}

fn wait_for_apply(h: &mut Harness<'static, App>) {
    settle(h, "the show to be answered", |a| {
        a.shell.anim.apply_inflight == 0
    });
    h.run_steps(2);
}

#[test]
fn play_moves_the_time_with_the_clock_shows_each_frame_and_pause_stops_it() {
    let (mut h, e0, e1) = playable();
    assert!(h.state().shell.anim.bar_drawn.0 > 0.0);
    let picks = h.state().shell.anim.picks_key.clone();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.step();
    assert!(h.state().shell.anim.playing);
    // the button says Pause now
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause");
    let t0 = h.state().shell.anim.time;
    // each step is 0.05 s of clock (a 32-bit number, so to a millionth): n steps move the time n x 0.05
    for n in 1..=12 {
        h.step();
        // time for the session to answer, so a window that asked again for its lists could
        std::thread::sleep(Duration::from_millis(30));
        let t = h.state().shell.anim.time;
        assert!(
            (t - (t0 + 0.05 * f64::from(n))).abs() < 1e-6,
            "{n}: {t} {t0}"
        );
    }
    assert!(h.state().shell.anim.time < 2.0);
    // while it plays, the lists a key points at are not asked for again (the shows rebuild
    // the part many times)
    assert_eq!(h.state().shell.anim.picks_key, picks);
    // the playhead on the bar is where the time says
    let r = bar(&h);
    let want = px(r, h.state().shell.anim.time);
    assert!((h.state().shell.anim.bar_drawn.0 - want).abs() < 0.6);
    // pause: the time stays, and the state shown is that of a frame at or before it
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause")
        .click();
    h.run_steps(2);
    assert!(!h.state().shell.anim.playing);
    wait_for_apply(&mut h);
    let t = h.state().shell.anim.time;
    h.run_steps(5);
    assert_eq!(h.state().shell.anim.time, t);
    let at = h.state().shell.anim.applied_at.unwrap();
    assert!(at <= t + 1e-9 && t - at < 0.5, "{at} {t}");
    assert!(h.state().shell.anim.play_shown >= 1);
    // 10 frames a second: the frame shown is a whole number of tenths
    assert!((at * 10.0 - (at * 10.0).round()).abs() < 1e-9, "{at}");
    // the box has the size the keys say at that frame: 40 + 20 x time, and the view the
    // camera between the two keys
    assert!(
        (w_now(&h) - (40.0 + 20.0 * at)).abs() < 1e-6,
        "{} {at}",
        w_now(&h)
    );
    let eye = h.state().shell.docs[0].camera.eye();
    for k in 0..3 {
        let want = e0[k] + (e1[k] - e0[k]) * at / 2.0;
        assert!((eye[k] - want).abs() < 1e-6, "{k}: {eye:?}");
    }
    // once it has stopped they are asked for again
    h.run_steps(4);
    answered(&mut h);
    assert_ne!(h.state().shell.anim.picks_key, picks);
    // pressing Play again goes on from where it stopped
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.anim.time > t);
}

#[test]
fn play_stops_at_the_end_with_the_last_state_shown_and_a_new_play_starts_over() {
    let (mut h, _e0, e1) = playable();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(2);
    let t = Instant::now();
    let mut last = 0.0;
    while h.state().shell.anim.playing {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for the end");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
        let now = h.state().shell.anim.time;
        // never beyond the end, never back
        assert!(now <= 2.0 && now >= last, "{now} {last}");
        last = now;
    }
    // 2 s at 0.05 s a step: it takes about 40 steps; it stopped on the end
    assert_eq!(h.state().shell.anim.time, 2.0);
    wait_for_apply(&mut h);
    assert_eq!(h.state().shell.anim.applied_at, Some(2.0));
    assert!((w_now(&h) - 80.0).abs() < 1e-6);
    let eye = h.state().shell.docs[0].camera.eye();
    for k in 0..3 {
        assert!((eye[k] - e1[k]).abs() < 1e-6, "{k}: {eye:?} {e1:?}");
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play");
    // Play at the end begins at 0
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(2);
    assert!(h.state().shell.anim.playing);
    assert!(
        h.state().shell.anim.time < 0.2,
        "{}",
        h.state().shell.anim.time
    );
}

#[test]
fn with_loop_play_goes_on_from_the_start_when_it_reaches_the_end() {
    let (mut h, _, _) = playable();
    // start between frames of the clock, so the wrapped time is not the start by luck
    type_in(&mut h, "Time in seconds", "0.02");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Loop")
        .click();
    h.run_steps(2);
    assert!(h.state().shell.anim.looping);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    let mut before = h.state().shell.anim.time;
    let mut wrapped = false;
    for _ in 0..120 {
        h.step();
        let now = h.state().shell.anim.time;
        assert!((0.0..=2.0).contains(&now), "{now}");
        if now < before {
            // 0.05 s of clock past the end comes back as the same time after the start
            assert!((now - (before + 0.05 - 2.0)).abs() < 1e-6, "{before} {now}");
            wrapped = true;
            break;
        }
        before = now;
    }
    assert!(wrapped, "the time never wrapped");
    assert!(h.state().shell.anim.playing);
    // it keeps playing after the wrap
    let t = h.state().shell.anim.time;
    h.run_steps(4);
    assert!((h.state().shell.anim.time - (t + 0.2)).abs() < 1e-6);
    // Pause, and untick Loop: nothing plays on its own
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Pause")
        .click();
    h.run_steps(2);
    assert!(!h.state().shell.anim.playing);
}

#[test]
fn play_never_floods_the_session_with_shows_and_a_slow_answer_skips_frames() {
    let (mut h, _, _) = playable();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    // the kittest clock runs far faster than a real one (a step takes a few milliseconds but
    // stands for 50 ms): at most one show is out at any time
    for _ in 0..30 {
        h.step();
        assert!(h.state().shell.anim.apply_inflight <= 1);
    }
    // 30 steps are 1.5 s: 15 frames at 10 a second, so never more shows than frames passed
    assert!(
        h.state().shell.anim.play_shown <= 17,
        "{}",
        h.state().shell.anim.play_shown
    );
}

#[test]
fn closing_the_window_or_a_failed_show_stops_play() {
    let (mut h, _, _) = playable();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.anim.playing);
    press(&mut h, "Close animation window");
    h.run_steps(2);
    assert!(!h.state().shell.anim.playing);
}

#[test]
fn a_show_that_fails_while_playing_stops_play_and_says_why() {
    let (mut h, _, _) = playable();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(3);
    wait_for_apply(&mut h);
    assert!(h.state().shell.anim.playing);
    // the parameter the keys point at is called something else now: the next show fails
    call(
        &h,
        "param.rename",
        json!({"name": "w", "new_name": "width"}),
    );
    let t = Instant::now();
    while h.state().shell.anim.playing {
        assert!(t.elapsed() < Duration::from_secs(30), "play never stopped");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert!(h.state().shell.anim.time < 2.0);
    assert!(h.state().shell.anim.error.is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play");
}

#[test]
fn ctrl_wheel_zooms_about_the_pointer_and_the_time_under_it_stays_under_it() {
    let mut h = with_three_keys();
    let r = bar(&h);
    let y = r.max.y - 2.0;
    // the pointer a quarter of the way along: 0.5 s
    h.hover_at(egui::pos2(r.min.x + 0.25 * r.width(), y));
    h.step();
    assert_eq!(h.state().shell.anim.bar_zoom, 1.0);
    let before = marker(&h, "0.5").x;
    // a wheel of 200 x ln 4 points is a factor 4
    let wheel = |h: &Harness<'static, App>, dy: f32, dx: f32, mods: egui::Modifiers| {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx, dy),
            modifiers: mods,
            phase: egui::TouchPhase::Move,
        });
    };
    wheel(&h, 200.0 * 4f32.ln(), 0.0, egui::Modifiers::CTRL);
    h.run_steps(2);
    let z = h.state().shell.anim.bar_zoom;
    assert!((z - 4.0).abs() < 1e-5, "{z}");
    // the view now starts at 0.5 - 0.25 x 0.5 = 0.375 s and shows 0.5 s
    let s = h.state().shell.anim.bar_start;
    assert!((s - 0.375).abs() < 1e-5, "{s}");
    let r2 = bar(&h);
    assert_eq!(r2, r);
    // the key at 0.5 s has not moved on the screen
    assert!((marker(&h, "0.5").x - before).abs() < 0.6);
    // the other keys (0 s and 2 s) are out of view: the only diamond is the one in view
    assert_eq!(h.state().shell.anim.bar_drawn.1.len(), 1);
    // a click at 3/4 of the bar is 0.375 + 0.75 x 0.5 = 0.75 s
    click_at(
        &mut h,
        egui::pos2(r.min.x + 0.75 * r.width(), r.min.y + 3.0),
    );
    let one_pixel = 0.5 / f64::from(r.width());
    assert!((h.state().shell.anim.time - 0.75).abs() <= one_pixel);
    // zoom in far: never beyond 20, and out far: never beyond 1 with the start back at 0
    h.hover_at(egui::pos2(r.min.x + 0.25 * r.width(), y));
    h.step();
    wheel(&h, 4000.0, 0.0, egui::Modifiers::CTRL);
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_zoom, 20.0);
    wheel(&h, -4000.0, 0.0, egui::Modifiers::CTRL);
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_zoom, 1.0);
    assert_eq!(h.state().shell.anim.bar_start, 0.0);
    assert_eq!(h.state().shell.anim.bar_drawn.1.len(), 3);
    // a wheel without Ctrl or Shift and without sideways motion does nothing to the view
    wheel(&h, 300.0, 0.0, egui::Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_zoom, 1.0);
    // a pinch zooms too
    h.event(egui::Event::Zoom(2.0));
    h.run_steps(2);
    assert!((h.state().shell.anim.bar_zoom - 2.0).abs() < 1e-9);
}

#[test]
fn the_wheel_moves_the_view_sideways_and_the_middle_button_drags_it_and_fit_shows_all() {
    let mut h = with_three_keys();
    let r = bar(&h);
    let y = r.max.y - 2.0;
    h.hover_at(egui::pos2(r.min.x + 0.25 * r.width(), y));
    h.step();
    h.event(egui::Event::Zoom(4.0));
    h.run_steps(2);
    assert!((h.state().shell.anim.bar_start - 0.375).abs() < 1e-9);
    // a sideways wheel of -0.2 bar widths moves the view 0.2 x 0.5 s = 0.1 s later
    let wheel = |h: &Harness<'static, App>, dx: f32, dy: f32, mods: egui::Modifiers| {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx, dy),
            modifiers: mods,
            phase: egui::TouchPhase::Move,
        });
    };
    wheel(&h, -0.2 * r.width(), 0.0, egui::Modifiers::NONE);
    h.run_steps(2);
    assert!((h.state().shell.anim.bar_start - 0.475).abs() < 1e-5);
    // the key at 0.5 s is at (0.5 - 0.475) / 0.5 = 5 % of the bar
    assert!((marker(&h, "0.5").x - (r.min.x + 0.05 * r.width())).abs() < 0.6);
    // Shift and the ordinary wheel move it the other way
    wheel(&h, 0.0, 0.1 * r.width(), egui::Modifiers::SHIFT);
    h.run_steps(2);
    assert!((h.state().shell.anim.bar_start - (0.475 - 0.05)).abs() < 1e-5);
    // the middle button dragged 20 % of the bar to the right moves the view 0.1 s earlier
    let from = egui::pos2(r.min.x + 0.5 * r.width(), r.min.y + 3.0);
    let to = egui::pos2(from.x + 0.2 * r.width(), from.y);
    let middle = |pressed: bool, pos: egui::Pos2| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let s0 = h.state().shell.anim.bar_start;
    let time0 = h.state().shell.anim.time;
    h.hover_at(from);
    h.step();
    h.event(middle(true, from));
    h.step();
    h.hover_at(egui::pos2(from.x + 0.1 * r.width(), from.y));
    h.step();
    h.hover_at(to);
    h.run_steps(2);
    h.event(middle(false, to));
    h.run_steps(2);
    let s1 = h.state().shell.anim.bar_start;
    assert!(
        (s1 - (s0 - 0.1)).abs() < 0.5 / f64::from(r.width()) * 2.0,
        "{s0} {s1}"
    );
    // the time did not move with the middle button
    assert_eq!(h.state().shell.anim.time, time0);
    // the view cannot be pushed past either end
    wheel(&h, 5.0 * r.width(), 0.0, egui::Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_start, 0.0);
    wheel(&h, -5.0 * r.width(), 0.0, egui::Modifiers::NONE);
    h.run_steps(2);
    assert!((h.state().shell.anim.bar_start - 1.5).abs() < 1e-9);
    // Fit shows it all again
    press(&mut h, "Fit timeline");
    assert_eq!(h.state().shell.anim.bar_zoom, 1.0);
    assert_eq!(h.state().shell.anim.bar_start, 0.0);
    assert_eq!(h.state().shell.anim.bar_drawn.1.len(), 3);
}

#[test]
fn the_ruler_ticks_follow_the_zoom_down_to_each_frame_and_a_zoomed_key_still_drags() {
    let (mut h, _) = with_animation();
    // a long animation: 60 s at 10 frames a second
    type_in(&mut h, "Length in seconds", "60");
    press(&mut h, "Set timing");
    answered(&mut h);
    choose(&mut h, "Key target", "Parameter");
    key(&mut h, "10", "w", "40");
    key(&mut h, "30", "w", "80");
    let r = bar(&h);
    let (tick, label) = h.state().shell.anim.ruler;
    let per_second = f64::from(r.width()) / 60.0;
    // whole view: ticks at least 10 pixels apart, labels at least 50, labels on ticks
    assert!(tick * per_second >= 10.0 && tick > 0.1, "{tick}");
    assert!(label * per_second >= 50.0, "{label}");
    assert!(((label / tick) - (label / tick).round()).abs() < 1e-9);
    // zoomed 20 times a frame is wide enough to have a tick of its own
    h.hover_at(egui::pos2(px60(r, 10.0), r.max.y - 2.0));
    h.step();
    h.event(egui::Event::Zoom(20.0));
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_zoom, 20.0);
    let (tick, label) = h.state().shell.anim.ruler;
    assert!((tick - 0.1).abs() < 1e-12, "{tick}");
    assert!(label >= tick && label * per_second * 20.0 >= 50.0);
    // the key at 10 s stayed under the pointer, and is dragged one frame later at this zoom:
    // 20 x zoom is 3 s in view, the bar ~w px, so a frame is a good many pixels wide
    let m = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Key Parameter w at 10")
        .rect()
        .center();
    assert!((m.x - px60(r, 10.0)).abs() < 0.6);
    let frame_px = (0.1 * f64::from(r.width()) / 3.0) as f32;
    assert!(frame_px > 5.0);
    grab_pos(&mut h, m, egui::pos2(m.x + 3.0 * frame_px, m.y));
    assert_eq!(h.state().shell.anim.drag.clone().unwrap().to, 10.3);
    let_go(&mut h, egui::pos2(m.x + 3.0 * frame_px, m.y));
    assert_eq!(keys_now(&h)[0].0, 10.3);
}

fn px60(r: egui::Rect, t: f64) -> f32 {
    r.min.x + (t / 60.0) as f32 * r.width()
}

#[test]
fn while_playing_a_zoomed_bar_follows_the_playhead() {
    let (mut h, _, _) = playable();
    let r = bar(&h);
    h.hover_at(egui::pos2(r.min.x + 2.0, r.max.y - 2.0));
    h.step();
    h.event(egui::Event::Zoom(20.0));
    h.run_steps(2);
    assert_eq!(h.state().shell.anim.bar_zoom, 20.0);
    // a tenth of a second is in view; at 0.4 s it is not unless the view moves
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .click();
    h.run_steps(8);
    let (t, s) = (h.state().shell.anim.time, h.state().shell.anim.bar_start);
    assert!(t > 0.3, "{t}");
    assert!(s <= t + 1e-9 && t <= s + 0.1 + 1e-9, "{t} {s}");
}

#[test]
fn the_bar_pure_arithmetic() {
    use sf_gui::animui::{drag_time, ruler_steps, view_pan, view_zoom};
    // snapping: 0.04 s at 10 a second is frame 0 (0.0), 0.06 is frame 1 (0.1)
    assert_eq!(drag_time(0.04, 10.0, 0.0, 2.0, 2.0), 0.0);
    assert!((drag_time(0.06, 10.0, 0.0, 2.0, 2.0) - 0.1).abs() < 1e-12);
    // between neighbours, the neighbour's own time at the edges, never past the end
    assert_eq!(drag_time(0.9, 10.0, 1.0, 1.5, 2.0), 1.0);
    assert_eq!(drag_time(1.9, 10.0, 1.0, 1.5, 2.0), 1.5);
    assert_eq!(drag_time(5.0, 10.0, 1.0, 9.0, 2.0), 2.0);
    // zoom about a point: the time under it stays; limits 1 and 20
    let (z, s) = view_zoom(1.0, 0.0, 10.0, 0.5, 2.0);
    assert_eq!((z, s), (2.0, 2.5));
    let (z, s) = view_zoom(2.0, 2.5, 10.0, 0.0, 2.0);
    assert_eq!((z, s), (4.0, 2.5));
    let (z, s) = view_zoom(4.0, 2.5, 10.0, 1.0, 0.25);
    assert_eq!(z, 1.0);
    assert_eq!(s, 0.0);
    assert_eq!(view_zoom(10.0, 0.0, 10.0, 0.5, 5.0).0, 20.0);
    // moving keeps the view inside: 4x of 10 s shows 2.5 s
    assert_eq!(view_pan(4.0, 1.0, 10.0, 2.0), 3.0);
    assert_eq!(view_pan(4.0, 1.0, 10.0, -5.0), 0.0);
    assert_eq!(view_pan(4.0, 1.0, 10.0, 50.0), 7.5);
    // ruler: seconds, halves, tenths, frames
    assert_eq!(ruler_steps(1.0, 30.0), (10.0, 60.0));
    assert_eq!(ruler_steps(20.0, 30.0), (0.5, 5.0));
    assert_eq!(ruler_steps(200.0, 30.0), (0.05, 0.5));
    let (t, l) = ruler_steps(400.0, 30.0);
    assert!((t - 1.0 / 30.0).abs() < 1e-12 && (l - 0.2).abs() < 1e-12);
    // a rate that no round time divides: the labels go on every few frames
    let (t, l) = ruler_steps(2000.0, 24.0);
    assert!((t - 1.0 / 24.0).abs() < 1e-12 && (l - 1.0 / 24.0).abs() < 1e-12);
    let (t, l) = ruler_steps(700.0, 24.0);
    assert!((t - 1.0 / 24.0).abs() < 1e-12 && (l / t - 2.0).abs() < 1e-9);
}

#[test]
fn the_window_keeps_its_height_whatever_the_number_of_keys_so_controls_do_not_move() {
    let (mut h, _) = with_animation();
    choose(&mut h, "Key target", "Parameter");
    let top = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Frames per second")
            .rect()
            .min
            .y
    };
    let before = top(&h);
    // many keys: 6 times on one track
    for t in ["0", "0.2", "0.4", "0.6", "0.8", "1"] {
        key(&mut h, t, "w", "50");
        assert!(
            (top(&h) - before).abs() < 0.5,
            "the controls moved at {t}: {} then {}",
            before,
            top(&h)
        );
    }
    // more tracks: the camera, the sun and the exposure (the bar and the list scroll)
    for what in ["Key the sun", "Key exposure", "Key the camera"] {
        if what == "Key the camera" {
            choose(&mut h, "Key target", "Camera");
        }
        press(&mut h, what);
        answered(&mut h);
        // 1.5 and not 0.5: with the taller text of Noto Sans the camera's own controls are 1 point
        // taller than the parameter's; the window must still not grow with the number of keys
        assert!(
            (top(&h) - before).abs() < 1.5,
            "the controls moved at {what}: {} then {}",
            before,
            top(&h)
        );
    }
}

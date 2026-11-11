#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The camera's moves checked against the old program's own, measured on its real OpenCASCADE
//! view and kept in `oracle/navigation.json`: the arrows round the cube, the free camera's three
//! turns, a frame of SpaceMouse motion, the mouse turning the model.

use serde_json::Value;
use sf_viewport::{OrbitCamera, Step};

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/navigation.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn v3(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    [0, 1, 2].map(|i| a[i].as_f64().unwrap())
}

/// A camera standing where the old program's was (it looks orthographically).
fn camera_of(state: &Value) -> OrbitCamera {
    OrbitCamera {
        target: v3(&state["centre"]),
        towards: v3(&state["toward"]),
        up: v3(&state["up"]),
        distance: state["distance"].as_f64().unwrap(),
        perspective: false,
        ..OrbitCamera::default()
    }
}

fn close(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

fn same_place(ours: &OrbitCamera, theirs: &Value, what: &str) {
    assert!(
        close(ours.target, v3(&theirs["centre"]), 1e-6),
        "{what} target {:?} vs {}",
        ours.target,
        theirs["centre"]
    );
    assert!(
        close(ours.towards, v3(&theirs["toward"]), 1e-9),
        "{what} towards {:?} vs {}",
        ours.towards,
        theirs["toward"]
    );
    assert!(
        close(ours.up, v3(&theirs["up"]), 1e-9),
        "{what} up {:?} vs {}",
        ours.up,
        theirs["up"]
    );
}

#[test]
fn the_arrows_round_the_cube_turn_the_camera_as_the_old_program_does() {
    let o = oracle();
    let step = o["constants"]["nav_step_deg"].as_f64().unwrap();
    let mut n = 0;
    for case in o["arrows"].as_array().unwrap() {
        let action = case["action"].as_str().unwrap();
        let before = camera_of(&case["before"]);
        let what = format!("{} {action}", case["pose"]);
        let after = match action {
            "yaw_left" => before.stepped(Step::YawLeft, step, before.target),
            "yaw_right" => before.stepped(Step::YawRight, step, before.target),
            "pitch_up" => before.stepped(Step::PitchUp, step, before.target),
            "pitch_down" => before.stepped(Step::PitchDown, step, before.target),
            "roll_cw" => before.stepped(Step::RollCw, step, before.target),
            "roll_ccw" => before.stepped(Step::RollCcw, step, before.target),
            "reverse" => before.stepped(Step::YawLeft, 180.0, before.target),
            _ => continue, // the house button fits as well as turns: its own test
        };
        same_place(&after, &case["after"], &what);
        n += 1;
    }
    assert_eq!(n, 42);
}

#[test]
fn the_free_cameras_three_turns_come_out_as_the_real_view_gives_them() {
    let o = oracle();
    let cases = o["rotate"].as_array().unwrap();
    assert_eq!(cases.len(), 80);
    for case in cases {
        let a = v3(&case["angles"]);
        let about = v3(&case["about"]);
        let before = camera_of(&case["before"]);
        let after = before.rotated(a[0], a[1], a[2], about);
        same_place(
            &after,
            &case["after"],
            &format!("{} {a:?} about {about:?}", case["pose"]),
        );
    }
}

#[test]
fn a_frame_of_spacemouse_motion_moves_the_camera_as_the_old_program_does() {
    let o = oracle();
    let cases = o["spacemouse_camera"].as_array().unwrap();
    assert_eq!(cases.len(), 96);
    let aspect = o["view"]["width"].as_f64().unwrap() / o["view"]["height"].as_f64().unwrap();
    for case in cases {
        let f: Vec<f64> = case["frame"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let s = v3(&case["speeds"]);
        let mut cam = camera_of(&case["before"]);
        // the old program's view is as tall as its scale says; ours follows the distance
        let scale0 = case["before"]["scale"].as_f64().unwrap();
        cam.distance = scale0 / (2.0 * (cam.fov_deg.to_radians() / 2.0).tan());
        let moved = cam.apply_puck([f[0], f[1], f[2], f[3], f[4], f[5]], s, aspect, None);
        let what = format!("{} {f:?} {s:?}", case["pose"]);
        same_place(&cam, &case["after"], &what);
        let scale1 = cam.view_height();
        let want = case["after"]["scale"].as_f64().unwrap();
        assert!(
            (scale1 - want).abs() <= 1e-9 * want.max(1.0),
            "{what} size {scale1} vs {want}"
        );
        assert_eq!(moved, f.iter().any(|v| v.abs() > 1e-6), "{what}");
    }
}

#[test]
fn the_mouse_turning_the_model_is_the_old_views_rotation() {
    let o = oracle();
    let size = [
        o["view"]["width"].as_f64().unwrap(),
        o["view"]["height"].as_f64().unwrap(),
    ];
    let cases = o["rotation"].as_array().unwrap();
    assert_eq!(cases.len(), 60);
    for case in cases {
        let p = |k: &str| -> [f64; 2] {
            let a = case[k].as_array().unwrap();
            [a[0].as_f64().unwrap(), a[1].as_f64().unwrap()]
        };
        let before = camera_of(&case["before"]);
        let after = before.trackball(p("start"), p("to"), size, before.target);
        same_place(
            &after,
            &case["after"],
            &format!("{} {:?}->{:?}", case["pose"], p("start"), p("to")),
        );
    }
}

#[test]
fn a_click_on_the_cube_looks_from_that_facet_with_the_up_nearest_to_the_one_it_had() {
    let o = oracle();
    let cases = o["cube_clicks"].as_array().unwrap();
    assert_eq!(cases.len(), 43);
    for case in cases {
        // the facet the camera went to is what the old view says it looked from; the name
        // the exporter recorded for the pixel is, a few times, not the one the click found
        let t = v3(&case["after"]["toward"]);
        let dir = t.map(|c| if c.abs() > 0.3 { c.signum() } else { 0.0 });
        let name = case["facet"].as_str().unwrap();
        let before = camera_of(&case["before"]);
        let after = before.looked_toward(dir);
        let want = &case["after"];
        assert!(
            close(after.towards, v3(&want["toward"]), 1e-9),
            "{name}: {:?} vs {}",
            after.towards,
            want["toward"]
        );
        assert!(
            close(after.up, v3(&want["up"]), 1e-9),
            "{name} from {}: up {:?} vs {}",
            case["pose"],
            after.up,
            want["up"]
        );
    }
}

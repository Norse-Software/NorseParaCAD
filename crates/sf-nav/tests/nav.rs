#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pointer's handling of the cube against the old program's: a drag on the cube turns the
//! view four times as far as the pointer went, a press that stays put is a click on the facet,
//! and a button works the moment it is pressed.

use serde_json::Value;
use sf_nav::nav::{Action, Nav, plan};
use sf_nav::overlay::{Button, button_at};
use sf_viewport::OrbitCamera;

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/navigation.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn v3(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    [0, 1, 2].map(|i| a[i].as_f64().unwrap())
}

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

#[test]
fn dragging_the_cube_turns_the_view_as_the_old_program_does() {
    let o = oracle();
    let w = o["view"]["width"].as_f64().unwrap();
    let h = o["view"]["height"].as_f64().unwrap();
    let drags = o["cube_drags"].as_array().unwrap();
    assert_eq!(drags.len(), 6);
    for case in drags {
        let cam0 = camera_of(&case["before"]);
        let f = case["from"].as_array().unwrap();
        // Qt hands the widget whole pixels
        let (cx, cy) = (
            f[0].as_f64().unwrap().round(),
            f[1].as_f64().unwrap().round(),
        );
        let by = case["by"].as_array().unwrap();
        let (ddx, ddy) = (by[0].as_f64().unwrap(), by[1].as_f64().unwrap());
        let steps = case["steps"].as_u64().unwrap();
        let mut nav = Nav::default();
        let (taken, action) = nav.press(&cam0, w, cx, cy);
        assert!(
            taken && action.is_none(),
            "{}: the press is on the cube",
            case["pose"]
        );
        let mut cam = cam0;
        let mut last = None;
        for i in 1..=steps {
            let (x, y) = (
                (cx + ddx * i as f64 / steps as f64).round(),
                (cy + ddy * i as f64 / steps as f64).round(),
            );
            if let Some(c) = nav.drag(&cam, x, y, [w, h], cam0.target) {
                cam = c;
                last = Some(c);
            }
        }
        let cam = last.expect("it became a drag");
        assert!(nav.dragging());
        assert_eq!(nav.release(), None, "a drag is not a click");
        let want = &case["after"];
        for k in 0..3 {
            assert!(
                (cam.towards[k] - v3(&want["toward"])[k]).abs() < 1e-9
                    && (cam.up[k] - v3(&want["up"])[k]).abs() < 1e-9,
                "{} by {by:?}: {:?} vs {}",
                case["pose"],
                cam.towards,
                want["toward"]
            );
        }
    }
}

#[test]
fn a_press_that_stays_put_is_a_click_on_the_facet_and_a_small_wobble_is_still_a_click() {
    let o = oracle();
    let w = o["view"]["width"].as_f64().unwrap();
    let h = o["view"]["height"].as_f64().unwrap();
    let cam = camera_of(&o["cube"]["iso"]["state"]);
    let mut nav = Nav::default();
    let (x, y) = (w - 85.0, 85.0);
    let (taken, action) = nav.press(&cam, w, x, y);
    assert!(taken && action.is_none());
    let facet = nav.hover(&cam, w, x, y).facet.unwrap();
    // ten pixels either way is not a drag
    assert!(
        nav.drag(&cam, x + 10.0, y - 10.0, [w, h], cam.target)
            .is_none()
    );
    assert!(!nav.dragging());
    assert_eq!(nav.release(), Some(Action::Look(nav.facets[facet].dir)));
    // eleven is
    nav.press(&cam, w, x, y);
    assert!(nav.drag(&cam, x + 11.0, y, [w, h], cam.target).is_some());
    assert!(nav.dragging());
    assert_eq!(nav.release(), None);
}

#[test]
fn a_press_away_from_the_cube_and_its_buttons_is_not_the_navs() {
    let o = oracle();
    let w = o["view"]["width"].as_f64().unwrap();
    let cam = camera_of(&o["cube"]["iso"]["state"]);
    let mut nav = Nav::default();
    assert_eq!(nav.press(&cam, w, 300.0, 300.0), (false, None));
    assert!(!nav.pressing());
    assert_eq!(nav.release(), None);
}

#[test]
fn a_button_acts_when_pressed_and_its_release_is_not_a_click() {
    let o = oracle();
    let w = o["view"]["width"].as_f64().unwrap();
    let cam = camera_of(&o["cube"]["iso"]["state"]);
    for b in sf_nav::overlay::BUTTONS {
        let [x, y] = b.anchor(w);
        assert_eq!(button_at(w, x, y), Some(b));
        let mut nav = Nav::default();
        let (taken, action) = nav.press(&cam, w, x, y);
        assert!(taken, "{b:?}");
        assert_eq!(action, Some(Action::Button(b)));
        assert_eq!(nav.release(), None, "{b:?}");
    }
}

#[test]
fn the_moves_are_eased_and_take_the_old_programs_times() {
    let o = oracle();
    let cam = camera_of(&o["cube"]["iso"]["state"]);
    let fit = |_: &mut OrbitCamera| {};
    let turn = plan(Action::Button(Button::YawLeft), &cam, cam.target, fit).unwrap();
    // a quarter of a second and a bit: 260 ms
    let (mid, done) = turn.at(130.0);
    assert!(!done);
    // smoothstep at the half: half of the turn
    let half = cam.stepped(sf_viewport::Step::YawLeft, 22.5, cam.target);
    for k in 0..3 {
        assert!((mid.towards[k] - half.towards[k]).abs() < 1e-9);
    }
    let (end, done) = turn.at(260.0);
    assert!(done);
    let full = cam.stepped(sf_viewport::Step::YawLeft, 45.0, cam.target);
    for k in 0..3 {
        assert!((end.towards[k] - full.towards[k]).abs() < 1e-9);
    }
    // a quarter in, the move is not a quarter of the way but a smoothstep of it: 5/32
    let look0 = plan(Action::Look([0, -1, 0]), &cam, cam.target, fit).unwrap();
    let (q, _) = look0.at(80.0);
    let (a, b) = (cam, look0.end());
    let linear = a.lerp(&b, 0.25);
    let eased = a.lerp(&b, 5.0 / 32.0);
    for k in 0..3 {
        assert!((q.towards[k] - eased.towards[k]).abs() < 1e-9);
    }
    assert!((0..3).any(|k| (q.towards[k] - linear.towards[k]).abs() > 1e-4));
    // a move to a facet takes 320 ms
    let look = plan(Action::Look([0, -1, 0]), &cam, cam.target, fit).unwrap();
    assert!(!look.at(319.0).1);
    assert!(look.at(320.0).1);
    // the menu is not a move
    assert!(plan(Action::Button(Button::Menu), &cam, cam.target, fit).is_none());
}

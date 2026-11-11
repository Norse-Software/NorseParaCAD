#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Coils, called the way an agent calls them. The volume of a wire carried along a helix with its
//! section kept in the plane through the axis is, in cylindrical coordinates, the integral over
//! the angle of the integral of rho over the section: for a section symmetric about its centre at
//! radius R that is area * R per radian, so area * 2 pi R per turn (Pappus). Every figure below is
//! worked out from that and from the geometry of the section, not from the crate's own code.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

/// A new part with a coil as its first feature.
fn coil(args: Value) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let made = run(&r, &mut s, "feature.add_coil", args);
    (r, s, made)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!(
        (got - want).abs() <= tol * want.abs().max(1e-9),
        "{what}: {got} against {want}"
    );
}

fn close_to(got: f64, want: f64, abs: f64, what: &str) {
    assert!((got - want).abs() <= abs, "{what}: {got} against {want}");
}

fn volume_of(b: &Value) -> f64 {
    b["volume"].as_f64().unwrap()
}

fn centre_of(b: &Value) -> [f64; 3] {
    let c = b["centre_of_mass"].as_array().unwrap();
    [0, 1, 2].map(|i| c[i].as_f64().unwrap())
}

fn error_of(made: &Value) -> String {
    assert_eq!(made["ok"], json!(true), "{made}");
    made["warnings"][0]
        .as_str()
        .unwrap_or_else(|| panic!("no warning in {made}"))
        .to_owned()
}

const ROUND: fn() -> Value =
    || json!({"shape": "round", "wire_diameter": 2, "radius": 10, "pitch": 5, "turns": 6});

#[test]
fn a_round_wire_coil_holds_area_times_the_way_round() {
    let (r, mut s, made) = coil(ROUND());
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    assert_eq!(ok(&made)["type"], json!("coil"));
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 1);
    near(
        volume_of(&b[0]),
        PI * 1.0 * 2.0 * PI * 10.0 * 6.0,
        3e-3,
        "round",
    );
    assert_eq!(b[0]["solids"], json!(1));
}

#[test]
fn a_rectangular_wire_coil_holds_width_times_height_times_the_way_round() {
    let (r, mut s, made) = coil(json!({
        "shape": "rectangular", "width": 3, "height": 2, "radius": 10, "pitch": 5, "turns": 4
    }));
    ok(&made);
    let b = bodies(&r, &mut s);
    near(
        volume_of(&b[0]),
        3.0 * 2.0 * 2.0 * PI * 10.0 * 4.0,
        3e-3,
        "rectangular",
    );
}

#[test]
fn turns_may_be_fractional_and_an_expression() {
    let (r, mut s, made) = coil(json!({
        "shape": "round", "wire_diameter": 2, "radius": 10, "pitch": 5, "turns": "2 + 1/2"
    }));
    ok(&made);
    near(
        volume_of(&bodies(&r, &mut s)[0]),
        PI * 2.0 * PI * 10.0 * 2.5,
        3e-3,
        "2.5 turns",
    );
}

#[test]
fn a_left_handed_coil_has_the_volume_and_the_mirrored_centre_of_a_right_handed_one() {
    // three quarters of a turn: the centre of mass is off the axis, so it shows the hand.
    // Angles run 0..1.5 pi and the integral of sin over them is 1, so
    // y = (R^2 + r^2/4) / (R * 1.5 pi) (the integral of rho^2 over the disc is A (R^2 + r^2/4)).
    let args = |hand: &str| {
        json!({"shape": "round", "wire_diameter": 2, "radius": 10, "pitch": 5, "turns": 0.75,
               "handedness": hand})
    };
    let (r, mut s, made) = coil(args("right"));
    ok(&made);
    let right = bodies(&r, &mut s)[0].clone();
    let (r2, mut s2, made) = coil(args("left"));
    ok(&made);
    let left = bodies(&r2, &mut s2)[0].clone();
    near(volume_of(&left), volume_of(&right), 1e-6, "volume");
    let want = (100.0 + 0.25) / (10.0 * 1.5 * PI);
    near(centre_of(&right)[1], want, 5e-3, "right y");
    near(centre_of(&left)[1], -want, 5e-3, "left y");
    close_to(centre_of(&left)[0], centre_of(&right)[0], 1e-3, "x");
    close_to(centre_of(&left)[2], centre_of(&right)[2], 1e-3, "z");
}

#[test]
fn ground_ends_take_off_what_lies_beyond_the_two_end_planes() {
    // each end of a rectangular wire loses R * w * integral of (h/2 - P phi / 2 pi) over the
    // angle where that is positive: R w (h/2)^2 pi / P
    let (w, h, big_r, p, turns) = (3.0, 2.0, 10.0, 5.0, 4.0);
    let (r, mut s, made) = coil(json!({
        "shape": "rectangular", "width": w, "height": h, "radius": big_r, "pitch": p,
        "turns": turns, "ground_ends": true
    }));
    ok(&made);
    let end = big_r * w * (h / 2.0) * (h / 2.0) * PI / p;
    let want = w * h * 2.0 * PI * big_r * turns - 2.0 * end;
    near(volume_of(&bodies(&r, &mut s)[0]), want, 3e-3, "ground");
    // and without it the whole wire stays
    let (r, mut s, _) = coil(json!({
        "shape": "rectangular", "width": w, "height": h, "radius": big_r, "pitch": p,
        "turns": turns
    }));
    near(
        volume_of(&bodies(&r, &mut s)[0]),
        w * h * 2.0 * PI * big_r * turns,
        3e-3,
        "not ground",
    );
}

#[test]
fn the_origin_moves_the_coil_and_the_axis_turns_it() {
    // whole turns: the centre of mass is on the axis, half way up the coil's height H = P N
    let h = 5.0 * 6.0;
    let (r, mut s, _) = coil(ROUND());
    let base = centre_of(&bodies(&r, &mut s)[0]);
    close_to(base[0], 0.0, 0.02, "x");
    close_to(base[1], 0.0, 0.02, "y");
    close_to(base[2], h / 2.0, 0.02, "z");

    let mut args = ROUND();
    args["origin"] = json!([5, 6, 7]);
    let (r, mut s, _) = coil(args);
    let c = centre_of(&bodies(&r, &mut s)[0]);
    close_to(c[0], 5.0, 0.02, "moved x");
    close_to(c[1], 6.0, 0.02, "moved y");
    close_to(c[2], 7.0 + h / 2.0, 0.02, "moved z");

    for (axis, unit) in [
        ([1, 0, 0], [1.0, 0.0, 0.0]),
        ([0, 1, 0], [0.0, 1.0, 0.0]),
        ([0, 0, -1], [0.0, 0.0, -1.0]),
        ([2, 2, 0], [0.5_f64.sqrt(), 0.5_f64.sqrt(), 0.0]),
        ([3, 0, 4], [0.6, 0.0, 0.8]),
    ] {
        let mut args = ROUND();
        args["origin"] = json!([5, 6, 7]);
        args["axis"] = json!(axis);
        let (r, mut s, _) = coil(args);
        let b = bodies(&r, &mut s);
        let c = centre_of(&b[0]);
        let want = [0, 1, 2].map(|i| [5.0, 6.0, 7.0][i] + unit[i] * h / 2.0);
        for (i, (got, want)) in c.iter().zip(want).enumerate() {
            close_to(*got, want, 0.03, &format!("axis {axis:?} component {i}"));
        }
        near(
            volume_of(&b[0]),
            PI * 2.0 * PI * 10.0 * 6.0,
            3e-3,
            &format!("axis {axis:?} volume"),
        );
    }
}

#[test]
fn a_coil_joins_the_core_it_wraps_into_one_solid() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    // a core of radius 9.5 from z = -1 to z = 21; a rectangular wire 3 wide centred on radius 10
    // covers 8.5 to 11.5 and is 2 tall, over 4 turns of pitch 5 (z from -1 to 21), so the inner
    // third of its width, 8.5 to 9.5 (centre 9, 1 wide), lies inside the core
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 9.5, "b": 22, "origin": [0, 0, -1]}),
    ));
    let made = run(
        &r,
        &mut s,
        "feature.add_coil",
        json!({"shape": "rectangular", "width": 3, "height": 2, "radius": 10, "pitch": 5,
               "turns": 4}),
    );
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 1, "{b:?}");
    assert_eq!(b[0]["solids"], json!(1));
    let inside = 1.0 * 2.0 * 2.0 * PI * 9.0 * 4.0;
    let want = PI * 9.5 * 9.5 * 22.0 + 3.0 * 2.0 * 2.0 * PI * 10.0 * 4.0 - inside;
    near(volume_of(&b[0]), want, 4e-3, "core and coil");
}

#[test]
fn a_coil_cut_leaves_a_groove_and_new_leaves_a_second_body() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 40}),
    ));
    // a round wire of radius 1 at radius 10, 5 turns of pitch 4 from z = 5: z from 4 to 26,
    // entirely inside the cylinder
    let args = |op: &str| {
        json!({"shape": "round", "wire_diameter": 2, "radius": 10, "pitch": 4, "turns": 5,
               "origin": [0, 0, 5], "operation": op})
    };
    let made = run(&r, &mut s, "feature.add_coil", args("cut"));
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 1);
    let coil_volume = PI * 1.0 * 2.0 * PI * 10.0 * 5.0;
    near(
        volume_of(&b[0]),
        PI * 400.0 * 40.0 - coil_volume,
        2e-3,
        "cylinder less coil",
    );

    // as a new body it stands beside it
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 40}),
    ));
    ok(&run(&r, &mut s, "feature.add_coil", args("new")));
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 2);
    near(volume_of(&b[0]), PI * 400.0 * 40.0, 1e-6, "cylinder");
    near(volume_of(&b[1]), coil_volume, 3e-3, "coil");
}

#[test]
fn a_coil_can_be_edited_and_undone() {
    let (r, mut s, made) = coil(ROUND());
    let id = ok(&made)["feature"].clone();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"turns": 3, "radius": 12, "handedness": "left"}}),
    ));
    let b = bodies(&r, &mut s);
    near(volume_of(&b[0]), PI * 2.0 * PI * 12.0 * 3.0, 3e-3, "edited");
    // left: the 3-turn coil has its centre of mass on the axis whatever the hand, so the hand
    // shows in a coil of three quarters
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"turns": 0.75}}),
    ));
    assert!(centre_of(&bodies(&r, &mut s)[0])[1] < -1.0);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    near(
        volume_of(&bodies(&r, &mut s)[0]),
        PI * 2.0 * PI * 10.0 * 6.0,
        3e-3,
        "back to the original",
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let measured = run(&r, &mut s, "part.measure", json!({}));
    let n = measured["result"]["bodies"].as_array().map_or(0, Vec::len);
    assert_eq!(n, 0, "undoing the feature removes the body: {measured}");
}

#[test]
fn a_wire_as_thick_as_the_pitch_is_refused_with_the_numbers() {
    let (_, _, made) = coil(json!({"wire_diameter": 5, "pitch": 5, "radius": 10, "turns": 3}));
    let e = error_of(&made);
    assert!(e.contains("wire diameter 5"), "{e}");
    assert!(e.contains("pitch 5"), "{e}");
    assert!(e.contains("overlap"), "{e}");
    let (_, _, made) = coil(json!({"wire_diameter": 6, "pitch": 5, "radius": 10, "turns": 3}));
    assert!(error_of(&made).contains("wire diameter 6"));
    // just inside is fine
    let (_, _, made) = coil(json!({"wire_diameter": 4.5, "pitch": 5, "radius": 10, "turns": 3}));
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    // a rectangle is limited by its height
    let (_, _, made) = coil(
        json!({"shape": "rectangular", "width": 1, "height": 5, "pitch": 5,
                                   "radius": 10, "turns": 3}),
    );
    let e = error_of(&made);
    assert!(e.contains("wire height 5") && e.contains("pitch 5"), "{e}");
}

#[test]
fn the_radius_must_exceed_half_the_wire() {
    let (_, _, made) = coil(json!({"wire_diameter": 4, "pitch": 5, "radius": 2, "turns": 3}));
    let e = error_of(&made);
    assert!(
        e.contains("radius 2") && e.contains("half the wire's diameter (2)"),
        "{e}"
    );
    let (_, _, made) = coil(
        json!({"shape": "rectangular", "width": 6, "height": 1, "pitch": 5,
                                   "radius": 3, "turns": 3}),
    );
    let e = error_of(&made);
    assert!(e.contains("radius 3") && e.contains("width"), "{e}");
    let (_, _, made) = coil(json!({"wire_diameter": 4, "pitch": 5, "radius": 2.1, "turns": 3}));
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
}

#[test]
fn the_turns_must_be_above_nothing_and_below_two_hundred() {
    for turns in [json!(0), json!(-1), json!(200), json!(250)] {
        let (_, _, made) =
            coil(json!({"wire_diameter": 1, "pitch": 5, "radius": 10, "turns": turns}));
        let e = error_of(&made);
        assert!(e.contains("above 0 and below 200"), "{turns}: {e}");
    }
}

#[test]
fn other_bad_input_is_named() {
    let (_, _, made) = coil(json!({"pitch": 0}));
    assert!(error_of(&made).contains("pitch must be positive"));
    let (_, _, made) = coil(json!({"wire_diameter": 0, "pitch": 5}));
    assert!(error_of(&made).contains("wire diameter must be positive"));
    let (_, _, made) = coil(json!({"axis": [0, 0, 0]}));
    assert!(error_of(&made).contains("axis needs a direction"));
    // an unknown shape or hand is not a coil at all
    let (_, _, made) = coil(json!({"shape": "square"}));
    assert_eq!(made["ok"], json!(false), "{made}");
    let (_, _, made) = coil(json!({"handedness": "sideways"}));
    assert_eq!(made["ok"], json!(false), "{made}");
    let (_, _, made) = coil(json!({"nonsense": 1}));
    assert_eq!(made["ok"], json!(false), "{made}");
}

#[test]
fn the_command_says_where_the_coil_goes_and_which_way_it_winds() {
    let (r, mut s) = setup();
    let all = ok(&run(&r, &mut s, "commands.list", json!({}))).clone();
    let this = all["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "feature.add_coil")
        .expect("feature.add_coil is registered")
        .clone();
    let text = this.to_string();
    for needle in [
        "origin",
        "axis",
        "right",
        "left",
        "counter-clockwise",
        "pitch",
    ] {
        assert!(text.contains(needle), "{needle} missing from {text}");
    }
}

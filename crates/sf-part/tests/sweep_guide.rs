#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sweep with a twist and with a guide curve, through the commands. The numbers are worked out
//! here: a square swept straight up 60 and turned keeps its area at every level (Cavalieri), so
//! the volume is area x 60; the centre of a thin slice at the top is the profile's centre turned
//! by the angle there, averaged over the slice (the integral of cos and sin, or Simpson's rule
//! for the guide's angle atan2(t, 1 - t)); a guide that sizes the square gives a square frustum.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

const H: f64 = 60.0;

/// A rectangle sketch on XY, and two 3D sketches each with one line.
fn parts(
    r: &CommandRegistry,
    s: &mut Session,
    c1: [f64; 2],
    c2: [f64; 2],
    guide: Option<[[f64; 3]; 2]>,
) -> (i64, i64, i64) {
    let sq = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sq, "corner1": c1, "corner2": c2}),
    ));
    let line = |r: &CommandRegistry, s: &mut Session, pts: [[f64; 3]; 2]| -> i64 {
        let id = ok(&run(r, s, "sketch.new_space", json!({})))["sketch"]
            .as_i64()
            .unwrap();
        ok(&run(
            r,
            s,
            "sketch.add_space_polyline",
            json!({"sketch": id, "points": pts}),
        ));
        id
    };
    let path = line(r, s, [[0.0, 0.0, 0.0], [0.0, 0.0, H]]);
    let g = guide.map_or(0, |g| line(r, s, g));
    (sq, path, g)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

/// The centre (x, y) of the top millimetre of the one body.
fn top_centre(r: &CommandRegistry, s: &mut Session) -> [f64; 2] {
    let id = ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 200, "b": 200, "c": 1, "origin": [-100, -100, H - 1.0],
               "operation": "intersect"}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let c = bodies(r, s)[0]["centre_of_mass"].clone();
    run(r, s, "feature.remove", json!({"feature": id}));
    [c[0].as_f64().unwrap(), c[1].as_f64().unwrap()]
}

#[test]
fn a_twisted_sweep_keeps_the_volume_and_turns_the_profile_round_the_path() {
    let (r, mut s) = setup();
    let (sq, path, _) = parts(&r, &mut s, [10.0, -5.0], [20.0, 5.0], None);
    let v = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "twist": "45 * 2"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let volume = bodies(&r, &mut s)[0]["volume"].as_f64().unwrap();
    assert!((volume - 6000.0).abs() < 6.0, "{volume}");
    // the centre (15, 0) is turned 88.5 to 90 degrees in the top millimetre
    let (a0, a1) = (88.5f64.to_radians(), 90f64.to_radians());
    let want = [
        15.0 * (a1.sin() - a0.sin()) / (a1 - a0),
        15.0 * (a0.cos() - a1.cos()) / (a1 - a0),
    ];
    let c = top_centre(&r, &mut s);
    assert!(
        (c[0] - want[0]).abs() < 0.03 && (c[1] - want[1]).abs() < 0.03,
        "{c:?} {want:?}"
    );
}

#[test]
fn a_guide_curve_turns_the_profile_towards_it() {
    let (r, mut s) = setup();
    // the guide from (30, 0, 0) to (0, 30, 60): at a share t of the height it is
    // at (30 (1 - t), 30 t), so the profile is turned atan2(t, 1 - t)
    let guide = [[30.0, 0.0, 0.0], [0.0, 30.0, H]];
    let (sq, path, g) = parts(&r, &mut s, [10.0, -5.0], [20.0, 5.0], Some(guide));
    let v = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "guide_id": g}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let volume = bodies(&r, &mut s)[0]["volume"].as_f64().unwrap();
    assert!((volume - 6000.0).abs() < 6.0, "{volume}");
    // the mean of 15 (cos, sin) of that angle over the top millimetre, by Simpson's rule
    let n = 200;
    let (t0, t1) = ((H - 1.0) / H, 1.0);
    let mut sum = [0.0, 0.0];
    for i in 0..=n {
        let t = t0 + (t1 - t0) * i as f64 / n as f64;
        let w = if i == 0 || i == n {
            1.0
        } else if i % 2 == 1 {
            4.0
        } else {
            2.0
        };
        let a = f64::atan2(t, 1.0 - t);
        sum[0] += w * a.cos();
        sum[1] += w * a.sin();
    }
    let want = [
        15.0 * sum[0] / (3.0 * n as f64),
        15.0 * sum[1] / (3.0 * n as f64),
    ];
    let c = top_centre(&r, &mut s);
    assert!(
        (c[0] - want[0]).abs() < 0.05 && (c[1] - want[1]).abs() < 0.05,
        "{c:?} {want:?}"
    );
}

#[test]
fn a_guide_that_sizes_the_profile_makes_a_frustum() {
    let (r, mut s) = setup();
    // from the corner (10, 10, 0) out to (20, 20, 60): 20 across grows to 40
    let guide = [[10.0, 10.0, 0.0], [20.0, 20.0, H]];
    let (sq, path, g) = parts(&r, &mut s, [-10.0, -10.0], [10.0, 10.0], Some(guide));
    let v = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "guide_id": g, "guide_mode": "scale"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let (a1, a2) = (400.0, 1600.0);
    let want = H / 3.0 * (a1 + a2 + f64::sqrt(a1 * a2));
    let volume = bodies(&r, &mut s)[0]["volume"].as_f64().unwrap();
    assert!((volume - want).abs() < 0.01 * want, "{volume} {want}");
}

#[test]
fn twist_and_guide_are_kept_in_the_file_left_out_when_unused_and_refused_together() {
    let (r, mut s) = setup();
    let guide = [[30.0, 0.0, 0.0], [0.0, 30.0, H]];
    let (sq, path, g) = parts(&r, &mut s, [-10.0, -10.0], [10.0, 10.0], Some(guide));
    let both = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "guide_id": g, "twist": 30}),
    );
    assert_eq!(both["ok"], json!(false), "{both}");
    assert!(both.to_string().contains("not both"), "{both}");
    let lonely = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "guide_mode": "scale"}),
    );
    assert_eq!(lonely["ok"], json!(false), "{lonely}");
    let v = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "guide_id": g, "guide_mode": "scale"}),
    );
    let id = ok(&v)["feature"].as_i64().unwrap();
    // a sizing guide that does not start on the rim is a build error that says so
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    assert!(v.to_string().contains("rim"), "{v}");
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).to_string();
    assert!(
        got.contains("\"guide_mode\":\"scale\"") && got.contains("\"guide_id\""),
        "{got}"
    );
    // the guide cannot be removed while the sweep uses it
    let gone = run(&r, &mut s, "feature.remove", json!({"feature": g}));
    assert_eq!(gone["ok"], json!(false), "{gone}");
    // switched to a twist: the guide goes, the twist is stored
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"guide_id": null, "guide_mode": null, "twist": 30}}),
    ));
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).to_string();
    let stored = ok(&run(&r, &mut s, "feature.get", json!({"feature": id})))["feature"].clone();
    assert!(stored["guide_id"].as_i64().unwrap_or(0) == 0, "{got}");
    assert!(
        stored["guide_mode"].as_str().is_none_or(|m| m == "orient"),
        "{got}"
    );
    assert_eq!(stored["twist"], json!("30"), "{got}");
    assert!(
        ok(&run(&r, &mut s, "part.rebuild", json!({})))["errors"]
            .as_array()
            .is_none_or(|e| e.is_empty())
    );
    // a plain sweep writes none of them
    let plain = run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path, "operation": "new"}),
    );
    let id = ok(&plain)["feature"].as_i64().unwrap();
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).to_string();
    assert!(!got.contains("twist") && !got.contains("guide"), "{got}");
}

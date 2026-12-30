#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 2 hole options, called the way an agent calls them: the depth of a blind hole measured to
//! the tip of its drill point, the conical (tapered) hole, and holes placed without circles: at
//! the points of a sketch, on a face at distances from two edges, and on a work point. Volumes are
//! worked out here from the formulas of cylinders, cones and frustums; the places from the sizes
//! of the box, by hand.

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

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn rebuild_text(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({}))).to_string()
}

/// A box `a` x 30 x 20 (`a` a parameter `len`, 40 to begin with) standing on the origin.
fn the_box(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "len", "expression": "40"}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "len", "b": 30, "c": 20}),
    ));
}

const BOX: f64 = 40.0 * 30.0 * 20.0;

/// The box with one circle at (20, 15) on its bottom and a hole made with `hole` (drilled up).
fn removed(hole: Value) -> f64 {
    let (r, mut s, made) = drilled(hole);
    ok(&made);
    BOX - volume(&r, &mut s)
}

fn drilled(hole: Value) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20.0, 15.0], "radius": 1.0}),
    ));
    let mut args = hole;
    args["sketch_id"] = sk;
    let made = run(&r, &mut s, "feature.add_hole", args);
    (r, s, made)
}

fn frustum(r1: f64, r2: f64, h: f64) -> f64 {
    PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

/// The round faces of the part: (radius, bounding box min, max).
fn round_faces(r: &CommandRegistry, s: &mut Session) -> Vec<(f64, [f64; 3], [f64; 3])> {
    let v = ok(&run(
        r,
        s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))
    .clone();
    v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let p = |k: &str| -> [f64; 3] {
                let a = &f["bbox"][k];
                [0, 1, 2].map(|i| a[i].as_f64().unwrap())
            };
            (f["radius"].as_f64().unwrap(), p("min"), p("max"))
        })
        .collect()
}

// ---------------------------------------------------------------- depth to the tip

#[test]
fn a_depth_to_the_tip_puts_the_point_inside_the_depth() {
    // 6 across, 10 to the tip of a 118 degree point: the point is h = 3 / tan 59 high, the full
    // diameter goes 10 - h
    let got = removed(json!({
        "diameter": 6, "through": false, "depth": 10, "drill_point": true, "depth_to": "tip"
    }));
    let h = 3.0 / 59.0_f64.to_radians().tan();
    let want = PI * 9.0 * (10.0 - h) + PI * 9.0 * h / 3.0;
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // measured to the shoulder, the same hole is h deeper and takes out a whole cylinder more
    let shoulder = removed(json!({
        "diameter": 6, "through": false, "depth": 10, "drill_point": true
    }));
    assert!(near(shoulder - got, PI * 9.0 * h, 1e-6), "{shoulder} {got}");
    // without a point the word changes nothing: a flat bottom 10 deep
    let flat = removed(json!({"diameter": 6, "through": false, "depth": 10, "depth_to": "tip"}));
    assert!(near(flat, PI * 9.0 * 10.0, 1e-6), "{flat}");
}

#[test]
fn a_depth_to_the_tip_shorter_than_the_point_is_refused() {
    // a 6 mm drill's point is 1.80 deep: 1.5 to the tip leaves nothing of the full diameter
    let (r, mut s, made) = drilled(json!({
        "diameter": 6, "through": false, "depth": 1.5, "drill_point": true, "depth_to": "tip"
    }));
    ok(&made);
    let text = rebuild_text(&r, &mut s);
    assert!(
        text.contains("leaves no room for the full diameter"),
        "{text}"
    );
}

// ---------------------------------------------------------------- tapered hole

#[test]
fn a_tapered_blind_hole_is_a_frustum_narrowing_inwards() {
    // 8 across at the surface, 10 deep, 5 degrees a side: 4 - 10 tan 5 at the bottom
    let got = removed(json!({"diameter": 8, "through": false, "depth": 10, "taper": 5}));
    let r2 = 4.0 - 10.0 * 5.0_f64.to_radians().tan();
    let want = frustum(4.0, r2, 10.0);
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // a straight hole of the same size takes more
    let straight = removed(json!({"diameter": 8, "through": false, "depth": 10}));
    assert!(straight > got + 1.0, "{straight} {got}");
}

#[test]
fn a_tapered_through_hole_is_widest_where_it_starts() {
    // drilled up from the bottom (z = 0) through the 20 of the box: 4 at the bottom, 4 - 20 tan 5 at the top
    let (r, mut s, made) = drilled(json!({"diameter": 8, "taper": 5}));
    ok(&made);
    let top = 4.0 - 20.0 * 5.0_f64.to_radians().tan();
    let got = BOX - volume(&r, &mut s);
    assert!(near(got, frustum(4.0, top, 20.0), 1e-6), "{got}");
    // the circle at the top of the hole has the smaller radius, the one at the bottom the larger
    for (radius, z) in [(top, 20.0), (4.0, 0.0)] {
        let edges = ok(&run(
            &r,
            &mut s,
            "model.edges",
            json!({"where": {"type": "circle", "radius": radius, "at": {"axis": "z", "value": z}}}),
        ))
        .clone();
        assert_eq!(edges["edges"].as_array().unwrap().len(), 1, "{edges}");
    }
}

#[test]
fn a_taper_with_a_drill_point_measured_to_the_tip() {
    // 6 across, 2 degrees, 10 to the tip of a 118 degree point: the full cone goes d, where
    // d + (3 - d tan 2) / tan 59 = 10
    let (s2, t59) = (2.0_f64.to_radians().tan(), 59.0_f64.to_radians().tan());
    let d = (10.0 - 3.0 / t59) / (1.0 - s2 / t59);
    let rb = 3.0 - d * s2;
    let want = frustum(3.0, rb, d) + PI * rb * rb * (rb / t59) / 3.0;
    let got = removed(json!({
        "diameter": 6, "through": false, "depth": 10, "taper": 2,
        "drill_point": true, "depth_to": "tip"
    }));
    assert!(near(got, want, 1e-6), "{got} against {want}");
    assert!(near(d + rb / t59, 10.0, 1e-12));
}

#[test]
fn plain_errors_for_a_taper_that_closes_up_is_too_steep_or_is_tapped() {
    for (hole, says) in [
        (json!({"diameter": 4, "taper": 30}), "closes up"),
        (
            json!({"diameter": 4, "through": false, "depth": 10, "taper": 30}),
            "closes up",
        ),
        (json!({"diameter": 4, "taper": 45}), "from 0 up to 45"),
        (json!({"diameter": 4, "taper": -2}), "from 0 up to 45"),
        (
            json!({"standard": "M8", "purpose": "tapped", "taper": 2}),
            "cannot also be tapered",
        ),
    ] {
        let (r, mut s, made) = drilled(hole.clone());
        ok(&made);
        let text = rebuild_text(&r, &mut s);
        assert!(text.contains(says), "{hole}: {text}");
    }
}

// ---------------------------------------------------------------- placement

#[test]
fn holes_at_the_points_of_a_sketch() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    for p in [[10.0, 10.0], [30.0, 20.0]] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_point",
            json!({"sketch": sk, "at": p}),
        ));
    }
    // a circle in the same sketch is not a place when the points are asked for
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20.0, 15.0], "radius": 1.0}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"sketch_id": sk, "placement": "sketch_points", "diameter": 4}),
    ));
    let got = BOX - volume(&r, &mut s);
    assert!(near(got, 2.0 * PI * 4.0 * 20.0, 1e-6), "{got}");
    let mut at: Vec<[f64; 2]> = round_faces(&r, &mut s)
        .iter()
        .map(|(_, lo, hi)| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
        .collect();
    at.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert!(
        near(at[0][0], 10.0, 1e-6) && near(at[0][1], 10.0, 1e-6),
        "{at:?}"
    );
    assert!(
        near(at[1][0], 30.0, 1e-6) && near(at[1][1], 20.0, 1e-6),
        "{at:?}"
    );
}

#[test]
fn a_hole_from_two_edges_sits_at_the_distances_and_follows_the_edges() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    // on the top: 7 from the back edge (y = 30) and 12 from the right edge (x = len), so by hand
    // the centre is at x = len - 12 = 28, y = 30 - 7 = 23
    let v = run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({
            "placement": "two_edges",
            "face": {"near": [20, 15, 20]},
            "edge1": {"near": [20, 30, 20]}, "distance1": 7,
            "edge2": {"near": [40, 15, 20]}, "distance2": 12,
            "diameter": 4
        }),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let check = |r: &CommandRegistry, s: &mut Session, x: f64, len: f64| {
        let faces = round_faces(r, s);
        assert_eq!(faces.len(), 1, "{faces:?}");
        let (radius, lo, hi) = faces[0];
        assert!(near(radius, 2.0, 1e-9));
        assert!(near((lo[0] + hi[0]) / 2.0, x, 1e-6), "{lo:?} {hi:?}");
        assert!(near((lo[1] + hi[1]) / 2.0, 23.0, 1e-6), "{lo:?} {hi:?}");
        // drilled down from the top, through the 20 of the box
        assert!(
            near(lo[2], 0.0, 1e-6) && near(hi[2], 20.0, 1e-6),
            "{lo:?} {hi:?}"
        );
        let got = len * 30.0 * 20.0 - volume(r, s);
        assert!(near(got, PI * 4.0 * 20.0, 1e-6), "{got}");
    };
    check(&r, &mut s, 28.0, 40.0);
    // the box grows to 50 long: the right edge moves and the hole with it, 12 from it
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "len", "expression": "50"}),
    ));
    check(&r, &mut s, 38.0, 50.0);
    // a distance is an expression and can be edited
    let id = v["result"]["feature"].clone();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"distance2": "len / 5"}}),
    ));
    check(&r, &mut s, 40.0, 50.0);
}

#[test]
fn plain_errors_for_two_edges_that_run_the_same_way_or_a_centre_off_the_face() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({
            "placement": "two_edges",
            "face": {"near": [20, 15, 20]},
            "edge1": {"near": [20, 30, 20]}, "distance1": 7,
            "edge2": {"near": [20, 0, 20]}, "distance2": 7,
            "diameter": 4
        }),
    );
    assert!(v.to_string().contains("run the same way"), "{v}");
    let v = run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({
            "placement": "two_edges",
            "face": {"near": [20, 15, 20]},
            "edge1": {"near": [20, 30, 20]}, "distance1": 70,
            "edge2": {"near": [40, 15, 20]}, "distance2": 7,
            "diameter": 4
        }),
    );
    assert!(v.to_string().contains("is not on the face"), "{v}");
    // the command says what it needs before anything is built
    let v = run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"placement": "two_edges", "face": {"near": [20, 15, 20]}}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(v.to_string().contains("edge1"), "{v}");
}

#[test]
fn a_hole_on_a_work_point_at_a_corner_takes_a_quarter_and_one_above_the_face_drops_onto_it() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    // a work point at the corner where the top's front edge starts or ends: both are corners
    ok(&run(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"mode": "vertex", "edge": {"near": [20, 0, 20]}, "end": "start", "name": "Corner"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"placement": "work_point", "point": "Corner", "face": {"near": [20, 15, 20]},
               "diameter": 4}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // a quarter of a 4 mm hole, 20 long, at the corner
    let got = BOX - volume(&r, &mut s);
    assert!(near(got, PI * 4.0 * 20.0 / 4.0, 1e-6), "{got}");

    // a point floating 15 over the top at (10, 5) drops onto the top: a whole hole there
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"mode": "xyz", "xyz": [10, 5, 35], "name": "Above"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"placement": "work_point", "point": "Above", "face": {"near": [20, 15, 20]},
               "diameter": 4, "through": false, "depth": 6}),
    ));
    let got = BOX - volume(&r, &mut s);
    assert!(near(got, PI * 4.0 * 6.0, 1e-6), "{got}");
    let (_, lo, hi) = round_faces(&r, &mut s)[0];
    assert!(near((lo[0] + hi[0]) / 2.0, 10.0, 1e-6) && near((lo[1] + hi[1]) / 2.0, 5.0, 1e-6));
    assert!(
        near(lo[2], 14.0, 1e-6) && near(hi[2], 20.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // a name that is not there is said plainly
    ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"placement": "work_point", "point": "Nowhere", "face": {"near": [20, 15, 20]}}),
    ));
    let text = rebuild_text(&r, &mut s);
    assert!(text.contains("no work point `Nowhere`"), "{text}");
}

#[test]
fn a_placed_hole_survives_save_and_open() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({
            "placement": "two_edges",
            "face": {"near": [20, 15, 20]},
            "edge1": {"near": [20, 30, 20]}, "distance1": 7,
            "edge2": {"near": [40, 15, 20]}, "distance2": 12,
            "diameter": 4, "taper": 3, "through": false, "depth": 8,
            "drill_point": true, "depth_to": "tip"
        }),
    ));
    let before = volume(&r, &mut s);
    let dir = std::env::temp_dir().join(format!("sf-hole-place-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "placed"})));
    let (r2, mut s2) = setup();
    s2.project_dir = Some(dir.clone());
    ok(&run(
        &r2,
        &mut s2,
        "document.open",
        json!({"path": "placed.sforge"}),
    ));
    let after = volume(&r2, &mut s2);
    std::fs::remove_dir_all(&dir).ok();
    assert!(near(before, after, 1e-9), "{before} {after}");
}

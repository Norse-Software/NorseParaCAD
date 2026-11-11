#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sketches in space (3D sketches) through the commands: drawing, constraining, the path a
//! sweep and a pattern follow, undo, redo, save and reopen. The expected numbers are worked out
//! here: a polyline with legs (0,0,0)-(0,0,10)-(10,0,10) is 10 + 10 = 20 long, and a 2 x 2
//! square swept along it with a mitred bend fills 4 x 20.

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

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["message"].as_str().unwrap_or("").to_owned()
}

fn space(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new_space", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    ok(&run(r, s, "sketch.space_info", json!({"sketch": sk}))).clone()
}

fn total_volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

const LEGS: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 10.0]];

/// A 2 x 2 square about the origin on XY (square to the path's first leg) and the path.
fn square_and_path(r: &CommandRegistry, s: &mut Session) -> (i64, i64) {
    let sq = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sq, "corner1": [-1, -1], "corner2": [1, 1]}),
    ));
    let path = space(r, s);
    ok(&run(
        r,
        s,
        "sketch.add_space_polyline",
        json!({"sketch": path, "points": LEGS}),
    ));
    (sq, path)
}

#[test]
fn a_polyline_in_space_is_twenty_long_and_a_square_swept_along_it_fills_four_times_twenty() {
    let (r, mut s) = setup();
    let (sq, path) = square_and_path(&r, &mut s);
    let i = info(&r, &mut s, path);
    let legs: f64 = LEGS
        .windows(2)
        .map(|w| {
            ((w[1][0] - w[0][0]).powi(2)
                + (w[1][1] - w[0][1]).powi(2)
                + (w[1][2] - w[0][2]).powi(2))
            .sqrt()
        })
        .sum();
    assert_eq!(legs, 20.0);
    assert!((i["path_length"].as_f64().unwrap() - legs).abs() < 1e-9);
    assert_eq!(i["points"].as_array().unwrap().len(), 3);
    assert_eq!(i["status"]["degrees_of_freedom"], json!(9));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path}),
    ));
    let v = total_volume(&r, &mut s);
    // the square is 2 x 2 = 4; the mitre at the bend gains on the outside what it loses inside
    let want = 2.0 * 2.0 * legs;
    assert!((v - want).abs() < 0.01 * want, "volume {v}, want {want}");
}

#[test]
fn constraints_in_space_move_the_path_and_the_sweep_follows() {
    let (r, mut s) = setup();
    let (sq, path) = square_and_path(&r, &mut s);
    let i = info(&r, &mut s, path);
    let pts: Vec<u64> = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_u64().unwrap())
        .collect();
    let lines: Vec<u64> = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_u64().unwrap())
        .collect();
    let c = |kind: &str, extra: Value| {
        let mut a = json!({"sketch": path, "kind": kind});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c("fix", json!({"points": [pts[0]]})),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c(
            "parallel_axis",
            json!({"entities": [lines[0]], "axis": "z"}),
        ),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c(
            "parallel_axis",
            json!({"entities": [lines[1]], "axis": "x"}),
        ),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c("equal", json!({"entities": [lines[0], lines[1]]})),
    ));
    let d = ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c("distance", json!({"points": [pts[0], pts[1]], "value": 15})),
    ))
    .clone();
    assert_eq!(d["name"], json!("d1"));
    assert_eq!(d["status"]["degrees_of_freedom"], json!(0), "{d}");
    // 15 + 15
    assert!((d["path_length"].as_f64().unwrap() - 30.0).abs() < 1e-6);
    ok(&run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path}),
    ));
    assert!((total_volume(&r, &mut s) - 4.0 * 30.0).abs() < 1.2);
    // the dimension follows a parameter
    ok(&run(
        &r,
        &mut s,
        "sketch.set_space_dimension",
        json!({"sketch": path, "constraint": d["constraint"], "value": 12}),
    ));
    assert!((total_volume(&r, &mut s) - 4.0 * 24.0).abs() < 1.0);
    // a point on a named plane
    let p = ok(&run(
        &r,
        &mut s,
        "sketch.add_space_point",
        json!({"sketch": path, "at": [3, 4, 5]}),
    ))["points"][0]
        .as_u64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        c("on_plane", json!({"points": [p], "plane": "XY"})),
    ));
    let at = info(&r, &mut s, path)["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"] == json!(p))
        .unwrap()["at"]
        .clone();
    assert!(at[2].as_f64().unwrap().abs() < 1e-6, "{at}");
}

#[test]
fn spheres_repeated_along_a_path_in_space_sit_on_it() {
    let (r, mut s) = setup();
    let ball = ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 1, "origin": [0, 0, 0]}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let path = space(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_space_polyline",
        json!({"sketch": path, "points": LEGS}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [ball], "path_id": path, "count1": 3, "spacing1": 10}),
    ));
    // three balls, 10 apart along the path: at its start, its bend and its end
    let v = total_volume(&r, &mut s);
    let one = 4.0 / 3.0 * std::f64::consts::PI;
    assert!((v - 3.0 * one).abs() < 1e-3 * v, "{v}");
    let faces = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "sphere"}}),
    ))["faces"]
        .clone();
    let mut centres: Vec<[f64; 3]> = faces
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let c = &f["centre"];
            [
                c[0].as_f64().unwrap(),
                c[1].as_f64().unwrap(),
                c[2].as_f64().unwrap(),
            ]
        })
        .collect();
    centres.sort_by(|a, b| (a[0] + a[2]).total_cmp(&(b[0] + b[2])));
    assert_eq!(centres.len(), 3, "{centres:?}");
    for (c, want) in centres.iter().zip(LEGS) {
        let d =
            ((c[0] - want[0]).powi(2) + (c[1] - want[1]).powi(2) + (c[2] - want[2]).powi(2)).sqrt();
        assert!(d < 1e-3, "{c:?} vs {want:?}");
    }
}

#[test]
fn a_space_sketch_survives_undo_redo_save_and_reopen() {
    let d = std::env::temp_dir().join(format!("sf-space-sketch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (r, mut s) = setup();
    s.project_dir = Some(d);
    let (sq, path) = square_and_path(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_space_arc",
        json!({"sketch": path, "start": [10, 0, 10], "through": [15, 0, 15], "end": [20, 0, 10]}),
    ));
    // the arc through those three is half a circle of radius 5
    let long = 20.0 + std::f64::consts::PI * 5.0;
    assert!((info(&r, &mut s, path)["path_length"].as_f64().unwrap() - long).abs() < 1e-9);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!((info(&r, &mut s, path)["path_length"].as_f64().unwrap() - 20.0).abs() < 1e-9);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!((info(&r, &mut s, path)["path_length"].as_f64().unwrap() - long).abs() < 1e-9);
    ok(&run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": path}),
    ));
    let v = total_volume(&r, &mut s);
    ok(&run(&r, &mut s, "document.save", json!({"path": "space"})));
    let opened = run(&r, &mut s, "document.open", json!({"path": "space.sforge"}));
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    let again = ok(&run(
        &r,
        &mut s,
        "sketch.space_info",
        json!({"doc": doc, "sketch": path}),
    ))
    .clone();
    assert!((again["path_length"].as_f64().unwrap() - long).abs() < 1e-9);
    let v2: f64 = ok(&run(&r, &mut s, "part.measure", json!({"doc": doc})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!((v - v2).abs() < 1e-6 * v);
    assert!((v - 4.0 * long).abs() < 0.02 * 4.0 * long, "{v}");
}

#[test]
fn plain_english_refusals() {
    let (r, mut s) = setup();
    let path = space(&r, &mut s);
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.add_space_line",
        json!({"sketch": sk, "from": [0, 0, 0], "to": [1, 0, 0]}),
    ));
    assert!(m.contains("not a 3D sketch"), "{m}");
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.add_space_line",
        json!({"sketch": path, "from": [0, 0, 0], "to": [0, 0, 0]}),
    ));
    assert!(m.contains("two different ends"), "{m}");
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.add_space_arc",
        json!({"sketch": path, "start": [0, 0, 0], "through": [1, 1, 1], "end": [2, 2, 2]}),
    ));
    assert!(m.contains("one line"), "{m}");
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_space_line",
        json!({"sketch": path, "from": [0, 0, 0], "to": [1, 0, 0]}),
    ))["entities"][0]
        .clone();
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        json!({"sketch": path, "kind": "parallel_axis", "entities": [l]}),
    ));
    assert!(m.contains("needs `axis`"), "{m}");
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        json!({"sketch": path, "kind": "parallel_axis", "entities": [l], "axis": "w"}),
    ));
    assert!(m.contains("x`, `y` or `z"), "{m}");
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.constrain_space",
        json!({"sketch": path, "kind": "on_plane", "points": [1], "plane": "Nowhere"}),
    ));
    assert!(m.contains("no plane"), "{m}");
    // a 2D command on a 3D sketch says what it is
    let m = refused(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": path, "from": [0, 0], "to": [1, 0]}),
    ));
    assert!(m.contains("not a sketch"), "{m}");
}

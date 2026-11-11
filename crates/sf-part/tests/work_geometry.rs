#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Work geometry (planes, axes, points, coordinate systems) and the new ways to place the copies
//! of a pattern. Every number is worked out here from the geometry, not taken from the crate:
//! the plane through (0,0,10), (1,0,10), (0,1,10) is z = 10; an axis through two points runs along
//! their difference; five holes 20 apart along a 100 mm path are at x = 10, 30, 50, 70, 90.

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
    let dir = std::env::temp_dir().join(format!(
        "sf-workgeo-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir);
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["message"].as_str().unwrap().to_owned()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| close(a[i], b[i]))
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn start() -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    (r, s)
}

/// Add a feature; returns what the add said. A feature that does not build is reported by
/// `part.rebuild`, which the tests read when they need the error.
fn add(r: &CommandRegistry, s: &mut Session, command: &str, args: Value) -> Value {
    run(r, s, command, args)
}

fn made(v: &Value) -> i64 {
    ok(v)["feature"].as_i64().unwrap()
}

fn plate(r: &CommandRegistry, s: &mut Session) {
    ok(&add(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    ));
}

fn geometry(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.work_geometry", json!({})))
}

fn find<'a>(list: &'a Value, key: &str, name: &str) -> &'a Value {
    list[key]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == name)
        .unwrap_or_else(|| panic!("no {key} called {name} in {list}"))
}

fn point(r: &CommandRegistry, s: &mut Session, name: &str, at: [f64; 3]) {
    ok(&add(
        r,
        s,
        "feature.add_work_point",
        json!({"name": name, "mode": "xyz", "xyz": at}),
    ));
}

// ------------------------------------------------------------------ planes

#[test]
fn a_plane_through_three_points_is_the_plane_they_lie_in() {
    let (r, mut s) = start();
    point(&r, &mut s, "A", [0.0, 0.0, 10.0]);
    point(&r, &mut s, "B", [1.0, 0.0, 10.0]);
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "C", "mode": "xyz", "xyz": [0, 1, "5 + 5"]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Top", "kind": "three_points", "p1": "A", "p2": "B", "p3": "C"}),
    ));
    let g = geometry(&r, &mut s);
    let p = find(&g, "planes", "Top");
    let n = v3(&p["normal"]);
    // z = 10: the normal is along z, and the origin and the other two points are at height 10
    assert!(
        close(n[0], 0.0) && close(n[1], 0.0) && close(n[2].abs(), 1.0),
        "{p}"
    );
    assert!(close(v3(&p["origin"])[2], 10.0), "{p}");
    // typed numbers work as well as names
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Slope", "kind": "three_points", "p1": [0, 0, 0], "p2": [10, 0, 0], "p3": [0, 10, 10]}),
    ));
    let g = geometry(&r, &mut s);
    let n = v3(&find(&g, "planes", "Slope")["normal"]);
    // contains the x axis and the direction (0, 1, 1): normal is along (0, -1, 1) / sqrt 2
    let s2 = 0.5f64.sqrt();
    assert!(
        close(n[0], 0.0) && close(n[1].abs(), s2) && close(n[2].abs(), s2) && n[1] * n[2] < 0.0,
        "{n:?}"
    );
}

#[test]
fn three_points_on_one_line_are_refused_in_plain_words() {
    let (r, mut s) = start();
    let v = add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"kind": "three_points", "p1": [0, 0, 0], "p2": [1, 1, 1], "p3": [2, 2, 2]}),
    );
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("lie on one line"), "{v} {rebuilt}");
    let v = add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"kind": "three_points", "p1": [0, 0, 0], "p2": "Nowhere", "p3": [2, 2, 2]}),
    );
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        rebuilt.contains("no work point called `Nowhere`"),
        "{v} {rebuilt}"
    );
}

#[test]
fn a_plane_at_an_angle_is_the_base_plane_turned_about_the_axis() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Hinge", "from": [0, 5, 0], "to": [10, 5, 0]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Tilted", "kind": "angle", "base": "XY", "about_axis": "Hinge", "angle": 30}),
    ));
    let g = geometry(&r, &mut s);
    let p = find(&g, "planes", "Tilted");
    // XY turned 30 degrees about the +x line through (0, 5, 0): the normal z becomes (0, -sin 30, cos 30)
    let n = v3(&p["normal"]);
    assert!(close3(n, [0.0, -0.5, 0.75f64.sqrt()]), "{n:?}");
    // the hinge line stays in the plane: the origin (0, 0, 0) turned about the line
    let o = v3(&p["origin"]);
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    // the vector from the line to the origin is (0, -5, 0); turned about +x it becomes (0, -5c, -5sn)
    assert!(close3(o, [0.0, 5.0 - 5.0 * c, -5.0 * sn]), "{o:?}");
    // and a world axis by its letter
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "About Y", "kind": "angle", "base": "XY", "about_axis": "Y", "angle": 90}),
    ));
    let g = geometry(&r, &mut s);
    assert!(close3(
        v3(&find(&g, "planes", "About Y")["normal"]),
        [1.0, 0.0, 0.0]
    ));
}

#[test]
fn a_plane_at_an_angle_about_an_edge() {
    let (r, mut s) = start();
    plate(&r, &mut s);
    // the vertical edge at the origin (x 0, y 0), turned about by 90 degrees from the plane XZ
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Turned", "kind": "angle", "base": "YZ", "about_edge": {"near": [0, 0, 10]}, "angle": 90}),
    ));
    let g = geometry(&r, &mut s);
    let p = find(&g, "planes", "Turned");
    // YZ has the normal +x; turned 90 degrees about the z line it points along +y
    assert!(close3(v3(&p["normal"]), [0.0, 1.0, 0.0]), "{p}");
    assert!(
        close(v3(&p["origin"])[0], 0.0) && close(v3(&p["origin"])[1], 0.0),
        "{p}"
    );
}

#[test]
fn a_plane_tangent_to_a_cylinder_touches_it_at_the_side_asked_for() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "East", "kind": "tangent", "face": {"where": {"type": "cylinder"}}, "at": [20, 0, 5]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "South", "kind": "tangent", "face": {"where": {"type": "cylinder"}}, "at": [0, -50, 5]}),
    ));
    let g = geometry(&r, &mut s);
    let east = find(&g, "planes", "East");
    assert!(
        close3(v3(&east["normal"]), [1.0, 0.0, 0.0]) && close(v3(&east["origin"])[0], 10.0),
        "{east}"
    );
    let south = find(&g, "planes", "South");
    assert!(
        close3(v3(&south["normal"]), [0.0, -1.0, 0.0]) && close(v3(&south["origin"])[1], -10.0),
        "{south}"
    );
    // a flat face has nothing to touch along a line
    let (r, mut s) = start();
    plate(&r, &mut s);
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"kind": "tangent", "face": {"near": [10, 10, 20]}}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("not a cylinder"), "{rebuilt}");
}

#[test]
fn the_plane_between_two_planes() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "High", "offset": 10}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Half", "kind": "midplane", "plane1": "XY", "plane2": "High"}),
    ));
    // not parallel: the plane that splits the angle between XY and YZ
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Bisector", "kind": "midplane", "plane1": "XY", "plane2": "YZ"}),
    ));
    let g = geometry(&r, &mut s);
    let half = find(&g, "planes", "Half");
    assert!(
        close(v3(&half["origin"])[2], 5.0) && close(v3(&half["normal"])[2].abs(), 1.0),
        "{half}"
    );
    let b = find(&g, "planes", "Bisector");
    let s2 = 0.5f64.sqrt();
    assert!(
        close3(v3(&b["normal"]), [s2, 0.0, s2]) && close3(v3(&b["origin"]), [0.0; 3]),
        "{b}"
    );
}

// ------------------------------------------------------------------ axes

#[test]
fn an_axis_through_two_points_runs_along_their_difference() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "A1", "from": [1, 2, 3], "to": [1, 2, 13]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "A2", "from": [0, 0, 0], "to": [3, 4, 0]}),
    ));
    let g = geometry(&r, &mut s);
    let a1 = find(&g, "axes", "A1");
    assert!(
        close3(v3(&a1["direction"]), [0.0, 0.0, 1.0]) && close3(v3(&a1["origin"]), [1.0, 2.0, 3.0]),
        "{a1}"
    );
    assert!(close3(
        v3(&find(&g, "axes", "A2")["direction"]),
        [0.6, 0.8, 0.0]
    ));
    // the same point twice has no direction
    let v = add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"from": [1, 1, 1], "to": [1, 1, 1]}),
    );
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("the same point"), "{v} {rebuilt}");
}

#[test]
fn axes_from_an_edge_a_round_face_two_planes_and_a_face() {
    let (r, mut s) = start();
    plate(&r, &mut s);
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Edge", "mode": "edge", "edge": {"near": [0, 0, 10]}}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Normal", "mode": "face_normal", "face": {"near": [10, 10, 20]}, "at": [10, 10, 20]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Shelf", "offset": 5}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Cross", "mode": "planes", "plane1": "Shelf", "plane2": "YZ"}),
    ));
    let g = geometry(&r, &mut s);
    let edge = find(&g, "axes", "Edge");
    let d = v3(&edge["direction"]);
    assert!(close(d[2].abs(), 1.0), "{edge}");
    assert!(
        close(v3(&edge["origin"])[0], 0.0) && close(v3(&edge["origin"])[1], 0.0),
        "{edge}"
    );
    let n = find(&g, "axes", "Normal");
    assert!(
        close3(v3(&n["origin"]), [10.0, 10.0, 20.0])
            && close3(v3(&n["direction"]), [0.0, 0.0, 1.0]),
        "{n}"
    );
    // z = 5 meets x = 0 along y
    let c = find(&g, "axes", "Cross");
    assert!(
        close(v3(&c["direction"])[1].abs(), 1.0)
            && close(v3(&c["origin"])[0], 0.0)
            && close(v3(&c["origin"])[2], 5.0),
        "{c}"
    );
    // a plane that is not through the origin: z = 5 meets x = 7 along y, through (7, 0, 5)
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Wall", "base": "YZ", "offset": 7}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Cross2", "mode": "planes", "plane1": "Shelf", "plane2": "Wall"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Cross3", "mode": "planes", "plane1": "Wall", "plane2": "Shelf"}),
    ));
    let g = geometry(&r, &mut s);
    for name in ["Cross2", "Cross3"] {
        let c = find(&g, "axes", name);
        assert!(
            close(v3(&c["direction"])[1].abs(), 1.0)
                && close(v3(&c["origin"])[0], 7.0)
                && close(v3(&c["origin"])[2], 5.0),
            "{c}"
        );
    }
    // the axis of a round face
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30, "origin": [7, 8, 0]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Shaft", "mode": "cylinder", "face": {"where": {"type": "cylinder"}}}),
    ));
    let g = geometry(&r, &mut s);
    let a = find(&g, "axes", "Shaft");
    assert!(
        close(v3(&a["direction"])[2].abs(), 1.0)
            && close(v3(&a["origin"])[0], 7.0)
            && close(v3(&a["origin"])[1], 8.0),
        "{a}"
    );
    // a flat face has no axis; two parallel planes do not meet
    let (r, mut s) = start();
    plate(&r, &mut s);
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Bad", "mode": "cylinder", "face": {"near": [10, 10, 20]}}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Up", "offset": 3}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Never", "mode": "planes", "plane1": "XY", "plane2": "Up"}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        rebuilt.contains("not round") && rebuilt.contains("are parallel"),
        "{rebuilt}"
    );
}

// ------------------------------------------------------------------ points

#[test]
fn points_on_edges_and_where_an_axis_meets_a_plane() {
    let (r, mut s) = start();
    plate(&r, &mut s);
    let along_x = json!({"where": {"type": "line", "direction": "x"}, "near": [20, 0, 0]});
    let _ = along_x;
    let pick = json!({"near": [20, 0, 0]});
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Start", "mode": "vertex", "edge": pick, "end": "start"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "End", "mode": "vertex", "edge": pick, "end": "end"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Mid", "mode": "midpoint", "edge": pick}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Quarter", "mode": "on_edge", "edge": pick, "distance": "10"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Back", "mode": "on_edge", "edge": pick, "distance": 5, "from_end": true}),
    ));
    let g = geometry(&r, &mut s);
    let p = |n: &str| v3(&find(&g, "points", n)["at"]);
    let (a, b) = (p("Start"), p("End"));
    // the edge is the 40 long one at y 0, z 0: its ends are (0, 0, 0) and (40, 0, 0)
    let ends = [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]];
    assert!(
        (close3(a, ends[0]) && close3(b, ends[1])) || (close3(a, ends[1]) && close3(b, ends[0])),
        "{a:?} {b:?}"
    );
    assert!(close3(p("Mid"), [20.0, 0.0, 0.0]));
    let dist =
        |u: [f64; 3], v: [f64; 3]| ((0..3).map(|i| (u[i] - v[i]).powi(2)).sum::<f64>()).sqrt();
    assert!(
        close(dist(p("Quarter"), a), 10.0) && close(p("Quarter")[1], 0.0),
        "{:?}",
        p("Quarter")
    );
    assert!(close(dist(p("Back"), b), 5.0), "{:?}", p("Back"));
    // an axis through two of them meets a plane at the point worked out here
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Up", "mode": "xyz", "xyz": [3, 4, 1]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Up2", "mode": "xyz", "xyz": [3, 4, 2]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Rod", "from": "Up", "to": "Up2"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Level", "offset": 7}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Hit", "mode": "axis_plane", "axis": "Rod", "plane": "Level"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Hit0", "mode": "axis_plane", "axis": "Z", "plane": "Level"}),
    ));
    let g = geometry(&r, &mut s);
    assert!(close3(
        v3(&find(&g, "points", "Hit")["at"]),
        [3.0, 4.0, 7.0]
    ));
    assert!(close3(
        v3(&find(&g, "points", "Hit0")["at"]),
        [0.0, 0.0, 7.0]
    ));
    // a slanted axis along (1, 0, 1) from the origin climbs 7 while going 7 across: it meets z = 7 at (7, 0, 7)
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Slant", "from": [0, 0, 0], "to": [1, 0, 1]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Hit2", "mode": "axis_plane", "axis": "Slant", "plane": "Level"}),
    ));
    let g = geometry(&r, &mut s);
    assert!(
        close3(v3(&find(&g, "points", "Hit2")["at"]), [7.0, 0.0, 7.0]),
        "{g}"
    );
    // too far along the edge, and an axis parallel to the plane
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Far", "mode": "on_edge", "edge": pick, "distance": 50}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Never", "mode": "axis_plane", "axis": "X", "plane": "Level"}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        rebuilt.contains("does not fit on the edge, which is 40.000 long"),
        "{rebuilt}"
    );
    assert!(rebuilt.contains("parallel to the plane"), "{rebuilt}");
}

#[test]
fn a_point_on_an_edge_follows_the_parameters() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "width", "expression": 40}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    ));
    let pick = json!({"near": [20, 0, 0]});
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Mid", "mode": "midpoint", "edge": pick}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Third", "mode": "on_edge", "edge": pick, "distance": "width / 4"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Start", "mode": "vertex", "edge": pick, "end": "start"}),
    ));
    for width in [40.0, 64.0, 100.0] {
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "width", "expression": width}),
        ));
        let g = geometry(&r, &mut s);
        let p = |n: &str| v3(&find(&g, "points", n)["at"]);
        assert!(
            close3(p("Mid"), [width / 2.0, 0.0, 0.0]),
            "width {width}: {:?}",
            p("Mid")
        );
        assert!(
            close((p("Third")[0] - p("Start")[0]).abs(), width / 4.0),
            "width {width}: {:?} {:?}",
            p("Third"),
            p("Start")
        );
    }
}

// ------------------------------------------------------------------ coordinate systems

#[test]
fn a_coordinate_system_brings_three_planes_a_sketch_can_be_drawn_on() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_ucs",
        json!({"name": "Fixture", "origin": [5, 5, 5], "x_dir": [0, 1, 0], "y_dir": [-1, 0, 0]}),
    ));
    let g = geometry(&r, &mut s);
    let u = find(&g, "coordinate_systems", "Fixture");
    // z = x cross y = (0,1,0) x (-1,0,0) = (0,0,1)
    assert!(
        close3(v3(&u["z"]), [0.0, 0.0, 1.0])
            && close3(v3(&u["x"]), [0.0, 1.0, 0.0])
            && close3(v3(&u["y"]), [-1.0, 0.0, 0.0]),
        "{u}"
    );
    let xy = find(&g, "planes", "Fixture XY");
    assert!(
        close3(v3(&xy["origin"]), [5.0; 3])
            && close3(v3(&xy["normal"]), [0.0, 0.0, 1.0])
            && close3(v3(&xy["x_dir"]), [0.0, 1.0, 0.0]),
        "{xy}"
    );
    // a rectangle 10 along the system's X and 20 along its Y, 5 thick: u is world y, v is world -x
    let sk = ok(&run(
        &r,
        &mut s,
        "sketch.new",
        json!({"plane": "Fixture XY"}),
    ))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[0, 0], [10, 0], [10, 20], [0, 20]], "closed": true}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5}),
    ));
    let m = ok(&run(&r, &mut s, "part.measure", json!({})));
    let b = &m["bodies"][0];
    assert!(close(b["volume"].as_f64().unwrap(), 1000.0), "{b}");
    assert!(
        close3(v3(&b["bbox"]["min"]), [-15.0, 5.0, 5.0])
            && close3(v3(&b["bbox"]["max"]), [5.0, 15.0, 10.0]),
        "{b}"
    );
    // a system with X and Y along one line is refused in plain words
    ok(&add(
        &r,
        &mut s,
        "feature.add_ucs",
        json!({"name": "Flat", "x_dir": [1, 0, 0], "y_dir": [2, 0, 0]}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("point along the same line"), "{rebuilt}");
}

// ------------------------------------------------------------------ patterns

/// A post of radius 3 standing on the XY plane at x, y.
fn post(r: &CommandRegistry, s: &mut Session, x: f64, y: f64) -> i64 {
    made(&add(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10, "origin": [x, y, 0], "operation": "join"}),
    ))
}

/// Where the round faces of the part are: the (x, y) of the axis of each, sorted.
fn posts(r: &CommandRegistry, s: &mut Session) -> Vec<(f64, f64)> {
    let f = ok(&run(
        r,
        s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"]
        .clone();
    let mut out: Vec<(f64, f64)> = f
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["centre"][0].as_f64().unwrap(),
                x["centre"][1].as_f64().unwrap(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

fn same(found: &[(f64, f64)], want: &[(f64, f64)]) {
    assert_eq!(found.len(), want.len(), "{found:?} vs {want:?}");
    for (a, b) in found.iter().zip(want) {
        assert!(close(a.0, b.0) && close(a.1, b.1), "{found:?} vs {want:?}");
    }
}

fn line_sketch(r: &CommandRegistry, s: &mut Session, from: [f64; 2], to: [f64; 2]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": from, "to": to}),
    ));
    sk
}

#[test]
fn five_posts_along_a_straight_path_are_twenty_apart() {
    let (r, mut s) = start();
    let p = post(&r, &mut s, 10.0, 20.0);
    let path = line_sketch(&r, &mut s, [10.0, 20.0], [110.0, 20.0]);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [p], "path_id": path, "count1": 5, "spacing1": 20}),
    ));
    same(
        &posts(&r, &mut s),
        &[
            (10.0, 20.0),
            (30.0, 20.0),
            (50.0, 20.0),
            (70.0, 20.0),
            (90.0, 20.0),
        ],
    );
    // a path that is too short is refused with the numbers
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [p], "path_id": path, "count1": 8, "spacing1": 20, "name": "Too many"}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        rebuilt.contains(
            "8 copies 20.000 apart need a path 140.000 long, but the path is only 100.000 long"
        ),
        "{rebuilt}"
    );
    // spread: the same five over the whole path are 25 apart
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [p], "path_id": path, "count1": 5, "spread": true, "name": "Spread"}),
    ));
}

#[test]
fn the_spread_pattern_covers_the_whole_path() {
    let (r, mut s) = start();
    let p = post(&r, &mut s, 0.0, 0.0);
    let path = line_sketch(&r, &mut s, [0.0, 0.0], [100.0, 0.0]);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [p], "path_id": path, "count1": 5, "spread": true}),
    ));
    same(
        &posts(&r, &mut s),
        &[
            (0.0, 0.0),
            (25.0, 0.0),
            (50.0, 0.0),
            (75.0, 0.0),
            (100.0, 0.0),
        ],
    );
}

#[test]
fn a_path_can_be_an_edge_of_the_part_and_follows_it_when_it_changes() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "length", "expression": 100}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "length", "b": 40, "c": 10}),
    ));
    // where the front edge starts: the post goes there
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Begin", "mode": "vertex", "edge": {"near": [50, 0, 0]}, "end": "start"}),
    ));
    let g = geometry(&r, &mut s);
    let begin = v3(&find(&g, "points", "Begin")["at"]);
    let toward = if begin[0] < 1.0 { 1.0 } else { -1.0 };
    let p = made(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 5, "origin": [begin[0], begin[1] + 5.0, 10], "operation": "join"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "path", "parents": [p], "path": {"near": [50, 0, 0]}, "count1": 3, "spacing1": "length / 4"}),
    ));
    let xs = |s: &mut Session| -> Vec<f64> {
        let mut v: Vec<f64> = posts(&r, s).iter().map(|p| p.0).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v
    };
    for length in [100.0, 60.0] {
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "length", "expression": length}),
        ));
        let g = geometry(&r, &mut s);
        let begin = v3(&find(&g, "points", "Begin")["at"]);
        let want: Vec<f64> = {
            let mut w: Vec<f64> = (0..3)
                .map(|i| begin[0] + toward * length / 4.0 * f64::from(i))
                .collect();
            w.sort_by(|a, b| a.partial_cmp(b).unwrap());
            w
        };
        let found = xs(&mut s);
        // the original post stays where it was drawn; the copies are spaced along the edge as it is now
        assert_eq!(found.len(), 3, "{found:?}");
        let mut gaps = [found[1] - found[0], found[2] - found[1]];
        gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!(
            close(gaps[0], length / 4.0) || close(gaps[1], length / 4.0),
            "length {length}: {found:?} wanted {want:?}"
        );
    }
}

#[test]
fn a_pattern_that_follows_a_path_turns_with_it() {
    // a bar 10 long and 2 wide at the start of an L-shaped path; the second copy is at the
    // corner's far end, where the path points along +y: kept it is only moved, followed it is turned a quarter
    for (orientation, want_max_x, want_max_y) in [("keep", 60.0, 52.0), ("follow", 50.0, 60.0)] {
        let (r, mut s) = start();
        let bar = made(&add(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": 10, "b": 2, "c": 2, "operation": "new"}),
        ));
        let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
            .as_i64()
            .unwrap();
        ok(&run(
            &r,
            &mut s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [[0, 0], [50, 0], [50, 50]], "closed": false}),
        ));
        ok(&add(
            &r,
            &mut s,
            "feature.add_pattern",
            json!({"mode": "path", "parents": [bar], "path_id": sk, "count1": 2, "spread": true, "orientation": orientation}),
        ));
        let m = ok(&run(&r, &mut s, "part.measure", json!({})));
        let b = &m["bodies"][0];
        assert!(
            close(b["volume"].as_f64().unwrap(), 80.0),
            "{orientation}: {b}"
        );
        assert!(
            close(v3(&b["bbox"]["max"])[0], want_max_x)
                && close(v3(&b["bbox"]["max"])[1], want_max_y),
            "{orientation}: {b}"
        );
    }
}

#[test]
fn three_sketch_points_place_three_copies_at_those_points() {
    let (r, mut s) = start();
    let p = post(&r, &mut s, 10.0, 0.0);
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    for at in [[10.0, 0.0], [30.0, 5.0], [50.0, 20.0]] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_point",
            json!({"sketch": sk, "at": at}),
        ));
    }
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "points", "parents": [p], "points_id": sk}),
    ));
    same(
        &posts(&r, &mut s),
        &[(10.0, 0.0), (30.0, 5.0), (50.0, 20.0)],
    );
    // with the original at the sketch origin, every point gets a copy besides it
    let (r, mut s) = start();
    let p = post(&r, &mut s, 0.0, 0.0);
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    for at in [[10.0, 0.0], [30.0, 5.0], [50.0, 20.0]] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_point",
            json!({"sketch": sk, "at": at}),
        ));
    }
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "points", "parents": [p], "points_id": sk, "reference": "origin"}),
    ));
    same(
        &posts(&r, &mut s),
        &[(0.0, 0.0), (10.0, 0.0), (30.0, 5.0), (50.0, 20.0)],
    );
    // a sketch without points
    let empty = line_sketch(&r, &mut s, [0.0, 0.0], [5.0, 5.0]);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "points", "parents": [p], "points_id": empty, "name": "Nothing"}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("has no points"), "{rebuilt}");
}

#[test]
fn a_pattern_placed_in_a_coordinate_system_uses_its_axes_and_origin() {
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_ucs",
        json!({"name": "Jig", "origin": [50, 50, 0], "x_dir": [0, 1, 0], "y_dir": [-1, 0, 0]}),
    ));
    let p = post(&r, &mut s, 0.0, 0.0);
    // along the system's X, which is the world's +y
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "rectangular", "parents": [p], "count1": 3, "spacing1": 20, "dir1": "X", "placement": "Jig"}),
    ));
    same(&posts(&r, &mut s), &[(0.0, 0.0), (0.0, 20.0), (0.0, 40.0)]);
    // round the system's Z through its origin: a post at (60, 50) goes to (50, 60), (40, 50), (50, 40)
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_ucs",
        json!({"name": "Jig", "origin": [50, 50, 0]}),
    ));
    let p = post(&r, &mut s, 60.0, 50.0);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "circular", "parents": [p], "count1": 4, "placement": "Jig"}),
    ));
    same(
        &posts(&r, &mut s),
        &[(40.0, 50.0), (50.0, 40.0), (50.0, 60.0), (60.0, 50.0)],
    );
    // and round a work axis
    let (r, mut s) = start();
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Spindle", "from": [50, 50, 0], "to": [50, 50, 1]}),
    ));
    let p = post(&r, &mut s, 60.0, 50.0);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"mode": "circular", "parents": [p], "count1": 4, "about": "Spindle"}),
    ));
    same(
        &posts(&r, &mut s),
        &[(40.0, 50.0), (50.0, 40.0), (50.0, 60.0), (60.0, 50.0)],
    );
    // an unknown system is named in the error
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"parents": [p], "placement": "Nope", "name": "Lost"}),
    ));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        rebuilt.contains("no coordinate system called `Nope`"),
        "{rebuilt}"
    );
}

#[test]
fn the_count_of_a_pattern_can_be_an_expression_over_the_parameters() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "width", "expression": 100}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "pitch", "expression": 20}),
    ));
    let p = post(&r, &mut s, 0.0, 0.0);
    ok(&add(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"parents": [p], "count1": "floor(width / pitch)", "spacing1": "pitch"}),
    ));
    for (width, pitch) in [
        (100.0f64, 20.0f64),
        (110.0, 20.0),
        (119.0, 20.0),
        (120.0, 20.0),
        (100.0, 15.0),
        (30.0, 40.0),
    ] {
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "width", "expression": width}),
        ));
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "pitch", "expression": pitch}),
        ));
        let want = (width / pitch).floor().max(1.0) as usize;
        let found = posts(&r, &mut s);
        assert_eq!(found.len(), want, "width {width} pitch {pitch}: {found:?}");
        let xs: Vec<(f64, f64)> = (0..want).map(|i| (pitch * i as f64, 0.0)).collect();
        same(&found, &xs);
    }
}

// ------------------------------------------------------------------ agents: errors, undo, files

#[test]
fn the_commands_refuse_nonsense_in_plain_english() {
    let (r, mut s) = start();
    let m = refused(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"mode": "sideways"}),
    ));
    assert!(m.contains("sideways") || m.contains("variant"), "{m}");
    let m = refused(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"distnce": 4}),
    ));
    assert!(m.contains("distnce"), "{m}");
    // an edge pick with no body
    let m = refused(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"mode": "edge", "edge": {"index": 0}}),
    ));
    assert!(m.contains("no body"), "{m}");
    plate(&r, &mut s);
    let m = refused(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"mode": "midpoint", "edge": {"index": 999}}),
    ));
    assert!(!m.is_empty());
    // a work axis without anything to make it from builds with an error that says what to give
    add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"mode": "planes"}),
    );
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(rebuilt.contains("name the two planes"), "{rebuilt}");
}

#[test]
fn work_geometry_survives_undo_save_and_opening_again() {
    let (r, mut s) = start();
    plate(&r, &mut s);
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Pin", "from": [1, 2, 3], "to": [1, 2, 9]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_point",
        json!({"name": "Tip", "mode": "axis_plane", "axis": "Pin", "plane": "XY"}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_ucs",
        json!({"name": "Jig", "origin": "Tip", "x_dir": [0, 1, 0], "y_dir": [-1, 0, 0]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Slant", "kind": "angle", "base": "Jig XY", "about_axis": "Pin", "angle": 20}),
    ));
    let before = geometry(&r, &mut s);
    assert!(close3(
        v3(&find(&before, "points", "Tip")["at"]),
        [1.0, 2.0, 0.0]
    ));
    assert!(close3(
        v3(&find(&before, "coordinate_systems", "Jig")["origin"]),
        [1.0, 2.0, 0.0]
    ));
    // undo takes the plane away, redo brings it back exactly
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let undone = geometry(&r, &mut s);
    assert!(
        undone["planes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["name"] != "Slant")
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(geometry(&r, &mut s), before);
    // saved and opened again, it builds the same
    ok(&run(&r, &mut s, "document.save", json!({"path": "work"})));
    let opened = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "work.sforge"}),
    ));
    assert_eq!(opened["features"], json!(5), "{opened}");
    assert_eq!(geometry(&r, &mut s), before);
    // the file keeps the fields the person gave and nothing they did not
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": "Slant"})));
    assert_eq!(f["feature"]["kind"], json!("angle"), "{f}");
    assert_eq!(f["feature"]["about_axis"], json!("Pin"), "{f}");
    let plain = ok(&run(&r, &mut s, "feature.get", json!({"feature": "Pin"})));
    assert!(plain["feature"].get("edge_ref").is_none(), "{plain}");
}

#[test]
fn an_edge_reference_is_kept_and_found_again_after_the_part_changes() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "height", "expression": 20}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": "height"}),
    ));
    let id = made(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Rail", "mode": "edge", "edge": {"near": [40, 30, 10]}}),
    ));
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": id})));
    assert!(f["feature"]["edge_ref"].is_object(), "{f}");
    for height in [20.0, 50.0, 8.0] {
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "height", "expression": height}),
        ));
        let g = geometry(&r, &mut s);
        let a = find(&g, "axes", "Rail");
        // still the vertical edge at x 40, y 30
        assert!(close(v3(&a["direction"])[2].abs(), 1.0), "{a}");
        assert!(
            close(v3(&a["origin"])[0], 40.0) && close(v3(&a["origin"])[1], 30.0),
            "{a}"
        );
    }
    // changing the edge afterwards picks another and forgets the old one
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"edge": {"near": [0, 0, 4]}}}),
    ));
    let g = geometry(&r, &mut s);
    let a = find(&g, "axes", "Rail");
    assert!(
        close(v3(&a["origin"])[0], 0.0) && close(v3(&a["origin"])[1], 0.0),
        "{a}"
    );
}

#[test]
fn planes_made_from_faces_follow_the_faces_when_the_part_changes() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "width", "expression": 40}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    ));
    // halfway between the end faces at x = 0 and x = width, and an axis square to the far one
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Middle", "kind": "midplane", "face": {"near": [0, 15, 10]}, "face2": {"near": [40, 15, 10]}}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_work_axis",
        json!({"name": "Out", "mode": "face_normal", "face": {"near": [40, 15, 10]}, "at": [40, 15, 10]}),
    ));
    ok(&add(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Hinged", "kind": "angle", "base": "XY", "about_edge": {"near": [20, 0, 0]}, "angle": 90}),
    ));
    for width in [40.0, 70.0, 12.0] {
        ok(&run(
            &r,
            &mut s,
            "param.set",
            json!({"name": "width", "expression": width}),
        ));
        let g = geometry(&r, &mut s);
        let mid = find(&g, "planes", "Middle");
        assert!(
            close(v3(&mid["origin"])[0], width / 2.0) && close(v3(&mid["normal"])[0].abs(), 1.0),
            "width {width}: {mid}"
        );
        let out = find(&g, "axes", "Out");
        assert!(
            close(v3(&out["origin"])[0], width) && close(v3(&out["direction"])[0].abs(), 1.0),
            "width {width}: {out}"
        );
        // the front bottom edge runs along x at y 0, z 0: XY turned 90 degrees about it stands on that edge
        let hinged = find(&g, "planes", "Hinged");
        let n = v3(&hinged["normal"]);
        assert!(
            close(n[0], 0.0) && close(n[1].abs(), 1.0) && close(n[2], 0.0),
            "width {width}: {hinged}"
        );
        assert!(
            close(v3(&hinged["origin"])[1], 0.0) && close(v3(&hinged["origin"])[2], 0.0),
            "width {width}: {hinged}"
        );
    }
    // the references are kept in the file by what the faces are like, not by number
    let f = ok(&run(
        &r,
        &mut s,
        "feature.get",
        json!({"feature": "Middle"}),
    ));
    assert!(
        f["feature"]["face_ref"].is_object() && f["feature"]["face2_ref"].is_object(),
        "{f}"
    );
}

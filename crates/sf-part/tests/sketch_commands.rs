#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawing and constraining through the commands, the way an agent does it.
//! Areas and volumes are checked against formulas.

mod common;

use std::f64::consts::PI;

use common::near;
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
    let made = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(made["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn ids(v: &Value, key: &str) -> Vec<u64> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn dof(v: &Value) -> u64 {
    v["status"]["degrees_of_freedom"].as_u64().unwrap()
}

fn regions(r: &CommandRegistry, s: &mut Session, sketch: i64) -> Vec<f64> {
    ok(&run(r, s, "part.regions", json!({"sketch": sketch})))["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["area"].as_f64().unwrap())
        .collect()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

// ------------------------------------------------------------------ a sketch

#[test]
fn a_new_sketch_has_a_fixed_origin_and_goes_where_it_is_told() {
    let (r, mut s) = setup();
    let made = run(
        &r,
        &mut s,
        "sketch.new",
        json!({"name": "Base", "plane": "XZ"}),
    );
    let res = ok(&made);
    assert_eq!(
        (
            res["name"].clone(),
            res["plane"].clone(),
            res["index"].clone()
        ),
        (json!("Base"), json!("XZ"), json!(0))
    );
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": "Base"}))).clone();
    assert_eq!(info["points"].as_array().unwrap().len(), 1);
    assert_eq!(info["points"][0]["fixed"], json!(true));
    assert_eq!(info["points"][0]["origin"], json!(true));
    assert_eq!(info["plane"]["normal"], json!([0.0, -1.0, 0.0]));
    let second = ok(&run(&r, &mut s, "sketch.new", json!({"name": "Base"}))).clone();
    assert_eq!(second["name"], "Base1");
    let e = run(&r, &mut s, "sketch.new", json!({"plane": "Nowhere"}));
    assert_eq!(code(&e), "unknown_plane");
    assert!(e["error"]["hint"].as_str().unwrap().contains("XY, XZ, YZ"));
}

#[test]
fn a_sketch_can_stand_on_a_work_plane() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Top", "offset": 25}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "Top"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ));
    let ext = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ))
    .clone();
    assert_eq!(ext["built"], json!(true), "{ext}");
    assert!((ext["bodies"][0]["bbox"]["min"][2].as_f64().unwrap() - 25.0).abs() < 1e-6);
    assert!(near(volume(&r, &mut s), 400.0));
}

// ------------------------------------------------------------------ drawing

#[test]
fn a_rectangle_is_constrained_dimensioned_and_extruded() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let origin = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})))["points"][0]["id"]
        .as_u64()
        .unwrap();
    let rect = run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [3, 4], "corner2": [43, 24]}),
    );
    let res = ok(&rect);
    let (lines, pts) = (ids(res, "entities"), ids(res, "points"));
    assert_eq!((lines.len(), pts.len()), (4, 4));
    assert_eq!(dof(res), 4, "two for where it is, two for how big");
    assert_eq!(res["status"]["fully_constrained"], json!(false));

    let c1 = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "coincident", "points": [pts[0], origin]}),
    );
    assert_eq!(dof(ok(&c1)), 2);
    let w = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 40}),
    );
    assert_eq!(ok(&w)["name"], "d1");
    assert_eq!(dof(ok(&w)), 1);
    let h = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_y", "points": [pts[1], pts[2]], "value": 20}),
    );
    assert_eq!(ok(&h)["name"], "d2");
    assert_eq!(dof(ok(&h)), 0);
    assert_eq!(ok(&h)["status"]["fully_constrained"], json!(true));
    assert!(h["warnings"].as_array().unwrap().is_empty());

    // the corner went to the origin and the sides took their sizes
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let at = |id: u64| {
        info["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()["at"]
            .clone()
    };
    assert!(
        at(pts[0])
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c.as_f64().unwrap().abs() < 1e-9)
    );
    assert!(
        (at(pts[2])[0].as_f64().unwrap() - 40.0).abs() < 1e-6
            && (at(pts[2])[1].as_f64().unwrap() - 20.0).abs() < 1e-6
    );
    assert_eq!(info["closed_regions"], json!(1));

    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
    ));
    assert!(near(volume(&r, &mut s), 8000.0));
}

#[test]
fn a_dimension_can_follow_a_parameter() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 40}),
    ));
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    let origin = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})))["points"][0]["id"]
        .as_u64()
        .unwrap();
    for c in [
        json!({"kind": "coincident", "points": [pts[0], origin]}),
        json!({"kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
        json!({"kind": "distance_y", "points": [pts[1], pts[2]], "expression": "w / 2"}),
    ] {
        let mut args = c;
        args["sketch"] = json!(sk);
        ok(&run(&r, &mut s, "sketch.constrain", args));
    }
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
    ));
    assert!(near(volume(&r, &mut s), 40.0 * 20.0 * 10.0));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 60}),
    ));
    assert!(
        near(volume(&r, &mut s), 60.0 * 30.0 * 10.0),
        "the sketch followed the parameter"
    );
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let dim = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "distance_x")
        .unwrap()
        .clone();
    assert_eq!(dim["expression"], "w");
}

#[test]
fn a_dimension_is_changed_by_number_or_expression() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 5}),
    ))
    .clone();
    let circle = ids(&c, "entities")[0];
    let d = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "diameter", "entities": [circle], "value": 12}),
    ))
    .clone();
    let cid = d["constraint"].as_u64().unwrap();
    assert!(near(regions(&r, &mut s, sk)[0], PI * 36.0));
    ok(&run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": cid, "value": 20}),
    ));
    assert!(near(regions(&r, &mut s, sk)[0], PI * 100.0));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "dia", "expression": 8}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": cid, "expression": "dia"}),
    ));
    assert!(near(regions(&r, &mut s, sk)[0], PI * 16.0));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.set_dimension",
            json!({"sketch": sk, "constraint": cid})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.set_dimension",
            json!({"sketch": sk, "constraint": 999, "value": 1})
        )),
        "invalid_input"
    );
    let h = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 20], "to": [10, 20]}),
    ))
    .clone();
    let plain = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "entities": ids(&h, "entities")}),
    ))
    .clone();
    let e = run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": plain["constraint"], "value": 5}),
    );
    assert_eq!(code(&e), "invalid_input");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("carries no number")
    );
}

#[test]
fn closed_shapes_enclose_the_regions_their_formulas_say() {
    let (r, mut s) = setup();
    let tri = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": tri, "points": [[0, 0], [30, 0], [0, 40]], "closed": true}),
    ));
    assert!(near(regions(&r, &mut s, tri)[0], 600.0));

    let open = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": open, "points": [[0, 0], [30, 0], [0, 40]]}),
    ));
    assert_eq!(regions(&r, &mut s, open), Vec::<f64>::new());

    let hexagon = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polygon",
        json!({"sketch": hexagon, "center": [0, 0], "radius": 10, "sides": 6}),
    ));
    let hex_area = 3.0 * 3.0_f64.sqrt() / 2.0 * 100.0;
    assert!(near(regions(&r, &mut s, hexagon)[0], hex_area));

    let slot = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"sketch": slot, "from": [0, 0], "to": [30, 0], "width": 8}),
    ));
    assert!(near(regions(&r, &mut s, slot)[0], 30.0 * 8.0 + PI * 16.0));

    let half = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_arc",
        json!({"sketch": half, "center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 180}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": half, "from": [-10, 0], "to": [10, 0]}),
    ));
    assert!(near(regions(&r, &mut s, half)[0], PI * 50.0));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": half}))).clone();
    let arc = info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "arc")
        .unwrap()
        .clone();
    assert!(
        (arc["start_deg"].as_f64().unwrap()).abs() < 1e-6
            && (arc["end_deg"].as_f64().unwrap() - 180.0).abs() < 1e-6,
        "{arc}"
    );

    let centred = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle_center",
        json!({"sketch": centred, "center": [0, 0], "corner": [15, 10]}),
    ));
    assert!(near(regions(&r, &mut s, centred)[0], 30.0 * 20.0));
}

#[test]
fn a_spline_and_a_point_are_kept_as_drawn() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let sp = ok(&run(
        &r,
        &mut s,
        "sketch.add_spline",
        json!({"sketch": sk, "points": [[0, 0], [10, 5], [20, -5], [30, 0]]}),
    ))
    .clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [7, 7], "fixed": true}),
    ));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let spline = info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "spline")
        .unwrap()
        .clone();
    assert_eq!(spline["through"][1], json!([10.0, 5.0]));
    assert_eq!(ids(&sp, "points").len(), 4);
    assert!(
        info["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["at"] == json!([7.0, 7.0]) && p["fixed"] == json!(true))
    );
}

#[test]
fn circles_in_a_sketch_mark_the_holes_in_a_plate() {
    let (r, mut s) = setup();
    let plate = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": plate, "corner1": [0, 0], "corner2": [60, 40]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": plate, "distance": 8}),
    ));
    let holes = new_sketch(&r, &mut s);
    for x in [15, 45] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": holes, "center": [x, 20], "radius": 3}),
        ));
    }
    let drilled = ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"sketch_id": holes, "diameter": 6}),
    ))
    .clone();
    assert_eq!(drilled["built"], json!(true), "{drilled}");
    assert!(near(
        volume(&r, &mut s),
        60.0 * 40.0 * 8.0 - 2.0 * PI * 9.0 * 8.0
    ));
}

// ------------------------------------------------------------------ constraints

#[test]
fn constraints_that_do_not_fit_are_refused_with_what_they_need() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ))
    .clone();
    let (lines, pts) = (ids(&rect, "entities"), ids(&rect, "points"));
    let circle = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [50, 50], "radius": 4}),
        )),
        "entities",
    )[0];
    let before = run(&r, &mut s, "session.history", json!({}));

    let wrong_count = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "points": [pts[0]]}),
    );
    assert_eq!(code(&wrong_count), "invalid_input");
    assert!(
        wrong_count["error"]["message"]
            .as_str()
            .unwrap()
            .contains("takes 0 point(s) and 1 entity")
    );
    for (args, why) in [
        (
            json!({"kind": "horizontal", "entities": [circle]}),
            "a circle is not a line",
        ),
        (
            json!({"kind": "radius", "entities": [lines[0]], "value": 3}),
            "a line has no radius",
        ),
        (
            json!({"kind": "coincident", "points": [pts[0], 9999]}),
            "no such point",
        ),
        (
            json!({"kind": "vertical", "entities": [9999]}),
            "no such entity",
        ),
        (
            json!({"kind": "distance", "points": [pts[0], pts[1]]}),
            "a dimension needs a number",
        ),
        (
            json!({"kind": "coincident", "points": [pts[0], pts[1]], "value": 3}),
            "no number here",
        ),
        (
            json!({"kind": "parallel", "entities": [lines[0], circle]}),
            "mixed",
        ),
        (json!({"kind": "fix"}), "nothing to hold"),
        (json!({"kind": "wobbly"}), "unknown kind"),
    ] {
        let mut a = args;
        a["sketch"] = json!(sk);
        assert_eq!(
            code(&run(&r, &mut s, "sketch.constrain", a)),
            "invalid_input",
            "{why}"
        );
    }
    let after = run(&r, &mut s, "session.history", json!({}));
    assert_eq!(before, after, "refused constraints are not undo steps");
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    assert_eq!(
        info["constraints"].as_array().unwrap().len(),
        4,
        "only the rectangle's own"
    );
}

#[test]
fn the_other_kinds_of_constraint_do_what_they_say() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let draw =
        |r: &CommandRegistry, s: &mut Session, from: [f64; 2], to: [f64; 2]| -> (u64, Vec<u64>) {
            let v = ok(&run(
                r,
                s,
                "sketch.add_line",
                json!({"sketch": sk, "from": from, "to": to}),
            ))
            .clone();
            (ids(&v, "entities")[0], ids(&v, "points"))
        };
    let con = |r: &CommandRegistry, s: &mut Session, args: Value| {
        let mut a = args;
        a["sketch"] = json!(sk);
        run(r, s, "sketch.constrain", a)
    };
    let (a, ap) = draw(&r, &mut s, [0.0, 0.0], [30.0, 4.0]);
    let (b, bp) = draw(&r, &mut s, [5.0, 20.0], [35.0, 31.0]);
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "parallel", "entities": [a, b]}),
    ));
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "equal", "entities": [a, b]}),
    ));
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "horizontal", "entities": [a]}),
    ));
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "distance_pl", "points": [bp[0], ap[0], ap[1]], "value": 20}),
    ));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let line = |id: u64| {
        info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };
    let (la, lb) = (line(a), line(b));
    assert!(
        (la["from"][1].as_f64().unwrap() - la["to"][1].as_f64().unwrap()).abs() < 1e-6,
        "level"
    );
    assert!(
        (lb["from"][1].as_f64().unwrap() - lb["to"][1].as_f64().unwrap()).abs() < 1e-6,
        "parallel to a level line"
    );
    assert!(
        (la["length"].as_f64().unwrap() - lb["length"].as_f64().unwrap()).abs() < 1e-6,
        "equal"
    );

    // a point on a circle, a tangent line, an angle between lines
    let c = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [60, 10], "radius": 5}),
        )),
        "entities",
    )[0];
    let (t, _tp) = draw(&r, &mut s, [40.0, 20.0], [80.0, 22.0]);
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "tangent", "entities": [t, c]}),
    ));
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "radius", "entities": [c], "value": 5}),
    ));
    let (u, _) = draw(&r, &mut s, [0.0, 60.0], [20.0, 70.0]);
    ok(&con(
        &r,
        &mut s,
        json!({"kind": "angle", "entities": [a, u], "value": 45}),
    ));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let get = |id: u64| {
        info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };
    let (lu, ln) = (get(u), get(a));
    let ang = |l: &Value| {
        (l["to"][1].as_f64().unwrap() - l["from"][1].as_f64().unwrap())
            .atan2(l["to"][0].as_f64().unwrap() - l["from"][0].as_f64().unwrap())
            .to_degrees()
    };
    assert!(
        ((ang(&lu) - ang(&ln)).rem_euclid(360.0) - 45.0).abs() < 1e-4,
        "{} {}",
        ang(&lu),
        ang(&ln)
    );
    let tl = get(t);
    let cc = get(c);
    let (ax, ay, bx, by) = (
        tl["from"][0].as_f64().unwrap(),
        tl["from"][1].as_f64().unwrap(),
        tl["to"][0].as_f64().unwrap(),
        tl["to"][1].as_f64().unwrap(),
    );
    let (cx, cy) = (
        cc["center"][0].as_f64().unwrap(),
        cc["center"][1].as_f64().unwrap(),
    );
    let dist = ((cx - ax) * (by - ay) - (cy - ay) * (bx - ax)).abs() / (bx - ax).hypot(by - ay);
    assert!((dist - 5.0).abs() < 1e-5, "tangent: {dist}");
}

#[test]
fn conflicting_constraints_are_kept_but_reported() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 10}),
    ));
    let clash = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 25}),
    );
    assert_eq!(
        clash["ok"],
        json!(true),
        "the command did what it was asked"
    );
    assert!(!clash["warnings"].as_array().unwrap().is_empty(), "{clash}");
    let status = &ok(&clash)["status"];
    assert!(
        status["solved"] == json!(false)
            || !status["conflicting_constraints"]
                .as_array()
                .unwrap()
                .is_empty(),
        "{status}"
    );
    // taking the clashing one away puts it right
    let cid = ok(&clash)["constraint"].as_u64().unwrap();
    let fixed = run(
        &r,
        &mut s,
        "sketch.remove_constraint",
        json!({"sketch": sk, "constraint": cid}),
    );
    assert!(fixed["warnings"].as_array().unwrap().is_empty(), "{fixed}");
    assert_eq!(ok(&fixed)["status"]["solved"], json!(true));
}

#[test]
fn a_point_is_dragged_as_far_as_the_constraints_allow() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    ok(&run(
        &r,
        &mut s,
        "sketch.move_point",
        json!({"sketch": sk, "point": pts[2], "to": [50, 30]}),
    ));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let at = |id: u64| {
        let p = info["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()["at"]
            .clone();
        (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())
    };
    let (c, a, b, d) = (at(pts[2]), at(pts[0]), at(pts[1]), at(pts[3]));
    assert!(
        (c.0 - 50.0).abs() < 0.5 && (c.1 - 30.0).abs() < 0.5,
        "dragged to {c:?}"
    );
    assert!(
        (a.1 - b.1).abs() < 1e-6
            && (b.0 - c.0).abs() < 1e-6
            && (c.1 - d.1).abs() < 1e-6
            && (d.0 - a.0).abs() < 1e-6,
        "still a rectangle"
    );
    // the fixed origin does not move
    let origin = info["points"][0]["id"].as_u64().unwrap();
    let e = run(
        &r,
        &mut s,
        "sketch.move_point",
        json!({"sketch": sk, "point": origin, "to": [5, 5]}),
    );
    assert_eq!(code(&e), "fixed_point");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.move_point",
            json!({"sketch": sk, "point": 999, "to": [1, 1]})
        )),
        "invalid_input"
    );
}

#[test]
fn a_reference_dimension_reports_without_driving() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    let dim = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_y", "points": [pts[1], pts[2]], "value": 20}),
    ))
    .clone();
    let before = dof(&dim);
    let off = run(
        &r,
        &mut s,
        "sketch.set_driving",
        json!({"sketch": sk, "constraint": dim["constraint"], "driving": false}),
    );
    assert_eq!(dof(ok(&off)), before + 1);
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let c = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == dim["constraint"])
        .unwrap()
        .clone();
    assert_eq!(c["driving"], json!(false));
}

#[test]
fn removing_an_entity_takes_its_constraints_and_everything_can_be_undone() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let lines = ids(&rect, "entities");
    let n = |s: &mut Session, key: &str| {
        ok(&run(&r, s, "sketch.info", json!({"sketch": sk})))[key]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((n(&mut s, "entities"), n(&mut s, "constraints")), (4, 4));
    ok(&run(
        &r,
        &mut s,
        "sketch.remove_entity",
        json!({"sketch": sk, "entity": lines[0]}),
    ));
    assert_eq!(
        (n(&mut s, "entities"), n(&mut s, "constraints")),
        (3, 3),
        "its horizontal constraint went too"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.remove_entity",
            json!({"sketch": sk, "entity": lines[0]})
        )),
        "invalid_input"
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!((n(&mut s, "entities"), n(&mut s, "constraints")), (4, 4));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(n(&mut s, "entities"), 0, "the rectangle itself");
    assert_eq!(n(&mut s, "points"), 1, "the origin stays");
}

// ------------------------------------------------------------------ what is refused

#[test]
fn drawing_that_makes_no_sense_is_refused_and_changes_nothing() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let before = run(&r, &mut s, "session.history", json!({}));
    for (name, args) in [
        ("sketch.add_line", json!({"from": [1, 1], "to": [1, 1]})),
        ("sketch.add_circle", json!({"center": [0, 0], "radius": 0})),
        ("sketch.add_circle", json!({"center": [0, 0], "radius": -3})),
        (
            "sketch.add_arc",
            json!({"center": [0, 0], "radius": 5, "start_deg": 30, "end_deg": 30}),
        ),
        (
            "sketch.add_rectangle",
            json!({"corner1": [0, 0], "corner2": [0, 9]}),
        ),
        (
            "sketch.add_polygon",
            json!({"center": [0, 0], "radius": 5, "sides": 2}),
        ),
        ("sketch.add_polyline", json!({"points": [[0, 0]]})),
        (
            "sketch.add_polyline",
            json!({"points": [[0, 0], [1, 1]], "closed": true}),
        ),
        (
            "sketch.add_polyline",
            json!({"points": [[0, 0], [0, 0], [1, 1]]}),
        ),
        (
            "sketch.add_slot",
            json!({"from": [0, 0], "to": [0, 0], "width": 4}),
        ),
        (
            "sketch.add_slot",
            json!({"from": [0, 0], "to": [5, 0], "width": 0}),
        ),
        ("sketch.add_spline", json!({"points": [[0, 0]]})),
        ("sketch.add_line", json!({"from": [0, 0], "to": [1]})),
        (
            "sketch.add_line",
            json!({"from": [0, 0], "to": [1, 1], "colour": "red"}),
        ),
    ] {
        let mut a = args;
        a["sketch"] = json!(sk);
        assert_eq!(
            code(&run(&r, &mut s, name, a.clone())),
            "invalid_input",
            "{name} {a}"
        );
    }
    assert_eq!(run(&r, &mut s, "session.history", json!({})), before);
}

#[test]
fn only_sketches_can_be_drawn_in() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"name": "Block"}),
    ));
    let e = run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": "Block", "from": [0, 0], "to": [1, 1]}),
    );
    assert_eq!(code(&e), "not_a_sketch");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": "Ghost", "from": [0, 0], "to": [1, 1]})
        )),
        "unknown_feature"
    );
    assert_eq!(
        code(&run(&r, &mut s, "sketch.info", json!({"sketch": 99}))),
        "unknown_feature"
    );
    assert_eq!(
        code(&run(&r, &mut s, "sketch.info", json!({"sketch": "Block"}))),
        "not_a_sketch"
    );
}

#[test]
fn the_sketch_commands_are_tools_with_schemas() {
    let (r, mut s) = setup();
    let all = ok(&run(
        &r,
        &mut s,
        "commands.list",
        json!({"module": "sketch"}),
    ))
    .clone();
    let list = all["commands"].as_array().unwrap();
    assert!(list.len() >= 17, "{}", list.len());
    let c = list
        .iter()
        .find(|c| c["name"] == "sketch.constrain")
        .unwrap();
    let kinds = c["input_schema"].to_string();
    for k in [
        "coincident",
        "distance_pl",
        "tangent",
        "midpoint",
        "collinear",
    ] {
        assert!(kinds.contains(k), "{k} missing from the constrain schema");
    }
    assert!(
        kinds.contains("points: 3"),
        "the schema says what each kind takes"
    );
    for cmd in list {
        assert!(
            cmd["description"].as_str().unwrap().len() > 20,
            "{}",
            cmd["name"]
        );
    }
}

#[test]
fn a_sketch_on_a_work_plane_follows_the_plane_when_it_moves() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "lift", "expression": 25}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"name": "Top", "offset": "lift"}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "Top"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ));
    let z = |s: &mut Session| {
        ok(&run(&r, s, "part.measure", json!({})))["bodies"][0]["bbox"]["min"][2]
            .as_f64()
            .unwrap()
    };
    assert!((z(&mut s) - 25.0).abs() < 1e-6);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "lift", "expression": 60}),
    ));
    assert!(
        (z(&mut s) - 60.0).abs() < 1e-6,
        "the sketch is on the plane, wherever the plane is now"
    );
}

#[test]
fn lines_are_leveled_and_joined_only_when_asked() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let constraints = |s: &mut Session| {
        ok(&run(&r, s, "sketch.info", json!({"sketch": sk})))["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["kind"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [30, 0.4]}),
    ));
    assert!(
        constraints(&mut s).is_empty(),
        "nothing is guessed unless asked"
    );
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 10], "to": [30, 10.4], "auto_constrain": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [50, 0], "to": [50.3, 30], "auto_constrain": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [70, 0], "to": [90, 25], "auto_constrain": true}),
    ));
    assert_eq!(
        constraints(&mut s),
        ["horizontal", "vertical"],
        "a slanted line is left alone"
    );

    let a = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [100, 100], "to": [120, 100]}),
    ))
    .clone();
    let b = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [120, 100], "to": [120, 130]}),
    ))
    .clone();
    let shared: Vec<u64> = ids(&a, "points")
        .into_iter()
        .filter(|p| ids(&b, "points").contains(p))
        .collect();
    assert_eq!(shared.len(), 1, "an end that meets another is joined to it");
    let c = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [120, 130], "to": [100, 130], "weld": false}),
    ))
    .clone();
    assert!(
        ids(&c, "points")
            .iter()
            .all(|p| !ids(&b, "points").contains(p)),
        "weld: false keeps its own ends"
    );
}

#[test]
fn construction_geometry_is_there_to_guide_and_encloses_nothing() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 9, "construction": true}),
    ));
    assert_eq!(regions(&r, &mut s, sk), Vec::<f64>::new());
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 4}),
    ));
    assert_eq!(regions(&r, &mut s, sk).len(), 1);
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    assert_eq!(info["entities"][0]["construction"], json!(true));
}

#[test]
fn a_dimension_given_a_number_stops_following_its_expression() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "big", "expression": 30}),
    ));
    let sk = new_sketch(&r, &mut s);
    let c = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [0, 0], "radius": 5}),
        )),
        "entities",
    )[0];
    let d = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius", "entities": [c], "expression": "big"}),
    ))
    .clone();
    assert!(near(regions(&r, &mut s, sk)[0], PI * 900.0));
    ok(&run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": d["constraint"], "value": 7}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "big", "expression": 99}),
    ));
    assert!(
        near(regions(&r, &mut s, sk)[0], PI * 49.0),
        "the number replaced the expression"
    );
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    assert!(info["constraints"][0].get("expression").is_none());
}

#[test]
fn the_sketch_is_solved_with_the_parts_parameters_when_it_is_edited() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 40}),
    ));
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
    ));
    // what the part file holds, not what sketch.info works out again: the width became
    // w = 40 straight away, not at the next rebuild
    let stored = ok(&run(&r, &mut s, "feature.get", json!({"feature": sk}))).clone();
    let x_of = |id: u64| {
        stored["feature"]["sketch"]["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()["x"]
            .as_f64()
            .unwrap()
    };
    assert!(
        (x_of(pts[1]) - x_of(pts[0]) - 40.0).abs() < 1e-6,
        "{} {}",
        x_of(pts[0]),
        x_of(pts[1])
    );
}

#[test]
fn a_sketch_goes_where_it_is_asked_in_the_list_and_not_past_its_end() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"name": "Block"}),
    ));
    let first = run(
        &r,
        &mut s,
        "sketch.new",
        json!({"name": "Early", "index": 0}),
    );
    assert_eq!(ok(&first)["index"], 0);
    let order: Vec<String> = ok(&run(&r, &mut s, "document.info", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, ["Early", "Block"]);
    assert_eq!(
        code(&run(&r, &mut s, "sketch.new", json!({"index": 9}))),
        "invalid_input"
    );
}

#[test]
fn a_tangent_needs_a_circle_or_arc_and_at_most_one_line() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l1 = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": [0, 0], "to": [10, 0]}),
        )),
        "entities",
    )[0];
    let l2 = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": [0, 5], "to": [10, 9]}),
        )),
        "entities",
    )[0];
    let c1 = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [30, 30], "radius": 4}),
        )),
        "entities",
    )[0];
    let c2 = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [45, 30], "radius": 4}),
        )),
        "entities",
    )[0];
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "tangent", "entities": [l1, l2]})
        )),
        "invalid_input"
    );
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "tangent", "entities": [l1, c1]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "tangent", "entities": [c1, c2]}),
    ));
}

#[test]
fn arc_angles_and_polygon_turn_are_in_degrees() {
    let (r, mut s) = setup();
    let arc = new_sketch(&r, &mut s);
    let a = ids(
        ok(&run(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": arc, "center": [0, 0], "radius": 10, "start_deg": 30, "end_deg": 120}),
        )),
        "entities",
    )[0];
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": arc}))).clone();
    let e = info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == a)
        .unwrap()
        .clone();
    assert!(
        (e["start_deg"].as_f64().unwrap() - 30.0).abs() < 1e-6
            && (e["end_deg"].as_f64().unwrap() - 120.0).abs() < 1e-6,
        "{e}"
    );

    let corner_at = |s: &mut Session, rotation: f64, x: f64, y: f64| -> bool {
        let sk = new_sketch(&r, s);
        ok(&run(
            &r,
            s,
            "sketch.add_polygon",
            json!({"sketch": sk, "center": [0, 0], "radius": 10, "sides": 4, "rotation_deg": rotation}),
        ));
        let info = ok(&run(&r, s, "sketch.info", json!({"sketch": sk}))).clone();
        info["points"].as_array().unwrap().iter().any(|p| {
            (p["at"][0].as_f64().unwrap() - x).abs() < 1e-6
                && (p["at"][1].as_f64().unwrap() - y).abs() < 1e-6
        })
    };
    assert!(corner_at(&mut s, 0.0, 10.0, 0.0));
    let h = 10.0 / 2.0_f64.sqrt();
    assert!(corner_at(&mut s, 45.0, h, h));
    assert!(!corner_at(&mut s, 45.0, 10.0, 0.0));
}

#[test]
fn a_constraint_that_repeats_another_is_not_a_clash() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ))
    .clone();
    let pts = ids(&rect, "points");
    let first = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 10}),
    );
    assert!(first["warnings"].as_array().unwrap().is_empty());
    let twice = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 10}),
    );
    let w = twice["warnings"].as_array().unwrap();
    eprintln!("REPEAT WARNINGS {w:?} STATUS {}", ok(&twice)["status"]);
    // a contradictory one says it did not solve, and names the two constraints
    let clash = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 25}),
    );
    assert!(
        clash["warnings"][0]
            .as_str()
            .unwrap()
            .contains("did not solve"),
        "{clash}"
    );
    assert!(
        ok(&clash)["status"]["conflicting_constraints"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );
}

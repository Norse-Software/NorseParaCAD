#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Measure tool's values (`sf_assembly::measure`, `measure.entities`) on shapes whose sizes
//! are known: a box 10 x 20 x 30, a cylinder of radius 5 and height 10, half of it, and two boxes
//! side by side as two instances. Every expected number is worked out here from those sizes.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_assembly::measure::{Entity, Quantity, Row, Target, measure};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_kernel::{BoolOp, Kind, Shape, SurfaceGeometry};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn the_box() -> Shape {
    sf_kernel::init();
    sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap()
}

fn cylinder() -> Shape {
    sf_kernel::init();
    sf_kernel::cylinder(5.0, 10.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap()
}

fn value(rows: &[Row], key: &str, of: Option<usize>) -> Option<f64> {
    rows.iter()
        .find(|r| r.key == key && r.of == of)
        .map(|r| r.value)
}

fn face(shape: &Shape, body: &str, k: usize) -> Entity {
    Entity::on(shape, body, Target::Face, k, [0.0; 3]).unwrap()
}

fn edge(shape: &Shape, body: &str, k: usize) -> Entity {
    Entity::on(shape, body, Target::Edge, k, [0.0; 3]).unwrap()
}

fn corner(shape: &Shape, body: &str, p: [f64; 3]) -> Entity {
    Entity::on(shape, body, Target::Vertex, 0, p).unwrap()
}

/// The face whose plane has this normal (either way) and passes through `at` along it.
fn plane_face(shape: &Shape, axis: usize, at: f64) -> usize {
    (0..shape.count(Kind::Face))
        .find(|&k| {
            let f = shape.sub(Kind::Face, k).unwrap();
            match f.surface_geometry().unwrap() {
                SurfaceGeometry::Plane { normal, .. } => {
                    near(normal[axis].abs(), 1.0) && near(f.centre().unwrap()[axis], at)
                }
                _ => false,
            }
        })
        .expect("face")
}

/// The straight edge from `a` to `b` (either way round).
fn line_edge(shape: &Shape, a: [f64; 3], b: [f64; 3]) -> usize {
    let same = |p: [f64; 3], q: [f64; 3]| (0..3).all(|i| near(p[i], q[i]));
    (0..shape.count(Kind::Edge))
        .find(|&k| {
            let g = shape.sub(Kind::Edge, k).unwrap().edge_geometry().unwrap();
            (same(g.first, a) && same(g.last, b)) || (same(g.first, b) && same(g.last, a))
        })
        .expect("edge")
}

#[test]
fn the_edges_of_a_box_are_10_20_and_30_long_and_its_faces_200_300_and_600() {
    let b = the_box();
    let mut lengths: Vec<f64> = (0..b.count(Kind::Edge))
        .map(|k| value(&measure(&[edge(&b, "Box", k)]), "length", Some(0)).unwrap())
        .collect();
    lengths.sort_by(f64::total_cmp);
    let want = [
        10.0, 10.0, 10.0, 10.0, 20.0, 20.0, 20.0, 20.0, 30.0, 30.0, 30.0, 30.0,
    ];
    assert!(
        lengths.iter().zip(want).all(|(a, b)| near(*a, b)),
        "{lengths:?}"
    );
    let mut areas: Vec<f64> = (0..b.count(Kind::Face))
        .map(|k| value(&measure(&[face(&b, "Box", k)]), "area", Some(0)).unwrap())
        .collect();
    areas.sort_by(f64::total_cmp);
    let want = [200.0, 200.0, 300.0, 300.0, 600.0, 600.0];
    assert!(
        areas.iter().zip(want).all(|(a, b)| near(*a, b)),
        "{areas:?}"
    );
    // a straight edge has no radius
    let rows = measure(&[edge(&b, "Box", 0)]);
    assert!(value(&rows, "radius", Some(0)).is_none());
    assert!(rows.iter().all(|r| r.quantity == Quantity::Length));
}

#[test]
fn two_corners_give_the_distance_and_its_steps_along_x_y_and_z() {
    let b = the_box();
    let rows = measure(&[
        corner(&b, "Box", [0.0; 3]),
        corner(&b, "Box", [10.0, 20.0, 30.0]),
    ]);
    assert!(near(
        value(&rows, "distance", None).unwrap(),
        1400f64.sqrt()
    ));
    assert!(near(value(&rows, "dx", None).unwrap(), 10.0));
    assert!(near(value(&rows, "dy", None).unwrap(), 20.0));
    assert!(near(value(&rows, "dz", None).unwrap(), 30.0));
    // and where each corner is
    assert!(near(value(&rows, "z", Some(1)).unwrap(), 30.0));
    // the same body: no distance between bodies
    assert!(value(&rows, "bodies_min_distance", None).is_none());
}

#[test]
fn opposite_faces_are_parallel_at_their_distance_and_neighbours_at_right_angles() {
    let b = the_box();
    let (x0, x10, y0) = (
        plane_face(&b, 0, 0.0),
        plane_face(&b, 0, 10.0),
        plane_face(&b, 1, 0.0),
    );
    let rows = measure(&[face(&b, "Box", x0), face(&b, "Box", x10)]);
    assert!(near(value(&rows, "min_distance", None).unwrap(), 10.0));
    assert!(near(value(&rows, "angle", None).unwrap(), 0.0));
    let rows = measure(&[face(&b, "Box", x0), face(&b, "Box", y0)]);
    assert!(near(value(&rows, "min_distance", None).unwrap(), 0.0));
    assert!(near(value(&rows, "angle", None).unwrap(), 90.0));
    let r = rows.iter().find(|r| r.key == "angle").unwrap();
    assert_eq!(r.quantity, Quantity::Angle);
}

#[test]
fn edges_meeting_at_a_corner_give_their_angle_and_an_edge_its_angle_to_a_face() {
    let b = the_box();
    let along_x = line_edge(&b, [0.0; 3], [10.0, 0.0, 0.0]);
    let along_y = line_edge(&b, [0.0; 3], [0.0, 20.0, 0.0]);
    let along_z = line_edge(&b, [0.0; 3], [0.0, 0.0, 30.0]);
    let rows = measure(&[edge(&b, "Box", along_x), edge(&b, "Box", along_y)]);
    assert!(near(value(&rows, "angle", None).unwrap(), 90.0));
    assert!(near(value(&rows, "min_distance", None).unwrap(), 0.0));
    // an upright edge stands square on the bottom face, and lies along a side face
    let bottom = plane_face(&b, 2, 0.0);
    let side = plane_face(&b, 0, 0.0);
    let rows = measure(&[edge(&b, "Box", along_z), face(&b, "Box", bottom)]);
    assert!(near(value(&rows, "angle", None).unwrap(), 90.0));
    let rows = measure(&[face(&b, "Box", side), edge(&b, "Box", along_z)]);
    assert!(near(value(&rows, "angle", None).unwrap(), 0.0));
    // a far edge: the smallest distance to it
    let top_far = line_edge(&b, [0.0, 20.0, 30.0], [10.0, 20.0, 30.0]);
    let rows = measure(&[edge(&b, "Box", along_x), edge(&b, "Box", top_far)]);
    assert!(near(
        value(&rows, "min_distance", None).unwrap(),
        (20f64 * 20.0 + 30.0 * 30.0).sqrt()
    ));
}

#[test]
fn a_cylinder_r5_h10_gives_radius_diameter_circumference_and_its_areas() {
    let c = cylinder();
    let circles: Vec<usize> = (0..c.count(Kind::Edge))
        .filter(|&k| value(&measure(&[edge(&c, "Cyl", k)]), "radius", Some(0)).is_some())
        .collect();
    assert_eq!(circles.len(), 2, "the top and the bottom circle");
    for k in circles {
        let rows = measure(&[edge(&c, "Cyl", k)]);
        assert!(near(value(&rows, "radius", Some(0)).unwrap(), 5.0));
        assert!(near(value(&rows, "diameter", Some(0)).unwrap(), 10.0));
        assert!(near(value(&rows, "length", Some(0)).unwrap(), 10.0 * PI));
        assert!(
            value(&rows, "arc_angle", Some(0)).is_none(),
            "a whole circle"
        );
    }
    let mut round = None;
    let mut flat = Vec::new();
    for k in 0..c.count(Kind::Face) {
        let rows = measure(&[face(&c, "Cyl", k)]);
        match value(&rows, "radius", Some(0)) {
            Some(r) => {
                assert!(near(r, 5.0));
                round = value(&rows, "area", Some(0));
            }
            None => flat.push(value(&rows, "area", Some(0)).unwrap()),
        }
    }
    assert!(near(round.unwrap(), 2.0 * PI * 5.0 * 10.0));
    assert!(
        flat.len() == 2 && flat.iter().all(|a| near(*a, 25.0 * PI)),
        "{flat:?}"
    );
}

#[test]
fn half_a_cylinder_has_arcs_of_180_degrees() {
    let c = cylinder();
    let cutter = sf_kernel::box_shape(20.0, 10.0, 20.0, [-10.0, 0.0, -5.0], false).unwrap();
    let half = sf_kernel::boolean(&c, &cutter, BoolOp::Cut).unwrap();
    let arcs: Vec<Vec<Row>> = (0..half.count(Kind::Edge))
        .map(|k| measure(&[edge(&half, "Half", k)]))
        .filter(|rows| value(rows, "radius", Some(0)).is_some())
        .collect();
    assert_eq!(arcs.len(), 2);
    for rows in arcs {
        assert!(near(value(&rows, "arc_angle", Some(0)).unwrap(), 180.0));
        assert!(near(value(&rows, "length", Some(0)).unwrap(), 5.0 * PI));
        assert!(near(value(&rows, "diameter", Some(0)).unwrap(), 10.0));
    }
}

#[test]
fn two_instances_give_the_distance_between_them_and_between_their_centres() {
    let a = the_box();
    let b = sf_kernel::translate(&a, [30.0, 0.0, 0.0]).unwrap();
    let rows = measure(&[
        face(&a, "Box:1", plane_face(&a, 2, 30.0)),
        face(&b, "Box:2", plane_face(&b, 2, 30.0)),
    ]);
    assert!(near(
        value(&rows, "bodies_min_distance", None).unwrap(),
        20.0
    ));
    assert!(near(
        value(&rows, "bodies_centre_distance", None).unwrap(),
        30.0
    ));
    // the two top faces lie in one plane: 20 apart, parallel
    assert!(near(value(&rows, "min_distance", None).unwrap(), 20.0));
    assert!(near(value(&rows, "angle", None).unwrap(), 0.0));
}

// ------------------------------------------------------------------ through the session

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

#[test]
fn measure_entities_answers_for_a_part_and_says_the_unit_of_an_inch_document() {
    let r = registry();
    let mut s = Session::new();
    ok(&r.call(&mut s, "part.new", json!({})).0);
    ok(&r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
        )
        .0);
    let box_shape = the_box();
    let top = plane_face(&box_shape, 2, 30.0);
    let rows_of = |v: &Value| -> Vec<Row> { serde_json::from_value(v["rows"].clone()).unwrap() };
    let a = r
        .call(
            &mut s,
            "measure.entities",
            json!({"picks": [{"body": 0, "target": "face", "index": top}], "token": 7}),
        )
        .0;
    let res = ok(&a);
    assert_eq!(res["token"], json!(7));
    assert_eq!(res["units"], json!("mm"));
    // the part's box is the same box as here, so the face numbers agree
    let area = value(&rows_of(res), "area", Some(0)).unwrap();
    assert!(near(area, 200.0), "{area}");
    // an inch document: the values stay in millimetres, the answer says what is shown
    let set = r
        .call(&mut s, "document.set_units", json!({"units": "in"}))
        .0;
    assert_eq!(ok(&set)["units"], json!("inch"));
    let info = r.call(&mut s, "document.info", json!({})).0;
    assert_eq!(ok(&info)["units"], json!("inch"));
    let listed = r.call(&mut s, "document.list", json!({})).0;
    assert_eq!(ok(&listed)["documents"][0]["units"], json!("inch"));
    let measured = r.call(&mut s, "part.measure", json!({})).0;
    let body = ok(&measured)["bodies"][0]["name"].clone();
    let two = r
        .call(
            &mut s,
            "measure.entities",
            json!({"picks": [
                {"body": 0, "target": "vertex", "point": [0, 0, 0]},
                {"body": 0, "name": body, "target": "face", "index": top}
            ]}),
        )
        .0;
    let res = ok(&two);
    assert_eq!(res["units"], json!("inch"));
    assert!(near(
        value(&rows_of(res), "min_distance", None).unwrap(),
        30.0
    ));
    // a unit the document cannot show, and picks that are not there
    let bad = r
        .call(&mut s, "document.set_units", json!({"units": "furlong"}))
        .0;
    assert_eq!(bad["error"]["code"], json!("invalid_units"));
    let gone = r
        .call(
            &mut s,
            "measure.entities",
            json!({"picks": [{"body": 0, "target": "edge", "index": 99}]}),
        )
        .0;
    assert_eq!(gone["error"]["code"], json!("unknown_element"));
    let none = r.call(&mut s, "measure.entities", json!({"picks": []})).0;
    assert_eq!(none["error"]["code"], json!("bad_picks"));
    // the unit is one undo step
    ok(&r.call(&mut s, "session.undo", json!({})).0);
    let info = r.call(&mut s, "document.info", json!({})).0;
    assert_eq!(ok(&info)["units"], json!("mm"));
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Measuring a chain of edges (a loop) and a set of faces: the totals worked out here from a box
//! 10 x 20 x 30, and from edges written down as plain numbers. Also the units of a document
//! through `document.set_units` and what `part.measure` says in them.

use serde_json::{Value, json};
use sf_assembly::measure::{Chain, Entity, Link, MAX_PICKS, Row, Target, chain, measure};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_kernel::{Kind, Shape, SurfaceGeometry};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn the_box() -> Shape {
    sf_kernel::init();
    sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap()
}

fn value(rows: &[Row], key: &str) -> Option<f64> {
    rows.iter()
        .find(|r| r.key == key && r.of.is_none())
        .map(|r| r.value)
}

fn line_edge(shape: &Shape, a: [f64; 3], b: [f64; 3]) -> Entity {
    let same = |p: [f64; 3], q: [f64; 3]| (0..3).all(|i| near(p[i], q[i]));
    let k = (0..shape.count(Kind::Edge))
        .find(|&k| {
            let g = shape.sub(Kind::Edge, k).unwrap().edge_geometry().unwrap();
            (same(g.first, a) && same(g.last, b)) || (same(g.first, b) && same(g.last, a))
        })
        .expect("edge");
    Entity::on(shape, "Box", Target::Edge, k, [0.0; 3]).unwrap()
}

fn plane_face(shape: &Shape, axis: usize, at: f64) -> Entity {
    let k = (0..shape.count(Kind::Face))
        .find(|&k| {
            let f = shape.sub(Kind::Face, k).unwrap();
            match f.surface_geometry().unwrap() {
                SurfaceGeometry::Plane { normal, .. } => {
                    near(normal[axis].abs(), 1.0) && near(f.centre().unwrap()[axis], at)
                }
                _ => false,
            }
        })
        .expect("face");
    Entity::on(shape, "Box", Target::Face, k, [0.0; 3]).unwrap()
}

/// The four corners of the top face of the box, in order round it.
const TOP: [[f64; 3]; 4] = [
    [0.0, 0.0, 30.0],
    [10.0, 0.0, 30.0],
    [10.0, 20.0, 30.0],
    [0.0, 20.0, 30.0],
];

fn top_edges(shape: &Shape, n: usize) -> Vec<Entity> {
    (0..n)
        .map(|i| line_edge(shape, TOP[i], TOP[(i + 1) % 4]))
        .collect()
}

#[test]
fn the_four_edges_round_the_top_face_are_a_closed_loop_of_60() {
    let b = the_box();
    let rows = measure(&top_edges(&b, 4));
    assert!(near(
        value(&rows, "total_length").unwrap(),
        2.0 * (10.0 + 20.0)
    ));
    assert!(near(value(&rows, "chain_gap").unwrap(), 0.0));
    assert!(near(value(&rows, "loop_gap").unwrap(), 0.0));
    // each edge keeps its own length under its number
    let own: Vec<f64> = rows
        .iter()
        .filter(|r| r.key == "length")
        .map(|r| r.value)
        .collect();
    assert_eq!(own.len(), 4);
    assert!(near(own.iter().sum::<f64>(), 60.0));
}

#[test]
fn three_sides_are_a_chain_that_is_not_closed_by_the_missing_side() {
    let b = the_box();
    let rows = measure(&top_edges(&b, 3));
    // 10 + 20 + 10, joined end to end, the end is the 20 long side away from the start
    assert!(near(value(&rows, "total_length").unwrap(), 40.0));
    assert!(near(value(&rows, "chain_gap").unwrap(), 0.0));
    assert!(near(value(&rows, "loop_gap").unwrap(), 20.0));
}

#[test]
fn two_edges_apart_leave_a_gap_and_picked_in_any_order_still_join() {
    let b = the_box();
    // the two 20 long sides: 10 apart
    let sides = vec![line_edge(&b, TOP[1], TOP[2]), line_edge(&b, TOP[3], TOP[0])];
    let rows = measure(&sides);
    assert!(near(value(&rows, "total_length").unwrap(), 40.0));
    assert!(near(value(&rows, "chain_gap").unwrap(), 10.0));
    // the four sides picked 0, 2, 1, 3 (and one of them the other way round) are still one loop
    let order = [0usize, 2, 1, 3].map(|k| line_edge(&b, TOP[k], TOP[(k + 1) % 4]));
    let rows = measure(&order);
    assert!(near(value(&rows, "total_length").unwrap(), 60.0));
    // 0 then 2 are opposite sides (10 long, 10 apart across): the greedy chain goes on to the
    // nearest end each time, so a loop picked out of order still joins when each next is near
    assert!(value(&rows, "chain_gap").unwrap() < 20.0 + 1e-6);
}

#[test]
fn faces_add_up_their_areas() {
    let b = the_box();
    // 10 x 20 = 200 (top), 10 x 30 = 300 (front, y = 0), 20 x 30 = 600 (side, x = 0)
    let rows = measure(&[
        plane_face(&b, 2, 30.0),
        plane_face(&b, 1, 0.0),
        plane_face(&b, 0, 0.0),
    ]);
    assert!(near(
        value(&rows, "total_area").unwrap(),
        200.0 + 300.0 + 600.0
    ));
    // an edge and a face do not make a total of either kind of one thing
    let mixed = measure(&[plane_face(&b, 2, 30.0), top_edges(&b, 1).remove(0)]);
    assert!(value(&mixed, "total_area").is_none());
    assert!(value(&mixed, "total_length").is_none());
}

fn link(a: [f64; 3], b: [f64; 3]) -> Link {
    Link {
        first: a,
        last: b,
        length: ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt(),
    }
}

#[test]
fn the_chain_of_numbers_joins_edges_picked_out_of_order_and_the_wrong_way_round() {
    // a 3-4-5 triangle in the plane, the edges in any order and direction
    let (p, q, r) = ([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 4.0, 0.0]);
    let c = chain(&[link(p, q), link(r, p), link(r, q)]).unwrap();
    assert_eq!(
        c,
        Chain {
            total: 12.0,
            gap: 0.0,
            closing: 0.0
        }
    );
    // an open L: 3 + 4, the end 5 from the start
    let c = chain(&[link(q, p), link(q, r)]).unwrap();
    assert!(near(c.total, 7.0) && near(c.gap, 0.0) && near(c.closing, 5.0));
    // a gap of 2 between the two
    let c = chain(&[link(p, q), link([5.0, 0.0, 0.0], [5.0, 4.0, 0.0])]).unwrap();
    assert!(near(c.gap, 2.0));
    assert!(chain(&[]).is_none());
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
fn measure_entities_takes_up_to_the_most_picks_and_sums_them() {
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
    let picks = |n: usize| -> Vec<Value> {
        (0..n)
            .map(|k| json!({"body": 0, "target": "edge", "index": k % 12}))
            .collect()
    };
    let four = r
        .call(&mut s, "measure.entities", json!({"picks": picks(4)}))
        .0;
    let rows: Vec<Row> = serde_json::from_value(ok(&four)["rows"].clone()).unwrap();
    let own: f64 = rows
        .iter()
        .filter(|r| r.key == "length")
        .map(|r| r.value)
        .sum();
    assert!(near(value(&rows, "total_length").unwrap(), own));
    let too_many = r
        .call(
            &mut s,
            "measure.entities",
            json!({"picks": picks(MAX_PICKS + 1)}),
        )
        .0;
    assert_eq!(too_many["ok"], json!(false));
    let none = r.call(&mut s, "measure.entities", json!({"picks": []})).0;
    assert_eq!(none["ok"], json!(false));
}

#[test]
fn the_units_of_a_document_are_set_per_document_and_part_measure_writes_in_them() {
    let r = registry();
    let mut s = Session::new();
    ok(&r.call(&mut s, "part.new", json!({})).0);
    ok(&r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": 25.4, "b": 25.4, "c": 25.4}),
        )
        .0);
    let m = r.call(&mut s, "part.measure", json!({})).0;
    assert_eq!(ok(&m)["display"]["length_unit"], json!("mm"));
    assert_eq!(ok(&m)["display"]["angle_unit"], json!("deg"));
    let set = r
        .call(
            &mut s,
            "document.set_units",
            json!({"units": "in", "angle": "rad"}),
        )
        .0;
    assert_eq!(ok(&set)["units"], json!("inch,rad"));
    let m = r.call(&mut s, "part.measure", json!({})).0;
    let res = ok(&m);
    // the numbers stay in mm, the display is in inches: a 1 inch cube is 1 cubic inch
    assert!(near(
        res["bodies"][0]["volume"].as_f64().unwrap(),
        25.4_f64.powi(3)
    ));
    assert_eq!(res["display"]["total_volume"], json!("1.0000 in³"));
    assert_eq!(res["display"]["bodies"][0]["area"], json!("6.0000 in²"));
    // only the length changes: the angle stays
    let set = r
        .call(&mut s, "document.set_units", json!({"units": "cm"}))
        .0;
    assert_eq!(ok(&set)["units"], json!("cm,rad"));
    let bad = r
        .call(&mut s, "document.set_units", json!({"units": "furlong"}))
        .0;
    assert_eq!(bad["ok"], json!(false));
    let none = r.call(&mut s, "document.set_units", json!({})).0;
    assert_eq!(none["ok"], json!(false));
    // another document has its own
    ok(&r.call(&mut s, "part.new", json!({})).0);
    let info = r.call(&mut s, "document.info", json!({})).0;
    assert_eq!(ok(&info)["units"], json!("mm"));
}

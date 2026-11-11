#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assembly document and placements, against what can be worked out by hand.

mod common;

use std::f64::consts::{FRAC_PI_2, PI};

use common::root;
use serde_json::{Map, Value, json};
use sf_assembly::{Assembly, Placement, compose, rotation_matrix, rotation_vector, shorten};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

#[test]
fn a_quarter_turn_about_z_takes_x_to_y_and_y_to_minus_x() {
    let p = Placement::new([0.0; 3], [0.0, 0.0, FRAC_PI_2]);
    assert!(close(p.apply_direction([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
    assert!(close(p.apply_direction([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]));
    assert!(close(p.apply_direction([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
    // the turn first, then the shift
    let moved = Placement::new([10.0, 0.0, 5.0], [0.0, 0.0, FRAC_PI_2]);
    assert!(close(moved.apply_point([2.0, 0.0, 0.0]), [10.0, 2.0, 5.0]));
}

#[test]
fn a_rotation_matrix_is_a_rotation_and_goes_back_to_its_vector() {
    for w in [
        [0.3, -0.2, 0.9],
        [1.0, 2.0, -0.5],
        [0.0, 0.0, 3.0],
        [-2.0, 0.1, 0.0],
    ] {
        let m = rotation_matrix(w);
        // orthonormal, determinant 1
        for i in 0..3 {
            for j in 0..3 {
                let dot: f64 = (0..3).map(|k| m[k][i] * m[k][j]).sum();
                assert!(near(dot, if i == j { 1.0 } else { 0.0 }), "{w:?}");
            }
        }
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        assert!(near(det, 1.0));
        assert!(close(rotation_vector(&m), w), "{w:?}");
    }
    // nothing at all
    assert!(close(rotation_vector(&rotation_matrix([0.0; 3])), [0.0; 3]));
}

#[test]
fn a_half_turn_keeps_its_axis() {
    for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        let w = axis.map(|c| c * PI);
        let back = rotation_vector(&rotation_matrix(w));
        // the sign of a half turn's axis does not matter; what it turns about does
        let sign = back
            .iter()
            .zip(axis)
            .map(|(b, a)| b * a)
            .sum::<f64>()
            .signum();
        assert!(close(back.map(|c| c * sign), w), "{axis:?} {back:?}");
    }
}

#[test]
fn a_turn_of_more_than_half_is_shortened_to_the_other_way_round() {
    assert!(close(shorten([0.0, 0.0, 2.0 * PI + 0.3]), [0.0, 0.0, 0.3]));
    assert!(close(shorten([0.0, 0.0, 1.5 * PI]), [0.0, 0.0, -0.5 * PI]));
    assert!(close(shorten([0.0, 0.0, 0.4]), [0.0, 0.0, 0.4]));
    let long = shorten([3.0, 4.0, 0.0]);
    assert!(long.iter().map(|c| c * c).sum::<f64>().sqrt() <= PI + 1e-12);
}

#[test]
fn turns_add_when_they_share_an_axis_and_do_not_otherwise_commute() {
    assert!(close(
        compose([0.0, 0.0, 0.4], [0.0, 0.0, 0.5]),
        [0.0, 0.0, 0.9]
    ));
    let a = compose([FRAC_PI_2, 0.0, 0.0], [0.0, FRAC_PI_2, 0.0]);
    let b = compose([0.0, FRAC_PI_2, 0.0], [FRAC_PI_2, 0.0, 0.0]);
    assert!(!close(a, b));
    // the inner turn first: a quarter about x takes z to -y, then a quarter about z takes -y to x
    let m = rotation_matrix(compose([0.0, 0.0, FRAC_PI_2], [FRAC_PI_2, 0.0, 0.0]));
    assert!(close([m[0][2], m[1][2], m[2][2]], [1.0, 0.0, 0.0]));
}

#[test]
fn turning_about_a_point_keeps_the_body_rigid() {
    let p = Placement::new([10.0, 0.0, 0.0], [0.0; 3]);
    // a quarter turn about the world origin takes the component's origin from x to y
    let r = p.rotated([0.0, 0.0, FRAC_PI_2], Some([0.0; 3]));
    assert!(close(r.position, [0.0, 10.0, 0.0]));
    assert!(close(r.rotation, [0.0, 0.0, FRAC_PI_2]));
    // about its own origin, it stays where it is and only turns
    let s = p.rotated([0.0, 0.0, FRAC_PI_2], None);
    assert!(close(s.position, [10.0, 0.0, 0.0]));
}

fn model(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn what_is_not_the_assemblys_own_is_left_alone_when_it_is_written_back() {
    let m = model(json!({
        "units": "mm", "parameters": [{"name": "w"}], "material": "Steel", "rules": [1],
        "next_id": 3,
        "occurrences": [{"id": 1, "name": "A:1", "ref": {"path": "A.pdat", "name": "A.pdat"},
                         "colour": "red", "placement": {"position": [1, 2, 3], "rotation": [0, 0, 0], "note": "x"}}],
        "constraints": [], "future": {"a": 1}
    }));
    let a = Assembly::from_model(&m);
    let mut out = m.clone();
    a.write_into(&mut out);
    for key in ["units", "parameters", "material", "rules", "future"] {
        assert_eq!(out[key], m[key], "{key}");
    }
    assert_eq!(
        out["occurrences"][0]["colour"], "red",
        "an unknown key on an occurrence stays"
    );
    assert_eq!(out["occurrences"][0]["placement"]["note"], "x");
    assert_eq!(out["components"][0]["path"], "A.pdat");
}

#[test]
fn the_example_assemblies_come_through_the_old_reader_whole() {
    for (file, occurrences) in [
        ("oracle/examples/excavator/Excavator.adat", 48),
        ("oracle/examples/plywood-tote/Tote.adat", 5),
    ] {
        let doc = sf_io::legacy::read(&root().join(file)).unwrap().document;
        let a = Assembly::from_model(&doc.model);
        assert_eq!(a.occurrences.len(), occurrences, "{file}");
        assert!(a.occurrences.iter().all(|o| o.id > 0 && !o.name.is_empty()));
        let names: std::collections::BTreeSet<&str> =
            a.occurrences.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(
            names.len(),
            occurrences,
            "every occurrence has its own name"
        );
        // the same assembly, written and read again
        let mut written = doc.model.clone();
        a.write_into(&mut written);
        assert_eq!(Assembly::from_model(&written), a, "{file}");
    }
}

#[test]
fn names_numbers_and_ids_are_made_as_the_old_program_made_them() {
    let m = model(json!({"occurrences": [
        {"ref": {"path": "Bolt.pdat", "label": "Bolt"}}, {"ref": {"path": "Bolt.pdat", "label": "Bolt"}},
        {"id": 9, "ref": {"path": "x/Plate.v2.pdat", "name": "Plate.v2.pdat"}}, {"ref": {}}]}));
    let mut a = Assembly::from_model(&m);
    let names: Vec<&str> = a.occurrences.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Bolt:1", "Bolt:2", "Plate.v2:1", "Component:1"]);
    let ids: Vec<i64> = a.occurrences.iter().map(|o| o.id).collect();
    assert_eq!(
        ids,
        [10, 11, 9, 12],
        "ids missing come after the highest one"
    );
    assert_eq!(a.new_id(), 13);
    assert_eq!(a.unique_name("Bolt"), "Bolt:3");
}

#[test]
fn an_assembly_with_only_a_component_list_places_them_at_the_origin_or_where_the_transform_says() {
    let m = model(json!({"components": [
        {"path": "A.pdat", "name": "A.pdat", "transform": [1, 2, 3, 0.1, 0.2, 0.3]},
        {"path": "B.pdat", "name": "B.pdat"}]}));
    let a = Assembly::from_model(&m);
    assert_eq!(a.occurrences[0].placement.position, [1.0, 2.0, 3.0]);
    assert_eq!(a.occurrences[0].placement.rotation, [0.1, 0.2, 0.3]);
    assert_eq!(a.occurrences[1].placement, Placement::default());
}

#[test]
fn constraints_know_what_they_hold_on_to() {
    let m = model(
        json!({"occurrences": [{"id": 1, "ref": {}}, {"id": 2, "ref": {}}, {"id": 3, "ref": {}}],
        "constraints": [
          {"id": 4, "kind": "flush", "a": {"occurrence": 1}, "b": {"occurrence": 2}, "offset": 2.5, "flip": true},
          {"id": 5, "a": {"occurrence": 2}, "b": {"occurrence": 3}}]}),
    );
    let a = Assembly::from_model(&m);
    assert_eq!(a.constraints_on(2).len(), 2);
    assert_eq!(a.constraints_on(1).len(), 1);
    assert_eq!(a.constraints_on(9).len(), 0);
    let c = a.constraint(4).unwrap();
    assert_eq!(
        (c.kind.as_str(), c.offset.as_str(), c.flip),
        ("flush", "2.5", true)
    );
    assert_eq!(
        a.constraint(5).unwrap().kind,
        "mate",
        "a kind left out is a mate"
    );
    assert!(a.constraint(5).unwrap().a.reference.is_none());
    assert!(a.constraint(5).unwrap().a.valid());
    assert!(!a.constraint(5).unwrap().a.frame.axial());
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Extrude end conditions measured against formulas: symmetric, two distances, a taper on
//! each side. (Written independently of the code under test.)

mod common;

use common::{box_is, feature, near, only_body, part, rect, sketch_feature};
use serde_json::{Value, json};
use sf_part::rebuild;

fn build(features: Vec<Value>) -> sf_part::Rebuilt {
    sf_kernel::init();
    rebuild(&part(features), "")
}

fn plate(extra: Value) -> Vec<Value> {
    let mut f = json!({"sketch_id": 1});
    f.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    vec![
        sketch_feature(1, "XY", json!([rect([0.0, 0.0], [20.0, 10.0])])),
        feature("extrude", 2, f),
    ]
}

/// Volume of a 20 x 10 rectangle pushed `d` while its walls lean by `angle` degrees.
fn prism(d: f64, angle: f64) -> f64 {
    let t = angle.to_radians().tan();
    let (a, per) = (200.0, 60.0);
    a * d + per * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0
}

#[test]
fn symmetric_20_by_10_by_30_runs_from_minus_15_to_15_with_volume_6000() {
    let p = only_body(&build(plate(
        json!({"extent": "symmetric", "distance": "30"}),
    )));
    assert!(near(p.volume, 6000.0), "{}", p.volume);
    box_is(&p.bbox.unwrap(), [0.0, 0.0, -15.0], [20.0, 10.0, 15.0]);
    assert_eq!((p.solids, p.faces), (1, 6));
}

#[test]
fn two_distances_go_d1_along_the_normal_and_d2_against_it() {
    let p = only_body(&build(plate(
        json!({"extent": "two_distances", "distance": "12", "distance2": "5"}),
    )));
    assert!(near(p.volume, 200.0 * 17.0), "{}", p.volume);
    box_is(&p.bbox.unwrap(), [0.0, 0.0, -5.0], [20.0, 10.0, 12.0]);
    assert_eq!(p.solids, 1);

    // reversing swaps the sides
    let p = only_body(&build(plate(
        json!({"extent": "two_distances", "distance": "12", "distance2": "5", "reversed": true}),
    )));
    box_is(&p.bbox.unwrap(), [0.0, 0.0, -12.0], [20.0, 10.0, 5.0]);
}

#[test]
fn each_side_leans_by_its_own_taper() {
    let p = only_body(&build(plate(json!({
        "extent": "two_distances", "distance": "10", "distance2": "4",
        "taper": "5", "taper2": "-3"
    }))));
    let want = prism(10.0, 5.0) + prism(4.0, -3.0);
    assert!(near(p.volume, want), "{} vs {want}", p.volume);
    assert_eq!(p.solids, 1);
    box_is(
        &p.bbox.unwrap(),
        [
            -10.0 * 5f64.to_radians().tan(),
            -10.0 * 5f64.to_radians().tan(),
            -4.0,
        ],
        [
            20.0 + 10.0 * 5f64.to_radians().tan(),
            10.0 + 10.0 * 5f64.to_radians().tan(),
            10.0,
        ],
    );
}

#[test]
fn a_symmetric_taper_leans_both_halves_outward_from_the_middle_plane() {
    // the sketch is the waist: both halves open out by the same angle
    let p = only_body(&build(plate(
        json!({"extent": "symmetric", "distance": "20", "taper": "4"}),
    )));
    assert!(near(p.volume, 2.0 * prism(10.0, 4.0)), "{}", p.volume);
    assert_eq!(p.solids, 1);
}

#[test]
fn a_second_distance_of_zero_or_less_is_refused_in_plain_words() {
    let r = build(plate(
        json!({"extent": "two_distances", "distance": "10", "distance2": "0"}),
    ));
    assert!(
        r.errors
            .iter()
            .any(|e| e.1.contains("second distance must be positive")),
        "{:?}",
        r.errors
    );
}

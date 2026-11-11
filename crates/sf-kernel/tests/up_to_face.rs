#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What "extrude up to this face" is built from: the distance between shapes, a tool cut
//! down to one side of a face's surface, and the piece of a tool up to the first time
//! it meets a face.

use sf_kernel::{box_shape, distance_between, first_hit, limit_to_face, shapes_touch, sphere};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * a.abs().max(b.abs()).max(1.0)
}

fn highest_face(s: &sf_kernel::Shape) -> sf_kernel::Shape {
    // the flat face on top: the only one with the same height at both ends of its box
    let top = s
        .faces()
        .unwrap()
        .into_iter()
        .filter(|f| {
            let b = f.bounding_box().unwrap().unwrap();
            near(b.min[2], b.max[2])
        })
        .max_by(|a, b| {
            let z = |f: &sf_kernel::Shape| f.bounding_box().unwrap().unwrap().max[2];
            z(a).total_cmp(&z(b))
        });
    top.unwrap()
}

#[test]
fn the_distance_between_shapes_is_the_gap_and_touching_is_zero() {
    sf_kernel::init();
    let a = box_shape(10.0, 10.0, 10.0, [0.0; 3], false).unwrap();
    let apart = box_shape(10.0, 10.0, 10.0, [0.0, 0.0, 15.0], false).unwrap();
    let touching = box_shape(10.0, 10.0, 10.0, [0.0, 0.0, 10.0], false).unwrap();
    assert!(near(distance_between(&a, &apart).unwrap(), 5.0));
    assert!(near(distance_between(&a, &touching).unwrap(), 0.0));
    assert!(!shapes_touch(&a, &apart, 1e-6));
    assert!(shapes_touch(&a, &touching, 1e-6));
}

#[test]
fn a_tool_is_cut_down_to_the_side_of_a_face_that_holds_the_point() {
    sf_kernel::init();
    let block = box_shape(20.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let top = highest_face(&block);
    let tool = box_shape(10.0, 10.0, 100.0, [5.0, 5.0, -20.0], false).unwrap();
    // the side of the top face's plane that holds a point below it
    let below = limit_to_face(&tool, &top, [5.0, 5.0, 0.0]).unwrap();
    let v = below.properties().unwrap();
    assert!(near(v.volume, 10.0 * 10.0 * 50.0), "{}", v.volume);
    assert!(near(v.bbox.unwrap().max[2], 30.0));
    let above = limit_to_face(&tool, &top, [5.0, 5.0, 60.0]).unwrap();
    assert!(near(above.properties().unwrap().volume, 10.0 * 10.0 * 50.0));
    assert!(near(above.properties().unwrap().bbox.unwrap().min[2], 30.0));
}

#[test]
fn a_tool_is_cut_at_the_first_time_it_meets_a_curved_face() {
    sf_kernel::init();
    let ball = sphere(10.0, [0.0, 0.0, 50.0]).unwrap();
    let face = ball.faces().unwrap().remove(0);
    let profile = sf_kernel::circle_face([0.0; 3], [0.0, 0.0, 1.0], 2.0).unwrap();
    let tool = sf_kernel::extrude(&profile, [0.0, 0.0, 1.0], 100.0).unwrap();
    let piece = first_hit(&tool, &face, &profile, 100.0).unwrap();
    let b = piece.properties().unwrap().bbox.unwrap();
    // the rim of the column meets the sphere's underside at radius 2
    assert!(
        near(b.max[2], 50.0 - (100.0_f64 - 4.0).sqrt()),
        "{:?}",
        b.max
    );
    assert!(near(b.min[2], 0.0));
}

#[test]
fn a_face_that_does_not_cross_the_tool_is_refused() {
    sf_kernel::init();
    let ball = sphere(10.0, [0.0, 0.0, -50.0]).unwrap();
    let face = ball.faces().unwrap().remove(0);
    let profile = sf_kernel::circle_face([0.0; 3], [0.0, 0.0, 1.0], 2.0).unwrap();
    let tool = sf_kernel::extrude(&profile, [0.0, 0.0, 1.0], 100.0).unwrap();
    assert!(first_hit(&tool, &face, &profile, 100.0).is_err());
}

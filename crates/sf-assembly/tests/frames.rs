#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Frames of faces, edges and corners of shapes whose geometry is known by hand.

use sf_assembly::{AXIS, CIRCLE, Frame, PLANE, POINT, compatible, describe, frame_from_shape};
use sf_kernel::{Shape, box_shape, cone, cylinder, sphere, torus};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

/// The face of a shape whose centre is nearest a point.
fn face_near(s: &Shape, p: [f64; 3]) -> Shape {
    let mut faces = s.faces().unwrap();
    faces.sort_by(|a, b| {
        let d = |f: &Shape| {
            let c = f.centre().unwrap();
            (0..3).map(|i| (c[i] - p[i]).powi(2)).sum::<f64>()
        };
        d(a).total_cmp(&d(b))
    });
    faces.remove(0)
}

fn edge_near(s: &Shape, p: [f64; 3]) -> Shape {
    let mut edges = s.edges().unwrap();
    edges.sort_by(|a, b| {
        let d = |f: &Shape| {
            let c = f.centre().unwrap();
            (0..3).map(|i| (c[i] - p[i]).powi(2)).sum::<f64>()
        };
        d(a).total_cmp(&d(b))
    });
    edges.remove(0)
}

#[test]
fn the_faces_of_a_box_look_outwards_whichever_way_the_surface_was_made() {
    sf_kernel::init();
    let b = box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap();
    for (at, normal) in [
        ([20.0, 15.0, 20.0], [0.0, 0.0, 1.0]),
        ([20.0, 15.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 15.0, 10.0], [-1.0, 0.0, 0.0]),
        ([40.0, 15.0, 10.0], [1.0, 0.0, 0.0]),
        ([20.0, 0.0, 10.0], [0.0, -1.0, 0.0]),
        ([20.0, 30.0, 10.0], [0.0, 1.0, 0.0]),
    ] {
        let f = frame_from_shape(&face_near(&b, at)).unwrap();
        assert_eq!(f.kind, PLANE);
        assert!(close(f.origin, at), "{at:?}: {:?}", f.origin);
        assert!(close(f.direction, normal), "{at:?}: {:?}", f.direction);
        assert_eq!((f.radius, f.label.as_str()), (0.0, "planar face"));
    }
}

#[test]
fn a_cylinders_wall_is_an_axis_anchored_beside_the_face() {
    sf_kernel::init();
    let c = cylinder(5.0, 20.0, [10.0, 20.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
    let wall = c
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| frame_from_shape(f).is_some_and(|x| x.kind == AXIS))
        .unwrap();
    let f = frame_from_shape(&wall).unwrap();
    assert!(near(f.radius, 5.0));
    assert!(close(f.direction, [0.0, 0.0, 1.0]) || close(f.direction, [0.0, 0.0, -1.0]));
    // on the axis, level with the middle of the wall (z = 10)
    assert!(
        near(f.origin[0], 10.0) && near(f.origin[1], 20.0),
        "{:?}",
        f.origin
    );
    assert!((f.origin[2] - 10.0).abs() < 1e-6, "{:?}", f.origin);
    assert_eq!(f.label, "cylindrical face");
    // its rim is a circle, whose centre is at one end
    let rim = edge_near(&c, [10.0, 25.0, 20.0]);
    let r = frame_from_shape(&rim).unwrap();
    assert_eq!(r.kind, CIRCLE);
    assert!(near(r.radius, 5.0));
    assert!(close(r.origin, [10.0, 20.0, 20.0]), "{:?}", r.origin);
    assert!(r.axial());
}

#[test]
fn a_cone_has_an_axis_and_the_radius_at_its_reference_end() {
    sf_kernel::init();
    let k = cone(8.0, 3.0, 15.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let side = k
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| frame_from_shape(f).is_some_and(|x| x.label == "conical face"))
        .unwrap();
    let f = frame_from_shape(&side).unwrap();
    assert_eq!(f.kind, AXIS);
    assert!(near(f.radius, 8.0), "{}", f.radius);
}

#[test]
fn straight_edges_are_axes_and_corners_are_points() {
    sf_kernel::init();
    let b = box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap();
    let e = frame_from_shape(&edge_near(&b, [20.0, 0.0, 0.0])).unwrap();
    assert_eq!((e.kind.as_str(), e.label.as_str()), (AXIS, "straight edge"));
    assert!(close(e.direction, [1.0, 0.0, 0.0]));
    // the anchor is the point on the line nearest the edge's middle
    assert!(close(e.origin, [20.0, 0.0, 0.0]), "{:?}", e.origin);
    assert_eq!(e.radius, 0.0);
    let v = b
        .vertices()
        .unwrap()
        .into_iter()
        .find(|v| close(v.centre().unwrap(), [40.0, 30.0, 20.0]))
        .unwrap();
    let p = frame_from_shape(&v).unwrap();
    assert_eq!((p.kind.as_str(), p.label.as_str()), (POINT, "vertex"));
    assert!(close(p.origin, [40.0, 30.0, 20.0]));
    assert!(close(p.direction, [0.0, 0.0, 1.0]));
    assert!(!p.axial());
}

#[test]
fn nothing_can_be_mated_to_a_sphere_a_torus_a_spline_or_nothing_at_all() {
    sf_kernel::init();
    let ball = sphere(10.0, [0.0; 3]).unwrap();
    assert!(frame_from_shape(&ball.faces().unwrap()[0]).is_none());
    let ring = torus(20.0, 5.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    assert!(frame_from_shape(&ring.faces().unwrap()[0]).is_none());
    let curve =
        sf_kernel::spline_edge(&[[0.0, 0.0, 0.0], [5.0, 3.0, 0.0], [10.0, 0.0, 2.0]]).unwrap();
    assert!(frame_from_shape(&curve).is_none());
    // a whole body is not a face, an edge or a corner
    assert!(frame_from_shape(&ball).is_none());
}

fn f(kind: &str) -> Frame {
    Frame {
        kind: kind.to_owned(),
        ..Frame::default()
    }
}

#[test]
fn what_each_constraint_can_drive() {
    let (plane, axis, circle, point) = (f(PLANE), f(AXIS), f(CIRCLE), f(POINT));
    // insert needs two axes
    assert!(compatible(Some(&axis), Some(&circle), "insert"));
    assert!(!compatible(Some(&plane), Some(&axis), "insert"));
    // angle: anything but a corner
    assert!(compatible(Some(&plane), Some(&axis), "angle"));
    assert!(!compatible(Some(&point), Some(&plane), "angle"));
    // tangent: a round thing against a flat or round one, not two flats
    assert!(compatible(Some(&axis), Some(&plane), "tangent"));
    assert!(compatible(Some(&plane), Some(&circle), "tangent"));
    assert!(!compatible(Some(&plane), Some(&plane), "tangent"));
    // flush has nothing to align on a corner; mate takes any
    assert!(!compatible(Some(&point), Some(&plane), "flush"));
    assert!(compatible(Some(&point), Some(&point), "mate"));
    // a frame that could not be made is never driven
    assert!(!compatible(None, Some(&plane), "mate"));
    assert!(describe("mate", None, Some(&plane)).contains("does not apply to a ? and a"));
}

#[test]
fn a_constraint_is_described_in_a_line() {
    let mut plane = f(PLANE);
    plane.label = "planar face".into();
    assert_eq!(
        describe("mate", Some(&plane), Some(&plane)),
        "Faces turned towards each other."
    );
    assert_eq!(
        describe("flush", Some(&plane), Some(&plane)),
        "Faces turned the same way."
    );
    let mut hole = f(AXIS);
    hole.label = "cylindrical face".into();
    assert!(describe("mate", Some(&hole), Some(&hole)).starts_with("Axes made collinear"));
    assert!(describe("insert", Some(&hole), Some(&hole)).starts_with("Axes collinear"));
    assert_eq!(
        describe("mate", Some(&plane), Some(&hole)),
        "Mate between a planar face and a cylindrical face."
    );
}

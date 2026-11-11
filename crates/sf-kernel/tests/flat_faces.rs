#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Moving a plane to XY, the outline of a face, and a face from a wire: what flattening a
//! part for cutting is made of.

use sf_kernel::{
    BoolOp, Kind, Shape, boolean, box_shape, cylinder, face_of_wire, outer_wire, to_xy,
};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn top_of(plate: &Shape) -> Shape {
    plate
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| {
            near(f.centre().unwrap()[2], 6.0)
                && f.bounding_box().unwrap().unwrap().max[2]
                    - f.bounding_box().unwrap().unwrap().min[2]
                    < 1e-3
        })
        .unwrap()
}

fn holed() -> Shape {
    sf_kernel::init();
    let plate = box_shape(100.0, 60.0, 6.0, [0.0; 3], false).unwrap();
    let hole = cylinder(4.0, 30.0, [30.0, 30.0, -10.0], [0.0, 0.0, 1.0]).unwrap();
    boolean(&plate, &hole, BoolOp::Cut).unwrap()
}

#[test]
fn a_plane_is_moved_to_the_world_xy_plane_and_the_shape_with_it() {
    let top = top_of(&holed());
    let flat = to_xy(&top, top.centre().unwrap(), [0.0, 0.0, 1.0]).unwrap();
    let b = flat.bounding_box().unwrap().unwrap();
    // the face is now in z = 0, and its centre of area is where the origin was put
    assert!(b.min[2].abs() < 1e-6 && b.max[2].abs() < 1e-6, "{b:?}");
    assert!(b.max[0] - b.min[0] > 99.9 && b.max[1] - b.min[1] > 59.9);
    // tilted in space, it comes down flat all the same
    let tilted = sf_kernel::rotate(&top, [0.0; 3], [1.0, 1.0, 0.0], 30.0).unwrap();
    let n = {
        let sf_kernel::SurfaceGeometry::Plane { normal, .. } = tilted.surface_geometry().unwrap()
        else {
            panic!("not flat")
        };
        if tilted.is_reversed() {
            normal.map(|c| -c)
        } else {
            normal
        }
    };
    let down = to_xy(&tilted, tilted.centre().unwrap(), n).unwrap();
    let c = down.bounding_box().unwrap().unwrap();
    assert!(c.min[2].abs() < 1e-5 && c.max[2].abs() < 1e-5);
}

#[test]
fn the_outline_of_a_face_is_the_wire_that_is_not_a_hole() {
    let top = top_of(&holed());
    let wires = top.subs(Kind::Wire).unwrap();
    assert_eq!(wires.len(), 2);
    let outer = outer_wire(&top).unwrap();
    let b = outer.bounding_box().unwrap().unwrap();
    assert!(
        near(b.max[0] - b.min[0], 100.0) && near(b.max[1] - b.min[1], 60.0),
        "{b:?}"
    );
    assert!(wires.iter().any(|w| w.same_as(&outer)));
    // not a face: nothing to be the outline of
    assert!(outer_wire(&outer).is_err());
}

#[test]
fn a_flat_wire_bounds_a_face_whose_area_is_what_it_encloses() {
    let top = top_of(&holed());
    let wires = top.subs(Kind::Wire).unwrap();
    let outer = outer_wire(&top).unwrap();
    let hole = wires.iter().find(|w| !w.same_as(&outer)).unwrap();
    let flat = to_xy(hole, top.centre().unwrap(), [0.0, 0.0, 1.0]).unwrap();
    let f = face_of_wire(&flat).unwrap();
    assert!(near(
        f.properties().unwrap().area,
        std::f64::consts::PI * 16.0
    ));
    // a shape that is not a wire has no face
    assert!(face_of_wire(&top).is_err());
}

#[test]
fn a_wire_is_offset_in_both_directions_with_round_corners_and_its_edges_come_in_order() {
    use sf_kernel::{edge_start, offset_wire, polyline_wire, shared_area, wire_edges};
    sf_kernel::init();
    let square = polyline_wire(
        &[
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ],
        true,
    )
    .unwrap();
    // one of the two signs grows it and the other shrinks it; which is which is for the caller
    let area = |v: f64| {
        let r = offset_wire(&square, v).unwrap();
        let w = r.subs(Kind::Wire).unwrap().into_iter().next().unwrap_or(r);
        face_of_wire(&w).unwrap().properties().unwrap().area
    };
    let (a, b) = (area(1.0), area(-1.0));
    let (big, small) = if a > b { (a, b) } else { (b, a) };
    // grown: 100 + perimeter 40 * 1 + corners pi; shrunk: 8 x 8
    assert!(near(big, 100.0 + 40.0 + std::f64::consts::PI), "{big}");
    assert!(near(small, 64.0), "{small}");
    // four edges, in the order they are walked: each begins where the one before ended
    let edges = wire_edges(&square);
    assert_eq!(edges.len(), 4);
    for k in 0..4 {
        let this = edges[k].edge_geometry().unwrap();
        let next = edges[(k + 1) % 4].edge_geometry().unwrap();
        let end = if edges[k].is_reversed() {
            this.first
        } else {
            this.last
        };
        let begin = if edges[(k + 1) % 4].is_reversed() {
            next.last
        } else {
            next.first
        };
        assert!(
            (0..3).all(|i| near(end[i], begin[i])),
            "edge {k}: {end:?} {begin:?}"
        );
    }
    // where the first sets off, and which way
    let (p, d) = edge_start(&edges[0]).unwrap();
    assert!(near((d[0] * d[0] + d[1] * d[1]).sqrt(), 1.0));
    assert!(near(d[2], 0.0));
    assert!((p[0] == 0.0 || p[0] == 10.0 || near(p[0], 0.0) || near(p[0], 10.0)) && p[2] == 0.0);
    assert!(edge_start(&square).is_none());
    // the area two faces have in common
    let f = |x: f64| {
        let w = polyline_wire(
            &[
                [x, 0.0, 0.0],
                [x + 10.0, 0.0, 0.0],
                [x + 10.0, 10.0, 0.0],
                [x, 10.0, 0.0],
            ],
            true,
        )
        .unwrap();
        face_of_wire(&w).unwrap()
    };
    assert!(near(shared_area(&f(0.0), &f(4.0)), 60.0));
    assert!(near(shared_area(&f(0.0), &f(0.0)), 100.0));
    assert!(near(shared_area(&f(0.0), &f(20.0)), 0.0));
    assert_eq!(shared_area(&square, &square), 0.0, "wires have no area");
}

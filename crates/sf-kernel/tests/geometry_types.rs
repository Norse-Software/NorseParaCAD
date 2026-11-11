#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What kind of curve an edge lies on and what kind of surface a face lies on, and
//! which way round a face is. Naming leans on all three.

use sf_kernel::{CurveType, Shape, SurfaceType};

fn surfaces(s: &Shape) -> Vec<SurfaceType> {
    s.faces()
        .unwrap()
        .iter()
        .map(|f| f.surface_type().unwrap())
        .collect()
}

fn curves(s: &Shape) -> Vec<CurveType> {
    s.edges()
        .unwrap()
        .iter()
        .map(|e| e.curve_type().unwrap())
        .collect()
}

fn count<T: PartialEq>(list: &[T], what: T) -> usize {
    list.iter().filter(|x| **x == what).count()
}

#[test]
fn every_primitive_is_made_of_the_surfaces_and_curves_it_should_be() {
    sf_kernel::init();
    let z = [0.0, 0.0, 1.0];
    let cube = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    assert_eq!(surfaces(&cube), vec![SurfaceType::Plane; 6]);
    assert_eq!(curves(&cube), vec![CurveType::Line; 12]);

    let can = sf_kernel::cylinder(5.0, 10.0, [0.0; 3], z).unwrap();
    let s = surfaces(&can);
    assert_eq!(
        (
            count(&s, SurfaceType::Plane),
            count(&s, SurfaceType::Cylinder)
        ),
        (2, 1)
    );
    let c = curves(&can);
    assert_eq!(
        (count(&c, CurveType::Circle), count(&c, CurveType::Line)),
        (2, 1),
        "two rims and a seam"
    );

    assert_eq!(
        surfaces(&sf_kernel::sphere(5.0, [0.0; 3]).unwrap()),
        vec![SurfaceType::Sphere]
    );
    assert!(
        surfaces(&sf_kernel::torus(20.0, 4.0, [0.0; 3], z).unwrap()).contains(&SurfaceType::Torus)
    );
    let cone = sf_kernel::cone(8.0, 3.0, 12.0, [0.0; 3], z).unwrap();
    assert_eq!(count(&surfaces(&cone), SurfaceType::Cone), 1);
}

#[test]
fn a_fillet_makes_round_faces_and_a_curve_through_points_is_a_spline() {
    sf_kernel::init();
    let cube = sf_kernel::box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap();
    let rounded = sf_kernel::fillet(&cube, &[0], 4.0).unwrap();
    assert_eq!(count(&surfaces(&rounded), SurfaceType::Cylinder), 1);
    let spline = sf_kernel::spline_edge(&[
        [0.0, 0.0, 0.0],
        [10.0, 8.0, 0.0],
        [20.0, -4.0, 0.0],
        [30.0, 0.0, 0.0],
    ])
    .unwrap();
    assert_eq!(spline.curve_type().unwrap(), CurveType::BSpline);
    let arc = sf_kernel::arc_edge([10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [-10.0, 0.0, 0.0]).unwrap();
    assert_eq!(arc.curve_type().unwrap(), CurveType::Circle);
}

#[test]
fn a_faces_outside_is_the_side_its_orientation_says() {
    sf_kernel::init();
    let cube = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    // The surface of the face on the bottom looks up, but its outside is down: that is
    // what being reversed means, and it is true of exactly the faces whose surface
    // normal points into the box
    let mut reversed_where = Vec::new();
    for f in cube.faces().unwrap() {
        let p = f.face_plane().unwrap().unwrap();
        let centre = f.centre().unwrap();
        let from_middle = [centre[0] - 5.0, centre[1] - 10.0, centre[2] - 15.0];
        let inwards = (0..3).map(|i| p.normal[i] * from_middle[i]).sum::<f64>() < 0.0;
        assert_eq!(f.is_reversed(), inwards, "face at {centre:?}");
        reversed_where.push(f.is_reversed());
    }
    assert!(
        reversed_where.iter().any(|r| *r) && reversed_where.iter().any(|r| !*r),
        "a box has both"
    );
}

#[test]
fn the_names_are_words_and_read_back() {
    for c in [
        CurveType::Line,
        CurveType::Circle,
        CurveType::Ellipse,
        CurveType::Hyperbola,
        CurveType::Parabola,
        CurveType::Bezier,
        CurveType::BSpline,
        CurveType::Offset,
        CurveType::Other,
    ] {
        assert_eq!(CurveType::parse(c.as_str()), Some(c));
    }
    for s in [
        SurfaceType::Plane,
        SurfaceType::Cylinder,
        SurfaceType::Cone,
        SurfaceType::Sphere,
        SurfaceType::Torus,
        SurfaceType::Bezier,
        SurfaceType::BSpline,
        SurfaceType::Revolution,
        SurfaceType::Extrusion,
        SurfaceType::Offset,
        SurfaceType::Other,
    ] {
        assert_eq!(SurfaceType::parse(s.as_str()), Some(s));
    }
    // the words are what a document keeps, so they are fixed here
    let curves = [
        (CurveType::Line, "line"),
        (CurveType::Circle, "circle"),
        (CurveType::Ellipse, "ellipse"),
        (CurveType::Hyperbola, "hyperbola"),
        (CurveType::Parabola, "parabola"),
        (CurveType::Bezier, "bezier"),
        (CurveType::BSpline, "bspline"),
        (CurveType::Offset, "offset"),
        (CurveType::Other, "other"),
    ];
    for (c, word) in curves {
        assert_eq!(c.as_str(), word);
    }
    let surfaces = [
        (SurfaceType::Plane, "plane"),
        (SurfaceType::Cylinder, "cylinder"),
        (SurfaceType::Cone, "cone"),
        (SurfaceType::Sphere, "sphere"),
        (SurfaceType::Torus, "torus"),
        (SurfaceType::Bezier, "bezier"),
        (SurfaceType::BSpline, "bspline"),
        (SurfaceType::Revolution, "revolution"),
        (SurfaceType::Extrusion, "extrusion"),
        (SurfaceType::Offset, "offset"),
        (SurfaceType::Other, "other"),
    ];
    for (s, word) in surfaces {
        assert_eq!(s.as_str(), word);
    }
    assert_eq!(CurveType::parse("wobbly"), None);
    assert_eq!(
        SurfaceType::parse("circle"),
        None,
        "a curve is not a surface"
    );
}

// ------------------------------------------------------------ the surface itself

use sf_kernel::SurfaceGeometry;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

#[test]
fn a_surface_says_where_it_is_and_how_big() {
    sf_kernel::init();
    let z = [0.0, 0.0, 1.0];
    let can = sf_kernel::cylinder(5.0, 10.0, [1.0, 2.0, 3.0], z).unwrap();
    let side = can
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.surface_type().unwrap() == SurfaceType::Cylinder)
        .unwrap();
    match side.surface_geometry().unwrap() {
        SurfaceGeometry::Cylinder {
            origin,
            axis,
            radius,
        } => {
            assert!(near(radius, 5.0));
            assert!(near3(axis, z) || near3(axis, [0.0, 0.0, -1.0]));
            assert!(
                near(origin[0], 1.0) && near(origin[1], 2.0),
                "{origin:?}: on the axis"
            );
        }
        other => panic!("{other:?}"),
    }
    let ball = sf_kernel::sphere(7.5, [3.0, 4.0, 5.0]).unwrap();
    match ball.faces().unwrap()[0].surface_geometry().unwrap() {
        SurfaceGeometry::Sphere { centre, radius } => {
            assert!(near3(centre, [3.0, 4.0, 5.0]) && near(radius, 7.5))
        }
        other => panic!("{other:?}"),
    }
    let ring = sf_kernel::torus(20.0, 4.0, [0.0; 3], z).unwrap();
    match ring.faces().unwrap()[0].surface_geometry().unwrap() {
        SurfaceGeometry::Torus {
            centre,
            major,
            minor,
            ..
        } => assert!(near3(centre, [0.0; 3]) && near(major, 20.0) && near(minor, 4.0)),
        other => panic!("{other:?}"),
    }
    let cone = sf_kernel::cone(8.0, 3.0, 12.0, [0.0; 3], z).unwrap();
    let slope = cone
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.surface_type().unwrap() == SurfaceType::Cone)
        .unwrap();
    match slope.surface_geometry().unwrap() {
        SurfaceGeometry::Cone {
            half_angle,
            ref_radius,
            ..
        } => {
            assert!(
                near(half_angle.abs(), ((8.0_f64 - 3.0) / 12.0).atan()),
                "{half_angle}"
            );
            assert!(
                near(ref_radius, 8.0),
                "the radius at the origin, where the cone starts: {ref_radius}"
            );
        }
        other => panic!("{other:?}"),
    }
    let cube = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let top = cube
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.centre().unwrap()[2] > 29.0)
        .unwrap();
    match top.surface_geometry().unwrap() {
        SurfaceGeometry::Plane { origin, normal, .. } => {
            assert!(near(origin[2], 30.0));
            assert!(near3(normal, z) || near3(normal, [0.0, 0.0, -1.0]));
        }
        other => panic!("{other:?}"),
    }
    let spline = sf_kernel::spline_edge(&[[0.0; 3], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]]).unwrap();
    let _ = spline; // an edge has no surface, and asking is an error, not a crash
    assert!(
        spline.surface_geometry().is_err()
            || matches!(spline.surface_geometry(), Ok(SurfaceGeometry::Other))
    );
}

#[test]
fn an_edge_bounds_two_faces_and_a_face_has_as_many_edges_as_sides() {
    sf_kernel::init();
    let cube = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let edges = cube.edge_faces().unwrap();
    assert_eq!(edges.len(), 12);
    assert!(
        edges.iter().all(|f| f.len() == 2 && f[0] != f[1]),
        "{edges:?}"
    );
    let mut per_face = vec![0; 6];
    for faces in &edges {
        for f in faces {
            per_face[*f] += 1;
        }
    }
    assert_eq!(per_face, vec![4; 6]);
    // an edge between two faces is where they meet: the shared edge of the top and the front
    let faces = cube.faces().unwrap();
    let top = faces
        .iter()
        .position(|f| f.centre().unwrap()[2] > 29.0)
        .unwrap();
    let front = faces
        .iter()
        .position(|f| f.centre().unwrap()[1] < 1.0)
        .unwrap();
    let shared: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, f)| f.contains(&top) && f.contains(&front))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(shared.len(), 1);
    let c = cube.edges().unwrap()[shared[0]].centre().unwrap();
    assert!(near3(c, [5.0, 0.0, 30.0]), "{c:?}");
}

#[test]
fn a_seam_belongs_to_its_face_once_and_a_sheet_edge_to_one_face() {
    sf_kernel::init();
    let can = sf_kernel::cylinder(5.0, 10.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let faces = can.edge_faces().unwrap();
    let curves = curves(&can);
    for (f, kind) in faces.iter().zip(&curves) {
        match kind {
            CurveType::Circle => assert_eq!(f.len(), 2, "a rim joins the side and an end"),
            CurveType::Line => assert_eq!(f.len(), 1, "the seam is one face, once: {f:?}"),
            other => panic!("{other:?}"),
        }
    }
    let square =
        sf_kernel::polygon_face(&[[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]])
            .unwrap();
    assert!(square.edge_faces().unwrap().iter().all(|f| f.len() == 1));
}

#[test]
fn the_distance_from_a_point_is_to_the_nearest_part_of_the_shape() {
    sf_kernel::init();
    let cube = sf_kernel::box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap();
    assert!(near(cube.distance_to([50.0, 15.0, 10.0]).unwrap(), 10.0));
    assert!(
        near(cube.distance_to([20.0, 15.0, 10.0]).unwrap(), 0.0),
        "inside is zero"
    );
    assert!(
        near(cube.distance_to([43.0, 34.0, 20.0]).unwrap(), 5.0),
        "past a corner: 3 and 4 give 5"
    );
    let top = cube
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.centre().unwrap()[2] > 19.0)
        .unwrap();
    assert!(near(top.distance_to([20.0, 15.0, 27.0]).unwrap(), 7.0));
    let edge = cube
        .edges()
        .unwrap()
        .into_iter()
        .find(|e| near3(e.centre().unwrap(), [20.0, 0.0, 0.0]))
        .unwrap();
    assert!(near(edge.distance_to([20.0, -3.0, 4.0]).unwrap(), 5.0));
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Delete face (healing) and non-uniform scale in the kernel. The numbers are worked out here
//! from the sizes of the shapes.

use sf_kernel::surface::{delete_faces, scale_axes};
use sf_kernel::{Shape, SurfaceType, box_shape, cylinder, fillet};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn unit_box() -> Shape {
    sf_kernel::init();
    box_shape(10.0, 10.0, 10.0, [0.0; 3], false).unwrap()
}

/// The edge that runs along z at x = 10, y = 10.
fn corner_edge(b: &Shape) -> usize {
    b.edges()
        .unwrap()
        .iter()
        .position(|e| {
            let c = e.centre().unwrap();
            (c[0] - 10.0).abs() < 1e-9 && (c[1] - 10.0).abs() < 1e-9 && (c[2] - 5.0).abs() < 1e-9
        })
        .unwrap()
}

#[test]
fn deleting_the_face_of_a_rounded_corner_heals_it_back_to_the_sharp_box() {
    let b = unit_box();
    let rounded = fillet(&b, &[corner_edge(&b)], 2.0).unwrap();
    let faces = rounded.faces().unwrap();
    assert_eq!(faces.len(), 7);
    let round = faces
        .iter()
        .position(|f| f.surface_type().unwrap() == SurfaceType::Cylinder)
        .unwrap();
    // the corner took (1 - pi/4) r^2 of the section, over the height
    let cut = (1.0 - std::f64::consts::FRAC_PI_4) * 4.0 * 10.0;
    assert!(near(rounded.properties().unwrap().volume, 1000.0 - cut));
    let healed = delete_faces(&rounded, &[round]).unwrap();
    assert_eq!(healed.faces().unwrap().len(), 6);
    assert!(near(healed.properties().unwrap().volume, 1000.0));
}

#[test]
fn a_face_nothing_can_close_is_refused() {
    let b = unit_box();
    let top = b
        .faces()
        .unwrap()
        .iter()
        .position(|f| (f.centre().unwrap()[2] - 10.0).abs() < 1e-9)
        .unwrap();
    assert!(delete_faces(&b, &[top]).is_err());
}

#[test]
fn scale_two_one_three_makes_a_box_of_volume_six_thousand_with_flat_faces() {
    let b = unit_box();
    let s = scale_axes(&b, [2.0, 1.0, 3.0], [0.0; 3]).unwrap();
    assert!(near(s.properties().unwrap().volume, 6000.0));
    let bb = s.bounding_box().unwrap().unwrap();
    for (got, want) in bb.max.iter().zip([20.0, 10.0, 30.0]) {
        assert!(near(*got, want), "{got} {want}");
    }
    for f in s.faces().unwrap() {
        assert!(f.face_plane().unwrap().is_some(), "a face lost its plane");
    }
}

#[test]
fn scale_about_a_point_keeps_that_point_fixed() {
    let b = unit_box();
    let s = scale_axes(&b, [3.0, 1.0, 1.0], [5.0, 5.0, 5.0]).unwrap();
    let bb = s.bounding_box().unwrap().unwrap();
    assert!(near(bb.min[0], -10.0) && near(bb.max[0], 20.0), "{bb:?}");
    assert!(near(bb.min[1], 0.0) && near(bb.max[1], 10.0));
}

#[test]
fn stretching_a_cylinder_along_its_axis_scales_its_volume_by_the_factor() {
    sf_kernel::init();
    let c = cylinder(3.0, 10.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let v = std::f64::consts::PI * 9.0 * 10.0; // r 3, height 10
    let s = scale_axes(&c, [1.0, 1.0, 2.5], [0.0; 3]).unwrap();
    assert!(
        near(s.properties().unwrap().volume, v * 2.5),
        "{:?}",
        s.properties()
    );
    // across the axis the cylinder becomes an ellipse: x by 2, y by 1
    let e = scale_axes(&c, [2.0, 1.0, 1.0], [0.0; 3]).unwrap();
    assert!(near(e.properties().unwrap().volume, v * 2.0));
}

#[test]
fn zero_or_negative_factors_are_refused() {
    let b = unit_box();
    assert!(scale_axes(&b, [0.0, 1.0, 1.0], [0.0; 3]).is_err());
    assert!(scale_axes(&b, [1.0, -1.0, 1.0], [0.0; 3]).is_err());
}

// ------------------------------------------------------------------ lineage, offset, replace, bend

use sf_kernel::BoolOp;
use sf_kernel::surface::{BendFrame, bend_body, face_lineage, offset_faces, replace_face_by};

fn face_at(b: &Shape, p: [f64; 3]) -> usize {
    b.faces()
        .unwrap()
        .iter()
        .position(|f| {
            let c = f.centre().unwrap();
            (0..3).all(|k| (c[k] - p[k]).abs() < 1e-6)
        })
        .unwrap_or_else(|| panic!("a face centred at {p:?}"))
}

/// A box (feature 1) with a boss (feature 2) joined on top: every face of the boss above the box
/// was made by 2, the box's top (cut round the boss) still by 1 but changed by 2, the box's sides
/// by 1 and not changed.
#[test]
fn faces_keep_the_feature_that_made_them_through_a_boolean() {
    let b = unit_box();
    let none = Shape::null();
    let (m0, c0) = face_lineage(&none, &[], &[], &b, 1).unwrap();
    assert_eq!(m0, vec![1; 6]);
    assert_eq!(c0, vec![1; 6]);
    let boss = cylinder(2.0, 5.0, [5.0, 5.0, 10.0], [0.0, 0.0, 1.0]).unwrap();
    let joined = sf_kernel::combine(&b, &boss, BoolOp::Join).unwrap();
    let (m, c) = face_lineage(&b, &m0, &c0, &joined, 2).unwrap();
    let faces = joined.faces().unwrap();
    for (i, f) in faces.iter().enumerate() {
        let centre = f.centre().unwrap();
        let above = centre[2] > 10.0 + 1e-6;
        if above {
            assert_eq!(m[i], 2, "boss face {i} at {centre:?}");
        } else {
            assert_eq!(m[i], 1, "box face {i} at {centre:?}");
        }
        let top =
            (centre[2] - 10.0).abs() < 1e-6 && f.surface_type().unwrap() == SurfaceType::Plane;
        if top {
            assert_eq!(c[i], 2, "the top was cut round the boss");
        } else if !above {
            assert_eq!(c[i], 1, "side {i} untouched");
        }
    }
}

/// A trapezoid prism (base 40, top 20, height 20, depth 30) with its top moved 5 up: the sloping
/// walls run on, so the top is 15 wide at height 25: (40 + 15) / 2 x 25 x 30.
#[test]
fn a_top_between_sloping_walls_moves_and_the_walls_run_on() {
    sf_kernel::init();
    let section = sf_kernel::polygon_face(&[
        [0.0, 0.0, 0.0],
        [40.0, 0.0, 0.0],
        [30.0, 0.0, 20.0],
        [10.0, 0.0, 20.0],
    ])
    .unwrap();
    let prism = sf_kernel::extrude(&section, [0.0, 1.0, 0.0], 30.0).unwrap();
    let top = face_at(&prism, [20.0, 15.0, 20.0]);
    let up = offset_faces(&prism, &[top], &[5.0]).unwrap();
    let w = 40.0 - 2.0 * 25.0 * 10.0 / 20.0;
    assert!(near(
        up.properties().unwrap().volume,
        (40.0 + w) / 2.0 * 25.0 * 30.0
    ));
    let down = offset_faces(&prism, &[top], &[-5.0]).unwrap();
    let w = 40.0 - 2.0 * 15.0 * 10.0 / 20.0;
    assert!(near(
        down.properties().unwrap().volume,
        (40.0 + w) / 2.0 * 15.0 * 30.0
    ));
}

/// A hole of radius 5 through a 40 x 40 x 10 block, its wall moved 2 out of the part (into the
/// hole): radius 3, so 16000 - 9 pi 10; moved 2 into the part: radius 7.
#[test]
fn a_round_face_moved_changes_its_radius() {
    sf_kernel::init();
    let block = box_shape(40.0, 40.0, 10.0, [0.0; 3], false).unwrap();
    let pin = cylinder(5.0, 12.0, [20.0, 20.0, -1.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::combine(&block, &pin, BoolOp::Cut).unwrap();
    let wall = holed
        .faces()
        .unwrap()
        .iter()
        .position(|f| f.surface_type().unwrap() == SurfaceType::Cylinder)
        .unwrap();
    let pi = std::f64::consts::PI;
    let smaller = offset_faces(&holed, &[wall], &[2.0]).unwrap();
    assert!(near(
        smaller.properties().unwrap().volume,
        16000.0 - pi * 9.0 * 10.0
    ));
    let larger = offset_faces(&holed, &[wall], &[-2.0]).unwrap();
    assert!(near(
        larger.properties().unwrap().volume,
        16000.0 - pi * 49.0 * 10.0
    ));
}

/// The +x end of a 40 x 30 x 20 box put onto a round face of radius 50 about a line along z
/// through x = -5, y = 15: the end bulges to x = -5 + sqrt(2500 - (y - 15)^2).
#[test]
fn a_flat_face_replaced_by_a_round_one_follows_the_curve() {
    sf_kernel::init();
    let b = box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap();
    let drum = cylinder(50.0, 10.0, [-5.0, 15.0, -30.0], [0.0, 0.0, 1.0]).unwrap();
    let round = drum
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.surface_type().unwrap() == SurfaceType::Cylinder)
        .unwrap();
    let end = face_at(&b, [40.0, 15.0, 10.0]);
    let made = replace_face_by(&b, end, &round).unwrap();
    // integral of sqrt(R^2 - s^2) over s in -15..15
    let (r, h): (f64, f64) = (50.0, 15.0);
    let arc = h * (r * r - h * h).sqrt() + r * r * (h / r).asin();
    let want = 20.0 * (arc - 5.0 * 30.0);
    assert!(
        (made.properties().unwrap().volume - want).abs() < 1e-4 * want,
        "{} vs {want}",
        made.properties().unwrap().volume
    );
    // pushed in: a drum whose face lies inside the box cuts it
    let inner = cylinder(50.0, 10.0, [-15.0, 15.0, -30.0], [0.0, 0.0, 1.0]).unwrap();
    let round = inner
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| f.surface_type().unwrap() == SurfaceType::Cylinder)
        .unwrap();
    let cut = replace_face_by(&b, end, &round).unwrap();
    let want = 20.0 * (arc - 15.0 * 30.0);
    assert!((cut.properties().unwrap().volume - want).abs() < 1e-4 * want);
}

/// A plate 100 x 20 x 10 bent 90 degrees about the line x = 50 on its middle plane (z = 5), radius
/// 20: the middle plane keeps its length, so the volume stays 20000; the leg past the bend zone
/// (50 - 20 pi / 2 long) stands up at x = 70 +- 5, reaching z = 25 + that length.
#[test]
fn a_plate_bent_about_a_line_keeps_its_volume_and_stands_up() {
    sf_kernel::init();
    let plate = box_shape(100.0, 20.0, 10.0, [0.0; 3], false).unwrap();
    let frame = BendFrame {
        origin: [50.0, 0.0, 5.0],
        line: [0.0, 1.0, 0.0],
        across: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
    };
    let pi = std::f64::consts::PI;
    let bent = bend_body(&plate, &frame, 20.0, pi / 2.0).unwrap();
    let p = bent.properties().unwrap();
    assert!(near(p.volume, 20000.0), "{}", p.volume);
    let bb = bent.bounding_box().unwrap().unwrap();
    let leg = 50.0 - 20.0 * pi / 2.0;
    assert!((bb.max[0] - 75.0).abs() < 1e-4, "{bb:?}");
    assert!((bb.max[2] - (25.0 + leg)).abs() < 1e-4, "{bb:?}");
    // the neutral plane on the bottom face: Pappus, the zone is 200 x (pi/2) x (20 - 5)
    let low = BendFrame {
        origin: [50.0, 0.0, 0.0],
        ..frame
    };
    let bent = bend_body(&plate, &low, 20.0, pi / 2.0).unwrap();
    let want = 20000.0 - 200.0 * 20.0 * pi / 2.0 + 200.0 * (pi / 2.0) * 15.0;
    assert!(near(bent.properties().unwrap().volume, want));
    // too tight: the axis would run through the plate
    assert!(bend_body(&plate, &low, 5.0, pi / 2.0).is_err());
    // too long: the zone runs past the end
    assert!(bend_body(&plate, &frame, 40.0, pi).is_err());
}

/// A bar whose cross-section changes in the bend zone is refused.
#[test]
fn a_body_that_changes_section_in_the_bend_zone_is_refused() {
    sf_kernel::init();
    let plate = box_shape(100.0, 20.0, 10.0, [0.0; 3], false).unwrap();
    let hole = cylinder(3.0, 20.0, [55.0, 10.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::combine(&plate, &hole, BoolOp::Cut).unwrap();
    let frame = BendFrame {
        origin: [50.0, 0.0, 5.0],
        line: [0.0, 1.0, 0.0],
        across: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
    };
    let e = bend_body(&holed, &frame, 20.0, std::f64::consts::FRAC_PI_2).unwrap_err();
    assert!(e.0.contains("same cross-section"), "{e}");
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Taper, sweep and loft, checked against formulas rather than against the old
//! app. The old tapered extrude was wrong for most profiles (see
//! the kernel notes), so for the taper the formulas are the reference.

use std::f64::consts::PI;

use sf_kernel::{Kind, Shape};

const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn near(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

fn setup() {
    sf_kernel::init();
}

fn rect(x0: f64, y0: f64, w: f64, h: f64) -> Vec<[f64; 3]> {
    vec![
        [x0, y0, 0.0],
        [x0 + w, y0, 0.0],
        [x0 + w, y0 + h, 0.0],
        [x0, y0 + h, 0.0],
    ]
}

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

/// Volume of a frustum of a cone.
fn frustum(h: f64, r1: f64, r2: f64) -> f64 {
    PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

// -------------------------------------------------------------------- taper

#[test]
fn a_tapered_circle_is_a_cone_wherever_it_stands() {
    setup();
    let (r, d) = (10.0, 20.0);
    for (centre, angle) in [
        ([0.0, 0.0, 0.0], 5.0),
        ([50.0, -20.0, 0.0], 5.0),
        ([0.0, 0.0, 0.0], -5.0),
        ([50.0, -20.0, 0.0], -8.0),
    ] {
        let profile = sf_kernel::circle_face(centre, Z, r).unwrap();
        let shape = sf_kernel::extrude_tapered(&profile, Z, d, angle).unwrap();
        let r2 = r + d * f64::tan(f64::to_radians(angle));
        let p = shape.properties().unwrap();
        assert!(
            near(p.volume, frustum(d, r, r2)),
            "angle {angle} at {centre:?}: {} vs {}",
            p.volume,
            frustum(d, r, r2)
        );
        assert_eq!((p.faces, p.solids), (3, 1), "a cone, its base and its top");
        assert!(shape.is_valid());
        // the base stays where the profile was
        let b = p.bbox.unwrap();
        assert!(
            (b.min[2]).abs() < 1e-6 && (b.max[2] - d).abs() < 1e-6,
            "{b:?}"
        );
    }
}

#[test]
fn a_tapered_rectangle_grows_on_every_side_from_its_corner() {
    setup();
    let (w, h, d, angle) = (40.0, 25.0, 20.0, 5.0);
    let grow = d * f64::tan(f64::to_radians(angle));
    let shape = sf_kernel::extrude_tapered(
        &sf_kernel::polygon_face(&rect(0.0, 0.0, w, h)).unwrap(),
        Z,
        d,
        angle,
    )
    .unwrap();
    // sections of a rectangle that grows by the same amount on every side are
    // not similar, so the frustum formula does not apply; integrate the area
    // instead: A(s) = w h + 2 (w + h) s + 4 s^2 with s = z tan(angle)
    let t = f64::tan(f64::to_radians(angle));
    let want = w * h * d + 2.0 * (w + h) * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0;
    let p = shape.properties().unwrap();
    assert!(near(p.volume, want), "{} vs {want}", p.volume);
    assert_eq!(
        (p.faces, p.edges, p.vertices),
        (6, 12, 8),
        "still a box-like solid with flat walls"
    );
    let b = p.bbox.unwrap();
    assert!(
        (b.min[0] + grow).abs() < 1e-6 && (b.max[0] - (w + grow)).abs() < 1e-6,
        "{b:?}"
    );
    assert!(
        (b.min[1] + grow).abs() < 1e-6 && (b.max[1] - (h + grow)).abs() < 1e-6,
        "{b:?}"
    );
    // every wall is a plane
    for face in shape.faces().unwrap() {
        assert!(face.area().unwrap() > 0.0);
    }
}

#[test]
fn a_tapered_l_shape_follows_the_corner_formula() {
    setup();
    // for a polygon with square corners the area at offset s is A + P s + 4 s^2
    let pts = [
        [0.0, 0.0, 0.0],
        [60.0, 0.0, 0.0],
        [60.0, 20.0, 0.0],
        [20.0, 20.0, 0.0],
        [20.0, 50.0, 0.0],
        [0.0, 50.0, 0.0],
    ];
    let (area, perimeter) = (1800.0, 220.0);
    let (d, angle) = (20.0, 5.0);
    let t = f64::tan(f64::to_radians(angle));
    let shape =
        sf_kernel::extrude_tapered(&sf_kernel::polygon_face(&pts).unwrap(), Z, d, angle).unwrap();
    let want = area * d + perimeter * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0;
    assert!(near(volume(&shape), want), "{} vs {want}", volume(&shape));
    assert_eq!(shape.properties().unwrap().faces, 8);
    // and closing in instead
    let shrunk =
        sf_kernel::extrude_tapered(&sf_kernel::polygon_face(&pts).unwrap(), Z, d, -angle).unwrap();
    let want = area * d - perimeter * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0;
    assert!(near(volume(&shrunk), want), "{} vs {want}", volume(&shrunk));
}

#[test]
fn a_hole_closes_up_as_the_material_grows() {
    setup();
    let outline = rect(0.0, 0.0, 60.0, 40.0);
    let hole = rect(20.0, 15.0, 20.0, 10.0);
    let profile = sf_kernel::polygon_face_with_holes(&outline, &[&hole]).unwrap();
    assert!(near(profile.area().unwrap(), 2400.0 - 200.0));
    let (d, angle) = (10.0, 5.0);
    let t = f64::tan(f64::to_radians(angle));
    let shape = sf_kernel::extrude_tapered(&profile, Z, d, angle).unwrap();
    // outline grows and hole shrinks: the square-corner terms cancel
    let want = (2400.0 - 200.0) * d + (200.0 + 60.0) * t * d * d / 2.0;
    let p = shape.properties().unwrap();
    assert!(near(p.volume, want), "{} vs {want}", p.volume);
    assert_eq!(
        p.faces, 10,
        "four outer walls, four inner walls, base and top"
    );
    assert!(shape.is_valid());
}

#[test]
fn travel_decides_which_end_grows() {
    setup();
    let (w, h, d, angle) = (40.0, 25.0, 20.0, 5.0);
    let grow = d * f64::tan(f64::to_radians(angle));
    let profile = sf_kernel::polygon_face(&rect(0.0, 0.0, w, h)).unwrap();
    // the other way: the far end is below the profile, and it is the one that grows
    let down = sf_kernel::extrude_tapered(&profile, Z, -d, angle).unwrap();
    let up = sf_kernel::extrude_tapered(&profile, Z, d, angle).unwrap();
    assert!(near(volume(&down), volume(&up)));
    let b = down.properties().unwrap().bbox.unwrap();
    assert!(
        (b.min[2] + d).abs() < 1e-6 && b.max[2].abs() < 1e-6,
        "{b:?}"
    );
    assert!(
        (b.min[0] + grow).abs() < 1e-6,
        "the far end must be the wide one: {b:?}"
    );
}

#[test]
fn the_taper_works_in_any_direction() {
    setup();
    let (d, angle) = (20.0, 5.0);
    // the same rectangle, standing in the YZ plane and pushed along x
    let pts = [
        [0.0, 0.0, 0.0],
        [0.0, 40.0, 0.0],
        [0.0, 40.0, 25.0],
        [0.0, 0.0, 25.0],
    ];
    let shape = sf_kernel::extrude_tapered(
        &sf_kernel::polygon_face(&pts).unwrap(),
        [1.0, 0.0, 0.0],
        d,
        angle,
    )
    .unwrap();
    let t = f64::tan(f64::to_radians(angle));
    let want = 1000.0 * d + 2.0 * (40.0 + 25.0) * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0;
    assert!(near(volume(&shape), want), "{} vs {want}", volume(&shape));
    let b = shape.properties().unwrap().bbox.unwrap();
    assert!(
        (b.min[0]).abs() < 1e-6 && (b.max[0] - d).abs() < 1e-6,
        "{b:?}"
    );
}

#[test]
fn the_profile_stays_where_it_is_in_space() {
    setup();
    let (w, h, d, angle) = (40.0, 25.0, 20.0, 5.0);
    let t = f64::tan(f64::to_radians(angle));
    let want = w * h * d + (w + h) * t * d * d + 4.0 * t * t * d * d * d / 3.0;
    // a profile high above the origin, and one in a tilted plane: the walls must
    // lean about the plane the profile lies in, not about some other plane
    let raised: Vec<[f64; 3]> = rect(0.0, 0.0, w, h)
        .iter()
        .map(|p| [p[0], p[1], 7.0])
        .collect();
    let shape = sf_kernel::extrude_tapered(&sf_kernel::polygon_face(&raised).unwrap(), Z, d, angle)
        .unwrap();
    assert!(near(volume(&shape), want), "{} vs {want}", volume(&shape));
    let base = shape
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| (f.centre().unwrap()[2] - 7.0).abs() < 1e-9)
        .expect("a face at z = 7");
    assert!(
        near(base.area().unwrap(), w * h),
        "the base must keep its size: {}",
        base.area().unwrap()
    );

    let flat = sf_kernel::polygon_face(&rect(0.0, 0.0, w, h)).unwrap();
    let turned = sf_kernel::rotate(&flat, [10.0, 5.0, 3.0], [1.0, 2.0, 0.5], 37.0).unwrap();
    let plane_normal = {
        let p = turned.faces().unwrap();
        assert_eq!(p.len(), 1);
        // the normal of the rotated profile: the rotated z axis
        let (a, b) = ([10.0, 5.0, 3.0], [1.0_f64, 2.0, 0.5]);
        let n = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2]).sqrt();
        let k = [b[0] / n, b[1] / n, b[2] / n];
        let (c, s) = (
            f64::cos(f64::to_radians(37.0)),
            f64::sin(f64::to_radians(37.0)),
        );
        // Rodrigues' rotation of (0, 0, 1)
        let v = [0.0, 0.0, 1.0];
        let kxv = [
            k[1] * v[2] - k[2] * v[1],
            k[2] * v[0] - k[0] * v[2],
            k[0] * v[1] - k[1] * v[0],
        ];
        let kv = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
        let _ = a;
        [
            v[0] * c + kxv[0] * s + k[0] * kv * (1.0 - c),
            v[1] * c + kxv[1] * s + k[1] * kv * (1.0 - c),
            v[2] * c + kxv[2] * s + k[2] * kv * (1.0 - c),
        ]
    };
    let tilted = sf_kernel::extrude_tapered(&turned, plane_normal, d, angle).unwrap();
    assert!(near(volume(&tilted), want), "{} vs {want}", volume(&tilted));
}

#[test]
fn no_taper_is_a_plain_extrude_and_bad_tapers_are_refused() {
    setup();
    let profile = sf_kernel::polygon_face(&rect(0.0, 0.0, 40.0, 25.0)).unwrap();
    let plain = sf_kernel::extrude(&profile, Z, 12.0).unwrap();
    let none = sf_kernel::extrude_tapered(&profile, Z, 12.0, 0.0).unwrap();
    assert!(near(volume(&plain), volume(&none)));
    assert_eq!(
        sf_kernel::extrude_tapered(&profile, Z, 0.0, 5.0)
            .unwrap_err()
            .0,
        "extrude distance is zero"
    );
    assert_eq!(
        sf_kernel::extrude_tapered(&profile, Z, 10.0, 89.0)
            .unwrap_err()
            .0,
        "the taper must be less than 89 degrees"
    );
    // closing in past the point where the section vanishes (a 10 mm square is gone after 5 mm at 45 degrees)
    let small = sf_kernel::polygon_face(&rect(0.0, 0.0, 10.0, 10.0)).unwrap();
    match sf_kernel::extrude_tapered(&small, Z, 20.0, -45.0) {
        Err(e) => assert!(
            e.0.starts_with("tapered extrude failed") || e.0.contains("invalid"),
            "{e}"
        ),
        Ok(s) => assert!(
            s.is_valid() && volume(&s) > 0.0,
            "an invalid or empty solid must not come back as a success"
        ),
    }
}

// -------------------------------------------------------------------- sweep

#[test]
fn a_profile_swept_along_a_path_fills_its_area_times_the_length() {
    setup();
    let square = sf_kernel::polygon_face(&rect(-5.0, -5.0, 10.0, 10.0)).unwrap();
    // along a path with a corner, the corner is mitered and the length is kept
    let elbow =
        sf_kernel::polyline_wire(&[[0.0; 3], [0.0, 0.0, 30.0], [30.0, 0.0, 30.0]], false).unwrap();
    let swept =
        sf_kernel::sweep(&sf_kernel::circle_face([0.0; 3], Z, 5.0).unwrap(), &elbow).unwrap();
    assert!(near(volume(&swept), PI * 25.0 * 60.0), "{}", volume(&swept));
    assert!(swept.is_valid() && swept.count(Kind::Solid) == 1);

    // a line and then an arc: the profile's centre follows the path (Pappus)
    let line = sf_kernel::line_edge([0.0; 3], [0.0, 0.0, 20.0]).unwrap();
    let arc = sf_kernel::arc_edge(
        [0.0, 0.0, 20.0],
        [
            20.0 - 20.0 / std::f64::consts::SQRT_2,
            0.0,
            20.0 + 20.0 / std::f64::consts::SQRT_2,
        ],
        [20.0, 0.0, 40.0],
    )
    .unwrap();
    let path = sf_kernel::wire_of(&[&line, &arc]).unwrap();
    let curved = sf_kernel::sweep(&square, &path).unwrap();
    assert!(
        near(volume(&curved), 100.0 * (20.0 + 10.0 * PI)),
        "{}",
        volume(&curved)
    );
}

#[test]
fn a_circle_swept_round_a_circle_is_a_torus() {
    setup();
    let (big, small) = (20.0, 3.0);
    let profile = sf_kernel::circle_face([big, 0.0, 0.0], [0.0, 1.0, 0.0], small).unwrap();
    let path = sf_kernel::circle_wire([0.0; 3], Z, big).unwrap();
    let ring = sf_kernel::sweep(&profile, &path).unwrap();
    assert!(
        near(volume(&ring), 2.0 * PI * PI * big * small * small),
        "{}",
        volume(&ring)
    );
    assert!(ring.is_valid());
}

#[test]
fn a_wire_profile_sweeps_like_the_face_inside_it() {
    setup();
    let pts = rect(-5.0, -5.0, 10.0, 10.0);
    let path = sf_kernel::polyline_wire(&[[0.0; 3], [0.0, 0.0, 50.0]], false).unwrap();
    let from_face = sf_kernel::sweep(&sf_kernel::polygon_face(&pts).unwrap(), &path).unwrap();
    let from_wire =
        sf_kernel::sweep(&sf_kernel::polyline_wire(&pts, true).unwrap(), &path).unwrap();
    assert!(near(volume(&from_face), 5000.0) && near(volume(&from_wire), 5000.0));
}

#[test]
fn a_path_that_is_not_a_wire_is_refused() {
    setup();
    let profile = sf_kernel::circle_face([0.0; 3], Z, 5.0).unwrap();
    let edge = sf_kernel::line_edge([0.0; 3], [0.0, 0.0, 20.0]).unwrap();
    assert_eq!(
        sf_kernel::sweep(&profile, &edge).unwrap_err().0,
        "the sweep path is not a wire"
    );
    assert_eq!(
        sf_kernel::sweep(&profile, &Shape::null()).unwrap_err().0,
        "the sweep path is not a wire"
    );
}

// --------------------------------------------------------------------- loft

#[test]
fn lofts_between_similar_sections_follow_the_frustum_formulas() {
    setup();
    // square 40 to square 20, 30 apart
    let sq = |half: f64, z: f64| {
        sf_kernel::polygon_face(&[
            [-half, -half, z],
            [half, -half, z],
            [half, half, z],
            [-half, half, z],
        ])
        .unwrap()
    };
    let loft = sf_kernel::loft(&[&sq(20.0, 0.0), &sq(10.0, 30.0)], true, false).unwrap();
    let (a1, a2) = (1600.0_f64, 400.0_f64);
    assert!(
        near(volume(&loft), 30.0 / 3.0 * (a1 + a2 + (a1 * a2).sqrt())),
        "{}",
        volume(&loft)
    );

    // circles: two ruled frusta end to end
    let disc = |r: f64, z: f64| sf_kernel::circle_face([0.0, 0.0, z], Z, r).unwrap();
    let ruled = sf_kernel::loft(
        &[&disc(10.0, 0.0), &disc(15.0, 20.0), &disc(8.0, 40.0)],
        true,
        true,
    )
    .unwrap();
    assert!(
        near(
            volume(&ruled),
            frustum(20.0, 10.0, 15.0) + frustum(20.0, 15.0, 8.0)
        ),
        "{}",
        volume(&ruled)
    );
    // smoothing the same three sections bulges between them, so it holds more
    let smooth = sf_kernel::loft(
        &[&disc(10.0, 0.0), &disc(15.0, 20.0), &disc(8.0, 40.0)],
        true,
        false,
    )
    .unwrap();
    assert!(volume(&smooth) > volume(&ruled));
}

#[test]
fn an_open_loft_is_only_the_sides() {
    setup();
    let sq = |half: f64, z: f64| {
        sf_kernel::polygon_face(&[
            [-half, -half, z],
            [half, -half, z],
            [half, half, z],
            [-half, half, z],
        ])
        .unwrap()
    };
    let open = sf_kernel::loft(&[&sq(20.0, 0.0), &sq(10.0, 30.0)], false, true).unwrap();
    assert_eq!(open.count(Kind::Solid), 0);
    let slant = (30.0f64.powi(2) + 10.0f64.powi(2)).sqrt();
    let want = 4.0 * (40.0 + 20.0) / 2.0 * slant;
    assert!(
        near(open.properties().unwrap().area, want),
        "{}",
        open.properties().unwrap().area
    );
}

#[test]
fn a_loft_needs_two_profiles_with_wires() {
    setup();
    let sq = sf_kernel::polygon_face(&rect(0.0, 0.0, 10.0, 10.0)).unwrap();
    assert_eq!(
        sf_kernel::loft(&[&sq], true, false).unwrap_err().0,
        "loft needs at least two profiles"
    );
    let point = sf_kernel::vertex_at([0.0, 0.0, 30.0]).unwrap();
    assert_eq!(
        sf_kernel::loft(&[&sq, &point], true, false).unwrap_err().0,
        "loft profile has no wire"
    );
}

// ------------------------------------------------------------- wire builders

#[test]
fn edges_and_wires_are_checked_when_they_are_built() {
    setup();
    assert!(
        sf_kernel::line_edge([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]).is_err(),
        "a line from a point to itself"
    );
    assert!(
        sf_kernel::arc_edge([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]).is_err(),
        "three points in a line are no arc"
    );
    let a = sf_kernel::line_edge([0.0; 3], [10.0, 0.0, 0.0]).unwrap();
    let far = sf_kernel::line_edge([50.0, 0.0, 0.0], [60.0, 0.0, 0.0]).unwrap();
    assert!(
        sf_kernel::wire_of(&[&a, &far]).is_err(),
        "edges that do not meet do not make a wire"
    );
    let face = sf_kernel::polygon_face(&rect(0.0, 0.0, 5.0, 5.0)).unwrap();
    assert!(
        sf_kernel::wire_of(&[&face]).is_err(),
        "a face is not an edge"
    );
    assert!(sf_kernel::polyline_wire(&[[0.0; 3]], false).is_err());
    assert!(sf_kernel::circle_wire([0.0; 3], Z, 0.0).is_err());
    let ok = sf_kernel::wire_of(&[
        &a,
        &sf_kernel::line_edge([10.0, 0.0, 0.0], [10.0, 10.0, 0.0]).unwrap(),
    ])
    .unwrap();
    assert_eq!(ok.count(Kind::Edge), 2);
}

#[test]
fn a_face_with_a_hole_has_the_area_of_the_outline_minus_the_hole() {
    setup();
    // the hole may be given either way round
    let outline = rect(0.0, 0.0, 60.0, 40.0);
    let hole_a = rect(20.0, 15.0, 20.0, 10.0);
    let mut hole_b = hole_a.clone();
    hole_b.reverse();
    for hole in [&hole_a, &hole_b] {
        let face = sf_kernel::polygon_face_with_holes(&outline, &[hole]).unwrap();
        assert!(near(face.area().unwrap(), 2400.0 - 200.0));
        let solid = sf_kernel::extrude(&face, Z, 5.0).unwrap();
        assert!(near(volume(&solid), (2400.0 - 200.0) * 5.0) && solid.is_valid());
    }
    assert!(sf_kernel::polygon_face_with_holes(&[[0.0; 3], [1.0, 0.0, 0.0]], &[]).is_err());
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The wall thickness measured by rays (`wall_thickness`), the refinement of thin walls
//! (`add_wall_rules`) and the count of elements across a wall (`elements_across`), against sizes
//! worked out here:
//!
//! * a plate 100 x 60 x 6: its thinnest wall is 6, found wherever its big faces are, with about
//!   as many rays as the budget whatever few triangles the surface has;
//! * a tube of outer radius 20 and inner radius 17 (made of 20 000 triangles, more than the old
//!   measurement's limit of 6000): its wall is 3 within the chords' error;
//! * a single short ray on a small piece is not the thinnest wall, a thin wall over an area is;
//! * a spike (a prism 2 wide at its base and 20 high): no ray is longer than about the spike's
//!   width where it starts, so a ray from the base that runs up along the steep sides is not a
//!   wall;
//! * with the mesher: the plate meshed with the wall rule has at least two elements across its
//!   6 mm (its thickness over the mean edge of the elements a line across it passes through,
//!   found here by putting points of the line into the elements that hold them), and fewer
//!   without the rule.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

use std::f64::consts::PI;

use sf_netgen::{
    MIN_REFINE_FRACTION, MeshOptions, Mesher, NetgenError, SurfaceMesh, ThinWall,
    WALL_REQUEST_DIVISOR, WALL_SAMPLES, WallSample, add_wall_rules, elements_across,
    wall_thickness,
};

fn mesher(test: &str) -> Option<Mesher> {
    match Mesher::load() {
        Ok(m) => Some(m),
        Err(NetgenError::Unavailable { tried, why }) => {
            if std::env::var_os("SF_NETGEN_REQUIRE").is_some() {
                panic!("{test}: the mesher is required but not available: {why} ({tried:?})");
            }
            println!("SKIPPED {test}: mesher not available ({why})");
            None
        }
        Err(e) => panic!("{test}: {e}"),
    }
}

/// A tube from z = 0 to `h`, radii `outer` and `inner`, `n` facets around and `m` along.
fn tube(outer: f64, inner: f64, h: f64, n: usize, m: usize) -> SurfaceMesh {
    let mut verts = Vec::new();
    // outer rings j = 0..=m, then inner rings
    for (r, _) in [(outer, 0), (inner, 1)] {
        for j in 0..=m {
            for i in 0..n {
                let a = 2.0 * PI * i as f64 / n as f64;
                verts.push([r * a.cos(), r * a.sin(), h * j as f64 / m as f64]);
            }
        }
    }
    let o = |i: usize, j: usize| (j * n + i % n) as u32;
    let k = |i: usize, j: usize| ((m + 1) * n + j * n + i % n) as u32;
    let mut tris = Vec::new();
    for j in 0..m {
        for i in 0..n {
            tris.push([o(i, j), o(i + 1, j), o(i + 1, j + 1)]);
            tris.push([o(i, j), o(i + 1, j + 1), o(i, j + 1)]);
            tris.push([k(i, j), k(i + 1, j + 1), k(i + 1, j)]);
            tris.push([k(i, j), k(i, j + 1), k(i + 1, j + 1)]);
        }
    }
    for i in 0..n {
        // top (z = h) facing up, bottom facing down
        tris.push([o(i, m), o(i + 1, m), k(i + 1, m)]);
        tris.push([o(i, m), k(i + 1, m), k(i, m)]);
        tris.push([o(i, 0), k(i + 1, 0), o(i + 1, 0)]);
        tris.push([o(i, 0), k(i, 0), k(i + 1, 0)]);
    }
    SurfaceMesh { verts, tris }
}

#[test]
fn a_plate_has_its_thickness_as_the_thinnest_wall_with_rays_by_area_not_by_triangle() {
    let plate = SurfaceMesh::cuboid([0.0; 3], [100.0, 60.0, 6.0]);
    assert_eq!(plate.tris.len(), 12);
    let w = wall_thickness(&plate, WALL_SAMPLES);
    // the rays follow the area: about the budget, not 12
    assert!(
        w.rays > WALL_SAMPLES / 2 && w.rays < 2 * WALL_SAMPLES,
        "{}",
        w.rays
    );
    let t = w.thinnest.expect("a wall");
    assert!((t.thickness - 6.0).abs() < 1e-9, "{t:?}");
    // across the plate: from one big face straight to the other
    assert!((t.from[2] - t.to[2]).abs() > 6.0 - 1e-9, "{t:?}");
    assert!((t.middle()[2] - 3.0).abs() < 1e-9);
    // every ray from a big face measures 6, from the sides 60 or 100
    for s in &w.samples {
        let ok = [6.0, 60.0, 100.0]
            .iter()
            .any(|x| (s.thickness - x).abs() < 1e-6);
        assert!(ok, "{s:?}");
    }
    // the pieces cover the surface: their area is the plate's
    let area: f64 = w.samples.iter().map(|s| s.area).sum();
    let want = 2.0 * (100.0 * 60.0 + 100.0 * 6.0 + 60.0 * 6.0);
    assert!((area - want).abs() < 1e-6 * want, "{area} against {want}");
    // the same surface gives the same answer
    assert_eq!(wall_thickness(&plate, WALL_SAMPLES), w);
}

#[test]
fn a_tube_of_twenty_thousand_triangles_has_its_wall_measured() {
    let t = tube(20.0, 17.0, 50.0, 200, 24);
    assert!(t.tris.len() >= 20_000, "{}", t.tris.len());
    let w = wall_thickness(&t, WALL_SAMPLES);
    let thin = w.thinnest.expect("a wall");
    // the chords cut 20 (1 - cos(pi / 200)) = 0.0025 off the outer radius at most
    assert!((thin.thickness - 3.0).abs() < 0.01, "{thin:?}");
    let r = |p: [f64; 3]| p[0].hypot(p[1]);
    let (a, b) = (r(thin.from), r(thin.to));
    assert!(
        (a.min(b) - 17.0).abs() < 0.01 && (a.max(b) - 20.0).abs() < 0.01,
        "{thin:?}"
    );
}

fn piece(area: f64, thickness: f64) -> WallSample {
    let s = (2.0 * area).sqrt();
    WallSample {
        tri: [[0.0; 3], [s, 0.0, 0.0], [0.0, s, 0.0]],
        area,
        from: [0.0; 3],
        to: [0.0, 0.0, thickness],
        thickness,
    }
}

#[test]
fn a_short_ray_on_a_small_piece_is_not_the_thinnest_wall_but_a_thin_wall_over_an_area_is() {
    // a ray of 0.5 on a piece of 0.1 mm2 (less than 0.5 x 0.5) and walls of 5 over 400 mm2
    let mut samples = vec![piece(0.1, 0.5)];
    samples.extend((0..100).map(|_| piece(4.0, 5.0)));
    let t = sf_netgen::wall::thinnest(&samples).unwrap();
    assert_eq!(t.thickness, 5.0);
    // with 0.3 mm2 at 0.5 (more than 0.25) it is a wall
    samples.push(piece(0.2, 0.55));
    let t = sf_netgen::wall::thinnest(&samples).unwrap();
    assert_eq!(t.thickness, 0.5);
}

/// A prism along y (0..10) over the triangle (0, 0), (2, 0), (1, 20) in x, z: a spike 2 wide at
/// its base and 20 high, its sides 87 degrees steep. Faces outward.
fn spike() -> SurfaceMesh {
    let verts = vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [1.0, 0.0, 20.0],
        [0.0, 10.0, 0.0],
        [2.0, 10.0, 0.0],
        [1.0, 10.0, 20.0],
    ];
    let (a0, b0, c0, a1, b1, c1) = (0, 1, 2, 3, 4, 5);
    let tris = vec![
        [a0, b1, b0],
        [a0, a1, b1],
        [a0, b0, c0],
        [a1, c1, b1],
        [b0, c1, c0],
        [b0, b1, c1],
        [c0, a1, a0],
        [c0, c1, a1],
    ];
    SurfaceMesh { verts, tris }
}

#[test]
fn a_ray_along_a_steep_side_is_not_a_wall() {
    let w = wall_thickness(&spike(), WALL_SAMPLES);
    assert!(w.samples.len() > 1000, "{}", w.samples.len());
    let mut checked = 0;
    for s in &w.samples {
        // the end faces (y = 0, y = 10) see each other 10 apart: that is a wall
        if s.from[1].abs() < 1e-6 || (s.from[1] - 10.0).abs() < 1e-6 {
            continue;
        }
        // across the spike at the height a ray starts it is 2 (1 - z / 20) wide; a ray across it
        // is about that long, a ray up along the sides is up to 20
        let width = 2.0 * (1.0 - s.from[2] / 20.0);
        assert!(
            s.thickness <= 1.5 * width + 1e-9,
            "a ray of {} from {:?} where the spike is {width} wide",
            s.thickness,
            s.from
        );
        checked += 1;
    }
    assert!(checked > 100, "{checked}");
    let t = w.thinnest.expect("a thinnest wall");
    assert!(t.thickness < 2.0 + 1e-9, "{}", t.thickness);
}

#[test]
fn the_wall_rule_refines_the_plate_s_big_faces_only_and_never_below_the_floor() {
    let plate = SurfaceMesh::cuboid([0.0; 3], [100.0, 60.0, 6.0]);
    let w = wall_thickness(&plate, WALL_SAMPLES);
    let mut o = MeshOptions::new(10.0);
    let n = add_wall_rules(&mut o, &w, WALL_REQUEST_DIVISOR, MIN_REFINE_FRACTION);
    assert!(n > 0);
    let want = 6.0 / WALL_REQUEST_DIVISOR;
    assert!(!o.surfaces.is_empty());
    for s in &o.surfaces {
        assert!(s.h <= want + 1e-12 && s.h >= want / 1.1 - 1e-12, "{}", s.h);
        // only the big faces (z = 0, z = 6) and their copies in the middle (z = 3)
        for t in &s.tris {
            let z = t[0][2];
            assert!(t.iter().all(|p| (p[2] - z).abs() < 1e-9), "{t:?}");
            assert!([0.0, 3.0, 6.0].iter().any(|c| (z - c).abs() < 1e-9), "{z}");
        }
    }
    // every piece on a face has its copy in the middle of the wall: as many there as on the faces
    let at = |z: f64| {
        o.surfaces
            .iter()
            .flat_map(|s| &s.tris)
            .filter(|t| (t[0][2] - z).abs() < 1e-9)
            .count()
    };
    assert!(at(3.0) > 0);
    assert_eq!(at(3.0), at(0.0) + at(6.0));
    // a wall far thinner than the global size is held at the floor
    let thin = SurfaceMesh::cuboid([0.0; 3], [100.0, 60.0, 0.3]);
    let mut o = MeshOptions::new(10.0);
    add_wall_rules(
        &mut o,
        &wall_thickness(&thin, WALL_SAMPLES),
        WALL_REQUEST_DIVISOR,
        MIN_REFINE_FRACTION,
    );
    assert!(
        o.surfaces
            .iter()
            .all(|s| s.h >= 10.0 * MIN_REFINE_FRACTION - 1e-12)
    );
}

/// The elements a line holds: points along it (1000 of them) put in the element that holds them
/// by their barycentric coordinates, counted once each.
fn elements_on_line(mesh: &sf_fem::TetMesh, a: [f64; 3], b: [f64; 3]) -> Vec<usize> {
    let vol = |p: [[f64; 3]; 4]| {
        let u = [0, 1, 2].map(|k| p[1][k] - p[0][k]);
        let v = [0, 1, 2].map(|k| p[2][k] - p[0][k]);
        let w = [0, 1, 2].map(|k| p[3][k] - p[0][k]);
        u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
            + u[2] * (v[0] * w[1] - v[1] * w[0])
    };
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..1000 {
        let f = (i as f64 + 0.5) / 1000.0;
        let q = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f);
        for t in 0..mesh.tet_count() {
            let p = mesh.tet_points(t);
            let c = [p[0], p[1], p[2], p[3]];
            let total = vol(c);
            let inside = (0..4).all(|j| {
                let mut d = c;
                d[j] = q;
                vol(d) * total.signum() >= 0.0
            });
            if inside {
                seen.insert(t);
                break;
            }
        }
    }
    seen.into_iter().collect()
}

/// How many elements of their size fit across a wall of `thickness`: the thickness over the
/// mean length of the six edges between the corners of `elements`.
fn fit_across(mesh: &sf_fem::TetMesh, elements: &[usize], thickness: f64) -> f64 {
    let mut sum = 0.0;
    for &t in elements {
        let p = mesh.tet_points(t);
        for i in 0..4 {
            for j in (i + 1)..4 {
                sum += (0..3)
                    .map(|k| (p[i][k] - p[j][k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
            }
        }
    }
    thickness / (sum / (6.0 * elements.len() as f64))
}

#[test]
fn the_plate_meshed_with_the_wall_rule_has_two_elements_across_and_more_than_without() {
    let Some(m) = mesher("the_plate_meshed_with_the_wall_rule_has_two_elements_across") else {
        return;
    };
    let plate = SurfaceMesh::cuboid([0.0; 3], [100.0, 60.0, 6.0]);
    let w = wall_thickness(&plate, WALL_SAMPLES);
    let mut o = MeshOptions::new(10.0);
    add_wall_rules(&mut o, &w, WALL_REQUEST_DIVISOR, MIN_REFINE_FRACTION);
    let (fine, _) = m.mesh(&plate, &o).unwrap();
    let (coarse, _) = m.mesh(&plate, &MeshOptions::new(10.0)).unwrap();
    let mut fine_total = 0.0;
    let mut coarse_total = 0.0;
    for (x, y) in [(30.0, 20.0), (50.0, 30.0), (71.0, 43.0)] {
        let wall = ThinWall {
            thickness: 6.0,
            from: [x, y, 0.0],
            to: [x, y, 6.0],
        };
        let mine = fit_across(&fine, &elements_on_line(&fine, wall.from, wall.to), 6.0);
        let without = fit_across(&coarse, &elements_on_line(&coarse, wall.from, wall.to), 6.0);
        let theirs = elements_across(&fine, &wall).unwrap();
        eprintln!(
            "({x}, {y}): {mine:.2} elements across (elements_across {:.2} from {} on its line); without the rule {without:.2}",
            theirs.layers, theirs.elements
        );
        assert!(mine >= 2.0, "{mine} at ({x}, {y})");
        assert!(theirs.layers >= 2.0, "{theirs:?}");
        assert!(
            (theirs.layers - mine).abs() < 0.25 * mine,
            "{theirs:?} against {mine}"
        );
        fine_total += mine;
        coarse_total += without;
    }
    assert!(
        fine_total > coarse_total,
        "{fine_total} against {coarse_total}"
    );
}

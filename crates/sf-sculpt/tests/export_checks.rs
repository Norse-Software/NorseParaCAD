//! Wall thickness and overhang checks (F14.6).

#![allow(clippy::needless_range_loop)]

mod export_common;

use export_common::*;
use sf_sculpt::export::{DEFAULT_MIN_WALL, Mesh, OverhangOptions, overhangs, wall_thickness};

#[test]
fn hollow_box_with_one_millimetre_walls_measures_one() {
    // outer 10 mm cube, cavity 8 mm: every wall is 1 mm
    let m = merge(
        &cuboid([0.0; 3], [10.0; 3], false),
        &cuboid([1.0; 3], [9.0; 3], true),
    );
    let r = wall_thickness(&m, DEFAULT_MIN_WALL);
    assert_eq!(r.per_triangle.len(), 24);
    for (i, v) in r.per_triangle.iter().enumerate() {
        let v = v.expect("every triangle has a far side");
        assert!(close(v, 1.0), "triangle {i}: {v}");
    }
    assert!(close(r.min.unwrap(), 1.0));
    assert_eq!(r.thin.len(), 24, "1.0 is below the default 1.2 limit");
    assert_eq!(r.limit, DEFAULT_MIN_WALL);
    // a printer that manages 0.9 mm is happy
    assert!(wall_thickness(&m, 0.9).thin.is_empty());
    // the limit is a strict "below"
    assert!(wall_thickness(&m, 1.0).thin.is_empty());
}

#[test]
fn solid_box_thickness_is_its_size_and_nothing_is_thin() {
    // 10 x 6 x 4: the ray from a face runs straight through to the opposite face
    let m = cuboid([0.0; 3], [10.0, 6.0, 4.0], false);
    let r = wall_thickness(&m, DEFAULT_MIN_WALL);
    assert!(r.thin.is_empty());
    for t in 0..12 {
        let n = m.unit_normal(t).unwrap();
        let expect = if n[0].abs() > 0.5 {
            10.0
        } else if n[1].abs() > 0.5 {
            6.0
        } else {
            4.0
        };
        let got = r.per_triangle[t].unwrap();
        assert!(close(got, expect), "triangle {t}: {got} vs {expect}");
    }
    assert!(close(r.min.unwrap(), 4.0));
    // with a limit above the smallest side the 4 mm pair of faces (4 triangles) is flagged
    let big = wall_thickness(&m, 5.0);
    assert_eq!(big.thin.len(), 4);
    for &t in &big.thin {
        assert!(m.unit_normal(t as usize).unwrap()[2].abs() > 0.5);
    }
}

#[test]
fn only_the_thin_wall_of_an_uneven_hollow_box_is_listed() {
    // cavity x 3..9, y 3..7, z 3..7 in a 10 mm cube: walls 3, 1 (at +x), 3, 3, 3, 3
    let m = merge(
        &cuboid([0.0; 3], [10.0; 3], false),
        &cuboid([3.0, 3.0, 3.0], [9.0, 7.0, 7.0], true),
    );
    let r = wall_thickness(&m, DEFAULT_MIN_WALL);
    assert!(close(r.min.unwrap(), 1.0));
    assert_eq!(
        r.thin.len(),
        4,
        "outer +x face and cavity +x face, two triangles each"
    );
    for &t in &r.thin {
        let c = m.centroid(t as usize);
        assert!(close(c[0], 9.0) || close(c[0], 10.0), "centroid {c:?}");
        assert!(m.unit_normal(t as usize).unwrap()[0].abs() > 0.5);
    }
    // the other cavity faces see 3 mm, the outer faces 3 mm or 10 mm
    for t in 0..24 {
        if !r.thin.contains(&(t as u32)) {
            assert!(r.per_triangle[t].unwrap() >= 3.0 - 1e-9);
        }
    }
}

#[test]
fn open_surface_has_no_thickness() {
    let m = Mesh::new(
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        vec![[0, 1, 2]],
    );
    let r = wall_thickness(&m, 1.0);
    assert_eq!(r.per_triangle, vec![None]);
    assert_eq!(r.min, None);
    assert!(r.thin.is_empty());
}

/// Apex down (at z = 0), square top at z = h with half-width 1.
fn inverted_pyramid(h: f64) -> Mesh {
    Mesh::new(
        vec![
            [0.0, 0.0, 0.0],
            [-1.0, -1.0, h],
            [1.0, -1.0, h],
            [1.0, 1.0, h],
            [-1.0, 1.0, h],
        ],
        // counter-clockwise seen from outside: the sides face down and out, the top up
        vec![
            [0, 2, 1],
            [0, 3, 2],
            [0, 4, 3],
            [0, 1, 4],
            [1, 3, 4],
            [1, 2, 3],
        ],
    )
}

/// Apex up, square base on z = 0, half-width 1.
fn pyramid(h: f64) -> Mesh {
    Mesh::new(
        vec![
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [0.0, 0.0, h],
        ],
        vec![
            [0, 2, 1],
            [0, 3, 2],
            [0, 1, 4],
            [1, 2, 4],
            [2, 3, 4],
            [3, 0, 4],
        ],
    )
}

#[test]
fn pyramid_on_its_base_needs_no_support() {
    let r = overhangs(&pyramid(2.0), &OverhangOptions::default());
    assert!(r.triangles.is_empty());
    assert_eq!(r.area, 0.0);
}

#[test]
fn cube_on_the_bed_needs_no_support_but_a_floating_cube_does() {
    let r = overhangs(
        &cuboid([0.0; 3], [2.0; 3], false),
        &OverhangOptions::default(),
    );
    assert!(r.triangles.is_empty());
    // the same cube with a bed at -1: the underside is a ceiling over empty air, area 4
    let opt = OverhangOptions {
        bed_height: Some(-1.0),
        ..OverhangOptions::default()
    };
    let r = overhangs(&cuboid([0.0; 3], [2.0; 3], false), &opt);
    assert_eq!(r.triangles.len(), 2);
    assert!(close(r.area, 4.0));
}

#[test]
fn flat_inverted_pyramid_overhangs_by_hand_computed_area() {
    // h = 0.5: each side face is a triangle of base 2 and slant height sqrt(0.25 + 1);
    // it leans 26.6 degrees from the horizontal, i.e. 63.4 from the vertical: over 45
    let m = inverted_pyramid(0.5);
    let r = overhangs(&m, &OverhangOptions::default());
    assert_eq!(r.triangles, vec![0, 1, 2, 3]);
    assert!(
        close(r.area, 4.0 * 0.5 * 2.0 * 1.25f64.sqrt()),
        "area {}",
        r.area
    );
    // a steep one (h = 4: 76 degrees from the horizontal, 14 from the vertical) is fine
    assert!(
        overhangs(&inverted_pyramid(4.0), &OverhangOptions::default())
            .triangles
            .is_empty()
    );
}

#[test]
fn the_angle_limit_is_honoured() {
    // h = 1 gives faces at 45 degrees from the vertical (slope atan(1/1) is 45 degrees)
    let m = inverted_pyramid(1.0);
    let at = |deg: f64| {
        overhangs(
            &m,
            &OverhangOptions {
                max_angle_deg: deg,
                ..OverhangOptions::default()
            },
        )
        .triangles
        .len()
    };
    assert_eq!(at(40.0), 4);
    assert_eq!(at(50.0), 0);
    // a lenient 80 degree printer accepts the flat one too
    let flat = inverted_pyramid(0.5);
    let lenient = OverhangOptions {
        max_angle_deg: 80.0,
        ..OverhangOptions::default()
    };
    assert!(overhangs(&flat, &lenient).triangles.is_empty());
}

#[test]
fn other_build_directions_turn_the_answer() {
    // the cube lying on the bed is fine in Z; build along X and the bed is the x = 0 face
    let cube = cuboid([0.0; 3], [2.0; 3], false);
    let along_x = OverhangOptions {
        build_direction: [1.0, 0.0, 0.0],
        ..OverhangOptions::default()
    };
    assert!(overhangs(&cube, &along_x).triangles.is_empty());
    // build downwards (-Z): the former top is now the bed, the former bottom a ceiling...
    // ...but its bed is the lowest point along -Z, so the top face lies on it and the
    // former bottom is the far face, pointing up in build terms: nothing overhangs.
    let flipped = OverhangOptions {
        build_direction: [0.0, 0.0, -1.0],
        ..OverhangOptions::default()
    };
    assert!(overhangs(&cube, &flipped).triangles.is_empty());
    // pyramid grown downwards: its apex is up for the printer, base at the far end, fine
    // but the inverted pyramid (apex down) printed along -Z has apex up: no overhang
    assert!(
        overhangs(&inverted_pyramid(0.5), &flipped)
            .triangles
            .is_empty()
    );
    // and the plain pyramid along -Z is an inverted one for the printer
    assert_eq!(overhangs(&pyramid(0.5), &flipped).triangles.len(), 4);
}

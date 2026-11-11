#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Corner reliefs in the flat pattern, against areas worked out here: a square relief of size `a`
//! at a corner with a seam `g` takes `a^2` out of the plate and `a (a - g/2)` out of each flange's
//! blank; a round one takes the quarter circle instead of the square out of the plate (drawn with
//! straight pieces: `a^2 / 2 * N sin(pi / 2N)` for N pieces, which tends to `pi a^2 / 4`).

use std::f64::consts::PI;

use sf_sheet::{
    Base, CORNER_ARC_SEGMENTS, Corner, CornerKind, CornerRelief, CornerReliefKind, Direction,
    EdgeSel, Flange, SheetDef, Tree, signed_area,
};

const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;

fn ba90() -> f64 {
    PI / 2.0 * (R + K * T)
}

/// A 60 x 40 plate, counter-clockwise or clockwise, with a 90 degree flange on the bottom edge
/// (id 1, leg 10) and one on the right edge (id 2, leg 12).
fn two_flanges(clockwise: bool) -> Tree {
    let mut points = vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    if clockwise {
        points.reverse();
    }
    let mut t = Tree::new(
        SheetDef {
            thickness: T,
            radius: R,
            k_factor: K,
            material: "steel".to_owned(),
        },
        Base { points, z0: 0.0 },
    )
    .unwrap();
    // the bottom edge and the right edge, whichever way round the base runs
    let (bottom, right) = if clockwise { (2, 1) } else { (0, 1) };
    for (id, edge, leg) in [(1, bottom, 10.0), (2, right, 12.0)] {
        t.add_flange(Flange {
            id,
            parent: None,
            edge: Some(EdgeSel::Index(edge)),
            offset: 0.0,
            width: None,
            length: leg,
            angle: 90.0,
            radius: None,
            direction: Direction::Up,
        })
        .unwrap();
    }
    t
}

fn corner(kind: CornerKind, gap: f64) -> Corner {
    Corner {
        id: 3,
        flange1: 1,
        flange2: 2,
        kind,
        gap,
    }
}

fn relief(kind: CornerReliefKind, size: f64) -> CornerRelief {
    CornerRelief { kind, size }
}

fn quarter_polygon(a: f64) -> f64 {
    let n = CORNER_ARC_SEGMENTS as f64;
    a * a / 2.0 * n * (PI / (2.0 * n)).sin()
}

#[test]
fn a_square_corner_relief_takes_three_squares_out_of_the_blank_and_the_outline_goes_round_it() {
    for clockwise in [false, true] {
        let mut t = two_flanges(clockwise);
        let before = t.flat_pattern().unwrap();
        let a = 3.0;
        t.add_corner_with_relief(
            corner(CornerKind::Closed, 0.0),
            relief(CornerReliefKind::Square, a),
        )
        .unwrap();
        let flat = t.flat_pattern().unwrap();
        let want = before.area - 3.0 * a * a;
        assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
        assert!((signed_area(&flat.outline).abs() - want).abs() < 1e-9);
        // the outline has the corner of the relief in the plate, 3 in from the corner (60, 0)
        assert!(
            flat.outline
                .iter()
                .any(|p| (p[0] - 57.0).abs() < 1e-9 && (p[1] - 3.0).abs() < 1e-9),
            "{:?}",
            flat.outline
        );
        // and the corner point itself is gone from it
        assert!(
            !flat
                .outline
                .iter()
                .any(|p| (p[0] - 60.0).abs() < 1e-9 && p[1].abs() < 1e-9)
        );
        // the relief is listed with the cut-outs of the flat pattern
        assert_eq!(flat.cutouts.len(), 1);
        assert!((signed_area(&flat.cutouts[0]).abs() - 3.0 * a * a).abs() < 1e-9);
    }
}

#[test]
fn a_round_corner_relief_has_a_quarter_circle_in_the_plate() {
    let mut t = two_flanges(false);
    let before = t.flat_pattern().unwrap().area;
    let a = 4.0;
    t.add_corner_with_relief(
        corner(CornerKind::Closed, 0.0),
        relief(CornerReliefKind::Round, a),
    )
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    let want = before - 2.0 * a * a - quarter_polygon(a);
    assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
    assert!((signed_area(&flat.outline).abs() - want).abs() < 1e-9);
    // the drawn quarter is within 0.1 % of the true quarter circle
    assert!((quarter_polygon(a) - PI * a * a / 4.0).abs() < 1e-3 * PI * a * a / 4.0);
    // every point of the arc is on the circle of radius a about the corner (60, 0)
    let on_arc = flat
        .outline
        .iter()
        .filter(|p| p[0] <= 60.0 + 1e-9 && p[1] >= -1e-9)
        .filter(|p| ((p[0] - 60.0).hypot(p[1]) - a).abs() < 1e-9)
        .count();
    assert_eq!(on_arc, CORNER_ARC_SEGMENTS + 1);
}

#[test]
fn an_open_corner_with_a_relief_leaves_the_seam_out_of_the_flange_parts() {
    let mut t = two_flanges(false);
    let a = 3.0;
    let g = 2.0;
    t.add_corner_with_relief(
        corner(CornerKind::Open, g),
        relief(CornerReliefKind::Square, a),
    )
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    let blanks = (60.0 - g / 2.0) * (ba90() + 10.0) + (40.0 - g / 2.0) * (ba90() + 12.0);
    let want = 2400.0 + blanks - a * a - 2.0 * a * (a - g / 2.0);
    assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
    assert!((signed_area(&flat.outline).abs() - want).abs() < 1e-9);
    let layout = t.layout().unwrap();
    let c = &layout.corner_reliefs[0];
    // flange 1 is on the bottom edge, which ends at the corner; flange 2 starts there
    assert_eq!((c.start_flange, c.end_flange), (2, 1));
    assert!((c.start_s[0] - 1.0).abs() < 1e-9 && (c.start_s[1] - 3.0).abs() < 1e-9);
    assert!((c.end_s[0] - 57.0).abs() < 1e-9 && (c.end_s[1] - 59.0).abs() < 1e-9);
}

#[test]
fn corner_reliefs_that_cannot_be_made_are_refused_and_leave_the_tree_alone() {
    let cases: [(CornerKind, f64, CornerReliefKind, f64, &str); 4] = [
        // no bigger than half the seam: nothing of the flanges is cut
        (
            CornerKind::Open,
            4.0,
            CornerReliefKind::Square,
            2.0,
            "bigger than half the seam",
        ),
        // longer than the flat blank of flange 1 (ba + 10)
        (
            CornerKind::Closed,
            0.0,
            CornerReliefKind::Round,
            20.0,
            "shorter than the flat blank",
        ),
        (
            CornerKind::Closed,
            0.0,
            CornerReliefKind::Square,
            0.0,
            "size above 0",
        ),
        (
            CornerKind::Closed,
            0.0,
            CornerReliefKind::Square,
            -1.0,
            "size above 0",
        ),
    ];
    for (kind, gap, rk, size, needle) in cases {
        let mut t = two_flanges(false);
        let before = t.clone();
        let e = t
            .add_corner_with_relief(corner(kind, gap), relief(rk, size))
            .unwrap_err();
        assert!(e.0.contains(needle), "{e} for {needle}");
        assert_eq!(t, before);
    }
    // the plate is too small for the relief: a 5 x 5 plate and a 6 mm relief
    let mut t = Tree::new(
        SheetDef {
            thickness: T,
            radius: R,
            k_factor: K,
            material: "steel".to_owned(),
        },
        Base {
            points: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]],
            z0: 0.0,
        },
    )
    .unwrap();
    for (id, edge) in [(1, 0), (2, 1)] {
        t.add_flange(Flange {
            id,
            parent: None,
            edge: Some(EdgeSel::Index(edge)),
            offset: 0.0,
            width: None,
            length: 20.0,
            angle: 90.0,
            radius: None,
            direction: Direction::Up,
        })
        .unwrap();
    }
    let e = t
        .add_corner_with_relief(
            corner(CornerKind::Closed, 0.0),
            relief(CornerReliefKind::Square, 6.0),
        )
        .unwrap_err();
    assert!(e.0.contains("longer than flange"), "{e}");
}

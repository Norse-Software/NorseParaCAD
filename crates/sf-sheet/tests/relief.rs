#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bend relief and hems in the sheet-metal model, against numbers worked out here by hand.

use std::f64::consts::PI;

use sf_sheet::{
    Base, Direction, EdgeSel, Flange, Hem, HemKind, Relief, ReliefKind, SheetDef, Tree, signed_area,
};

const T: f64 = 2.0;

fn tree() -> Tree {
    Tree::new(
        SheetDef {
            thickness: T,
            radius: 2.0,
            k_factor: 0.4,
            material: "steel".to_owned(),
        },
        // counter-clockwise: edge 0 is the bottom, y = 0, x from 0 to 100; the outside is below
        Base {
            points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]],
            z0: 0.0,
        },
    )
    .unwrap()
}

fn flange(id: i64, offset: f64, width: Option<f64>) -> Flange {
    Flange {
        id,
        parent: None,
        edge: Some(EdgeSel::Index(0)),
        offset,
        width,
        length: 10.0,
        angle: 90.0,
        radius: None,
        direction: Direction::Up,
    }
}

fn rect(w: f64, d: f64) -> Relief {
    Relief {
        kind: ReliefKind::Rectangular,
        width: w,
        depth: d,
    }
}

#[test]
fn a_relief_notch_is_beside_each_end_of_the_bend_and_inside_the_plate() {
    let mut t = tree();
    t.add_flange_with_relief(flange(1, 20.0, Some(40.0)), rect(3.0, 5.0))
        .unwrap();
    let layout = t.layout().unwrap();
    assert_eq!(layout.reliefs.len(), 2);
    let a = &layout.reliefs[0];
    let b = &layout.reliefs[1];
    assert!(a.at_start && !b.at_start);
    assert_eq!(a.s_range, [17.0, 20.0]);
    assert_eq!(b.s_range, [60.0, 63.0]);
    // the notch is on the plate side of the bend's start line (y from 0 up to 5)
    for c in [a, b] {
        assert!(c.path.iter().all(|p| p[1] >= -1e-12 && p[1] <= 5.0 + 1e-12));
        assert!((c.area - 15.0).abs() < 1e-12);
    }
    let flat = t.flat_pattern().unwrap();
    let ba = PI / 2.0 * 2.8;
    assert!((flat.area - (5000.0 + 40.0 * (ba + 10.0) - 30.0)).abs() < 1e-9);
    // the outline's own area (the shoelace formula) agrees: the notches are in it
    assert!((signed_area(&flat.outline).abs() - flat.area).abs() < 1e-9);
    assert_eq!(flat.cutouts.len(), 2);
}

#[test]
fn no_relief_changes_nothing() {
    let mut a = tree();
    a.add_flange(flange(1, 20.0, Some(40.0))).unwrap();
    let mut b = tree();
    b.add_flange_with_relief(
        flange(1, 20.0, Some(40.0)),
        Relief {
            kind: ReliefKind::None,
            width: 3.0,
            depth: 5.0,
        },
    )
    .unwrap();
    assert_eq!(a.flat_pattern().unwrap(), b.flat_pattern().unwrap());
}

#[test]
fn the_notch_is_cut_short_by_the_corner_and_a_flange_to_the_corner_has_none_there() {
    let mut t = tree();
    t.add_flange_with_relief(flange(1, 0.0, Some(40.0)), rect(3.0, 5.0))
        .unwrap();
    let l = t.layout().unwrap();
    // flange from the corner: only the end side
    assert_eq!(l.reliefs.len(), 1);
    assert!(!l.reliefs[0].at_start);
    let mut t = tree();
    t.add_flange_with_relief(flange(1, 1.5, Some(40.0)), rect(3.0, 5.0))
        .unwrap();
    let l = t.layout().unwrap();
    assert_eq!(l.reliefs[0].s_range, [0.0, 1.5]);
}

#[test]
fn bad_reliefs_are_refused_with_the_reason_and_the_tree_is_left_alone() {
    let mut t = tree();
    let e = t
        .add_flange_with_relief(flange(1, 20.0, Some(40.0)), rect(3.0, 80.0))
        .unwrap_err();
    assert!(e.0.contains("does not fit"), "{e}");
    assert!(t.flanges.is_empty() && t.reliefs.is_empty());
    let e = t
        .add_flange_with_relief(
            flange(1, 20.0, Some(40.0)),
            Relief {
                kind: ReliefKind::Round,
                width: 10.0,
                depth: 4.0,
            },
        )
        .unwrap_err();
    assert!(e.0.contains("at least half"), "{e}");
    let e = t
        .add_flange_with_relief(flange(1, 20.0, Some(40.0)), rect(-1.0, 4.0))
        .unwrap_err();
    assert!(e.0.contains("relief width"), "{e}");
    let e = t
        .add_flange_with_relief(flange(1, 20.0, Some(40.0)), rect(3.0, 0.0))
        .unwrap_err();
    assert!(e.0.contains("relief depth"), "{e}");
    // on a flange on a flange: refused
    t.add_flange(flange(1, 20.0, Some(40.0))).unwrap();
    let mut child = flange(2, 0.0, None);
    child.parent = Some(1);
    child.edge = None;
    let e = t.add_flange_with_relief(child, rect(3.0, 2.0)).unwrap_err();
    assert!(e.0.contains("on the base"), "{e}");
    // a repeated id does not leave its relief behind
    let e = t
        .add_flange_with_relief(flange(1, 70.0, Some(10.0)), rect(3.0, 2.0))
        .unwrap_err();
    assert!(e.0.contains("already"), "{e}");
    assert!(t.reliefs.is_empty());
}

#[test]
fn a_hem_is_a_flange_of_180_less_the_gap_with_the_allowance_of_that_angle() {
    let hem = |kind, gap, radius| Hem {
        id: 1,
        edge: EdgeSel::Index(0),
        offset: 0.0,
        width: None,
        length: 12.0,
        kind,
        gap_angle: gap,
        radius,
        direction: Direction::Up,
    };
    // closed: 180 degrees, radius 0 unless given
    let mut t = tree();
    t.add_hem(&hem(HemKind::Closed, 0.0, None)).unwrap();
    let f = t.flat_pattern().unwrap();
    assert_eq!(f.bends[0].angle, 180.0);
    assert_eq!(f.bends[0].radius, 0.0);
    assert!((f.bends[0].allowance - PI * 0.8).abs() < 1e-12);
    // developed length: leg + allowance
    assert!((f.height() - (50.0 + 12.0 + PI * 0.8)).abs() < 1e-9);
    // open, gap 40: 140 degrees on the sheet's radius
    let mut t = tree();
    t.add_hem(&hem(HemKind::Open, 40.0, None)).unwrap();
    let f = t.flat_pattern().unwrap();
    assert_eq!(f.bends[0].angle, 140.0);
    assert_eq!(f.bends[0].radius, 2.0);
    assert!((f.bends[0].allowance - 140.0_f64.to_radians() * 2.8).abs() < 1e-12);
    // wrong gaps
    for (kind, gap) in [
        (HemKind::Closed, 5.0),
        (HemKind::Open, 0.0),
        (HemKind::Open, 180.0),
        (HemKind::Open, f64::NAN),
    ] {
        assert!(tree().add_hem(&hem(kind, gap, None)).is_err(), "{gap}");
    }
}

#[test]
fn two_reliefs_that_meet_in_the_gap_between_two_flanges_are_refused() {
    let mut t = tree();
    // flange 1 from 0 to 30 with a relief at its end side (30 to 33)
    t.add_flange_with_relief(flange(1, 0.0, Some(30.0)), rect(3.0, 4.0))
        .unwrap();
    // flange 2 from 34: its start side relief is 31 to 34, which meets the first one at 31 to 33
    let e = t
        .add_flange_with_relief(flange(2, 34.0, Some(30.0)), rect(3.0, 4.0))
        .unwrap_err();
    assert!(e.0.contains("overlaps the relief of flange 1"), "{e}");
    assert_eq!(t.flanges.len(), 1);
    // 6 mm apart: both fit, side by side, and the blank has all four notches' areas out
    t.add_flange_with_relief(flange(2, 36.0, Some(30.0)), rect(3.0, 4.0))
        .unwrap();
    let l = t.layout().unwrap();
    // flange 1 has an end notch only; flange 2 has both
    assert_eq!(l.reliefs.len(), 1 + 2);
    let flat = t.flat_pattern().unwrap();
    let ba = PI / 2.0 * 2.8;
    let want = 5000.0 + 2.0 * 30.0 * (ba + 10.0) - 3.0 * 12.0;
    assert!((flat.area - want).abs() < 1e-9, "{} {want}", flat.area);
    assert!((signed_area(&flat.outline).abs() - want).abs() < 1e-9);
}

#[test]
fn a_notch_beside_a_flange_that_ends_near_the_far_corner_stops_at_the_corner() {
    let mut t = tree();
    // the flange ends at 98 of the 100: 2 mm of edge is left, a relief of 3 is 2 wide there
    t.add_flange_with_relief(flange(1, 20.0, Some(78.0)), rect(3.0, 5.0))
        .unwrap();
    let l = t.layout().unwrap();
    assert_eq!(l.reliefs.len(), 2);
    assert_eq!(l.reliefs[0].s_range, [17.0, 20.0]);
    assert_eq!(l.reliefs[1].s_range, [98.0, 100.0]);
    assert!((l.reliefs[1].area - 2.0 * 5.0).abs() < 1e-12);
}

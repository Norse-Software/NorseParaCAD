#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Overlapping corners in the flat pattern, against areas and points worked out here by hand.
//!
//! A 60 x 40 plate (t = 2, r = 2, K = 0.4) has a 90 degree flange on the bottom edge (id 1, leg
//! 10) and one on the right edge (id 2, leg 12). With flange 1 overlapping and a seam g, flange 1's
//! leg gets a tab of r + t = 4 past the corner (60, 0), and flange 2's leg a tab of r - g towards
//! it; with g above r flange 2 is cut back by g - r instead. Each tab adds its width times its leg
//! length to the blank.

use std::f64::consts::PI;

use sf_sheet::{
    Base, Corner, CornerKind, CornerRelief, CornerReliefKind, Direction, EdgeSel, Flange, SheetDef,
    Tree, signed_area,
};

const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;

fn ba90() -> f64 {
    PI / 2.0 * (R + K * T)
}

fn sheet() -> SheetDef {
    SheetDef {
        thickness: T,
        radius: R,
        k_factor: K,
        material: "steel".to_owned(),
    }
}

fn flange(id: i64, edge: usize, leg: f64, angle: f64) -> Flange {
    Flange {
        id,
        parent: None,
        edge: Some(EdgeSel::Index(edge)),
        offset: 0.0,
        width: None,
        length: leg,
        angle,
        radius: None,
        direction: Direction::Up,
    }
}

fn two_flanges(clockwise: bool, angle: f64) -> Tree {
    let mut points = vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    if clockwise {
        points.reverse();
    }
    let mut t = Tree::new(sheet(), Base { points, z0: 0.0 }).unwrap();
    let (bottom, right) = if clockwise { (2, 1) } else { (0, 1) };
    t.add_flange(flange(1, bottom, 10.0, angle)).unwrap();
    t.add_flange(flange(2, right, 12.0, angle)).unwrap();
    t
}

fn overlap(over: i64, under: i64, gap: f64) -> Corner {
    Corner {
        id: 3,
        flange1: over,
        flange2: under,
        kind: CornerKind::Overlap,
        gap,
    }
}

fn has(outline: &[[f64; 2]], x: f64, y: f64) -> bool {
    outline
        .iter()
        .any(|p| (p[0] - x).abs() < 1e-9 && (p[1] - y).abs() < 1e-9)
}

/// The blank before any corner: the plate and the two flange blanks.
fn plain_area() -> f64 {
    60.0 * 40.0 + 60.0 * (ba90() + 10.0) + 40.0 * (ba90() + 12.0)
}

#[test]
fn an_overlapping_corner_adds_a_tab_of_r_plus_t_and_one_of_r_minus_the_seam() {
    for clockwise in [false, true] {
        for gap in [0.0, 0.5, 1.5] {
            let mut t = two_flanges(clockwise, 90.0);
            t.add_corner(overlap(1, 2, gap)).unwrap();
            let flat = t.flat_pattern().unwrap();
            let want = plain_area() + (R + T) * 10.0 + (R - gap) * 12.0;
            assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
            // the outline goes round both tabs: its own area is the same
            assert!(
                (signed_area(&flat.outline).abs() - want).abs() < 1e-9,
                "{:?}",
                flat.outline
            );
            // the tab of flange 1 runs from x = 60 to 64, from y = -ba to -(ba + 10)
            let b = ba90();
            assert!(has(&flat.outline, 64.0, -b), "{:?}", flat.outline);
            assert!(has(&flat.outline, 64.0, -(b + 10.0)));
            // the tab of flange 2 runs from y = 0 down to -(r - g), x from 60 + ba to 60 + ba + 12
            assert!(
                has(&flat.outline, 60.0 + b, -(R - gap)),
                "{:?}",
                flat.outline
            );
            assert!(has(&flat.outline, 72.0 + b, -(R - gap)));
            let layout = t.layout().unwrap();
            assert_eq!(layout.corner_tabs.len(), 2);
            assert!((layout.corner_tabs[0].extend - (R + T)).abs() < 1e-12);
            assert!((layout.corner_tabs[1].extend - (R - gap)).abs() < 1e-12);
        }
    }
}

#[test]
fn either_flange_can_overlap_and_the_tabs_swap() {
    let mut t = two_flanges(false, 90.0);
    t.add_corner(overlap(2, 1, 0.0)).unwrap();
    let flat = t.flat_pattern().unwrap();
    let want = plain_area() + (R + T) * 12.0 + R * 10.0;
    assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
    // flange 2's tab now reaches 4 below the corner, flange 1's 2 past it
    let b = ba90();
    assert!(has(&flat.outline, 60.0 + b, -(R + T)), "{:?}", flat.outline);
    assert!(has(&flat.outline, 60.0 + R, -b), "{:?}", flat.outline);
}

#[test]
fn a_seam_wider_than_the_radius_cuts_the_other_flange_back() {
    let mut t = two_flanges(false, 90.0);
    let gap = 3.0;
    t.add_corner(overlap(1, 2, gap)).unwrap();
    let flat = t.flat_pattern().unwrap();
    // flange 2 loses g - r = 1 along its edge, over its whole blank; flange 1 still gets its tab
    let want = plain_area() - (gap - R) * (ba90() + 12.0) + (R + T) * 10.0;
    assert!((flat.area - want).abs() < 1e-9, "{} want {want}", flat.area);
    let layout = t.layout().unwrap();
    assert_eq!(layout.corner_tabs.len(), 1);
    let p2 = layout.placed.iter().find(|p| p.id == 2).unwrap();
    assert!(
        (p2.s_range[0] - (gap - R)).abs() < 1e-12,
        "{:?}",
        p2.s_range
    );
}

#[test]
fn an_overlapping_corner_that_cannot_be_made_is_refused_and_the_tree_is_left_alone() {
    // not 90 degrees
    let mut t = two_flanges(false, 80.0);
    let e = t.add_corner(overlap(1, 2, 0.0)).unwrap_err();
    assert!(e.0.contains("bent 90 degrees"), "{e}");
    assert!(t.corners.is_empty());
    // with a corner relief
    let mut t = two_flanges(false, 90.0);
    let e = t
        .add_corner_with_relief(
            overlap(1, 2, 0.0),
            CornerRelief {
                kind: CornerReliefKind::Square,
                size: 3.0,
            },
        )
        .unwrap_err();
    assert!(e.0.contains("no corner relief"), "{e}");
    assert!(t.corners.is_empty() && t.corner_reliefs.is_empty());
    // a flange added later on the overlapping flange
    let mut t = two_flanges(false, 90.0);
    t.add_corner(overlap(1, 2, 0.0)).unwrap();
    let mut on = flange(4, 0, 5.0, 90.0);
    on.parent = Some(1);
    on.edge = None;
    assert!(t.add_flange(on).is_err());
    assert_eq!(t.flanges.len(), 2);
    // the kind reads from text
    assert_eq!(CornerKind::parse("Overlap"), Some(CornerKind::Overlap));
    assert_eq!(CornerKind::Overlap.name(), "overlap");
}

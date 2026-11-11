#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Contour flanges, corners, cut-outs, forms and styles in the sheet-metal model, against numbers
//! worked out here by hand: developed length = sum of legs + arc * (r + K t) per bend.

use std::f64::consts::PI;

use sf_sheet::rules::{self, Style};
use sf_sheet::{
    Base, Corner, CornerKind, Cutout, Direction, EdgeSel, Flange, Form, FormKind, Relief,
    ReliefKind, SheetDef, Tree, contour_segments,
};

const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;

/// A 60 x 40 plate: edge 0 is the bottom (y = 0, the outside is below), edge 1 the right side.
fn tree() -> Tree {
    Tree::new(
        SheetDef {
            thickness: T,
            radius: R,
            k_factor: K,
            material: "steel".to_owned(),
        },
        Base {
            points: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
            z0: 0.0,
        },
    )
    .unwrap()
}

fn ba(angle: f64) -> f64 {
    angle.to_radians() * (R + K * T)
}

fn flange(id: i64, edge: usize, length: f64) -> Flange {
    Flange {
        id,
        parent: None,
        edge: Some(EdgeSel::Index(edge)),
        offset: 0.0,
        width: None,
        length,
        angle: 90.0,
        radius: None,
        direction: Direction::Up,
    }
}

const NO_RELIEF: Relief = Relief {
    kind: ReliefKind::None,
    width: 0.0,
    depth: 0.0,
};

// ------------------------------------------------------------------ contour flange

#[test]
fn a_profile_becomes_legs_and_turns_and_collinear_segments_join() {
    // up 20, then along 10, then on along 5 in the same line: the last two are one leg of 15
    let s = contour_segments(&[[0.0, 0.0], [0.0, 20.0], [10.0, 20.0], [15.0, 20.0]]).unwrap();
    assert_eq!(s.len(), 2);
    assert!((s[0].0 - 20.0).abs() < 1e-12 && (s[0].1 - 90.0).abs() < 1e-9);
    assert!((s[1].0 - 15.0).abs() < 1e-12 && (s[1].1 + 90.0).abs() < 1e-9);
    // a profile that starts flat is refused with the reason
    let e = contour_segments(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]).unwrap_err();
    assert!(e.0.contains("must leave the edge at an angle"), "{e}");
    assert!(contour_segments(&[[0.0, 0.0]]).is_err());
    assert!(contour_segments(&[[1.0, 1.0], [1.0, 1.0]]).is_err());
}

#[test]
fn a_contour_flange_unfolds_to_the_sum_of_its_legs_plus_the_bend_allowances() {
    let mut t = tree();
    // a hat brim: up 20, then outwards 10
    let segs = contour_segments(&[[0.0, 0.0], [0.0, 20.0], [10.0, 20.0]]).unwrap();
    let ids = t
        .add_contour(7, EdgeSel::Index(0), 0.0, None, &segs, None, NO_RELIEF)
        .unwrap();
    assert_eq!(ids.len(), 2);
    let flat = t.flat_pattern().unwrap();
    // developed length from the bend line outward: ba(90) + 20 + ba(90) + 10
    let developed = ba(90.0) + 20.0 + ba(90.0) + 10.0;
    assert!((developed - (2.0 * PI / 2.0 * 2.8 + 30.0)).abs() < 1e-12);
    assert!((flat.min[1] + developed).abs() < 1e-9, "{:?}", flat.min);
    assert!((flat.area - (2400.0 + 60.0 * developed)).abs() < 1e-8);
    assert_eq!(flat.bends.len(), 2);
    assert!((flat.bends[0].angle - 90.0).abs() < 1e-9);
    assert_eq!(flat.bends[0].direction, Direction::Up);
    assert_eq!(flat.bends[1].direction, Direction::Down);
    assert!((flat.bends[1].allowance - ba(90.0)).abs() < 1e-12);
    // folded: the second leg runs outwards at the height of the first leg's top plus the outer
    // radius of the second bend: z = (z0 + t) + r + 20 + (t + r), y = -(r + (t + r) + 10)
    let layout = t.layout().unwrap();
    let tip = layout.placed[1].tip.origin;
    assert!((tip[2] - (T + R + 20.0 + T + R)).abs() < 1e-9, "{tip:?}");
    assert!((tip[1] + (R + T + R + 10.0)).abs() < 1e-9, "{tip:?}");
}

#[test]
fn a_contour_flange_with_a_slanted_segment_adds_the_allowance_of_its_own_angle() {
    let mut t = tree();
    // out of the plate at 90 up, then turn 45 degrees down (to 45 degrees from the sheet)
    let segs = [(15.0, 90.0), (10.0, -45.0)];
    t.add_contour(
        3,
        EdgeSel::Index(0),
        5.0,
        Some(30.0),
        &segs,
        Some(3.0),
        NO_RELIEF,
    )
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    let k_len = |angle: f64| angle.to_radians() * (3.0 + K * T);
    let developed = k_len(90.0) + 15.0 + k_len(45.0) + 10.0;
    assert!((flat.area - (2400.0 + 30.0 * developed)).abs() < 1e-8);
    assert!((flat.bends[1].angle - 45.0).abs() < 1e-9);
    assert!((flat.bends[1].radius - 3.0).abs() < 1e-12);
}

#[test]
fn a_contour_flange_that_does_not_fit_is_refused_whole() {
    let mut t = tree();
    let e = t
        .add_contour(
            1,
            EdgeSel::Index(0),
            0.0,
            Some(100.0),
            &[(10.0, 90.0)],
            None,
            NO_RELIEF,
        )
        .unwrap_err();
    assert!(e.0.contains("wider than its edge"), "{e}");
    assert!(t.flanges.is_empty());
    // a turn of more than 180 degrees
    let e = t
        .add_contour(
            1,
            EdgeSel::Index(0),
            0.0,
            None,
            &[(10.0, 90.0), (5.0, 200.0)],
            None,
            NO_RELIEF,
        )
        .unwrap_err();
    assert!(e.0.contains("segment 2"), "{e}");
    assert!(t.flanges.is_empty(), "the first segment was taken back");
    assert!(
        t.add_contour(1, EdgeSel::Index(0), 0.0, None, &[], None, NO_RELIEF)
            .is_err()
    );
}

#[test]
fn a_contour_flange_gets_the_relief_at_its_first_bend() {
    let mut t = tree();
    let relief = Relief {
        kind: ReliefKind::Rectangular,
        width: 3.0,
        depth: 5.0,
    };
    t.add_contour(
        1,
        EdgeSel::Index(0),
        10.0,
        Some(30.0),
        &[(10.0, 90.0), (5.0, 90.0)],
        None,
        relief,
    )
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    assert_eq!(flat.cutouts.len(), 2);
    let developed = ba(90.0) + 10.0 + ba(90.0) + 5.0;
    assert!((flat.area - (2400.0 + 30.0 * developed - 2.0 * 15.0)).abs() < 1e-8);
}

// ------------------------------------------------------------------ corner

fn two_flanges() -> Tree {
    let mut t = tree();
    t.add_flange(flange(1, 0, 10.0)).unwrap();
    t.add_flange(flange(2, 1, 12.0)).unwrap();
    t
}

#[test]
fn an_open_corner_cuts_half_the_gap_from_each_flange_and_the_blank_follows() {
    let mut t = two_flanges();
    let before = t.flat_pattern().unwrap().area;
    assert!((before - (2400.0 + 60.0 * (ba(90.0) + 10.0) + 40.0 * (ba(90.0) + 12.0))).abs() < 1e-8);
    t.add_corner(Corner {
        id: 3,
        flange1: 1,
        flange2: 2,
        kind: CornerKind::Open,
        gap: 3.0,
    })
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    // flange 1 ends 1.5 before the corner, flange 2 starts 1.5 after it
    let want = 2400.0 + (60.0 - 1.5) * (ba(90.0) + 10.0) + (40.0 - 1.5) * (ba(90.0) + 12.0);
    assert!((flat.area - want).abs() < 1e-8, "{} want {want}", flat.area);
    let layout = t.layout().unwrap();
    assert!((layout.placed[0].s_range[1] - 58.5).abs() < 1e-9);
    assert!((layout.placed[1].s_range[0] - 1.5).abs() < 1e-9);
    // each flange lost 1.5 of its width: together they leave the seam of 3
    let lost = (60.0 - layout.placed[0].width) + (40.0 - layout.placed[1].width);
    assert!((lost - 3.0).abs() < 1e-9);
}

#[test]
fn a_closed_corner_changes_nothing_and_an_open_one_without_a_gap_is_refused() {
    let mut t = two_flanges();
    let before = t.flat_pattern().unwrap().area;
    t.add_corner(Corner {
        id: 3,
        flange1: 1,
        flange2: 2,
        kind: CornerKind::Closed,
        gap: 0.0,
    })
    .unwrap();
    assert!((t.flat_pattern().unwrap().area - before).abs() < 1e-9);
    let mut t = two_flanges();
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Open,
            gap: 0.0,
        })
        .unwrap_err();
    assert!(e.0.contains("needs a gap above 0"), "{e}");
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Closed,
            gap: 1.0,
        })
        .unwrap_err();
    assert!(e.0.contains("closed corner has no gap"), "{e}");
    assert!(t.corners.is_empty());
}

#[test]
fn a_corner_needs_neighbouring_flanges_that_reach_it() {
    // not neighbours: edge 0 and edge 2
    let mut t = tree();
    t.add_flange(flange(1, 0, 10.0)).unwrap();
    t.add_flange(flange(2, 2, 10.0)).unwrap();
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Open,
            gap: 2.0,
        })
        .unwrap_err();
    assert!(e.0.contains("not on neighbouring edges"), "{e}");
    // a flange that stops short of the corner
    let mut t = tree();
    let mut short = flange(1, 0, 10.0);
    short.width = Some(30.0);
    t.add_flange(short).unwrap();
    t.add_flange(flange(2, 1, 10.0)).unwrap();
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Open,
            gap: 2.0,
        })
        .unwrap_err();
    assert!(e.0.contains("does not reach the corner"), "{e}");
    // an unknown flange, the same flange twice, a flange bent past 90 degrees
    let mut t = two_flanges();
    assert!(
        t.add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 9,
            kind: CornerKind::Closed,
            gap: 0.0
        })
        .unwrap_err()
        .0
        .contains("does not exist")
    );
    assert!(
        t.add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 1,
            kind: CornerKind::Closed,
            gap: 0.0
        })
        .is_err()
    );
    let mut t = tree();
    t.add_flange(flange(1, 0, 10.0)).unwrap();
    let mut wide = flange(2, 1, 10.0);
    wide.angle = 120.0;
    t.add_flange(wide).unwrap();
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Closed,
            gap: 0.0,
        })
        .unwrap_err();
    assert!(e.0.contains("at most 90 degrees"), "{e}");
}

#[test]
fn a_corner_of_the_base_that_is_not_a_right_angle_is_refused() {
    let mut t = Tree::new(
        SheetDef {
            thickness: T,
            radius: R,
            k_factor: K,
            material: String::new(),
        },
        Base {
            points: vec![[0.0, 0.0], [60.0, 0.0], [50.0, 40.0], [0.0, 40.0]],
            z0: 0.0,
        },
    )
    .unwrap();
    t.add_flange(flange(1, 0, 10.0)).unwrap();
    t.add_flange(flange(2, 1, 10.0)).unwrap();
    let e = t
        .add_corner(Corner {
            id: 3,
            flange1: 1,
            flange2: 2,
            kind: CornerKind::Open,
            gap: 2.0,
        })
        .unwrap_err();
    assert!(e.0.contains("not a right angle"), "{e}");
}

#[test]
fn a_corner_gap_keeps_the_relief_away_from_the_seam() {
    // a relief on flange 1 must not make a notch in the gap side: the plate there is the seam's
    let mut t = tree();
    t.add_flange_with_relief(
        flange(1, 0, 10.0),
        Relief {
            kind: ReliefKind::Rectangular,
            width: 3.0,
            depth: 5.0,
        },
    )
    .unwrap();
    t.add_flange(flange(2, 1, 10.0)).unwrap();
    t.add_corner(Corner {
        id: 3,
        flange1: 1,
        flange2: 2,
        kind: CornerKind::Open,
        gap: 4.0,
    })
    .unwrap();
    assert!(t.layout().unwrap().reliefs.is_empty());
}

// ------------------------------------------------------------------ cut-out

#[test]
fn a_cutout_across_the_fold_is_a_hole_of_the_flat_area_of_the_rectangle() {
    let mut t = tree();
    t.add_flange(flange(1, 0, 20.0)).unwrap();
    let before = t.flat_pattern().unwrap().area;
    // 10 wide, from 5 mm into the plate (y = -5) to 12 mm out across the bend and into the leg
    t.add_cutout(Cutout {
        id: 4,
        flange: 1,
        s_start: 10.0,
        width: 10.0,
        y_start: -5.0,
        length: 17.0,
    })
    .unwrap();
    let flat = t.flat_pattern().unwrap();
    assert!((flat.area - (before - 170.0)).abs() < 1e-9);
    assert_eq!(flat.holes.len(), 1);
    // the hole in the flat pattern: x 10..20, y -5..12 measured from the bend line, which runs
    // below the plate (the flange goes down the page in the flat pattern)
    let h = &flat.holes[0];
    assert_eq!(h.polygon.len(), 4);
    let xs: Vec<f64> = h.polygon.iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = h.polygon.iter().map(|p| p[1]).collect();
    let (xmin, xmax) = (
        xs.iter().cloned().fold(f64::MAX, f64::min),
        xs.iter().cloned().fold(f64::MIN, f64::max),
    );
    let (ymin, ymax) = (
        ys.iter().cloned().fold(f64::MAX, f64::min),
        ys.iter().cloned().fold(f64::MIN, f64::max),
    );
    assert!((xmax - xmin - 10.0).abs() < 1e-9 && (ymax - ymin - 17.0).abs() < 1e-9);
    // the blank hangs below y = 0, so the hole is from y = 5 (in the plate) to y = -12
    assert!(
        (ymax - 5.0).abs() < 1e-9 && (ymin + 12.0).abs() < 1e-9,
        "{ys:?}"
    );
}

#[test]
fn a_cutout_that_is_not_a_hole_is_refused_with_the_reason() {
    let mut t = tree();
    t.add_flange(flange(1, 0, 20.0)).unwrap();
    let c = |s: f64, w: f64, y: f64, l: f64| Cutout {
        id: 4,
        flange: 1,
        s_start: s,
        width: w,
        y_start: y,
        length: l,
    };
    // past the end of the leg: the blank is ba + 20 long
    let e = t.add_cutout(c(0.0, 5.0, 10.0, 20.0)).unwrap_err();
    assert!(e.0.contains("runs past the end of the flange"), "{e}");
    // sticks out at the side
    let e = t.add_cutout(c(55.0, 10.0, 1.0, 5.0)).unwrap_err();
    assert!(e.0.contains("sticks out at the side"), "{e}");
    // reaches out of the plate on the far side (the plate is 40 deep, the cut-out 50 into it)
    let e = t.add_cutout(c(1.0, 5.0, -50.0, 55.0)).unwrap_err();
    assert!(e.0.contains("not wholly inside the flat blank"), "{e}");
    // bad numbers
    assert!(t.add_cutout(c(1.0, 0.0, 1.0, 5.0)).is_err());
    assert!(t.add_cutout(c(-1.0, 5.0, 1.0, 5.0)).is_err());
    assert!(
        t.add_cutout(Cutout {
            id: 4,
            flange: 99,
            s_start: 0.0,
            width: 1.0,
            y_start: 0.0,
            length: 1.0
        })
        .is_err()
    );
    assert!(t.cutouts.is_empty());
    // two that meet
    t.add_cutout(c(10.0, 10.0, 1.0, 10.0)).unwrap();
    let mut second = c(15.0, 10.0, 5.0, 10.0);
    second.id = 5;
    let e = t.add_cutout(second).unwrap_err();
    assert!(e.0.contains("overlaps cut-out 4"), "{e}");
}

#[test]
fn a_cutout_may_sit_on_a_flange_of_a_contour_chain_inside_its_own_blank() {
    let mut t = tree();
    t.add_contour(
        1,
        EdgeSel::Index(0),
        0.0,
        None,
        &[(20.0, 90.0), (10.0, -90.0)],
        None,
        NO_RELIEF,
    )
    .unwrap();
    // the second link's leg: a slot 4 x 6 in its leg
    let second = sf_sheet::contour_flange_id(1, 1);
    t.add_cutout(Cutout {
        id: 9,
        flange: second,
        s_start: 5.0,
        width: 4.0,
        y_start: ba(90.0) + 2.0,
        length: 6.0,
    })
    .unwrap();
    let e = t
        .add_cutout(Cutout {
            id: 10,
            flange: second,
            s_start: 5.0,
            width: 4.0,
            y_start: -1.0,
            length: 3.0,
        })
        .unwrap_err();
    assert!(e.0.contains("stays inside its own blank"), "{e}");
}

// ------------------------------------------------------------------ forms

fn form(id: i64, kind: FormKind, at: [f64; 2]) -> Form {
    Form {
        id,
        kind,
        at,
        rotation: 0.0,
        size: 12.0,
        length: 20.0,
        height: 3.0,
        angle: 30.0,
    }
}

#[test]
fn forms_on_the_plate_show_as_marks_and_do_not_change_the_blank_area() {
    let mut t = tree();
    t.add_form(form(1, FormKind::Dimple, [15.0, 20.0])).unwrap();
    t.add_form(form(2, FormKind::Bead, [40.0, 20.0])).unwrap();
    let mut l = form(3, FormKind::Louvre, [15.0, 5.0]);
    l.rotation = 0.0;
    l.size = 8.0;
    l.length = 6.0;
    t.add_form(l).unwrap();
    let flat = t.flat_pattern().unwrap();
    assert!((flat.area - 2400.0).abs() < 1e-9);
    assert_eq!(flat.marks.len(), 3);
    // the dimple: its foot circle (radius 6) and its top circle (radius 6 - 3), 24 corners each
    let (_, kind, marks) = &flat.marks[0];
    assert_eq!(*kind, FormKind::Dimple);
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].points.len(), 24);
    assert!(
        (marks[0].points[0][0] - 21.0).abs() < 1e-9 && (marks[0].points[0][1] - 20.0).abs() < 1e-9
    );
    assert!((marks[1].points[0][0] - 18.0).abs() < 1e-9);
    // the bead: 20 long (x 30..50), 12 wide (y 14..26)
    let b = &flat.marks[1].2[0].points;
    let xs: Vec<f64> = b.iter().map(|p| p[0]).collect();
    assert!(
        xs.iter().any(|x| (x - 30.0).abs() < 1e-9) && xs.iter().any(|x| (x - 50.0).abs() < 1e-9)
    );
    // the louvre has its hinge as a bend mark, 8 long
    let hinge = flat.marks[2].2.iter().find(|m| m.role == "bend").unwrap();
    assert!((hinge.points[0][0] - 11.0).abs() < 1e-9 && (hinge.points[1][0] - 19.0).abs() < 1e-9);
    assert!((hinge.points[0][1] - 5.0).abs() < 1e-9);
}

#[test]
fn a_form_is_refused_when_it_does_not_fit_the_plate_or_the_rules_of_its_shape() {
    let mut t = tree();
    // a dimple of 12 at 3 mm from the edge sticks out
    let e = t
        .add_form(form(1, FormKind::Dimple, [3.0, 20.0]))
        .unwrap_err();
    assert!(e.0.contains("does not lie wholly on the plate"), "{e}");
    // too tall for its foot
    let mut d = form(1, FormKind::Dimple, [30.0, 20.0]);
    d.height = 7.0;
    assert!(
        t.add_form(d)
            .unwrap_err()
            .0
            .contains("needs a diameter above 14")
    );
    let mut b = form(1, FormKind::Bead, [30.0, 20.0]);
    b.height = 6.0;
    assert!(
        t.add_form(b)
            .unwrap_err()
            .0
            .contains("needs a width above 12")
    );
    let mut l = form(1, FormKind::Louvre, [30.0, 20.0]);
    l.angle = 100.0;
    assert!(t.add_form(l).unwrap_err().0.contains("at most 90 degrees"));
    // two forms on top of each other
    t.add_form(form(1, FormKind::Dimple, [30.0, 20.0])).unwrap();
    let e = t
        .add_form(form(2, FormKind::Dimple, [34.0, 20.0]))
        .unwrap_err();
    assert!(e.0.contains("meets the dimple 1"), "{e}");
    // a form on the blank of a flange
    t.add_flange(flange(5, 0, 10.0)).unwrap();
    assert!(t.forms.len() == 1);
    // a form that runs into the bend
    let mut near = form(3, FormKind::Bead, [10.0, 6.0]);
    near.rotation = 90.0;
    near.size = 12.0;
    // its foot reaches y = 0 at the edge or beyond: x 4..16, y -4..16 is outside the plate
    assert!(t.add_form(near).is_err());
}

// ------------------------------------------------------------------ styles

#[test]
fn a_style_starts_as_the_material_row_and_knows_its_radius_and_relief() {
    let steel = Style::of(rules::material("steel").unwrap());
    assert_eq!(steel.min_radius, 1.0);
    assert_eq!(steel.default_radius(2.0), 2.0);
    // stainless asks for 1.5 thicknesses
    let stainless = Style::of(rules::material("stainless").unwrap());
    assert!((stainless.default_radius(2.0) - 3.0).abs() < 1e-12);
    // the relief of aluminium is round, 1 thickness wide and 1.5 deep
    let al = Style::of(rules::material("aluminium").unwrap());
    let (kind, w, d) = al.relief_for(2.0);
    assert_eq!((kind, w, d), ("round", 2.0, 3.0));
    // the style's K-factor picks by radius as the table does
    for (r, want) in [(1.0, 0.33), (2.0, 0.40), (6.0, 0.50)] {
        assert_eq!(steel.k_factor(r, 2.0), want);
    }
    assert!(steel.validate().is_ok());
    let mut bad = steel.clone();
    bad.k_middle = 0.7;
    assert!(
        bad.validate()
            .unwrap_err()
            .contains("middle-radius K-factor")
    );
    let mut bad = al.clone();
    bad.relief_depth = 0.4;
    assert!(bad.validate().unwrap_err().contains("at least half"));
    assert_eq!(rules::DEFAULT_MATERIAL, "steel");
}

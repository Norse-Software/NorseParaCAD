#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sheet-metal model against numbers worked out by hand here: blanks, bend lines, frames.

use std::f64::consts::PI;

use sf_sheet::{Base, Direction, EdgeSel, Flange, SheetDef, Tree, signed_area};

const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;

fn def() -> SheetDef {
    SheetDef {
        thickness: T,
        radius: R,
        k_factor: K,
        material: "steel".to_owned(),
    }
}

/// A 100 x 50 plate, counter-clockwise from the origin: edge 0 is the bottom (y = 0), edge 1 the
/// right side (x = 100), edge 2 the top, edge 3 the left side.
fn plate() -> Base {
    Base {
        points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]],
        z0: 0.0,
    }
}

fn flange(id: i64, parent: Option<i64>, edge: Option<usize>, length: f64, angle: f64) -> Flange {
    Flange {
        id,
        parent,
        edge: edge.map(EdgeSel::Index),
        offset: 0.0,
        width: None,
        length,
        angle,
        radius: None,
        direction: Direction::Up,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * (1.0 + b.abs())
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    near(a[0], b[0]) && near(a[1], b[1])
}

fn ba90() -> f64 {
    // a quarter turn about a neutral line at r + k t = 2.8
    (PI / 2.0) * (2.0 + 0.4 * 2.0)
}

#[test]
fn the_bend_allowance_is_the_angle_times_radius_plus_k_times_thickness() {
    // 90 degrees, r 2, t 2, k 0.4: pi/2 * 2.8
    assert!(near(
        sf_sheet::bend_allowance(90.0, 2.0, 0.4, 2.0),
        4.398_229_715_025_71
    ));
    // a half turn of a zero radius and K 0.5 on 1 mm sheet: pi * 0.5
    assert!(near(
        sf_sheet::bend_allowance(180.0, 0.0, 0.5, 1.0),
        PI * 0.5
    ));
    // 30 degrees with r 5, t 3, k 0.25: (pi/6) * 5.75
    assert!(near(
        sf_sheet::bend_allowance(30.0, 5.0, 0.25, 3.0),
        PI / 6.0 * 5.75
    ));
}

#[test]
fn an_l_bracket_blank_is_base_plus_bend_allowance_plus_leg() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(10, None, Some(1), 30.0, 90.0))
        .unwrap();
    let flat = tree.flat_pattern().unwrap();
    let ba = ba90();
    assert!(near(flat.width(), 100.0 + ba + 30.0), "{}", flat.width());
    assert!(near(flat.height(), 50.0));
    assert!(near(flat.area, 5000.0 + 50.0 * (ba + 30.0)));
    // a rectangle, running counter-clockwise, enclosing exactly that
    assert_eq!(flat.outline.len(), 4);
    assert!(near(signed_area(&flat.outline), flat.area));
    // one bend line, in the middle of the bend zone, along the whole side
    assert_eq!(flat.bends.len(), 1);
    let b = &flat.bends[0];
    assert_eq!((b.bend, b.flange), (1, 10));
    assert!(near(b.length, 50.0));
    let (lo, hi) = if b.from[1] < b.to[1] {
        (b.from, b.to)
    } else {
        (b.to, b.from)
    };
    assert!(close(lo, [100.0 + ba / 2.0, 0.0]) && close(hi, [100.0 + ba / 2.0, 50.0]));
    assert!(near(b.angle, 90.0) && near(b.radius, 2.0) && near(b.allowance, ba));
    assert_eq!(b.direction, Direction::Up);
}

#[test]
fn a_u_channel_has_a_leg_on_each_side_and_a_blank_as_long_as_all_three_parts() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 30.0, 90.0))
        .unwrap();
    tree.add_flange(flange(2, None, Some(3), 20.0, 90.0))
        .unwrap();
    let flat = tree.flat_pattern().unwrap();
    let ba = ba90();
    assert!(near(flat.width(), 100.0 + 2.0 * ba + 30.0 + 20.0));
    assert!(near(flat.height(), 50.0));
    assert!(near(flat.min[0], -(ba + 20.0)));
    assert!(near(flat.max[0], 100.0 + ba + 30.0));
    assert!(near(flat.area, 5000.0 + 50.0 * (2.0 * ba + 50.0)));
    assert_eq!(flat.outline.len(), 4);
    // the second bend line is on the left side
    let b = &flat.bends[1];
    assert!(near(b.from[0], -ba / 2.0) && near(b.to[0], -ba / 2.0));
}

#[test]
fn a_flange_on_a_flange_continues_the_blank_with_its_own_allowance() {
    // a Z: the first leg up 90 degrees, then a second one bent down 90 degrees with its own radius
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 20.0, 90.0))
        .unwrap();
    let mut second = flange(2, Some(1), None, 25.0, 90.0);
    second.direction = Direction::Down;
    second.radius = Some(4.0);
    tree.add_flange(second).unwrap();
    let flat = tree.flat_pattern().unwrap();
    let ba1 = ba90();
    let ba2 = (PI / 2.0) * (4.0 + 0.4 * 2.0);
    assert!(
        near(flat.width(), 100.0 + ba1 + 20.0 + ba2 + 25.0),
        "{}",
        flat.width()
    );
    assert!(near(flat.height(), 50.0));
    // all three pieces have the same width, so the outline is still one rectangle
    assert_eq!(flat.outline.len(), 4);
    assert!(near(signed_area(&flat.outline), 50.0 * flat.width()));
    // the second bend is down and half way through its own zone
    let b = &flat.bends[1];
    assert_eq!(b.direction, Direction::Down);
    assert!(near(b.radius, 4.0) && near(b.allowance, ba2));
    assert!(near(b.from[0], 100.0 + ba1 + 20.0 + ba2 / 2.0));
}

#[test]
fn a_narrow_flange_makes_a_tab_in_the_outline() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    let mut f = flange(1, None, Some(0), 15.0, 90.0);
    // from the start of edge 0 (the origin), 10 along it and 20 wide
    f.offset = 10.0;
    f.width = Some(20.0);
    tree.add_flange(f).unwrap();
    let flat = tree.flat_pattern().unwrap();
    let ba = ba90();
    assert_eq!(flat.outline.len(), 8);
    assert!(near(flat.height(), 50.0 + ba + 15.0));
    assert!(near(flat.area, 5000.0 + 20.0 * (ba + 15.0)));
    // the tab hangs under the plate, between x = 10 and x = 30
    let xs: Vec<f64> = flat
        .outline
        .iter()
        .filter(|p| p[1] < -1.0)
        .map(|p| p[0])
        .collect();
    assert_eq!(xs.len(), 2);
    assert!(xs.iter().any(|&x| near(x, 10.0)) && xs.iter().any(|&x| near(x, 30.0)));
    assert!(near(flat.min[1], -(ba + 15.0)));
}

#[test]
fn the_direction_of_the_points_does_not_change_the_blank() {
    let cw = Base {
        points: vec![[0.0, 50.0], [100.0, 50.0], [100.0, 0.0], [0.0, 0.0]],
        z0: 0.0,
    };
    // edge 1 of this one runs from (100, 50) down to (100, 0): still the right side
    let mut tree = Tree::new(def(), cw).unwrap();
    tree.add_flange(flange(1, None, Some(1), 30.0, 90.0))
        .unwrap();
    let flat = tree.flat_pattern().unwrap();
    assert!(near(flat.width(), 100.0 + ba90() + 30.0));
    assert!(near(flat.height(), 50.0));
    assert!(near(signed_area(&flat.outline), flat.area));
    assert_eq!(flat.outline.len(), 4);
}

#[test]
fn an_edge_can_be_named_by_a_point_near_it() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    let mut f = flange(1, None, None, 30.0, 90.0);
    f.edge = Some(EdgeSel::Near([100.5, 40.0]));
    tree.add_flange(f).unwrap();
    assert_eq!(tree.flanges[0].edge, Some(EdgeSel::Index(1)));
    let mut f = flange(2, None, None, 30.0, 90.0);
    f.edge = Some(EdgeSel::Near([50.0, -3.0]));
    tree.add_flange(f).unwrap();
    assert_eq!(tree.flanges[1].edge, Some(EdgeSel::Index(0)));
}

#[test]
fn the_frames_of_an_l_bracket_fold_up_by_the_radius_and_the_leg() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 30.0, 90.0))
        .unwrap();
    let l = tree.layout().unwrap();
    let p = &l.placed[0];
    // the bend starts on the top face (z = 2) at the right side (100, 0)
    assert!(near(p.start.origin[0], 100.0) && near(p.start.origin[2], 2.0));
    // after a quarter turn about a centre r above the top face, r out: the leg stands up from
    // (100 + r, z = 2 + r) and ends 30 higher
    let e = p.bend_end.origin;
    assert!(
        near(e[0], 102.0) && near(e[1], 0.0) && near(e[2], 4.0),
        "{e:?}"
    );
    let tip = p.tip.origin;
    assert!(near(tip[0], 102.0) && near(tip[2], 34.0), "{tip:?}");
    // the leg runs straight up and its top (inner) face looks back at the plate
    assert!(near(p.bend_end.v[2], 1.0) && near(p.bend_end.w[0], -1.0));
    // the frame stays right-handed: u x v = w
    let (u, v, w) = (p.tip.u, p.tip.v, p.tip.w);
    let c = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    assert!((0..3).all(|i| near(c[i], w[i])), "{c:?} against {w:?}");
}

#[test]
fn a_down_bend_goes_under_the_plate_and_a_half_turn_goes_back_over_it() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.direction = Direction::Down;
    tree.add_flange(f).unwrap();
    let p = tree.layout().unwrap().placed[0].clone();
    // a down bend turns about a centre r below the underside (z = -2): the inner side is the
    // bottom face, and the top face is on the outside, at radius t + r = 4
    let e = p.bend_end.origin;
    assert!(near(e[0], 104.0) && near(e[2], 2.0 - 4.0), "{e:?}");
    assert!(near(p.tip.origin[2], -2.0 - 30.0), "{:?}", p.tip.origin);
    assert!(near(p.bend_end.v[2], -1.0));

    // a hem: 180 degrees up puts the leg back over the plate, 2 (t + r) above the start of the bend
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 30.0, 180.0))
        .unwrap();
    let p = tree.layout().unwrap().placed[0].clone();
    assert!(near(p.bend_end.origin[0], 100.0) && near(p.bend_end.origin[2], 2.0 + 2.0 * 2.0));
    assert!(near(p.tip.origin[0], 100.0 - 30.0));
}

#[test]
fn a_flange_on_a_flange_stands_where_its_parent_ends() {
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 20.0, 90.0))
        .unwrap();
    // bent 90 degrees up again, it turns back over the plate: (r + t) further than the parent's end
    tree.add_flange(flange(2, Some(1), None, 10.0, 90.0))
        .unwrap();
    let l = tree.layout().unwrap();
    // the parent ends at (102, 24); its inner face looks back at -x, so "up" for the child is -x
    let c = &l.placed[1];
    assert!(near(c.start.origin[0], 102.0) && near(c.start.origin[2], 24.0));
    assert!(near(c.bend_end.origin[0], 102.0 - 2.0) && near(c.bend_end.origin[2], 24.0 + 2.0));
    assert!(
        near(c.tip.origin[0], 90.0) && near(c.tip.origin[2], 26.0),
        "{:?}",
        c.tip.origin
    );
}

#[test]
fn the_wrong_numbers_are_refused_in_plain_words() {
    let bad = |d: SheetDef| Tree::new(d, plate()).unwrap_err().0;
    assert!(
        bad(SheetDef {
            thickness: 0.0,
            ..def()
        })
        .contains("thickness must be above 0")
    );
    assert!(
        bad(SheetDef {
            thickness: -1.0,
            ..def()
        })
        .contains("thickness must be above 0")
    );
    assert!(
        bad(SheetDef {
            radius: -0.1,
            ..def()
        })
        .contains("radius must not be negative")
    );
    assert!(
        bad(SheetDef {
            k_factor: 0.51,
            ..def()
        })
        .contains("K-factor must be from 0 to 0.5")
    );
    assert!(
        bad(SheetDef {
            k_factor: -0.01,
            ..def()
        })
        .contains("K-factor must be from 0 to 0.5")
    );
    // the ends of the range are fine
    assert!(
        Tree::new(
            SheetDef {
                k_factor: 0.5,
                ..def()
            },
            plate()
        )
        .is_ok()
    );
    assert!(
        Tree::new(
            SheetDef {
                k_factor: 0.0,
                radius: 0.0,
                ..def()
            },
            plate()
        )
        .is_ok()
    );

    let mut tree = Tree::new(def(), plate()).unwrap();
    let mut refuse = |f: Flange| tree.add_flange(f).unwrap_err().0;
    assert!(
        refuse(flange(1, None, Some(1), 30.0, 0.0))
            .contains("angle must be above 0 and at most 180")
    );
    assert!(
        refuse(flange(1, None, Some(1), 30.0, 180.5))
            .contains("angle must be above 0 and at most 180")
    );
    assert!(
        refuse(flange(1, None, Some(1), 30.0, -10.0))
            .contains("angle must be above 0 and at most 180")
    );
    assert!(refuse(flange(1, None, Some(1), 0.0, 90.0)).contains("length must be above 0"));
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.radius = Some(-1.0);
    assert!(refuse(f).contains("radius must not be negative"));
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.offset = -1.0;
    assert!(refuse(f).contains("offset must not be negative"));
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.width = Some(0.0);
    assert!(refuse(f).contains("width must be above 0"));
    assert!(refuse(flange(1, None, Some(4), 30.0, 90.0)).contains("there is no edge 4"));
    assert!(refuse(flange(1, None, None, 30.0, 90.0)).contains("needs its edge"));
    assert!(
        refuse(flange(1, Some(9), None, 30.0, 90.0)).contains("parent flange 9 does not exist")
    );
    assert!(refuse(flange(1, Some(9), Some(1), 30.0, 90.0)).contains("leave the edge out"));
    // wider than the edge: 20 + 40 on an edge of 50
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.offset = 20.0;
    f.width = Some(40.0);
    assert!(refuse(f).contains("wider than its edge"));
    let mut f = flange(1, None, Some(1), 30.0, 90.0);
    f.offset = 50.0;
    assert!(refuse(f).contains("wider than its edge"));
    // nothing was added by all that
    assert!(tree.flanges.is_empty());
}

#[test]
fn a_base_must_be_a_simple_polygon_with_an_area() {
    let b = |pts: Vec<[f64; 2]>| {
        Base {
            points: pts,
            z0: 0.0,
        }
        .validate()
        .unwrap_err()
        .0
    };
    assert!(b(vec![[0.0, 0.0], [1.0, 0.0]]).contains("at least 3 corners"));
    assert!(b(vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).contains("no area"));
    assert!(b(vec![[0.0, 0.0], [0.0, 0.0], [1.0, 1.0]]).contains("zero-length"));
    // the last edge cuts across the first
    assert!(b(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [4.0, -5.0]]).contains("crosses itself"));
}

#[test]
fn a_blank_that_would_run_into_the_base_or_another_blank_is_refused() {
    // a U-shaped plate with a slot x 40..60, y 20..50
    let u = Base {
        points: vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 50.0],
            [60.0, 50.0],
            [60.0, 20.0],
            [40.0, 20.0],
            [40.0, 50.0],
            [0.0, 50.0],
        ],
        z0: 0.0,
    };
    // edge 3 is the slot wall at x = 60, going down; its outward side is -x, into the slot
    let mut tree = Tree::new(def(), u.clone()).unwrap();
    // 4.4 + 10 = 14.4 fits in the 20 wide slot
    tree.add_flange(flange(1, None, Some(3), 10.0, 90.0))
        .unwrap();
    // 4.4 + 30 reaches the other wall of the slot
    let mut tree = Tree::new(def(), u).unwrap();
    let e = tree
        .add_flange(flange(1, None, Some(3), 30.0, 90.0))
        .unwrap_err()
        .0;
    assert!(
        e.contains("longer than possible") && e.contains("run into the base"),
        "{e}"
    );
    assert!(tree.flanges.is_empty());

    // two flanges on the same part of the same edge
    let mut tree = Tree::new(def(), plate()).unwrap();
    tree.add_flange(flange(1, None, Some(1), 30.0, 90.0))
        .unwrap();
    let e = tree
        .add_flange(flange(2, None, Some(1), 10.0, 90.0))
        .unwrap_err()
        .0;
    assert!(e.contains("overlap the blank of flange 1"), "{e}");
    // side by side they are fine
    let mut a = flange(2, None, Some(1), 10.0, 90.0);
    let mut first = Tree::new(def(), plate()).unwrap();
    let mut f1 = flange(1, None, Some(1), 30.0, 90.0);
    f1.width = Some(20.0);
    first.add_flange(f1).unwrap();
    a.offset = 20.0;
    a.width = Some(30.0);
    first.add_flange(a).unwrap();
    let flat = first.flat_pattern().unwrap();
    assert!(near(
        flat.area,
        5000.0 + 20.0 * (ba90() + 30.0) + 30.0 * (ba90() + 10.0)
    ));
    // the same id twice
    let e = first
        .add_flange(flange(2, None, Some(0), 10.0, 90.0))
        .unwrap_err()
        .0;
    assert!(e.contains("already a flange with id 2"));
}

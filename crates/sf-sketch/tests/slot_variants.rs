#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The five kinds of slot (centre to centre, overall, centre point, three-point arc and
//! centre-point arc). Each is a held shape: the numbers of degrees of freedom below are counted
//! by hand from the unknowns and the equations (see the module docs of `slot.rs`), and the
//! positions after solving are worked out here from the shape of a slot (rails `w/2` away from the
//! line of centres, tips `w/2` beyond the centres, rails of a bent slot at `R -+ w/2`), not read
//! from the program.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_3, PI};

use sf_sketch::{Plane, Sketch, SlotKind, SlotMade, SolveOptions};

fn sketch() -> Sketch {
    let mut s = Sketch::new(Plane::xy(), "Sketch");
    s.ensure_origin_point();
    s
}

fn solve(s: &mut Sketch) {
    assert!(s.solve(&SolveOptions::default()), "{}", s.solve_message);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn at(s: &Sketch, id: u64) -> (f64, f64) {
    let p = &s.points[&id];
    (p.x, p.y)
}

fn centre_of(s: &Sketch, arc: u64) -> (f64, f64) {
    at(s, s.entities[&arc].points[0])
}

/// How often each end point of the four curves of a profile is used: every end of a closed
/// outline is shared by exactly two curves (arcs have centre first, then two ends).
fn ends_used(s: &Sketch, profile: &[u64]) -> BTreeMap<u64, usize> {
    let mut n = BTreeMap::new();
    for id in profile {
        let e = &s.entities[id];
        let ends = if e.kind == "line" {
            &e.points[..]
        } else {
            &e.points[1..]
        };
        for p in ends {
            *n.entry(*p).or_insert(0) += 1;
        }
    }
    n
}

fn closed(s: &Sketch, profile: &[u64]) {
    let n = ends_used(s, profile);
    assert_eq!(n.len(), 4, "four meeting points: {n:?}");
    assert!(n.values().all(|&k| k == 2), "{n:?}");
}

fn dimension(s: &mut Sketch, kind: &str, points: &[u64], entities: &[u64], value: f64) -> u64 {
    let id = s.add_constraint(kind, points, entities, value, "").unwrap();
    solve(s);
    id
}

fn fix(s: &mut Sketch, p: u64) {
    s.add_constraint("fix", &[p], &[], 0.0, "").unwrap();
    solve(s);
}

// ------------------------------------------------------------------------ centre to centre

#[test]
fn a_centre_to_centre_slot_has_five_freedoms_and_none_after_five_numbers() {
    let mut s = sketch();
    let m = s
        .add_slot_of(SlotKind::CentreToCentre, [0.0, 0.0], [30.0, 0.0], 8.0)
        .unwrap();
    closed(&s, &m.profile);
    solve(&mut s);
    // 14 unknowns (2 centres = 4, 2 cap radii = 2, 4 tangent points = 8) - 4 (cap ends on their
    // radii) - 4 (rail tangent to cap) - 1 (equal caps) = 5
    assert_eq!(s.dof, 5);
    // a first corner of the centre line held: -2; its direction (the axis level): -1; the centre
    // distance: -1; the width as a diameter: -1
    let (cap2, cap1) = (m.profile[2], m.profile[3]);
    let (c1, c2) = (s.entities[&cap1].points[0], s.entities[&cap2].points[0]);
    fix(&mut s, c1);
    assert_eq!(s.dof, 3);
    let axis = m.construction[0];
    dimension(&mut s, "horizontal", &[], &[axis], 0.0);
    assert_eq!(s.dof, 2);
    let len = dimension(&mut s, "distance", &[c1, c2], &[], 30.0);
    assert_eq!(s.dof, 1);
    dimension(&mut s, "diameter", &[], &[cap1], 8.0);
    assert_eq!(s.dof, 0);
    // worked out: centres (0, 0) and (30, 0); rails at y = +-4; caps of radius 4
    assert!(near(at(&s, c2).0, 30.0) && near(at(&s, c2).1, 0.0));
    let (rail_a, rail_b) = (m.profile[0], m.profile[1]);
    for (rail, y) in [(rail_a, 4.0), (rail_b, -4.0)] {
        for p in &s.entities[&rail].points {
            assert!(near(at(&s, *p).1, y), "{rail}: {:?}", at(&s, *p));
        }
    }
    assert!(near(s.entities[&cap1].radius, 4.0) && near(s.entities[&cap2].radius, 4.0));
    // the numbers drive it: 50 between the centres, 12 across
    s.constraints.get_mut(&len).unwrap().value = 50.0;
    let w = s
        .constraints
        .values()
        .find(|c| c.kind == "diameter")
        .unwrap()
        .id;
    s.constraints.get_mut(&w).unwrap().value = 12.0;
    solve(&mut s);
    assert_eq!(s.dof, 0);
    assert!(near(centre_of(&s, cap2).0, 50.0));
    for p in &s.entities[&rail_a].points {
        assert!(near(at(&s, *p).1, 6.0));
        // (a tangent point sits where a line only just touches a circle: the equations are
        // flat there, so it is found to a few millionths of a millimetre, not to ten digits)
        assert!(
            (at(&s, *p).0 - 0.0).abs() < 1e-3 || (at(&s, *p).0 - 50.0).abs() < 1e-3,
            "{:?}",
            at(&s, *p)
        );
    }
    assert!(near(s.entities[&cap2].radius, 6.0));
}

#[test]
fn the_slot_drawn_at_an_angle_has_its_rails_a_half_width_from_the_line_of_centres() {
    let mut s = sketch();
    // a 3-4-5 direction: centres (0, 0) and (24, 18), 30 apart, width 10
    let m = s.add_slot([0.0, 0.0], [24.0, 18.0], 10.0);
    assert_eq!(m.len(), 4);
    solve(&mut s);
    assert_eq!(s.dof, 5);
    let c1 = centre_of(&s, m[3]);
    let c2 = centre_of(&s, m[2]);
    assert!(near(c1.0, 0.0) && near(c2.0, 24.0));
    // the rails: every end is 5 from the line of centres, on either side, and 5 from its centre
    for rail in &m[..2] {
        for p in &s.entities[rail].points {
            let (x, y) = at(&s, *p);
            let off = (x * 18.0 - y * 24.0).abs() / 30.0;
            assert!(near(off, 5.0), "{off}");
        }
    }
}

#[test]
fn the_slot_follows_when_a_centre_is_moved_and_stays_a_slot() {
    let mut s = sketch();
    let m = s
        .add_slot_of(SlotKind::CentreToCentre, [0.0, 0.0], [30.0, 0.0], 8.0)
        .unwrap();
    solve(&mut s);
    let (cap2, cap1) = (m.profile[2], m.profile[3]);
    let c2 = s.entities[&cap2].points[0];
    // drag the far centre to (0, 40) with a weak pull
    let mut o = SolveOptions::default();
    o.anchors.insert(c2, (0.0, 40.0));
    assert!(s.solve(&o));
    let (a, b) = (centre_of(&s, cap1), centre_of(&s, cap2));
    // the caps are still equal, and each rail is a radius from both centres
    assert!(near(s.entities[&cap1].radius, s.entities[&cap2].radius));
    let r = s.entities[&cap1].radius;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy);
    assert!(l > 1.0);
    for rail in &m.profile[..2] {
        for p in &s.entities[rail].points {
            let (x, y) = at(&s, *p);
            let off = ((x - a.0) * dy - (y - a.1) * dx).abs() / l;
            assert!(near(off, r), "{off} vs {r}");
        }
    }
}

// ----------------------------------------------------------------------------------- overall

#[test]
fn an_overall_slot_is_dimensioned_tip_to_tip() {
    let mut s = sketch();
    // tips at (0, 0) and (40, 0), 10 across: the centres are 5 in from the tips
    let m = s
        .add_slot_of(SlotKind::Overall, [0.0, 0.0], [40.0, 0.0], 10.0)
        .unwrap();
    closed(&s, &m.profile);
    let (cap2, cap1) = (m.profile[2], m.profile[3]);
    assert!(near(centre_of(&s, cap1).0, 5.0) && near(centre_of(&s, cap2).0, 35.0));
    solve(&mut s);
    // the 14 unknowns of a straight slot plus 4 for the two tips, - 9 as before, - 4 (each tip
    // on its cap, each centre on the line from tip to tip) = 5
    assert_eq!(s.dof, 5);
    let (t1, t2) = (m.anchors[0], m.anchors[1]);
    fix(&mut s, t1);
    assert_eq!(s.dof, 3);
    dimension(&mut s, "horizontal", &[], &[m.construction[0]], 0.0);
    assert_eq!(s.dof, 2);
    let overall = dimension(&mut s, "distance", &[t1, t2], &[], 40.0);
    assert_eq!(s.dof, 1);
    dimension(&mut s, "diameter", &[], &[cap2], 10.0);
    assert_eq!(s.dof, 0);
    // the centres are a radius in from the tips
    assert!(near(centre_of(&s, cap1).0, 5.0) && near(centre_of(&s, cap2).0, 35.0));
    // 60 overall with the same width: the centres move out to 5 and 55, the tips stay the ends
    s.constraints.get_mut(&overall).unwrap().value = 60.0;
    solve(&mut s);
    assert_eq!(s.dof, 0);
    assert!(near(at(&s, t2).0, 60.0), "{:?}", at(&s, t2));
    assert!(near(centre_of(&s, cap1).0, 5.0) && near(centre_of(&s, cap2).0, 55.0));
}

// ------------------------------------------------------------------------------ centre point

#[test]
fn a_centre_point_slot_stays_centred_on_the_point_it_was_drawn_from() {
    let mut s = sketch();
    // the middle at (10, 5), one end centre at (25, 5): the other at (-5, 5)
    let m = s
        .add_slot_of(SlotKind::CentrePoint, [10.0, 5.0], [25.0, 5.0], 6.0)
        .unwrap();
    closed(&s, &m.profile);
    let (cap2, cap1) = (m.profile[2], m.profile[3]);
    assert!(near(centre_of(&s, cap2).0, 25.0) && near(centre_of(&s, cap1).0, -5.0));
    solve(&mut s);
    // a straight slot (5) + the middle point (2) - the midpoint equations (2) = 5
    assert_eq!(s.dof, 5);
    let (mid, c2) = (m.anchors[0], m.anchors[1]);
    fix(&mut s, mid);
    assert_eq!(s.dof, 3);
    dimension(&mut s, "horizontal", &[], &[m.construction[0]], 0.0);
    assert_eq!(s.dof, 2);
    // the distance from the middle to an end centre is half the centre distance
    let half = dimension(&mut s, "distance", &[mid, c2], &[], 15.0);
    assert_eq!(s.dof, 1);
    dimension(&mut s, "diameter", &[], &[cap1], 6.0);
    assert_eq!(s.dof, 0);
    s.constraints.get_mut(&half).unwrap().value = 20.0;
    solve(&mut s);
    assert!(near(at(&s, mid).0, 10.0) && near(at(&s, mid).1, 5.0));
    assert!(near(centre_of(&s, cap2).0, 30.0) && near(centre_of(&s, cap1).0, -10.0));
    assert!(near(centre_of(&s, cap2).1, 5.0) && near(centre_of(&s, cap1).1, 5.0));
}

// ------------------------------------------------------------------------------------ bent

/// The centre, then the radius of the rail on the outside and on the inside, of a bent slot.
fn bent(s: &Sketch, m: &SlotMade) -> ((f64, f64), f64, f64) {
    (
        centre_of(s, m.profile[0]),
        s.entities[&m.profile[0]].radius,
        s.entities[&m.profile[1]].radius,
    )
}

#[test]
fn a_centre_point_arc_slot_has_six_freedoms_and_none_after_six_numbers() {
    let mut s = sketch();
    // middle line of radius 20 about (3, 4), from 10 degrees for 60, 6 across
    let start = 10f64.to_radians();
    let sweep = FRAC_PI_3;
    let m = s
        .add_arc_slot_of([3.0, 4.0], 20.0, start, sweep, 6.0)
        .unwrap();
    closed(&s, &m.profile);
    let (c, ro, ri) = bent(&s, &m);
    assert!(near(c.0, 3.0) && near(c.1, 4.0) && near(ro, 23.0) && near(ri, 17.0));
    solve(&mut s);
    // 18 unknowns - 8 (ends of the four arcs on their radii) - 4 (each cap tangent to each
    // rail) = 6; the construction arc adds a radius and two ends on it, one of which says what
    // the tangents said already
    assert_eq!(s.dof, 6);
    let centre = s.entities[&m.profile[0]].points[0];
    let mid = m.construction[0];
    let (cap_s, cap_e) = (m.profile[2], m.profile[3]);
    let cs = s.entities[&cap_s].points[0];
    fix(&mut s, centre);
    assert_eq!(s.dof, 4);
    dimension(&mut s, "radius", &[], &[mid], 20.0);
    assert_eq!(s.dof, 3);
    dimension(&mut s, "diameter", &[], &[cap_s], 6.0);
    assert_eq!(s.dof, 2);
    // the length along the middle line: R * 60 degrees; where it starts: the height of its start
    dimension(&mut s, "arc_length", &[], &[mid], 20.0 * sweep);
    assert_eq!(s.dof, 1);
    dimension(&mut s, "distance_y", &[centre, cs], &[], 20.0 * start.sin());
    assert_eq!(s.dof, 0);
    // worked out: the start cap is centred at C + 20 (cos 10, sin 10); the end cap 60 degrees on
    let want = |a: f64| (3.0 + 20.0 * a.cos(), 4.0 + 20.0 * a.sin());
    let (sx, sy) = want(start);
    let (ex, ey) = want(start + sweep);
    let (cx, cy) = centre_of(&s, cap_s);
    assert!(near(cx, sx) && near(cy, sy), "{:?} vs {sx} {sy}", (cx, cy));
    let (cx, cy) = centre_of(&s, cap_e);
    assert!(near(cx, ex) && near(cy, ey));
    // radius 30 and width 10 move the rails to 35 and 25
    let radius = s
        .constraints
        .values()
        .find(|c| c.kind == "radius")
        .unwrap()
        .id;
    s.constraints.get_mut(&radius).unwrap().value = 30.0;
    let dia = s
        .constraints
        .values()
        .find(|c| c.kind == "diameter")
        .unwrap()
        .id;
    s.constraints.get_mut(&dia).unwrap().value = 10.0;
    let len = s
        .constraints
        .values()
        .find(|c| c.kind == "arc_length")
        .unwrap()
        .id;
    s.constraints.get_mut(&len).unwrap().value = 30.0 * sweep;
    let y = s
        .constraints
        .values()
        .find(|c| c.kind == "distance_y")
        .unwrap()
        .id;
    s.constraints.get_mut(&y).unwrap().value = 30.0 * start.sin();
    solve(&mut s);
    assert_eq!(s.dof, 0);
    let (_, ro, ri) = bent(&s, &m);
    assert!(near(ro, 35.0) && near(ri, 25.0), "{ro} {ri}");
    assert!(near(s.entities[&cap_s].radius, 5.0) && near(s.entities[&cap_e].radius, 5.0));
}

#[test]
fn a_bent_slot_drawn_on_the_origin_has_four_freedoms_left() {
    let mut s = sketch();
    let origin = s.origin_point().unwrap().id;
    let since = s.next_id();
    let m = s
        .add_arc_slot_of([0.0, 0.0], 20.0, 0.0, FRAC_PI_2, 6.0)
        .unwrap();
    // only the centre is at a point that is there; the start cap centre (20, 0) is not
    assert_eq!(s.weld_points(&m.anchors, since), 1);
    assert_eq!(s.entities[&m.profile[0]].points[0], origin);
    assert_eq!(s.entities[&m.profile[1]].points[0], origin);
    assert_eq!(s.entities[&m.construction[0]].points[0], origin);
    solve(&mut s);
    // 6 - 2 for a centre that does not move
    assert_eq!(s.dof, 4);
}

#[test]
fn a_three_point_arc_slot_is_the_slot_round_the_circle_through_the_three_points() {
    for clockwise in [false, true] {
        let mut s = sketch();
        // the circle about the origin of radius 20: a quarter from (20, 0) to (0, 20)
        let d = 20.0 * 0.5f64.sqrt();
        let (a, b, c) = if clockwise {
            ([0.0, 20.0], [d, d], [20.0, 0.0])
        } else {
            ([20.0, 0.0], [d, d], [0.0, 20.0])
        };
        let m = s.add_arc_slot_three_points(a, b, c, 8.0).unwrap();
        closed(&s, &m.profile);
        solve(&mut s);
        assert_eq!(s.dof, 6);
        let (cen, ro, ri) = bent(&s, &m);
        assert!(near(cen.0, 0.0) && near(cen.1, 0.0), "{cen:?}");
        assert!(near(ro, 24.0) && near(ri, 16.0));
        // the two cap centres are the first and last point, in either order
        let caps = [centre_of(&s, m.profile[2]), centre_of(&s, m.profile[3])];
        let has = |p: [f64; 2]| caps.iter().any(|q| near(q.0, p[0]) && near(q.1, p[1]));
        assert!(has([20.0, 0.0]) && has([0.0, 20.0]), "{caps:?}");
        // and the slot covers the quarter, not the three quarters round the other way: its
        // construction arc runs 90 degrees (the angle at the centre between the two caps is a
        // right angle and the middle point is on the arc between them)
        let mid = &s.entities[&m.construction[0]];
        let (sa, ea) = {
            let p = |i: usize| at(&s, mid.points[i]);
            ((p(1).1).atan2(p(1).0), (p(2).1).atan2(p(2).0))
        };
        let sweep = (ea - sa).rem_euclid(2.0 * PI);
        assert!(near(sweep, FRAC_PI_2), "{sweep}");
    }
}

#[test]
fn slots_that_cannot_exist_are_refused_and_nothing_is_drawn() {
    let mut s = sketch();
    let before = (s.points.len(), s.entities.len(), s.constraints.len());
    // no width
    assert!(
        s.add_slot_of(SlotKind::CentreToCentre, [0.0, 0.0], [5.0, 0.0], 0.0)
            .is_err()
    );
    // the ends are one point
    assert!(
        s.add_slot_of(SlotKind::CentreToCentre, [1.0, 1.0], [1.0, 1.0], 2.0)
            .is_err()
    );
    // overall length 5 cannot hold two round ends of width 6
    assert!(
        s.add_slot_of(SlotKind::Overall, [0.0, 0.0], [5.0, 0.0], 6.0)
            .is_err()
    );
    // three points on a line
    assert!(
        s.add_arc_slot_three_points([0.0, 0.0], [5.0, 0.0], [10.0, 0.0], 2.0)
            .is_err()
    );
    // a middle line of radius 3 cannot take a slot 6 wide (the inner rail would have no radius)
    assert!(s.add_arc_slot_of([0.0, 0.0], 3.0, 0.0, 1.0, 6.0).is_err());
    // nothing, or the whole circle
    assert!(s.add_arc_slot_of([0.0, 0.0], 20.0, 0.0, 0.0, 4.0).is_err());
    assert!(
        s.add_arc_slot_of([0.0, 0.0], 20.0, 0.0, 2.0 * PI, 4.0)
            .is_err()
    );
    assert_eq!(
        before,
        (s.points.len(), s.entities.len(), s.constraints.len())
    );
}

// ----------------------------------------------------------------------------------- weld

#[test]
fn the_centres_of_a_slot_drawn_on_the_origin_are_welded_to_it() {
    let mut s = sketch();
    let origin = s.origin_point().unwrap().id;
    let since = s.next_id();
    let m = s
        .add_slot_of(SlotKind::CentreToCentre, [0.0, 0.0], [30.0, 0.0], 8.0)
        .unwrap();
    assert_eq!(s.weld_points(&m.anchors, since), 1);
    solve(&mut s);
    assert_eq!(s.entities[&m.profile[3]].points[0], origin);
    assert_eq!(s.entities[&m.construction[0]].points[0], origin);
    // 5 - the 2 of a centre that does not move
    assert_eq!(s.dof, 3);
}

#[test]
fn welding_only_the_listed_points_leaves_the_tangent_points_alone() {
    let mut s = sketch();
    // a line ending where a tangent point of the slot will be: (0, 4)
    s.add_line([0.0, 4.0], [0.0, 20.0], false, false);
    let since = s.next_id();
    let m = s
        .add_slot_of(SlotKind::CentreToCentre, [0.0, 0.0], [30.0, 0.0], 8.0)
        .unwrap();
    let before = s.points.len();
    // the centre at the origin goes; the tangent point on the line's end is not a click
    assert_eq!(s.weld_points(&m.anchors, since), 1);
    assert_eq!(s.points.len(), before - 1);
}

#[test]
fn a_slot_just_drawn_repeats_none_of_its_own_constraints() {
    // A rail ends on a cap, so the tangent holds at that shared end; written as "the line is
    // the radius away from the centre" its row was a copy of the cap's own "this end is on my
    // radius" row, and `redundant` named every tangent of a fresh slot (the sketch canvas then
    // drew it red, as over-constrained). Bent slots, whose caps meet their rails arc to arc,
    // are not covered here yet.
    let o = SolveOptions::default();
    for kind in [
        SlotKind::CentreToCentre,
        SlotKind::Overall,
        SlotKind::CentrePoint,
    ] {
        let mut s = sketch();
        s.add_slot_of(kind, [10.0, 10.0], [40.0, 10.0], 10.0)
            .unwrap();
        solve(&mut s);
        assert_eq!(s.redundant(&o), Vec::<u64>::new(), "{kind:?}");
        // and at an angle, not on the axes
        let mut s = sketch();
        s.add_slot_of(kind, [3.0, -7.0], [31.0, 12.0], 6.0).unwrap();
        solve(&mut s);
        assert_eq!(s.redundant(&o), Vec::<u64>::new(), "{kind:?} at an angle");
    }
}

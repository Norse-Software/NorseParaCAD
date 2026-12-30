#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A click on each of the cube's 26 facets goes to the view from that side. The expectations
//! are worked out by hand, not read from the code under test: the view from the facet
//! `(x, y, z)` looks along the unit vector `d / |d|` (a face 1, an edge sqrt 2, a corner sqrt 3
//! long before it is made a unit), Z is up on the screen (Y when looking along Z), and the
//! screen's right is `up x towards`. The commands' own answer (`view.standard`) must agree.

use sf_nav::cube::{Kind, facets};
use sf_nav::nav::{Action, Move, Nav, plan};
use sf_viewport::OrbitCamera;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

/// The hand rule: the unit direction of `dir`.
fn towards_of(dir: [i8; 3]) -> [f64; 3] {
    let n = dir
        .iter()
        .map(|c| f64::from(*c).powi(2))
        .sum::<f64>()
        .sqrt();
    dir.map(|c| f64::from(c) / n)
}

/// The hand rule for up: Z less its part along the line of sight, made a unit; for the two
/// facets on the Z axis, the Y axis.
fn up_of(dir: [i8; 3]) -> [f64; 3] {
    let t = towards_of(dir);
    let base = if dir[0] == 0 && dir[1] == 0 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let k = base[0] * t[0] + base[1] * t[1] + base[2] * t[2];
    let u = [0, 1, 2].map(|i| base[i] - k * t[i]);
    let n = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    u.map(|c| c / n)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn camera() -> OrbitCamera {
    OrbitCamera {
        perspective: false,
        ..OrbitCamera::default()
    }
}

#[test]
fn every_facet_click_goes_to_the_view_from_that_side() {
    let w = 1000.0;
    let mut seen_kinds = [0usize; 3];
    for f in facets() {
        // a camera that sees the facet well (the view from its own side, a little off)
        let from = camera().looking_along(f.dir.map(f64::from));
        let mut nav = Nav::default();
        let s = nav.seen(&from, w);
        let poly = s.polygon(&f);
        let n = poly.len() as f64;
        let (x, y) = (
            poly.iter().map(|p| p[0]).sum::<f64>() / n,
            poly.iter().map(|p| p[1]).sum::<f64>() / n,
        );
        let (taken, action) = nav.press(&from, w, x, y);
        assert!(taken && action.is_none(), "{:?}", f.dir);
        let Some(Action::Look(dir)) = nav.release() else {
            panic!("{:?}: the release was not a click", f.dir);
        };
        assert_eq!(dir, f.dir, "the click lands on the facet it was made on");
        // the move that follows ends looking from that side
        let start = camera();
        let mv = plan(Action::Look(dir), &start, start.target, |_| {}).unwrap();
        let end = mv.end();
        let (t, u) = (towards_of(f.dir), up_of(f.dir));
        assert!(
            near3(end.towards, t),
            "{:?}: towards {:?}",
            f.dir,
            end.towards
        );
        assert!(near3(end.up, u), "{:?}: up {:?}", f.dir, end.up);
        // the commands say the same, with the right of the screen as up x towards
        let (ct, cu, cr) = sf_views::standard_camera(f.dir).unwrap();
        assert!(near3(ct, t) && near3(cu, u), "{:?}", f.dir);
        assert!(near3(cr, cross(u, t)), "{:?}", f.dir);
        seen_kinds[match f.kind {
            Kind::Face => 0,
            Kind::Edge => 1,
            Kind::Corner => 2,
        }] += 1;
    }
    assert_eq!(seen_kinds, [6, 12, 8]);
}

#[test]
fn the_corner_clicks_have_the_numbers_worked_out_on_paper() {
    let r3 = 3f64.sqrt();
    let r6 = 6f64.sqrt();
    let start = camera();
    // (1, 1, 1): towards (1,1,1)/sqrt3; up Z - (1/3)(1,1,1) = (-1,-1,2)/3, length sqrt6/3
    let e = plan(Action::Look([1, 1, 1]), &start, start.target, |_| {})
        .unwrap()
        .end();
    assert!(near3(e.towards, [1.0 / r3, 1.0 / r3, 1.0 / r3]));
    assert!(near3(e.up, [-1.0 / r6, -1.0 / r6, 2.0 / r6]));
    // (1, -1, 1) is the isometric corner and is where Home goes
    let e = plan(Action::Look([1, -1, 1]), &start, start.target, |_| {})
        .unwrap()
        .end();
    assert!(near3(e.towards, [1.0 / r3, -1.0 / r3, 1.0 / r3]));
    assert!(near3(e.up, [-1.0 / r6, 1.0 / r6, 2.0 / r6]));
    let home = plan(
        Action::Button(sf_nav::overlay::Button::Home),
        &start,
        start.target,
        |_| {},
    )
    .unwrap()
    .end();
    assert!(near3(home.towards, e.towards) && near3(home.up, e.up));
    // (-1, -1, -1): below, behind-left: towards -(1,1,1)/sqrt3; up Z + (1/3)(-1,-1,-1)... that
    // is (0,0,1) - (-1/3)(-1,-1,-1) = (-1/3,-1/3,2/3): the same up as (1,1,1)
    let e = plan(Action::Look([-1, -1, -1]), &start, start.target, |_| {})
        .unwrap()
        .end();
    assert!(near3(e.towards, [-1.0 / r3, -1.0 / r3, -1.0 / r3]));
    assert!(near3(e.up, [-1.0 / r6, -1.0 / r6, 2.0 / r6]));
}

#[test]
fn a_click_eases_to_the_view_and_ends_exactly_on_it() {
    let start = camera();
    let mv = plan(Action::Look([0, 0, 1]), &start, start.target, |_| {}).unwrap();
    // halfway the camera is between the two, and at the end it is the top view: from +Z, Y up
    let (mid, done) = mv.at(160.0);
    assert!(!done);
    assert!(mid.towards[2] > start.towards[2] && mid.towards[2] < 1.0);
    let (end, done) = mv.at(1.0e6);
    assert!(done && matches!(mv, Move::Ease { .. }));
    assert!(near3(end.towards, [0.0, 0.0, 1.0]));
    assert!(near3(end.up, [0.0, 1.0, 0.0]));
}

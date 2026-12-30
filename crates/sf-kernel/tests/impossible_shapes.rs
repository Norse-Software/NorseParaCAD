#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shape operations that cannot be done are refused with a reason, and a shell with no face open
//! is a wall round a hollow. The volumes are the box and ball formulas.

use std::f64::consts::PI;

use sf_kernel::sweeps::{LoftOptions, SweepGuide, guided_sweep, loft_with};
use sf_kernel::{Shape, ShellSide};

fn near(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-6 * want.abs().max(1.0)
}

/// 40 x 30 x 20 box on the origin.
fn block() -> Shape {
    sf_kernel::init();
    sf_kernel::box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap()
}

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

fn said(r: Result<Shape, sf_kernel::KernelError>) -> String {
    match r {
        Ok(s) => panic!("it was built: volume {}", volume(&s)),
        Err(e) => e.0,
    }
}

/// Whether there is material at a point: what a small cube there has in common with the body.
fn material_at(shape: &Shape, at: [f64; 3]) -> bool {
    let bit = sf_kernel::box_shape(0.02, 0.02, 0.02, at.map(|x| x - 0.01), false).unwrap();
    sf_kernel::boolean(shape, &bit, sf_kernel::BoolOp::Intersect)
        .ok()
        .is_some_and(|s| volume(&s) > 4e-6)
}

fn face_at(b: &Shape, axis: usize, at: f64) -> usize {
    b.faces()
        .unwrap()
        .iter()
        .position(|f| (f.centre().unwrap()[axis] - at).abs() < 1e-9)
        .expect("a face there")
}

fn closed(b: &Shape, t: f64, side: ShellSide) -> Shape {
    sf_kernel::shell_sided(b, &[], t, side, &[], 0.0).unwrap()
}

#[test]
fn a_shell_with_no_face_open_is_the_wall_on_the_chosen_side() {
    let b = block();
    let inward = closed(&b, 2.0, ShellSide::Inward);
    let want = 24000.0 - 36.0 * 26.0 * 16.0;
    assert!(near(volume(&inward), want), "{}", volume(&inward));
    let p = inward.properties().unwrap();
    assert!(p.solids == 1 && p.faces == 12 && inward.is_valid(), "{p:?}");
    assert!(!material_at(&inward, [20.0, 15.0, 10.0]));
    assert!(material_at(&inward, [20.0, 15.0, 1.0]));

    // outward the corners may be sharp or rounded
    let outward = closed(&b, 2.0, ShellSide::Outward);
    let sharp = 44.0 * 34.0 * 24.0 - 24000.0;
    let areas = 2.0 * (40.0 * 30.0 + 40.0 * 20.0 + 30.0 * 20.0);
    let round = 2.0 * areas + PI * 4.0 * (40.0 + 30.0 + 20.0) + 4.0 / 3.0 * PI * 8.0;
    let got = volume(&outward);
    assert!(near(got, sharp) || near(got, round), "{got}");
    assert!(near(outward.bounding_box().unwrap().unwrap().max[0], 42.0));

    // half each way: 1 out and 1 in
    let both = volume(&closed(&b, 2.0, ShellSide::Both));
    let inner = 38.0 * 28.0 * 18.0;
    let sharp = 42.0 * 32.0 * 22.0 - inner;
    let round = 24000.0 + areas + PI * (40.0 + 30.0 + 20.0) + 4.0 / 3.0 * PI - inner;
    assert!(near(both, sharp) || near(both, round), "{both}");
}

#[test]
fn a_closed_shell_keeps_a_face_of_its_own_thickness() {
    let b = block();
    let bottom = face_at(&b, 2, 0.0);
    let s = sf_kernel::shell_sided(&b, &[], 2.0, ShellSide::Inward, &[bottom], 5.0).unwrap();
    let want = 24000.0 - 36.0 * 26.0 * 13.0;
    assert!(near(volume(&s), want), "{} vs {want}", volume(&s));
}

#[test]
fn a_wall_that_does_not_fit_is_refused_and_says_so() {
    let b = block();
    let top = face_at(&b, 2, 20.0);
    // open: 30 wide, so 15 is all there is
    for t in [16.0, 25.0] {
        let why = said(sf_kernel::shell(&b, &[top], t));
        assert!(why.contains("too thick") && why.contains("20.000"), "{why}");
    }
    assert!(sf_kernel::shell(&b, &[top], 14.0).is_ok());
    // closed: 20 high, so 10 is all there is
    for t in [10.5, 16.0] {
        let why = said(sf_kernel::shell(&b, &[], t));
        assert!(why.contains("too thick"), "{why}");
    }
    let ball = sf_kernel::sphere(10.0, [0.0; 3]).unwrap();
    assert!(said(sf_kernel::shell(&ball, &[], 10.5)).contains("too thick"));
    let can = sf_kernel::cylinder(10.0, 25.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let lid = face_at(&can, 2, 25.0);
    assert!(said(sf_kernel::shell(&can, &[lid], 10.5)).contains("too thick"));
}

fn all_edges(b: &Shape) -> Vec<usize> {
    (0..b.edges().unwrap().len()).collect()
}

#[test]
fn a_blend_that_leaves_no_body_is_refused_with_the_room_there_is() {
    let b = block();
    // two rounds share each 20 high side face: 10 is all there is
    let why = said(sf_kernel::fillet(&b, &all_edges(&b), 10.5));
    assert!(
        why.contains("no solid") && why.contains("about 10.000"),
        "{why}"
    );
    let can = sf_kernel::cylinder(10.0, 25.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let rim = can
        .edges()
        .unwrap()
        .iter()
        .position(|e| (e.centre().unwrap()[2] - 25.0).abs() < 1e-9 && e.length().unwrap() > 60.0)
        .expect("the top rim");
    let why = said(sf_kernel::chamfer(&can, &[rim], 10.5));
    assert!(
        why.contains("no solid") && why.contains("about 10.000"),
        "{why}"
    );
}

#[test]
fn a_draft_too_small_to_tilt_anything_is_refused() {
    let b = block();
    let side = face_at(&b, 0, 40.0);
    let up = [0.0, 0.0, 1.0];
    let why = said(sf_kernel::draft(&b, &[side], up, 0.001, [0.0; 3], up));
    assert!(why.contains("changes nothing"), "{why}");
    // about the middle of the face the volume stays, but the face has turned
    let mid = [0.0, 0.0, 10.0];
    let tilted = sf_kernel::draft(&b, &[side], up, 3.0, mid, up).unwrap();
    assert!(near(volume(&tilted), 24000.0), "{}", volume(&tilted));
}

fn disc(centre: [f64; 3], r: f64) -> Shape {
    sf_kernel::circle_face(centre, [1.0, 0.0, 0.0], r).unwrap()
}

/// A half turn in the XY plane from the origin, starting along x and bending towards +y.
fn bend(r: f64) -> Shape {
    let arc = sf_kernel::arc_edge([0.0; 3], [r, r, 0.0], [0.0, 2.0 * r, 0.0]).unwrap();
    sf_kernel::wire_of(&[&arc]).unwrap()
}

#[test]
fn a_sweep_that_would_fold_through_itself_is_refused() {
    sf_kernel::init();
    let why = said(sf_kernel::sweep(&disc([0.0; 3], 5.0), &bend(3.0)));
    assert!(
        why.contains("through itself") && why.contains("3.000"),
        "{why}"
    );
    assert!(
        said(guided_sweep(
            &disc([0.0; 3], 5.0),
            &bend(3.0),
            SweepGuide::Twist(1.0)
        ))
        .contains("through itself")
    );
    // Pappus: pi r^2 times the length of the centre's path
    let fits = sf_kernel::sweep(&disc([0.0; 3], 2.0), &bend(3.0)).unwrap();
    let want = PI * 4.0 * PI * 3.0;
    assert!(
        (volume(&fits) - want).abs() < 1e-3 * want,
        "{}",
        volume(&fits)
    );
    // as large as the profile likes on the outside of the bend: only the inward reach counts
    let outside = sf_kernel::sweep(&disc([0.0, -6.0, 0.0], 5.0), &bend(3.0));
    assert!(outside.is_ok(), "{:?}", outside.err());
    // the same disc on the inside is beyond the centre of the bend
    let why = said(sf_kernel::sweep(&disc([0.0, 2.0, 0.0], 2.0), &bend(3.0)));
    assert!(why.contains("reaches 4.0"), "{why}");
}

fn ring(r: f64, z: f64) -> Shape {
    sf_kernel::circle_wire([0.0, 0.0, z], [0.0, 0.0, 1.0], r).unwrap()
}

#[test]
fn a_loft_between_sections_in_one_plane_is_refused_and_a_thin_one_is_not() {
    sf_kernel::init();
    let (a, b) = (ring(5.0, 0.0), ring(8.0, 0.0));
    let options = LoftOptions {
        solid: true,
        ..LoftOptions::default()
    };
    assert!(said(sf_kernel::loft(&[&a, &b], true, true)).contains("no volume"));
    assert!(loft_with(&[&a, &b], options).is_err());
    let thin = sf_kernel::loft(&[&a, &ring(5.0, 0.001)], true, true).unwrap();
    assert!(near(volume(&thin), PI * 25.0 * 0.001), "{}", volume(&thin));
}

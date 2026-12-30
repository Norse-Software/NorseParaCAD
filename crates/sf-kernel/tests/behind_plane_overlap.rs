#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What lies behind a plane when the shape is several bodies and some of them overlap (a screw in
//! its tapped hole). Each body must come out as if it were cut alone. The volumes are worked out
//! here: a block 40 x 40 x 14 with a hole 5 across straight through, and a cylinder 6 across and
//! 20 long standing in it; cut in half through the middle.

use sf_kernel::{BoolOp, Shape, behind_plane, boolean, box_shape, compound, cylinder};

const PI: f64 = std::f64::consts::PI;

fn block() -> Shape {
    let b = box_shape(40.0, 40.0, 14.0, [0.0; 3], false).unwrap();
    let h = cylinder(2.5, 20.0, [20.0, 20.0, -3.0], [0.0, 0.0, 1.0]).unwrap();
    boolean(&b, &h, BoolOp::Cut).unwrap()
}

fn screw() -> Shape {
    cylinder(3.0, 20.0, [20.0, 20.0, -2.0], [0.0, 0.0, 1.0]).unwrap()
}

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

#[test]
fn overlapping_bodies_are_each_cut_as_if_alone() {
    sf_kernel::init();
    let both = compound(&[&block(), &screw()]);
    let half_block = (40.0 * 40.0 - PI * 6.25) * 14.0 / 2.0;
    let half_screw = PI * 9.0 * 20.0 / 2.0;
    // through the middle, the kept side is the one the normal points away from
    let cut = behind_plane(&both, [20.0, 20.0, 0.0], [0.0, -1.0, 0.0], 200.0).unwrap();
    assert!(
        (volume(&cut) - half_block - half_screw).abs() < 1e-3,
        "{} is not {half_block} + {half_screw}",
        volume(&cut)
    );
    assert_eq!(cut.solids().unwrap().len(), 2);
    // a plane beside the screw: the slice of the block behind it, 12 deep, and no screw
    let cut = behind_plane(&both, [20.0, 28.0, 0.0], [0.0, -1.0, 0.0], 200.0).unwrap();
    assert!(
        (volume(&cut) - 40.0 * 12.0 * 14.0).abs() < 1e-3,
        "{}",
        volume(&cut)
    );
}

#[test]
fn a_plane_that_leaves_nothing_of_several_bodies_is_an_error_as_for_one() {
    sf_kernel::init();
    let both = compound(&[&block(), &screw()]);
    for s in [&both, &block()] {
        let r = behind_plane(s, [0.0, 50.0, 0.0], [0.0, -1.0, 0.0], 200.0);
        let left = r.map(|s| s.solids().unwrap().len()).unwrap_or(0);
        assert_eq!(left, 0);
    }
}

#[test]
fn a_body_that_cannot_be_followed_is_never_said_to_be_away() {
    sf_kernel::init();
    let up = [0.0, 0.0, 1.0];
    // the block stands on z = 0: it reaches behind z = 5 and not behind its own underside
    assert!(sf_kernel::reaches_behind(&block(), [0.0, 0.0, 5.0], up));
    assert!(!sf_kernel::reaches_behind(&block(), [0.0; 3], up));
    // nothing to look at is no proof that nothing is there
    assert!(sf_kernel::reaches_behind(&Shape::null(), [0.0; 3], up));
}

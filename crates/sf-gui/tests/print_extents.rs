#![allow(clippy::unwrap_used, clippy::expect_used)]
//! When the view is framed again: only when what is drawn reaches out of the box it was framed
//! on (more than 0.001 mm), never for a body that stays inside it or a box that shrinks.

use sf_gui::printview::outgrown;

const BOX: Option<([f64; 3], [f64; 3])> = Some(([0.0, 0.0, 0.0], [10.0, 20.0, 30.0]));

#[test]
fn only_a_box_that_reaches_out_of_the_old_one_is_outgrown() {
    // the same, inside, smaller: nothing to do
    assert!(!outgrown(BOX, BOX));
    assert!(!outgrown(BOX, Some(([1.0, 1.0, 0.0], [9.0, 19.0, 29.0]))));
    // a hair over (rounding) is not a change
    assert!(!outgrown(
        BOX,
        Some(([-1e-4, 0.0, 0.0], [10.0, 20.0, 30.0 + 1e-4]))
    ));
    // 0.5 mm over the top, or 0.5 under the front, or moved sideways
    assert!(outgrown(BOX, Some(([0.0, 0.0, 0.0], [10.0, 20.0, 30.5]))));
    assert!(outgrown(BOX, Some(([0.0, -0.5, 0.0], [10.0, 20.0, 30.0]))));
    assert!(outgrown(BOX, Some(([5.0, 0.0, 0.0], [15.0, 20.0, 30.0]))));
    // no earlier box: the first fit frames it
    assert!(!outgrown(None, BOX));
    assert!(!outgrown(BOX, None));
}

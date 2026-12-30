#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What making a skin on a body costs (perf track D): `BrepFrame::new`, `restore` and
//! `replace_shape` at about 131k triangles on a box and on a box with a hole. The kernel is asked
//! face by face, many places per call; before, every point cost a projection onto its face
//! (about 1 s for the box, 2.5 s to restore the holed box). Prints the numbers; in a release
//! build checks the budgets (generous: they catch the per-point projection coming back, not the
//! noise of a shared machine).
//!
//! Run: `cargo test --release -p sf-sculpt-brep --test frame_budget -- --ignored --nocapture`.

mod common;

use common::*;
use sf_kernel::{BoolOp, Shape};
use sf_sculpt_brep::BrepFrame;
use std::time::Instant;

/// Milliseconds: (new, restore, replace_shape) for the box, and restore for the holed box.
const BOX_MS: (f64, f64, f64) = (250.0, 150.0, 150.0);
const HOLED_RESTORE_MS: f64 = 400.0;

fn the_box(x: f64) -> Shape {
    sf_kernel::box_shape(x, 80.0, 60.0, [0.0; 3], false).unwrap()
}

fn best(runs: usize, mut f: impl FnMut()) -> f64 {
    (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
#[ignore = "a measurement with time budgets: run with --release -- --ignored --nocapture"]
fn a_skin_on_a_body_is_made_without_a_projection_per_point() {
    init();
    let (block, longer) = (the_box(100.0), the_box(120.0));
    let mut frame = BrepFrame::new(block.clone(), 1.514).unwrap();
    let tris = frame.skin().triangles.len();
    let new = best(3, || {
        frame = BrepFrame::new(block.clone(), 1.514).unwrap();
    });
    let binding = frame.to_binding("b", 1);
    let restore = best(3, || {
        BrepFrame::restore(&binding, block.clone()).unwrap();
    });
    let mut k = 0;
    let replace = best(4, || {
        k += 1;
        let s = if k % 2 == 1 { &longer } else { &block };
        frame.replace_shape(s.clone()).unwrap();
    });
    let hole = sf_kernel::cylinder(15.0, 80.0, [50.0, 40.0, -10.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::boolean(&block, &hole, BoolOp::Cut).unwrap();
    let plate = BrepFrame::new(holed.clone(), 1.6).unwrap();
    let plate_tris = plate.skin().triangles.len();
    let binding = plate.to_binding("b", 1);
    let holed_restore = best(2, || {
        BrepFrame::restore(&binding, holed.clone()).unwrap();
    });
    println!(
        "box, {tris} triangles: new {new:.1} ms, restore {restore:.1} ms, replace_shape {replace:.1} ms; holed box, {plate_tris} triangles: restore {holed_restore:.1} ms"
    );
    if !cfg!(debug_assertions) {
        assert!(new <= BOX_MS.0, "new {new:.1} ms");
        assert!(restore <= BOX_MS.1, "restore {restore:.1} ms");
        assert!(replace <= BOX_MS.2, "replace_shape {replace:.1} ms");
        assert!(
            holed_restore <= HOLED_RESTORE_MS,
            "holed restore {holed_restore:.1} ms"
        );
    }
}

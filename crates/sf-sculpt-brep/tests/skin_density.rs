#![allow(clippy::unwrap_used, clippy::expect_used)]
//! BUG-57: a sculpted box that got a large round extrude froze the program while the sculpt was
//! made anew over the changed body. The skin of a round face had about eight times the triangles
//! an even mesh of its edge length needs (the kernel's long, thin triangles across a disc and
//! along a cylinder were cut into four as thin ones, round after round), so the new skin took
//! seconds and was several hundred thousand triangles. Now: no more than four times an even
//! mesh on a round body (3.4 measured; the triangles of a box are still cut into four as before,
//! so the skins of boxes stay as they were), worked out here from the area in closed form
//! (sqrt 3 / 4 e^2 a triangle), and the tester's case is skinned again within a time bound.

mod common;

use common::rig::Rig;
use serde_json::json;
use sf_sculpt_brep::BrepFrame;
use std::f64::consts::PI;
use std::time::{Duration, Instant};

/// Triangles of an even mesh of edge `e` over `area`.
fn even(area: f64, e: f64) -> f64 {
    area / (3f64.sqrt() / 4.0 * e * e)
}

#[test]
fn a_skin_on_a_round_body_has_at_most_four_times_the_triangles_of_an_even_mesh() {
    common::init();
    let (r, h, e) = (100.0, 80.0, 110.0 / 24.0);
    let cylinder = sf_kernel::cylinder(r, h, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let f = BrepFrame::new(cylinder, e).unwrap();
    let area = 2.0 * PI * r * h + 2.0 * PI * r * r;
    let tris = f.skin().triangles.len() as f64;
    assert!(
        tris < 4.0 * even(area, e),
        "{tris} triangles, an even mesh {:.0}",
        even(area, e)
    );
    // and every edge is still within the resolution
    let pts = f.skin().bare(&f);
    let longest = f
        .skin()
        .triangles
        .iter()
        .flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3])))
        .map(|(a, b)| {
            let (a, b) = (pts[a as usize], pts[b as usize]);
            (0..3).map(|d| (a[d] - b[d]).powi(2)).sum::<f64>().sqrt()
        })
        .fold(0.0, f64::max);
    assert!(longest <= e * (1.0 + 1e-9), "{longest} > {e}");
}

#[test]
fn a_skin_on_a_box_and_on_a_plate_with_a_hole_stays_near_an_even_mesh() {
    common::init();
    let e = 4.0;
    let block = sf_kernel::box_shape(110.0, 90.0, 80.0, [0.0; 3], true).unwrap();
    let f = BrepFrame::new(block, e).unwrap();
    let area = 2.0 * (110.0 * 90.0 + 110.0 * 80.0 + 90.0 * 80.0);
    let tris = f.skin().triangles.len() as f64;
    assert!(tris < 3.0 * even(area, e), "box: {tris}");
    // a plate 120 x 120 x 10 with a hole of radius 40 through it
    let plate = sf_kernel::box_shape(120.0, 120.0, 10.0, [0.0; 3], true).unwrap();
    let hole = sf_kernel::cylinder(40.0, 30.0, [0.0, 0.0, -15.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::boolean(&plate, &hole, sf_kernel::BoolOp::Cut).unwrap();
    let f = BrepFrame::new(holed, e).unwrap();
    let area =
        2.0 * (120.0 * 120.0 - PI * 40.0 * 40.0) + 4.0 * 120.0 * 10.0 + 2.0 * PI * 40.0 * 10.0;
    let tris = f.skin().triangles.len() as f64;
    // the edge of the hole keeps the kernel's finer points (about 4.4 times an even mesh here),
    // so the bound is five times
    assert!(tris < 5.0 * even(area, e), "plate with a hole: {tris}");
}

/// The tester's case: a box 110 x 90 x 80 with a sculpt, then a circle of radius 100 round it
/// extruded 80 and joined (the box is inside the new cylinder).
#[test]
fn the_testers_box_with_a_large_round_extrude_is_skinned_again_in_bounded_time_and_size() {
    let mut rig = Rig::empty();
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-55, -45], "corner2": [55, 45]}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 80}),
    );
    rig.ok(
        "sculpt.create",
        json!({"name": "Sculpt1", "frame": {"kind": "body"}, "resolution": 24}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [55, 0, 40], "radius": 20, "depth": 5}),
    );
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 100}),
    );
    let t = Instant::now();
    let v = rig.call(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 80}),
    );
    let took = t.elapsed();
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(
        v["warnings"].to_string().contains("made anew"),
        "the sculpt was not made anew: {v}"
    );
    // generous for a build that is not optimised on a shared machine (it took 1.1 s here before
    // the fix and about 0.4 s after; what this catches is a skin that runs away)
    assert!(took < Duration::from_secs(20), "{took:?}");
    let m = rig.ok("sculpt.mesh", json!({}));
    let tris = m["triangles"].as_f64().unwrap();
    let area = 2.0 * PI * 100.0 * 80.0 + 2.0 * PI * 100.0 * 100.0;
    // the skin keeps the edge it had: the box's 110 mm over 24 cells
    let e = 110.0 / 24.0;
    assert!(
        tris < 4.0 * even(area, e),
        "{tris} triangles, an even mesh {:.0}",
        even(area, e)
    );
}

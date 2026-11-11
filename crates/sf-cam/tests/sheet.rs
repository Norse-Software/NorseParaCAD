#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Recognising and flattening flat parts, on shapes whose every size is known by hand.

use std::f64::consts::PI;

use sf_cam::{
    detect_cut_face, flatten, opposite_face, place, placed_bbox, plane_of, thickness_between,
    wire_bbox,
};
use sf_kernel::{BoolOp, Shape, boolean, box_shape, cone, cylinder, rotate, sphere, translate};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn slab(w: f64, d: f64, t: f64) -> Shape {
    sf_kernel::init();
    box_shape(w, d, t, [0.0; 3], false).unwrap()
}

fn drill(body: &Shape, x: f64, y: f64, r: f64) -> Shape {
    let hole = cylinder(r, 100.0, [x, y, -50.0], [0.0, 0.0, 1.0]).unwrap();
    boolean(body, &hole, BoolOp::Cut).unwrap()
}

#[test]
fn a_plate_is_a_sheet_cut_from_its_top_and_the_thickness_is_the_gap_between_its_faces() {
    let plate = slab(100.0, 60.0, 6.0);
    let d = detect_cut_face(&plate);
    assert!(d.ok, "{}", d.reason);
    assert!(near(d.thickness, 6.0));
    // of the two faces of a sheet the one that looks up is taken, so a part reads as modelled
    assert!(near(d.normal[2], 1.0), "{:?}", d.normal);
    assert!(near(d.face.as_ref().unwrap().centre().unwrap()[2], 6.0));
    assert!(near(d.opposite.as_ref().unwrap().centre().unwrap()[2], 0.0));
    // turned over in space it is the same sheet, read from whichever face now looks most up
    let turned = rotate(&plate, [0.0; 3], [1.0, 0.0, 0.0], 90.0).unwrap();
    let t = detect_cut_face(&turned);
    assert!(t.ok && near(t.thickness, 6.0), "{}", t.reason);
}

#[test]
fn the_other_side_of_the_sheet_and_the_gap_to_it() {
    let plate = slab(100.0, 60.0, 6.0);
    let top = detect_cut_face(&plate).face.unwrap();
    let under = opposite_face(&plate, &top).unwrap();
    assert!(near(under.centre().unwrap()[2], 0.0));
    assert!(near(thickness_between(&top, Some(&under)), 6.0));
    assert_eq!(thickness_between(&top, None), 0.0);
    // a face with nothing behind it: the side of a cube has the other side, a sphere has no flat faces
    let ball = sphere(5.0, [0.0; 3]).unwrap();
    let face = ball.faces().unwrap().remove(0);
    assert!(plane_of(&face).is_none());
    assert!(opposite_face(&ball, &face).is_none());
    assert_eq!(thickness_between(&face, Some(&top)), 0.0);
}

#[test]
fn what_cannot_be_cut_flat_says_why() {
    sf_kernel::init();
    let ball = sphere(5.0, [0.0; 3]).unwrap();
    let d = detect_cut_face(&ball);
    assert!(!d.ok);
    assert_eq!(
        d.reason,
        "this part has no flat faces at all, so it was not cut from sheet"
    );
    let rod = cylinder(5.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    // a rod has two flat ends that look opposite ways: it is as thick as it is long
    assert!(detect_cut_face(&rod).ok);
    // a plate with a boss standing proud of it
    let boss = cylinder(5.0, 8.0, [50.0, 30.0, 6.0], [0.0, 0.0, 1.0]).unwrap();
    let proud = boolean(&slab(100.0, 60.0, 6.0), &boss, BoolOp::Join).unwrap();
    let d = detect_cut_face(&proud);
    assert!(!d.ok);
    assert!(
        d.reason.contains("something stands proud of the sheet"),
        "{}",
        d.reason
    );
    assert!(d.reason.starts_with(
        "this part is 14.00 mm thick overall but its sheet faces are only 6.00 mm apart"
    ));
    assert!(
        d.face.is_some(),
        "the face it would have been is still named"
    );
    // a cone has one flat face on each end but they do not look opposite ways of a sheet: they do
    let k = cone(10.0, 4.0, 15.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    assert!(detect_cut_face(&k).ok);
    // a part with no body
    assert_eq!(
        detect_cut_face(&Shape::null()).reason,
        "there is no body to read"
    );
}

#[test]
fn a_plate_with_holes_is_flattened_to_an_outline_and_holes_centred_on_the_outline() {
    let mut plate = slab(100.0, 60.0, 6.0);
    plate = drill(&plate, 30.0, 30.0, 4.0);
    plate = drill(&plate, 80.0, 20.0, 6.0);
    let d = detect_cut_face(&plate);
    let p = flatten(d.face.as_ref().unwrap(), d.thickness).unwrap();
    assert!(near(p.width, 100.0) && near(p.height, 60.0) && near(p.thickness, 6.0));
    assert_eq!(p.loops.len(), 3);
    // the outline first, then the holes, biggest first
    assert_eq!(p.loops[0].key, "outer");
    assert!(p.loops[0].outer && p.loops[0].label() == "Outline");
    assert!(near(p.loops[0].area, 6000.0));
    assert_eq!(p.loops[0].default_side(), "outside");
    // the middle of the outline is the origin; a hole at (80, 20) is at (30, -10) from it
    assert_eq!(p.loops[1].key, "hole@30.00,-10.00");
    assert!(near(p.loops[1].area, PI * 36.0) && near(p.loops[1].width, 12.0));
    assert_eq!(p.loops[1].label(), "Hole 12.0 mm");
    assert_eq!(p.loops[1].default_side(), "inside");
    assert_eq!(p.loops[2].key, "hole@-20.00,0.00");
    assert!(near(p.loops[2].area, PI * 16.0));
    assert!(p.loop_named("hole@-20.00,0.00").is_some() && p.loop_named("nowhere").is_none());
    assert_eq!(p.holes().len(), 2);
    let (x0, y0, x1, y1) = p.loops[0].bbox;
    assert!(near(x0, -50.0) && near(x1, 50.0) && near(y0, -30.0) && near(y1, 30.0));
}

#[test]
fn a_slot_is_an_opening_and_not_a_hole() {
    let mut plate = slab(100.0, 60.0, 6.0);
    let slot = box_shape(40.0, 8.0, 50.0, [30.0, 26.0, -20.0], false).unwrap();
    plate = boolean(&plate, &slot, BoolOp::Cut).unwrap();
    let p = flatten(&detect_cut_face(&plate).face.unwrap(), 6.0).unwrap();
    assert_eq!(p.loops[1].label(), "Opening 40.0 x 8.0 mm");
    assert!(
        (p.loops[1].width - 8.0).abs() < 1e-4,
        "the narrower side: {}",
        p.loops[1].width
    );
}

#[test]
fn a_part_is_put_on_the_sheet_by_turning_and_moving_its_middle() {
    let plate = slab(100.0, 60.0, 6.0);
    let p = flatten(&detect_cut_face(&plate).face.unwrap(), 6.0).unwrap();
    let (x0, y0, x1, y1) = placed_bbox(&p, [0.0, 0.0], 90.0, false);
    assert!(
        near(x0, -30.0) && near(x1, 30.0) && near(y0, -50.0) && near(y1, 50.0),
        "{x0} {y0} {x1} {y1}"
    );
    let (x0, y0, x1, y1) = placed_bbox(&p, [200.0, 100.0], 0.0, false);
    assert!(near(x0, 150.0) && near(x1, 250.0) && near(y0, 70.0) && near(y1, 130.0));
    // 360 degrees is no turn, and a tiny one is none
    let (x0, _, x1, _) = placed_bbox(&p, [0.0, 0.0], 360.0, false);
    assert!(near(x0, -50.0) && near(x1, 50.0));
    // mirrored it is the other way round: a hole at the left of the middle is at the right
    let holed = drill(&plate, 30.0, 30.0, 4.0);
    let q = flatten(&detect_cut_face(&holed).face.unwrap(), 6.0).unwrap();
    let hole = &q.loops[1].wire;
    let at = |mirror: bool, rotation: f64| {
        let w = place(hole, [0.0, 0.0], rotation, mirror).unwrap();
        let b = wire_bbox(&w);
        ((b.0 + b.2) * 0.5, (b.1 + b.3) * 0.5)
    };
    let (x, y) = at(false, 0.0);
    assert!(near(x, -20.0) && near(y, 0.0));
    let (x, y) = at(true, 0.0);
    assert!(near(x, 20.0) && near(y, 0.0), "{x} {y}");
    // mirrored and then turned a quarter: the mirrored hole at (20, 0) goes to (0, 20)
    let (x, y) = at(true, 90.0);
    assert!(near(x, 0.0) && near(y, 20.0), "{x} {y}");
    let _ = translate;
}

#[test]
fn a_loop_left_of_a_plate_turned_in_space_comes_out_the_same_size() {
    let holed = drill(&slab(100.0, 60.0, 6.0), 30.0, 30.0, 4.0);
    let moved = translate(
        &rotate(&holed, [0.0; 3], [0.0, 1.0, 0.0], 33.0).unwrap(),
        [5.0, -7.0, 20.0],
    )
    .unwrap();
    let a = flatten(&detect_cut_face(&holed).face.unwrap(), 6.0).unwrap();
    let b = flatten(&detect_cut_face(&moved).face.unwrap(), 6.0).unwrap();
    assert_eq!(a.loops.len(), b.loops.len());
    assert!(near(a.width, b.width) && near(a.height, b.height));
    assert!(near(a.loops[1].area, b.loops[1].area));
}

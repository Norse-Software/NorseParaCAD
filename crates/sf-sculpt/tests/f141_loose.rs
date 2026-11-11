//! F14.1: loose anchors. A frame change that removes the place of an anchor must not panic and
//! must not carry the offset along; the loose offsets can be listed, re-attached or deleted.

use sf_sculpt::{
    BoxFace, BoxFrame, Brush, CylinderFace, CylinderFrame, Layer, Skin, StretchMode, evaluate,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn max_z(points: &[[f64; 3]]) -> f64 {
    points.iter().map(|p| p[2]).fold(f64::MIN, f64::max)
}

fn cap_bump(skin: &Skin, frame: &CylinderFrame, at: [f64; 3], radius: f64) -> Layer {
    let mut l = Layer::new("cap", StretchMode::AbsoluteDepth);
    l.stroke(
        skin,
        frame,
        Brush {
            centre: at,
            radius,
            depth: 2.0,
        },
    );
    l
}

#[test]
fn a_removed_box_face_makes_its_anchors_loose_and_evaluation_skips_them() {
    let skin = Skin::on_box(8);
    let full = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("top", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &full,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 6.0,
            depth: 3.0,
        },
    );
    // the grid is 5 mm: the centre and its four neighbours are inside 6 mm, the diagonal
    // neighbours (7.07 mm) are not
    assert_eq!(layer.offset_count(), 5);
    assert!(close(
        max_z(&evaluate(&skin, &full, std::slice::from_ref(&layer))),
        13.0
    ));
    let open = full.without_face(BoxFace::MaxZ);
    // before anything is marked, evaluation already skips what has no place
    let pts = evaluate(&skin, &open, std::slice::from_ref(&layer));
    assert!(close(max_z(&pts), 10.0));
    assert!(layer.loose_anchors().is_empty());
    assert_eq!(layer.update_loose(&skin, &open), 5);
    assert_eq!(layer.loose_anchors().len(), 5);
    assert!(layer.is_loose([4, 4, 8]));
    assert!(close(
        max_z(&evaluate(&skin, &open, std::slice::from_ref(&layer))),
        10.0
    ));
    // the face comes back: the offsets are attached again
    assert_eq!(layer.update_loose(&skin, &full), 0);
    assert!(close(max_z(&evaluate(&skin, &full, &[layer])), 13.0));
}

#[test]
fn anchors_on_the_edge_of_a_removed_face_stay_while_another_face_is_there() {
    let skin = Skin::on_box(8);
    let full = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("edge", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &full,
        Brush {
            centre: [20.0, 0.0, 10.0],
            radius: 3.0,
            depth: 2.0,
        },
    );
    let open = full.without_face(BoxFace::MaxZ);
    layer.update_loose(&skin, &open);
    // the edge between the top and the front: the front face is still there
    assert!(!layer.is_loose([4, 0, 8]));
    // the top-only neighbour is not (the front is a different face from the top)
    assert!(!skin.exists(&open, [4, 1, 8]));
}

#[test]
fn a_cylinder_that_loses_its_top_cap_has_its_cap_offsets_loose() {
    let (r, h) = (10.0, 20.0);
    let frame = CylinderFrame::new(r, h);
    let skin = Skin::on_frame(&frame, 8);
    // centre of the cap, radius 4: the rings are 1.25 mm apart, so the centre and rings 1..=3
    let mut layer = cap_bump(&skin, &frame, [0.0, 0.0, h], 4.0);
    assert_eq!(layer.offset_count(), 1 + 3 * 32);
    let open = frame.without_face(CylinderFace::Top);
    assert_eq!(layer.update_loose(&skin, &open), 1 + 3 * 32);
    let pts = evaluate(&skin, &open, std::slice::from_ref(&layer));
    assert!(close(max_z(&pts), h));
    // delete them: nothing is left, and nothing else changed
    assert_eq!(layer.delete_loose(), 1 + 3 * 32);
    assert!(layer.is_empty());
    assert!(layer.loose_anchors().is_empty());
}

#[test]
fn a_loose_offset_can_be_moved_to_the_nearest_anchor_that_exists() {
    let (r, h) = (10.0, 20.0);
    let frame = CylinderFrame::new(r, h);
    let skin = Skin::on_frame(&frame, 8);
    // a bump on the cap at (5, 0, 20): that is ring 4 of 8 at turn 0, anchor [0, 8, 4]
    let mut layer = cap_bump(&skin, &frame, [5.0, 0.0, h], 2.0);
    let before = layer.offset_count();
    let open = frame.without_face(CylinderFace::Top);
    layer.update_loose(&skin, &open);
    assert_eq!(layer.loose_anchors().len(), before);
    // the nearest anchor that exists is the rim point (10, 0, 20), 5 mm away (the next side
    // ring is at 5.59 mm, the other rim points further round)
    let moved = layer.reattach([0, 8, 4], &skin, &open);
    assert_eq!(moved, Some([0, 8, 8]));
    assert_eq!(layer.loose_anchors().len(), before - 1);
    assert!(!layer.is_loose([0, 8, 8]));
    // the 2 mm push of the world vector (0, 0, 2) is now on the rim point
    let pts = evaluate(&skin, &open, std::slice::from_ref(&layer));
    let rim = skin.number_of([0, 8, 8]).unwrap() as usize;
    assert!(close(pts[rim][2], h + 2.0) && close(pts[rim][0], r));
    // an anchor that is not loose cannot be re-attached
    assert_eq!(layer.reattach([0, 8, 8], &skin, &open), None);
    // the rest follow in one call
    let n = layer.reattach_all(&skin, &open);
    assert_eq!(n, before - 1);
    assert!(layer.loose_anchors().is_empty());
    // everything now sits on anchors that exist: the cap's lost shape is carried by the wall
    assert!(layer.offset_count() < before);
}

#[test]
fn reattached_offsets_add_up_on_the_target() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = cap_bump(&skin, &frame, [5.0, 0.0, 20.0], 2.0);
    // a second push on the rim point itself
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [10.0, 0.0, 20.0],
            radius: 1.0,
            depth: 1.0,
        },
    );
    let open = frame.without_face(CylinderFace::Top);
    layer.update_loose(&skin, &open);
    // the rim point exists (the side is there) so its own push stays; the cap one joins it:
    // 1 mm along the rim bisector (1, 0, 1) / sqrt 2 plus 2 mm straight up
    let rim = skin.number_of([0, 8, 8]).unwrap() as usize;
    layer.reattach([0, 8, 4], &skin, &open);
    let pts = evaluate(&skin, &open, &[layer]);
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(close(pts[rim][0], 10.0 + h) && close(pts[rim][2], 20.0 + h + 2.0));
}

#[test]
fn a_collapsed_frame_makes_everything_loose_without_panic() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 4);
    let mut layer = cap_bump(&skin, &frame, [10.0, 0.0, 10.0], 5.0);
    let flat = CylinderFrame::new(10.0, 0.0);
    let pts = evaluate(&skin, &flat, std::slice::from_ref(&layer));
    assert_eq!(pts.len(), skin.len());
    assert!(pts.iter().all(|p| p[2] == 0.0));
    let n = layer.offset_count();
    assert_eq!(layer.update_loose(&skin, &flat), n);
    // nothing exists to re-attach to
    assert_eq!(layer.reattach_all(&skin, &flat), 0);
    assert_eq!(layer.delete_loose(), n);
}

#[test]
fn strokes_do_not_land_on_places_that_have_gone() {
    let frame = CylinderFrame::new(10.0, 20.0).without_face(CylinderFace::Top);
    let skin = Skin::on_frame(&frame, 8);
    let layer = cap_bump(&skin, &frame, [0.0, 0.0, 20.0], 4.0);
    // the centre and the cap rings are gone; only rim points within 4 mm get a push, and the
    // nearest rim point is 10 mm away
    assert!(layer.is_empty());
    assert_eq!(layer.strokes().len(), 1);
}

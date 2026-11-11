//! F14.1: tests added after the mutation round (each one catches a fault that the first set
//! let through).

#![allow(clippy::unwrap_used)] // helpers in a test file

use sf_sculpt::frame::{from_local, to_local};
use sf_sculpt::{
    BoxFace, BoxFrame, Brush, CylinderFace, CylinderFrame, Document, Frame, FrameKind, FrameSpec,
    Layer, Region, Skin, StretchMode, evaluate, remesh,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// A plane-like frame whose two tangents are not perpendicular: the second one leans over the
/// first. Only the local-terms conversion is used on it.
struct Skew;

impl Frame for Skew {
    fn kind(&self) -> FrameKind {
        FrameKind::Box
    }
    fn at(&self, p: [f64; 3]) -> [f64; 3] {
        p
    }
    fn normal_at(&self, _p: [f64; 3]) -> [f64; 3] {
        [0.0, 0.0, 1.0]
    }
    fn raw_tangents(&self, _p: [f64; 3]) -> [[f64; 3]; 2] {
        [[2.0, 0.0, 0.0], [1.0, 3.0, 0.0]]
    }
    fn param_of(&self, p: [f64; 3]) -> [f64; 3] {
        p
    }
    fn scales(&self) -> [f64; 3] {
        [1.0; 3]
    }
    fn exists_at(&self, _p: [f64; 3]) -> bool {
        true
    }
}

#[test]
fn local_terms_are_exact_also_for_tangents_that_are_not_perpendicular() {
    let world = [5.0, 6.0, 0.5];
    let (depth, tan) = to_local(&Skew, [0.0; 3], world);
    // 5 = 2 a + 1 b and 6 = 3 b: b = 2, a = 1.5
    assert!(close(depth, 0.5));
    assert!(close(tan[0], 1.5) && close(tan[1], 2.0));
    let back = from_local(&Skew, [0.0; 3], depth, tan);
    for k in 0..3 {
        assert!(close(back[k], world[k]));
    }
}

#[test]
fn the_bottom_rim_leans_down_and_out() {
    let cyl = CylinderFrame::new(10.0, 20.0);
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let n = cyl.normal_at([0.0, 0.0, 1.0]);
    assert!(close(n[0], s) && close(n[1], 0.0) && close(n[2], -s));
}

#[test]
fn a_drag_falls_off_like_the_brush_away_from_the_centre() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = Layer::new("drag", StretchMode::Free);
    layer.drag(
        &skin,
        &frame,
        Brush {
            centre: [10.0, 0.0, 10.0],
            radius: 4.0,
            depth: 0.0,
        },
        [0.0, 0.0, 2.0],
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    // the next anchor up is 2.5 mm away: 2 mm times (1 - (2.5 / 4)^2)^2
    let up = skin.number_of([0, 5, 8]).unwrap() as usize;
    let w = (1.0f64 - (2.5f64 / 4.0).powi(2)).powi(2);
    assert!(close(pts[up][2], 12.5 + 2.0 * w));
}

#[test]
fn a_baked_area_keeps_its_shape_after_the_mode_is_switched_and_the_frame_changes() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    layer.rebake(&skin, &frame, &Region::All);
    layer.set_mode(StretchMode::Proportional, &skin, &frame);
    // proportional now: a taller box makes the bump taller, and a retarget over the baked
    // area changes nothing (the baked values follow the new mode too)
    let tall = BoxFrame::new(40.0, 40.0, 20.0);
    let before = evaluate(&skin, &tall, std::slice::from_ref(&layer));
    layer.retarget(&skin, &tall, &Region::All);
    let after = evaluate(&skin, &tall, &[layer]);
    for (a, b) in before.iter().zip(&after) {
        for k in 0..3 {
            assert!(close(a[k], b[k]));
        }
    }
}

fn top_bump(skin: &Skin, frame: &BoxFrame) -> Layer {
    let mut layer = Layer::new("top", StretchMode::AbsoluteDepth);
    layer.stroke(
        skin,
        frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 6.0,
            depth: 3.0,
        },
    );
    layer
}

#[test]
fn a_loose_offset_stays_skipped_until_the_marks_are_updated() {
    let skin = Skin::on_box(8);
    let full = BoxFrame::new(40.0, 40.0, 10.0);
    let open = full.without_face(BoxFace::MaxZ);
    let mut layer = top_bump(&skin, &full);
    layer.update_loose(&skin, &open);
    // the face is back, but nobody has said so: the offsets are still loose and skipped
    let pts = evaluate(&skin, &full, std::slice::from_ref(&layer));
    let top = pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!(close(top, 10.0));
    layer.update_loose(&skin, &full);
    let pts = evaluate(&skin, &full, &[layer]);
    assert!(close(
        pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max),
        13.0
    ));
}

#[test]
fn a_reattached_offset_is_a_hand_edit_that_a_retarget_keeps() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = Layer::new("cap", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [5.0, 0.0, 20.0],
            radius: 2.0,
            depth: 2.0,
        },
    );
    let open = frame.without_face(CylinderFace::Top);
    layer.update_loose(&skin, &open);
    layer.reattach([0, 8, 4], &skin, &open);
    layer.delete_loose();
    layer.retarget(&skin, &open, &Region::All);
    let pts = evaluate(&skin, &open, &[layer]);
    let rim = skin.number_of([0, 8, 8]).unwrap() as usize;
    assert!(close(pts[rim][2], 22.0));
}

#[test]
fn deleting_a_loose_offset_leaves_nothing_to_come_back_from_a_retarget() {
    let skin = Skin::on_box(8);
    let full = BoxFrame::new(40.0, 40.0, 10.0);
    let open = full.without_face(BoxFace::MaxZ);
    let mut layer = Layer::new("hand", StretchMode::AbsoluteDepth);
    layer.add_local([4, 4, 8], &skin, &full, 1.0, [0.0, 0.0]);
    layer.update_loose(&skin, &open);
    assert_eq!(layer.delete_loose(), 1);
    // the face returns; replaying must not bring the deleted push back
    layer.retarget(&skin, &full, &Region::All);
    assert!(layer.is_empty());
}

#[test]
fn a_remesh_drops_loose_offsets() {
    let skin = Skin::on_box(8);
    let full = BoxFrame::new(40.0, 40.0, 10.0);
    let open = full.without_face(BoxFace::MaxZ);
    let mut layer = top_bump(&skin, &full);
    layer.update_loose(&skin, &open);
    // the offsets are marked loose while the frame is whole again: they must not be carried
    let (_, layers) = remesh(&skin, &full, &[layer], 16);
    assert!(layers[0].is_empty());
}

#[test]
fn the_json_of_equal_sculpts_is_the_same_text() {
    let make = || {
        let frame = BoxFrame::new(40.0, 40.0, 10.0);
        let mut d = Document::new(FrameSpec::Box(frame), 10);
        let skin = d.skin();
        d.layers.push(top_bump(&skin, &frame));
        d.layers[0].stroke(
            &skin,
            &frame,
            Brush {
                centre: [5.0, 5.0, 10.0],
                radius: 8.0,
                depth: 1.0,
            },
        );
        d.to_json().unwrap()
    };
    // each hash map has its own random order: only sorted output makes the texts equal
    let first = make();
    for _ in 0..5 {
        assert_eq!(make(), first);
    }
}

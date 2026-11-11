//! F14.1: remesh. A finer skin takes the layers over by position; the shape stays the same
//! within the tolerance of the coarse resolution.

use sf_sculpt::{
    BoxFrame, Brush, CylinderFrame, Layer, Region, Skin, SphereFrame, StretchMode, evaluate,
    remesh, volume,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_finer_box_skin_lies_on_the_surface_of_the_coarse_one() {
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &old,
        &frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    let old_pts = evaluate(&old, &frame, std::slice::from_ref(&layer));
    let (new, layers) = remesh(&old, &frame, &[layer], 16);
    assert_eq!(new.n, 16);
    let new_pts = evaluate(&new, &frame, &layers);
    let oz = |x: u32, y: u32| old_pts[old.number_of([x, y, 8]).unwrap() as usize][2];
    // every anchor of the finer top face: a coarse anchor keeps its height; the mid-point of a
    // coarse edge has the mean of the two ends; the middle of a coarse cell lies on the
    // diagonal from (i, j) to (i + 1, j + 1) of the coarse triangulation
    for x in 0..=16u32 {
        for y in 0..=16u32 {
            let want = match (x % 2, y % 2) {
                (0, 0) => oz(x / 2, y / 2),
                (1, 0) => (oz(x / 2, y / 2) + oz(x / 2 + 1, y / 2)) / 2.0,
                (0, 1) => (oz(x / 2, y / 2) + oz(x / 2, y / 2 + 1)) / 2.0,
                _ => (oz(x / 2, y / 2) + oz(x / 2 + 1, y / 2 + 1)) / 2.0,
            };
            let got = new_pts[new.number_of([x, y, 16]).unwrap() as usize][2];
            assert!(close(got, want), "({x}, {y}): {got} against {want}");
        }
    }
    // the volume is nearly the same, and above the box because of the bump
    let (vo, vn) = (
        volume(&old_pts, &old.triangles),
        volume(&new_pts, &new.triangles),
    );
    assert!(vn > 40.0 * 40.0 * 10.0);
    assert!((vo - vn).abs() / vo < 0.01);
    // layer settings are carried
    assert_eq!(layers[0].name, "bump");
    assert_eq!(layers[0].strokes().len(), 1);
}

#[test]
fn a_finer_sphere_keeps_the_pole_bump_and_the_untouched_part() {
    let frame = SphereFrame::new(10.0);
    let old = Skin::on_frame(&frame, 4);
    let mut layer = Layer::new("pole", StretchMode::AbsoluteDepth);
    layer.stroke(
        &old,
        &frame,
        Brush {
            centre: [0.0, 0.0, 10.0],
            radius: 5.0,
            depth: 2.0,
        },
    );
    let old_pts = evaluate(&old, &frame, std::slice::from_ref(&layer));
    let (new, layers) = remesh(&old, &frame, &[layer], 8);
    let new_pts = evaluate(&new, &frame, &layers);
    let pole = new.number_of([0, 16, 0]).unwrap() as usize;
    assert!(close(new_pts[pole][2], 12.0));
    // an anchor on the equator is far from the bump: still on the sphere
    let eq = new.number_of([3, 8, 0]).unwrap() as usize;
    let r = (new_pts[eq][0].powi(2) + new_pts[eq][1].powi(2) + new_pts[eq][2].powi(2)).sqrt();
    assert!(close(r, 10.0));
    // the finer skin follows the true sphere more closely, so its volume is larger; the
    // bump adds about the same to both
    let (vo, vn) = (
        volume(&old_pts, &old.triangles),
        volume(&new_pts, &new.triangles),
    );
    assert!(vn > vo && (vn - vo) / vo < 0.15);
    // the bump ring on the finer skin: the anchors that have an offset are inside 5 mm + one cell
    let moved = new_pts
        .iter()
        .filter(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() > 10.0 + 1e-9)
        .count();
    assert!(moved > 0 && moved < new.len() / 4);
}

#[test]
fn a_cylinder_remesh_keeps_mode_weight_and_visibility_and_all_modes_carry_over() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let old = Skin::on_frame(&frame, 4);
    let mut layers = Vec::new();
    for (i, mode) in [
        StretchMode::AbsoluteDepth,
        StretchMode::Proportional,
        StretchMode::Free,
    ]
    .into_iter()
    .enumerate()
    {
        let mut l = Layer::new(&format!("l{i}"), mode);
        l.stroke(
            &old,
            &frame,
            Brush {
                centre: [10.0, 0.0, 10.0],
                radius: 6.0,
                depth: 2.0,
            },
        );
        l.weight = 0.5;
        l.visible = i != 2;
        layers.push(l);
    }
    let (new, out) = remesh(&old, &frame, &layers, 8);
    assert_eq!(out.len(), 3);
    for (a, b) in layers.iter().zip(&out) {
        assert_eq!(
            (&a.name, a.mode, a.weight, a.visible),
            (&b.name, b.mode, b.weight, b.visible)
        );
        assert!(!b.is_empty());
    }
    // the anchor in the middle of the bump keeps its height: the wall at (10, 0, 10) is a
    // coarse anchor too, with half of the 2 mm (weight)
    let pts = evaluate(&new, &frame, &out[..1]);
    let a = new.number_of([0, 4, 8]).unwrap() as usize;
    assert!(close(pts[a][0], 11.0));
}

#[test]
fn a_remeshed_layer_can_still_be_retargeted() {
    // the strokes stay on the layer and are replayed on the finer grid
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &old,
        &frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    let (new, mut layers) = remesh(&old, &frame, &[layer], 16);
    // before: the carried values are the interpolated ones; after: exactly the brush formula
    layers[0].retarget(&new, &frame, &Region::All);
    let pts = evaluate(&new, &frame, &layers);
    // grid 2.5 mm: anchor (10, 8) is 5 mm from the centre
    let a = new.number_of([10, 8, 16]).unwrap() as usize;
    assert!(close(pts[a][2], 10.0 + 3.0 * (1.0f64 - 0.25).powi(2)));
}

#[test]
fn baked_anchors_stay_baked_through_a_remesh() {
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &old,
        &frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    layer.rebake(&old, &frame, &Region::All);
    let (new, mut layers) = remesh(&old, &frame, &[layer], 16);
    let before = evaluate(&new, &frame, &layers);
    layers[0].retarget(&new, &frame, &Region::All);
    let after = evaluate(&new, &frame, &layers);
    for (a, b) in before.iter().zip(&after) {
        for k in 0..3 {
            assert!(close(a[k], b[k]));
        }
    }
}

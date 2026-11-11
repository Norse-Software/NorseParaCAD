//! The prototype question (F14.0): a sculpt made on a box, then the box is resized; does the
//! sculpt follow? Expected values are worked out here from the box and the brush, not taken
//! from the code under test.

use sf_sculpt::{BoxFrame, Brush, Layer, Skin, StretchMode, evaluate, stretch, volume};

fn top_centre(f: &BoxFrame) -> [f64; 3] {
    [f.size[0] / 2.0, f.size[1] / 2.0, f.size[2]]
}

fn max_z(points: &[[f64; 3]]) -> f64 {
    points.iter().map(|p| p[2]).fold(f64::MIN, f64::max)
}

#[test]
fn bare_skin_is_the_box() {
    let skin = Skin::on_box(8);
    let frame = BoxFrame::new(40.0, 20.0, 10.0);
    let pts = evaluate(&skin, &frame, &[]);
    // 6 faces of 8x8 cells, two triangles each; the mesh is closed so the volume is the box
    assert_eq!(skin.triangles.len(), 6 * 8 * 8 * 2);
    assert_eq!(skin.len(), 9 * 9 * 9 - 7 * 7 * 7);
    assert!((volume(&pts, &skin.triangles) - 40.0 * 20.0 * 10.0).abs() < 1e-6);
}

#[test]
fn bump_has_the_asked_depth_at_its_centre() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 3.0,
        },
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    assert!((max_z(&pts) - 13.0).abs() < 1e-9);
}

#[test]
fn absolute_depth_survives_a_wider_box() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 3.0,
        },
    );
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    let pts = evaluate(&skin, &wide, &[layer]);
    // still 3 mm tall, and still on the middle of the (now longer) top
    assert!((max_z(&pts) - 13.0).abs() < 1e-9);
    let top = pts.iter().filter(|p| (p[2] - 13.0).abs() < 1e-9).count();
    assert!(top >= 1);
    let at = pts.iter().find(|p| (p[2] - 13.0).abs() < 1e-9).unwrap();
    assert!((at[0] - 40.0).abs() < 1e-9 && (at[1] - 20.0).abs() < 1e-9);
}

#[test]
fn proportional_depth_grows_with_the_height() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::Proportional);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 3.0,
        },
    );
    // the box becomes twice as high: the bump (0.3 of the height) is 6 mm on a 20 mm box
    let tall = BoxFrame::new(40.0, 40.0, 20.0);
    let pts = evaluate(&skin, &tall, &[layer]);
    assert!((max_z(&pts) - 26.0).abs() < 1e-9);
}

#[test]
fn free_mode_keeps_the_world_vector() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::Free);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 3.0,
        },
    );
    // frozen: the bump stays 3 mm above where the top was, at the same x and y
    let tall = BoxFrame::new(40.0, 40.0, 20.0);
    let pts = evaluate(&skin, &tall, &[layer]);
    assert!((max_z(&pts) - 23.0).abs() < 1e-9);
}

#[test]
fn switching_mode_does_not_make_the_shape_jump() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 3.0,
        },
    );
    let before = evaluate(&skin, &frame, std::slice::from_ref(&layer));
    layer.set_mode(StretchMode::Proportional, &skin, &frame);
    let after = evaluate(&skin, &frame, std::slice::from_ref(&layer));
    for (a, b) in before.iter().zip(&after) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-9);
        }
    }
    // and from here it follows the height
    let tall = BoxFrame::new(40.0, 40.0, 20.0);
    let pts = evaluate(&skin, &tall, &[layer]);
    assert!((max_z(&pts) - 26.0).abs() < 1e-9);
}

#[test]
fn layers_stack_hide_and_weigh() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let brush = Brush {
        centre: top_centre(&frame),
        radius: 10.0,
        depth: 2.0,
    };
    let mut a = Layer::new("a", StretchMode::AbsoluteDepth);
    let mut b = Layer::new("b", StretchMode::AbsoluteDepth);
    a.stroke(&skin, &frame, brush);
    b.stroke(&skin, &frame, brush);
    b.weight = 0.5;
    assert!((max_z(&evaluate(&skin, &frame, &[a, b])) - 13.0).abs() < 1e-9);
    let mut a = Layer::new("a", StretchMode::AbsoluteDepth);
    a.stroke(&skin, &frame, brush);
    a.visible = false;
    assert!((max_z(&evaluate(&skin, &frame, &[a])) - 10.0).abs() < 1e-9);
}

#[test]
fn a_bump_over_an_edge_has_no_seam() {
    // centre on the top edge: points of both faces move, the mesh stays closed
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("edge", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [0.0, 20.0, 10.0],
            radius: 8.0,
            depth: 2.0,
        },
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    // the edge point itself leans out between the two faces: a 2 mm step along (-1,0,1)/sqrt2
    let a = skin.number_of([0, 8, 16]).unwrap() as usize;
    let h = std::f64::consts::FRAC_1_SQRT_2 * 2.0;
    assert!((pts[a][0] + h).abs() < 1e-9 && (pts[a][2] - (10.0 + h)).abs() < 1e-9);
    // closed: every edge of the mesh is used by exactly two triangles
    let mut count = std::collections::HashMap::new();
    for t in &skin.triangles {
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            *count.entry((p.min(q), p.max(q))).or_insert(0) += 1;
        }
    }
    assert!(count.values().all(|&c| c == 2));
}

#[test]
fn stretch_map_marks_the_stretched_part() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let rest = evaluate(&skin, &frame, &[]);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    let now = evaluate(&skin, &wide, &[]);
    let heat = stretch(&skin, &rest, &now);
    // the inside of the top face has edges along x, twice as long: heat 2
    let top = skin.number_of([8, 8, 16]).unwrap() as usize;
    assert!((heat[top] - 2.0).abs() < 1e-9);
    // the inside of an end face (x = 0) has no edge along x: nothing is stretched there
    let end = skin.number_of([0, 8, 8]).unwrap() as usize;
    assert!((heat[end] - 1.0).abs() < 1e-9);
    // untouched frame: nothing is stretched
    let same = stretch(&skin, &rest, &rest);
    assert!(same.iter().all(|&h| (h - 1.0).abs() < 1e-12));
}

#[test]
fn proportional_depth_on_a_side_face_follows_the_width() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 30.0, 10.0);
    let mut layer = Layer::new("side", StretchMode::Proportional);
    // a bump 3 mm out of the left face (x = 0), which is 3/40 of the width
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [0.0, 15.0, 5.0],
            radius: 4.0,
            depth: 3.0,
        },
    );
    let wide = BoxFrame::new(80.0, 30.0, 10.0);
    let pts = evaluate(&skin, &wide, &[layer]);
    let min_x = pts.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    assert!((min_x + 6.0).abs() < 1e-9);
}

#[test]
fn the_brush_falls_off_smoothly() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: top_centre(&frame),
            radius: 10.0,
            depth: 4.0,
        },
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    // half the radius out (5 mm, two grid steps of 2.5): (1 - 0.25)^2 = 0.5625 of the depth
    let a = skin.number_of([10, 8, 16]).unwrap() as usize;
    assert!((pts[a][2] - (10.0 + 4.0 * 0.5625)).abs() < 1e-9);
    // and nothing beyond the radius
    let far = skin.number_of([16, 8, 16]).unwrap() as usize;
    assert!((pts[far][2] - 10.0).abs() < 1e-12);
}

#[test]
fn strokes_in_the_same_place_add_up() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    let brush = Brush {
        centre: top_centre(&frame),
        radius: 10.0,
        depth: 2.0,
    };
    layer.stroke(&skin, &frame, brush);
    layer.stroke(&skin, &frame, brush);
    assert!((max_z(&evaluate(&skin, &frame, &[layer])) - 14.0).abs() < 1e-9);
}

#[test]
fn proportional_depth_on_the_front_face_follows_the_depth() {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 30.0, 10.0);
    let mut layer = Layer::new("front", StretchMode::Proportional);
    // a bump 3 mm out of the front face (y = 0): a tenth of the 30 mm depth
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [20.0, 0.0, 5.0],
            radius: 4.0,
            depth: 3.0,
        },
    );
    let deep = BoxFrame::new(40.0, 60.0, 10.0);
    let pts = evaluate(&skin, &deep, &[layer]);
    let min_y = pts.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    assert!((min_y + 6.0).abs() < 1e-9);
}

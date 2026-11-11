//! F14.1: the skin on a cylinder and on a sphere. Expected values are worked out here from the
//! shapes (closed-form volumes, Euler's formula, trigonometry), not taken from the code.

use sf_sculpt::{
    BoxFrame, Brush, CylinderFrame, Frame, Layer, Skin, SphereFrame, StretchMode, evaluate, volume,
};
use std::collections::HashMap;
use std::f64::consts::PI;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn edges_used_twice(skin: &Skin) -> bool {
    let mut count = HashMap::new();
    for t in &skin.triangles {
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            *count.entry((p.min(q), p.max(q))).or_insert(0) += 1;
        }
    }
    count.values().all(|&c| c == 2)
}

fn euler(skin: &Skin) -> i64 {
    let f = skin.triangles.len() as i64;
    // a closed triangle mesh has 3 f / 2 edges
    skin.len() as i64 - 3 * f / 2 + f
}

#[test]
fn cylinder_skin_is_closed_with_the_expected_counts() {
    let (r, h, n) = (10.0, 20.0, 4u32);
    let frame = CylinderFrame::new(r, h);
    let skin = Skin::on_frame(&frame, n);
    let turns = 16usize; // 4 n
    // side rings (n + 1) of 16, two caps with n - 1 inner rings and a centre each
    assert_eq!(skin.len(), 5 * turns + 2 * (3 * turns + 1));
    // side: 16 x 4 quads; each cap: 16 fan triangles and 3 rings of 16 quads
    assert_eq!(skin.triangles.len(), 2 * 16 * 4 + 2 * (16 + 3 * 16 * 2));
    assert!(edges_used_twice(&skin));
    assert_eq!(euler(&skin), 2);
    // the polygonal prism: area of a regular 16-gon times the height
    let pts = evaluate(&skin, &frame, &[]);
    let prism = 0.5 * turns as f64 * r * r * (2.0 * PI / turns as f64).sin() * h;
    assert!((volume(&pts, &skin.triangles) - prism).abs() < 1e-6);
    // and every side point is at the radius
    for (i, a) in skin.anchors.iter().enumerate() {
        if a[2] == n {
            assert!(close(pts[i][0].hypot(pts[i][1]), r));
        }
    }
}

#[test]
fn cylinder_with_one_cell_has_no_inner_rings() {
    let frame = CylinderFrame::new(5.0, 8.0);
    let skin = Skin::on_frame(&frame, 1);
    // 4 turns: two rims of 4 and two centres
    assert_eq!(skin.len(), 4 + 4 + 2);
    assert!(edges_used_twice(&skin));
    assert_eq!(euler(&skin), 2);
    let pts = evaluate(&skin, &frame, &[]);
    // a square prism with the diagonal 2 r: side a = r sqrt 2
    assert!((volume(&pts, &skin.triangles) - 2.0 * 25.0 * 8.0).abs() < 1e-6);
}

#[test]
fn sphere_skin_is_closed_and_has_the_closed_form_volume() {
    let (r, n) = (10.0, 4u32);
    let frame = SphereFrame::new(r);
    let skin = Skin::on_frame(&frame, n);
    let turns = 16usize;
    assert_eq!(skin.len(), 2 + 7 * turns);
    // two pole bands with one triangle per sector, six bands with two
    assert_eq!(skin.triangles.len(), 2 * 16 + 6 * 16 * 2);
    assert!(edges_used_twice(&skin));
    assert_eq!(euler(&skin), 2);
    let pts = evaluate(&skin, &frame, &[]);
    for p in &pts {
        assert!(close((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt(), r));
    }
    // volume of the polyhedron: for a sector between rings 1 and 2 the two tetrahedra with the
    // centre add to sin(d) (rho1 + rho2) (rho1 z2 - rho2 z1) / 6, d the sector angle
    let rings = 2 * n as usize;
    let d = 2.0 * PI / turns as f64;
    let mut expected = 0.0;
    for j in 0..rings {
        let phi = |k: usize| PI * k as f64 / rings as f64;
        let (r1, z1) = (r * phi(j).sin(), -r * phi(j).cos());
        let (r2, z2) = (r * phi(j + 1).sin(), -r * phi(j + 1).cos());
        expected += turns as f64 * d.sin() * (r1 + r2) * (r1 * z2 - r2 * z1) / 6.0;
    }
    assert!((volume(&pts, &skin.triangles) - expected).abs() < 1e-6);
    // and it is close to, and below, the true sphere
    let ball = 4.0 / 3.0 * PI * r * r * r;
    assert!(expected < ball && expected > 0.9 * ball);
}

#[test]
fn normals_and_tangents_are_right_on_the_curved_frames() {
    let cyl = CylinderFrame::new(10.0, 20.0);
    let s = std::f64::consts::FRAC_1_SQRT_2;
    // side at a quarter turn: radial; cap: straight up or down; rim: between side and cap
    let n = cyl.normal_at([0.25, 0.5, 1.0]);
    assert!(close(n[0], 0.0) && close(n[1], 1.0) && close(n[2], 0.0));
    assert_eq!(cyl.normal_at([0.3, 1.0, 0.5]), [0.0, 0.0, 1.0]);
    assert_eq!(cyl.normal_at([0.3, 0.0, 0.5]), [0.0, 0.0, -1.0]);
    let rim = cyl.normal_at([0.0, 1.0, 1.0]);
    assert!(close(rim[0], s) && close(rim[2], s));
    let sph = SphereFrame::new(7.0);
    let p = sph.at([0.125, 0.25, 1.0]);
    let n = sph.normal_at([0.125, 0.25, 1.0]);
    for k in 0..3 {
        assert!(close(n[k], p[k] / 7.0));
    }
    assert_eq!(sph.normal_at([0.0, 1.0, 1.0]), [0.0, 0.0, 1.0]);
    assert_eq!(sph.normal_at([0.0, 0.0, 1.0]), [0.0, 0.0, -1.0]);
    // the tangents are perpendicular to the normal everywhere, also where faces meet
    let frames: [Box<dyn Frame>; 3] = [
        Box::new(BoxFrame::new(4.0, 5.0, 6.0)),
        Box::new(cyl),
        Box::new(sph),
    ];
    for f in &frames {
        for p in [
            [0.3, 0.5, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.5, 0.0],
            [0.125, 0.25, 0.5],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ] {
            let n = f.normal_at(p);
            for t in f.tangents_at(p) {
                assert!((t[0] * n[0] + t[1] * n[1] + t[2] * n[2]).abs() < 1e-9);
            }
        }
    }
}

#[test]
fn param_of_finds_the_surface_place_back() {
    let cyl = CylinderFrame::new(10.0, 20.0);
    for p in [
        [0.3, 0.5, 1.0],
        [0.6, 1.0, 0.5],
        [0.6, 0.0, 0.25],
        [0.1, 1.0, 1.0],
    ] {
        let q = cyl.param_of(cyl.at(p));
        for k in 0..3 {
            assert!(close(q[k], p[k]), "{p:?} -> {q:?}");
        }
    }
    let sph = SphereFrame::new(3.0);
    for p in [[0.3, 0.5, 1.0], [0.9, 0.2, 1.0], [0.7, 0.8, 1.0]] {
        let q = sph.param_of(sph.at(p));
        for k in 0..3 {
            assert!(close(q[k], p[k]));
        }
    }
    // a point off the surface goes to the nearest face of a box
    let b = BoxFrame::new(10.0, 10.0, 10.0);
    assert_eq!(b.param_of([5.0, 5.0, 9.0]), [0.5, 0.5, 1.0]);
}

#[test]
fn bump_at_the_sphere_pole_has_the_asked_height_and_falls_off_on_the_curve() {
    let (r, n) = (10.0, 8u32);
    let frame = SphereFrame::new(r);
    let skin = Skin::on_frame(&frame, n);
    let mut layer = Layer::new("pole", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [0.0, 0.0, r],
            radius: 5.0,
            depth: 2.0,
        },
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    let pole = skin.number_of([0, 16, 0]).unwrap() as usize;
    assert!(close(pts[pole][2], 12.0));
    // first ring below the pole: polar angle pi / 16, chord 2 r sin(pi / 32) from the pole
    let chord = 2.0 * r * (PI / 32.0).sin();
    let w = (1.0 - (chord / 5.0).powi(2)).powi(2);
    let a = skin.number_of([3, 15, 0]).unwrap() as usize;
    let polar = PI / 16.0;
    // the point lies on the sphere and is pushed out along its radius by 2 w
    assert!(close(pts[a][2], (r + 2.0 * w) * polar.cos()));
    let rho = pts[a][0].hypot(pts[a][1]);
    assert!(close(rho, (r + 2.0 * w) * polar.sin()));
    // far away nothing moved
    let eq = skin.number_of([0, 8, 0]).unwrap() as usize;
    assert!(close(pts[eq][0], r));
}

#[test]
fn stretch_modes_on_a_cylinder_wall() {
    // a 2 mm bump out of the wall at (10, 0, 10)
    let brush = Brush {
        centre: [10.0, 0.0, 10.0],
        radius: 4.0,
        depth: 2.0,
    };
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let wall = skin.number_of([0, 4, 8]).unwrap() as usize;
    let big = CylinderFrame::new(20.0, 20.0);
    let mut got = HashMap::new();
    for (name, mode) in [
        ("abs", StretchMode::AbsoluteDepth),
        ("free", StretchMode::Free),
        ("prop", StretchMode::Proportional),
    ] {
        let mut layer = Layer::new(name, mode);
        layer.stroke(&skin, &frame, brush);
        let here = evaluate(&skin, &frame, std::slice::from_ref(&layer));
        assert!(close(here[wall][0], 12.0));
        let pts = evaluate(&skin, &big, &[layer]);
        got.insert(name, pts[wall][0]);
    }
    // the radius doubles: the wall is at 20; a depth along the normal stays 2 mm (in both the
    // normal-following and the frozen mode: the normal of a wall point does not turn), and the
    // proportional bump is a fifth of the radius, so 4 mm
    assert!(close(got["abs"], 22.0));
    assert!(close(got["free"], 22.0));
    assert!(close(got["prop"], 24.0));
}

#[test]
fn free_and_absolute_depth_differ_for_a_sideways_push_on_a_cylinder() {
    // a drag that moves the wall 2 mm up and 3 mm round
    let brush = Brush {
        centre: [10.0, 0.0, 10.0],
        radius: 4.0,
        depth: 0.0,
    };
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let wall = skin.number_of([0, 4, 8]).unwrap() as usize;
    let build = |mode| {
        let mut l = Layer::new("drag", mode);
        l.drag(&skin, &frame, brush, [0.0, 3.0, 2.0]);
        l
    };
    // taller: 20 -> 40. Up is a tenth of the height as made, so 4 mm now with the surface-
    // following mode and still 2 mm in the frozen mode
    let tall = CylinderFrame::new(10.0, 40.0);
    let abs = evaluate(&skin, &tall, &[build(StretchMode::AbsoluteDepth)]);
    let free = evaluate(&skin, &tall, &[build(StretchMode::Free)]);
    assert!(close(abs[wall][2], 20.0 + 4.0));
    assert!(close(free[wall][2], 20.0 + 2.0));
    assert!(close(abs[wall][1], 3.0) && close(free[wall][1], 3.0));
    // wider: 10 -> 20. Round is 3 / (2 pi 10) of a turn; at radius 20 that is 6 mm
    let wide = CylinderFrame::new(20.0, 20.0);
    let abs = evaluate(&skin, &wide, &[build(StretchMode::AbsoluteDepth)]);
    let free = evaluate(&skin, &wide, &[build(StretchMode::Free)]);
    assert!(close(abs[wall][1], 6.0));
    assert!(close(free[wall][1], 3.0));
    assert!(close(abs[wall][2], 12.0) && close(free[wall][2], 12.0));
}

#[test]
fn free_and_absolute_depth_differ_for_a_sideways_push_on_a_sphere() {
    // at the equator, push 1.5 mm up (along the meridian)
    let frame = SphereFrame::new(10.0);
    let skin = Skin::on_frame(&frame, 8);
    let eq = skin.number_of([0, 8, 0]).unwrap() as usize;
    let build = |mode| {
        let mut l = Layer::new("drag", mode);
        l.drag(
            &skin,
            &frame,
            Brush {
                centre: [10.0, 0.0, 0.0],
                radius: 3.0,
                depth: 0.0,
            },
            [0.0, 0.0, 1.5],
        );
        l
    };
    let big = SphereFrame::new(20.0);
    let abs = evaluate(&skin, &big, &[build(StretchMode::AbsoluteDepth)]);
    let free = evaluate(&skin, &big, &[build(StretchMode::Free)]);
    // a meridian is longer in proportion to the radius: 3 mm against 1.5 mm
    assert!(close(abs[eq][2], 3.0));
    assert!(close(free[eq][2], 1.5));
    assert!(close(abs[eq][0], 20.0) && close(free[eq][0], 20.0));
}

#[test]
fn switching_mode_on_a_curved_frame_does_not_make_the_shape_jump() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = Layer::new("l", StretchMode::AbsoluteDepth);
    layer.drag(
        &skin,
        &frame,
        Brush {
            centre: [0.0, 10.0, 20.0],
            radius: 6.0,
            depth: 1.0,
        },
        [0.5, 0.0, 0.5],
    );
    let before = evaluate(&skin, &frame, std::slice::from_ref(&layer));
    for mode in [
        StretchMode::Free,
        StretchMode::Proportional,
        StretchMode::AbsoluteDepth,
    ] {
        layer.set_mode(mode, &skin, &frame);
        let after = evaluate(&skin, &frame, std::slice::from_ref(&layer));
        for (a, b) in before.iter().zip(&after) {
            for k in 0..3 {
                assert!(close(a[k], b[k]));
            }
        }
    }
}

#[test]
fn a_bump_on_the_cylinder_rim_has_no_seam() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = Layer::new("rim", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [10.0, 0.0, 20.0],
            radius: 3.0,
            depth: 2.0,
        },
    );
    let pts = evaluate(&skin, &frame, &[layer]);
    // the rim point leans out between the side and the top cap: 2 mm along (1, 0, 1) / sqrt 2
    let a = skin.number_of([0, 8, 8]).unwrap() as usize;
    let h = std::f64::consts::SQRT_2;
    assert!(close(pts[a][0], 10.0 + h) && close(pts[a][2], 20.0 + h));
    assert!(edges_used_twice(&skin));
}

#[test]
fn absolute_and_proportional_depth_follow_a_taller_cylinder_cap() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let top = skin.number_of([0, 8, 0]).unwrap() as usize;
    let brush = Brush {
        centre: [0.0, 0.0, 20.0],
        radius: 4.0,
        depth: 3.0,
    };
    let taller = CylinderFrame::new(10.0, 30.0);
    for (mode, z) in [
        (StretchMode::AbsoluteDepth, 33.0),
        (StretchMode::Free, 33.0),
        // 3 mm is 0.15 of the height as made; 0.15 of 30 is 4.5
        (StretchMode::Proportional, 34.5),
    ] {
        let mut layer = Layer::new("cap", mode);
        layer.stroke(&skin, &frame, brush);
        let pts = evaluate(&skin, &taller, &[layer]);
        assert!(close(pts[top][2], z), "{mode:?}");
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The wire: the triangle edges of the surfaces drawn by the viewport's own pipeline. On a
//! sphere made here by hand (so every vertex is known) three pictures are taken, shaded, shaded
//! with wire, and wire only, and the pixels along an edge of a triangle that faces the camera
//! are read; so are those along an edge on the far side, which must stay hidden. A cube checks
//! the reduced wire (creases only) that takes over above a triangle count.

mod common;

use common::*;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::{Body, WireMode};

const SIZE: (u32, u32) = (400, 300);
const GREY: [u8; 3] = [210, 210, 210];

type V3 = [f64; 3];

/// A sphere of radius 20 round (cx, 0, 0), welded: one node at each pole, `seg` nodes round.
fn sphere(cx: f64, rev: u64) -> Body {
    let (seg, rings) = (24usize, 16usize);
    let mut pos: Vec<f64> = Vec::new();
    let mut nor: Vec<f64> = Vec::new();
    let mut push = |p: V3| {
        pos.extend([cx + 20.0 * p[0], 20.0 * p[1], 20.0 * p[2]]);
        nor.extend(p);
    };
    push([0.0, 0.0, 1.0]);
    for r in 1..rings {
        let t = std::f64::consts::PI * r as f64 / rings as f64;
        for s in 0..seg {
            let a = std::f64::consts::TAU * s as f64 / seg as f64;
            push([t.sin() * a.cos(), t.sin() * a.sin(), t.cos()]);
        }
    }
    push([0.0, 0.0, -1.0]);
    let node = |r: usize, s: usize| (1 + (r - 1) * seg + s % seg) as u32;
    let south = (1 + (rings - 1) * seg) as u32;
    let mut idx: Vec<u32> = Vec::new();
    for s in 0..seg {
        idx.extend([0, node(1, s), node(1, s + 1)]);
    }
    for r in 1..rings - 1 {
        for s in 0..seg {
            idx.extend([node(r, s), node(r + 1, s), node(r + 1, s + 1)]);
            idx.extend([node(r, s), node(r + 1, s + 1), node(r, s + 1)]);
        }
    }
    for s in 0..seg {
        idx.extend([south, node(rings - 1, s + 1), node(rings - 1, s)]);
    }
    Body {
        id: 0,
        name: "ball".into(),
        colour: GREY,
        revision: rev,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: pos,
            normals: nor,
            indices: idx,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// A cube of side 10 with eight nodes shared by the twelve triangles.
fn cube() -> Body {
    let c = |i: usize| {
        [
            (i & 1) as f64 * 10.0,
            (i >> 1 & 1) as f64 * 10.0,
            (i >> 2 & 1) as f64 * 10.0,
        ]
    };
    let pos: Vec<f64> = (0..8).flat_map(c).collect();
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let idx: Vec<u32> = quads
        .iter()
        .flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]])
        .collect();
    Body {
        id: 0,
        name: "cube".into(),
        colour: GREY,
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            normals: pos.clone(),
            positions: pos,
            indices: idx,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

fn luma(p: [u8; 3]) -> f64 {
    0.3 * f64::from(p[0]) + 0.59 * f64::from(p[1]) + 0.11 * f64::from(p[2])
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The corners of a triangle of the body, as points.
fn corners(b: &Body, t: usize) -> [V3; 3] {
    let f = b.faces[0].as_ref().unwrap();
    [0, 1, 2].map(|k| {
        let i = f.indices[t * 3 + k] as usize * 3;
        [f.positions[i], f.positions[i + 1], f.positions[i + 2]]
    })
}

/// A triangle whose normal turns toward the eye (`front`) or away from it, nearest the middle
/// of the picture, and its normal.
fn triangle_facing(b: &Body, eye: V3, front: bool) -> usize {
    let n = b.faces[0].as_ref().unwrap().indices.len() / 3;
    let centre = [20.0, 0.0, 0.0];
    (0..n)
        .filter_map(|t| {
            let c = corners(b, t);
            let mid = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
            let normal = sub(mid, centre);
            let to_eye = sub(eye, mid);
            let l = dot(normal, normal).sqrt() * dot(to_eye, to_eye).sqrt();
            let cos = dot(normal, to_eye) / l;
            let ok = if front { cos > 0.9 } else { cos < -0.9 };
            ok.then_some((t, cos.abs()))
        })
        .max_by(|a, c| a.1.total_cmp(&c.1))
        .map(|x| x.0)
        .expect("a triangle facing that way")
}

/// The same body with only the triangles that turn toward the eye.
fn front_half(b: &Body, eye: V3) -> Body {
    let mut out = b.clone();
    out.revision += 100;
    let f = out.faces[0].as_mut().unwrap();
    let mut keep = Vec::new();
    for t in 0..f.indices.len() / 3 {
        let c = [0, 1, 2].map(|k| {
            let i = f.indices[t * 3 + k] as usize * 3;
            [f.positions[i], f.positions[i + 1], f.positions[i + 2]]
        });
        let mid = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
        if dot(sub(mid, [20.0, 0.0, 0.0]), sub(eye, mid)) > 0.0 {
            keep.extend_from_slice(&f.indices[t * 3..t * 3 + 3]);
        }
    }
    f.indices = keep;
    out
}

fn pixel(pic: &[[u8; 3]], x: f64, y: f64) -> [u8; 3] {
    pic[(y.round() as usize) * SIZE.0 as usize + x.round() as usize]
}

/// The darkest and the brightest grey within one pixel of the points between two corners.
fn along(pic: &[[u8; 3]], proj: &Projector, a: V3, b: V3) -> (f64, f64) {
    let (pa, pb) = (proj.project(a).unwrap(), proj.project(b).unwrap());
    let (mut lo, mut hi) = (f64::MAX, 0.0_f64);
    for k in 2..=8 {
        let t = f64::from(k) / 10.0;
        let (x, y) = (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t);
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let l = luma(pixel(pic, x + dx, y + dy));
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    (lo, hi)
}

fn dark_pixels(pic: &[[u8; 3]]) -> usize {
    pic.iter().filter(|p| luma(**p) < 45.0).count()
}

fn bright_blue(pic: &[[u8; 3]]) -> usize {
    pic.iter()
        .filter(|p| p[2] > 200 && p[0] > 100 && p[0] < 190 && p[1] > 150)
        .count()
}

#[test]
fn the_wire_is_drawn_along_the_triangle_edges_by_the_viewport_in_three_modes_and_hidden_lines_stay_hidden()
 {
    let gpu = software();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    let ball = sphere(20.0, 1);
    let bodies = [ball.clone()];
    let (_, cam) = camera_for(&bodies, sf_render::StandardView::Iso, true, SIZE);
    let proj = Projector::new(&cam, SIZE);
    vp.sync(&bodies);
    let front = triangle_facing(&ball, cam.eye, true);
    let fc = corners(&ball, front);
    let mid = |c: [V3; 3]| [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
    let inside = proj.project(mid(fc)).unwrap();

    // shaded: no wire anywhere
    assert_eq!(vp.wire_mode(), WireMode::Shaded);
    let shaded = gpu_picture(&mut vp, &cam, SIZE);
    dump("wire_shaded", &shaded, SIZE);
    assert_eq!(dark_pixels(&shaded), 0, "no line in the plain picture");
    let face = luma(pixel(&shaded, inside.0, inside.1));
    let (lo, _) = along(&shaded, &proj, fc[0], fc[1]);
    assert!(lo > face * 0.85, "shaded: {lo} against the face {face}");
    assert_eq!(vp.wire_info().lines, 0);

    // shaded with wire: the edge is dark against the face colour; the face between is not
    vp.set_wire_mode(WireMode::ShadedWire);
    let wired = gpu_picture(&mut vp, &cam, SIZE);
    dump("wire_shaded_wire", &wired, SIZE);
    let face2 = luma(pixel(&wired, inside.0, inside.1));
    assert!((face2 - face).abs() < 3.0, "the face keeps its shade");
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let (lo, _) = along(&wired, &proj, fc[a], fc[b]);
        assert!(
            lo < face * 0.7,
            "edge {a}-{b}: {lo} against the face {face}"
        );
    }
    let changed = shaded
        .iter()
        .zip(&wired)
        .filter(|(a, b)| luma(**a) - luma(**b) > 40.0)
        .count();
    assert!(changed > 300, "{changed} pixels carry the wire");
    let info = vp.wire_info();
    assert_eq!(
        (info.reduced, info.lines),
        (false, 3 * (2 * 24 + 14 * 2 * 24)),
        "{info:?}"
    );

    // wire only: dark faces, a light wire, and the far side hidden behind the near
    vp.set_wire_mode(WireMode::WireOnly);
    let only = gpu_picture(&mut vp, &cam, SIZE);
    dump("wire_only", &only, SIZE);
    let dark_face = luma(pixel(&only, inside.0, inside.1));
    assert!(dark_face < 45.0, "dark face, got {dark_face}");
    assert!(dark_pixels(&only) > 3000, "{}", dark_pixels(&only));
    assert!(bright_blue(&only) > 30, "{}", bright_blue(&only));
    let (_, hi) = along(&only, &proj, fc[0], fc[1]);
    assert!(hi > 90.0, "the wire on the near side: {hi}");
    // hidden lines stay hidden: the picture is the same as one of a ball with its far half cut
    // away, which has no far side to show
    let near = front_half(&ball, cam.eye);
    assert!(
        near.faces[0].as_ref().unwrap().indices.len()
            < ball.faces[0].as_ref().unwrap().indices.len()
    );
    let mut half = viewport(&gpu);
    half.set_show_edges(false);
    half.set_wire_mode(WireMode::WireOnly);
    half.sync(&[near]);
    let half_pic = gpu_picture(&mut half, &cam, SIZE);
    let differ = only
        .iter()
        .zip(&half_pic)
        .filter(|(a, b)| (luma(**a) - luma(**b)).abs() > 40.0)
        .count();
    assert!(differ < 40, "{differ} pixels show the far side");

    // a mesh that changes (a stroke) gives its wire at the new place and not at the old
    let moved = sphere(24.0, 2);
    vp.upsert(&moved);
    let after = gpu_picture(&mut vp, &cam, SIZE);
    let mc = corners(&moved, front);
    let (_, hi_new) = along(&after, &proj, mc[0], mc[1]);
    assert!(hi_new > 90.0, "wire follows the mesh: {hi_new}");
    let (_, hi_old) = along(&after, &proj, fc[0], fc[1]);
    let old_to_new = proj.project(fc[0]).unwrap();
    let new_pos = proj.project(mc[0]).unwrap();
    let apart = ((old_to_new.0 - new_pos.0).powi(2) + (old_to_new.1 - new_pos.1).powi(2)).sqrt();
    assert!(apart > 3.0, "the test moved the edge by {apart} px");
    assert!(hi_old < hi_new + 1.0);
    assert_ne!(only, after);

    // and back to shaded: nothing of the wire is left
    vp.set_wire_mode(WireMode::Shaded);
    let again = gpu_picture(&mut vp, &cam, SIZE);
    assert_eq!(dark_pixels(&again), 0);
}

#[test]
fn above_the_triangle_cap_only_the_creases_are_drawn_and_the_picture_says_so() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    let bodies = [cube()];
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, sf_render::StandardView::Iso, true, SIZE);
    vp.set_wire_mode(WireMode::ShadedWire);
    let full = gpu_picture(&mut vp, &cam, SIZE);
    let info = vp.wire_info();
    // 12 triangles, three lines each
    assert_eq!((info.triangles, info.lines, info.reduced), (12, 36, false));
    // above the cap: the 12 edges of the cube (each is two triangles' edge, drawn once), none
    // of the six diagonals
    vp.set_wire_cap(11);
    let reduced = gpu_picture(&mut vp, &cam, SIZE);
    let info = vp.wire_info();
    assert_eq!((info.triangles, info.lines, info.reduced), (12, 12, true));
    let ink = |p: &[[u8; 3]]| p.iter().filter(|p| luma(**p) < 150.0).count();
    assert!(ink(&reduced) > 50);
    assert!(
        ink(&reduced) < ink(&full),
        "the diagonals are gone: {} against {}",
        ink(&reduced),
        ink(&full)
    );
    // back below the cap
    vp.set_wire_cap(12);
    let _ = gpu_picture(&mut vp, &cam, SIZE);
    assert_eq!(vp.wire_info().lines, 36);
    // a smooth ball above the cap has no crease at all: nothing is drawn
    let ball = [sphere(20.0, 7)];
    vp.sync(&ball);
    vp.set_wire_cap(100);
    let _ = gpu_picture(&mut vp, &cam, SIZE);
    let info = vp.wire_info();
    assert!(info.reduced && info.lines == 0, "{info:?}");
}

#[test]
fn the_wire_does_not_change_what_is_picked() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    let bodies = [sphere(20.0, 1)];
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, sf_render::StandardView::Iso, true, SIZE);
    let before = vp.id_image(SIZE, &cam);
    vp.set_wire_mode(WireMode::WireOnly);
    let _ = gpu_picture(&mut vp, &cam, SIZE);
    assert_eq!(vp.id_image(SIZE, &cam), before);
}

#[test]
fn a_lone_triangle_has_all_three_of_its_edges_drawn() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    let tri = Body {
        id: 0,
        name: "tri".into(),
        colour: GREY,
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: vec![0.0, 0.0, 0.0, 40.0, 0.0, 0.0, 0.0, 30.0, 0.0],
            normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    };
    let bodies = [tri];
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, sf_render::StandardView::Top, false, SIZE);
    let proj = Projector::new(&cam, SIZE);
    vp.set_wire_mode(WireMode::WireOnly);
    // on black, so that nothing but the wire is light
    let rgba = vp.render_rgba(SIZE, &cam, [0, 0, 0]);
    let pic: Vec<[u8; 3]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let c = [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [0.0, 30.0, 0.0]];
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let (_, hi) = along(&pic, &proj, c[a], c[b]);
        assert!(hi > 90.0, "edge {a}-{b} is not drawn: {hi}");
    }
    assert_eq!(vp.wire_info().lines, 3);
}

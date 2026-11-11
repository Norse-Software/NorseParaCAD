#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The skin on a real body: closed meshes without seams on flat, curved and blended faces,
//! volumes, and the sculpt following a rebuilt body. Expected values are worked out here.

mod common;

use common::*;
use sf_kernel::{BoolOp, Shape};
use sf_sculpt::{Brush, Frame, Layer, StretchMode, evaluate, volume};
use sf_sculpt_brep::BrepFrame;
use std::f64::consts::PI;

const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn the_box(x: f64, y: f64, z: f64) -> Shape {
    sf_kernel::box_shape(x, y, z, [0.0; 3], false).unwrap()
}

fn on_top_face(p: V3, top: f64) -> bool {
    (p[2] - top).abs() < 1e-9
}

#[test]
fn a_bump_on_the_top_of_a_box_follows_when_the_box_is_made_wider() {
    init();
    let mut frame = BrepFrame::new(the_box(40.0, 30.0, 10.0), 5.0).unwrap();
    let before = bare(&frame);
    let centre = [20.0, 15.0, 10.0];
    let (radius, depth) = (8.0, 3.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        frame.skin(),
        &frame,
        Brush {
            centre,
            radius,
            depth,
        },
    );
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let mut lifted = 0;
    for (b, s) in before.iter().zip(&shown) {
        // the fall-off is worked out here; only the top face is within the brush (the sides
        // are at least 15 away from the centre)
        let lift = if on_top_face(*b, 10.0) {
            depth * falloff(dist(*b, centre), radius)
        } else {
            0.0
        };
        assert!(near(*s, [b[0], b[1], b[2] + lift], 1e-9), "{b:?} {s:?}");
        if lift > 0.0 {
            lifted += 1;
        }
    }
    assert!(lifted >= 4, "the bump touches several points ({lifted})");
    // the tallest point is the one nearest the centre
    let nearest = before
        .iter()
        .filter(|b| on_top_face(**b, 10.0))
        .map(|b| dist(*b, centre))
        .fold(f64::MAX, f64::min);
    let top = shown.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!((top - (10.0 + depth * falloff(nearest, radius))).abs() < 1e-9);

    // the box becomes 60 wide: x grows by 1.5 for every point (the box starts at x = 0), the
    // sculpt keeps its lift (AbsoluteDepth), and no face is lost
    let lost = frame.replace_shape(the_box(60.0, 30.0, 10.0)).unwrap();
    assert!(lost.is_empty());
    let wide = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let wide_bare = bare(&frame);
    for ((b, s), (w, wb)) in before.iter().zip(&shown).zip(wide.iter().zip(&wide_bare)) {
        assert!(near(*wb, [b[0] * 1.5, b[1], b[2]], 1e-9), "{b:?} -> {wb:?}");
        let lift = s[2] - b[2];
        assert!(
            near(*w, [b[0] * 1.5, b[1], b[2] + lift], 1e-9),
            "{b:?} {s:?} -> {w:?}"
        );
    }
    // the apex is now over x = 30, the middle of the wider top
    let apex = wide
        .iter()
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .copied()
        .unwrap();
    assert!((apex[2] - top).abs() < 1e-9 && (apex[0] - 30.0).abs() <= 5.0 * 1.5 / 2.0 + 1e-9);
    // and the same sculpt shown on a box that is also taller keeps the same depth
    frame.replace_shape(the_box(60.0, 30.0, 25.0)).unwrap();
    let tall = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    for ((b, s), t) in before.iter().zip(&shown).zip(&tall) {
        let top_face = on_top_face(*b, 10.0);
        let lift = s[2] - b[2];
        let want_z = if top_face { 25.0 + lift } else { b[2] * 2.5 };
        assert!((t[2] - want_z).abs() < 1e-9, "{b:?} -> {t:?}");
    }
}

#[test]
fn proportional_layers_scale_with_the_body() {
    init();
    let mut frame = BrepFrame::new(the_box(40.0, 30.0, 10.0), 10.0).unwrap();
    let before = bare(&frame);
    let mut layer = Layer::new("bump", StretchMode::Proportional);
    layer.stroke(
        frame.skin(),
        &frame,
        Brush {
            centre: [20.0, 15.0, 10.0],
            radius: 12.0,
            depth: 2.0,
        },
    );
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    frame.replace_shape(the_box(40.0, 30.0, 20.0)).unwrap();
    let tall = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let mut checked = 0;
    for ((b, s), t) in before.iter().zip(&shown).zip(&tall) {
        let lift = s[2] - b[2];
        if lift > 0.0 {
            // a fifth of the height of 10 is two; the height doubles, so the lift doubles
            // (the kernel pads a box by its tolerance of 1e-7, so the sizes are not exact)
            assert!((t[2] - (20.0 + 2.0 * lift)).abs() < 1e-6, "{b:?} {t:?}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn a_box_skin_has_one_welded_point_on_every_edge_and_corner() {
    init();
    let frame = BrepFrame::new(the_box(10.0, 10.0, 10.0), 5.0).unwrap();
    let skin = frame.skin();
    let t = topology(skin);
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 2);
    let pts = bare(&frame);
    assert!(longest_edge(skin, &pts) <= 5.0 + 1e-9);
    for (k, a) in skin.anchors.iter().enumerate() {
        let p = pts[k];
        // how many of the three coordinates are on the boundary: 1 a face point, 2 an edge
        // point, 3 a corner
        let on: Vec<usize> = (0..3)
            .filter(|&i| p[i].abs() < 1e-9 || (p[i] - 10.0).abs() < 1e-9)
            .collect();
        let faces: std::collections::HashSet<usize> =
            frame.places_of(*a).iter().map(|q| q.face).collect();
        assert_eq!(faces.len(), on.len(), "point {p:?}");
        // the normal leans out between the faces that meet there
        let mut n = [0.0f64; 3];
        for &i in &on {
            n[i] = if p[i] < 5.0 { -1.0 } else { 1.0 };
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!(
            near(frame_normal(&frame, *a), n.map(|c| c / l), 1e-9),
            "{p:?}"
        );
    }
    // the cube has no other points than its surface: all 6 * 3 * 3 - ... grid points exist
    assert!(
        pts.iter()
            .all(|p| (0..3).any(|i| { p[i].abs() < 1e-9 || (p[i] - 10.0).abs() < 1e-9 }))
    );
}

fn is_on_surface(shape: &Shape, p: V3) -> bool {
    shape.distance_to(p).unwrap() < 1e-6
}

#[test]
fn a_cylinder_skin_is_one_closed_mesh_with_a_volume_just_under_the_cylinder() {
    init();
    let (r, h, res) = (5.0, 10.0, 2.0);
    let shape = sf_kernel::cylinder(r, h, [0.0; 3], Z).unwrap();
    let frame = BrepFrame::new(shape.clone(), res).unwrap();
    let skin = frame.skin();
    let t = topology(skin);
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 2, "a cylinder is a sphere topologically");
    let pts = bare(&frame);
    assert!(longest_edge(skin, &pts) <= res + 1e-9);
    assert!(pts.iter().all(|&p| is_on_surface(&shape, p)));
    // the normals at the side points are radial, at the cap points axial, at the rim leaning
    for (k, a) in skin.anchors.iter().enumerate() {
        let (p, n) = (pts[k], frame_normal(&frame, *a));
        let on_side = (p[0].hypot(p[1]) - r).abs() < 1e-9;
        let on_cap = p[2].abs() < 1e-9 || (p[2] - h).abs() < 1e-9;
        let rad = [p[0] / r, p[1] / r, 0.0];
        let ax = [0.0, 0.0, if p[2] > h / 2.0 { 1.0 } else { -1.0 }];
        let want = match (on_side, on_cap) {
            (true, false) => rad,
            (false, true) => ax,
            (true, true) => {
                let s = [rad[0] + ax[0], rad[1] + ax[1], rad[2] + ax[2]];
                let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
                s.map(|c| c / l)
            }
            _ => panic!("a point inside the cylinder: {p:?}"),
        };
        assert!(near(n, want, 1e-9), "{p:?} {n:?} want {want:?}");
    }
    // volume: the skin is inscribed, so it is smaller than the cylinder; how much smaller is
    // at most the side area times the largest sag of a chord of length res on radius r
    // (res^2 / 8 r), twice (once for the side wall and once for the polygon caps' circle)
    let v = volume(&pts, &skin.triangles);
    let exact = shape.properties().unwrap().volume;
    assert!((exact - PI * r * r * h).abs() < 1e-9);
    let bound = 2.0 * (2.0 * PI * r * h) * (res * res / (8.0 * r));
    assert!(
        v < exact,
        "an inscribed skin is smaller: {v} against {exact}"
    );
    assert!(exact - v <= bound, "{} is not within {bound}", exact - v);
}

#[test]
fn a_filleted_box_skin_is_closed_and_follows_the_blend() {
    init();
    let b = the_box(20.0, 20.0, 20.0);
    let e = b
        .edges()
        .unwrap()
        .iter()
        .position(|e| near(e.centre().unwrap(), [20.0, 20.0, 10.0], 1e-6))
        .unwrap();
    let shape = sf_kernel::fillet(&b, &[e], 3.0).unwrap();
    let res = 2.5;
    let frame = BrepFrame::new(shape.clone(), res).unwrap();
    let skin = frame.skin();
    let t = topology(skin);
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 2);
    let pts = bare(&frame);
    assert!(longest_edge(skin, &pts) <= res + 1e-9);
    assert!(pts.iter().all(|&p| is_on_surface(&shape, p)));
    // the points of the blend lie 3 from the axis of the round at (17, 17)
    let blend: Vec<V3> = pts
        .iter()
        .copied()
        .filter(|p| p[0] > 17.0 + 1e-9 && p[1] > 17.0 + 1e-9 && p[2] > 1e-9 && p[2] < 20.0 - 1e-9)
        .collect();
    assert!(blend.len() >= 5);
    for p in &blend {
        assert!(
            ((p[0] - 17.0).hypot(p[1] - 17.0) - 3.0).abs() < 1e-9,
            "{p:?}"
        );
    }
    // exact volume of a box with one rounded edge: the corner square minus a quarter disc
    let exact = (400.0 - (9.0 - PI * 9.0 / 4.0)) * 20.0;
    assert!((shape.properties().unwrap().volume - exact).abs() < 1e-6);
    let v = volume(&pts, &skin.triangles);
    // the round is 3 wide in a quarter turn: its chords sag at most res^2 / 8 r; it is 20
    // high; the inscribed skin loses at most (arc length) x sag on each of the side and the
    // two caps' arcs, so (3 pi / 2) x 20 x sag x 2 is a safe bound
    let bound = 2.0 * (1.5 * PI * 20.0) * (res * res / (8.0 * 3.0));
    assert!(
        v <= exact + 1e-9 && exact - v <= bound,
        "{} {bound}",
        exact - v
    );
}

#[test]
fn a_sphere_and_a_torus_skin_close_with_the_right_topology() {
    init();
    let sphere = sf_kernel::sphere(7.0, [0.0; 3]).unwrap();
    let res = 2.0;
    let frame = BrepFrame::new(sphere.clone(), res).unwrap();
    let t = topology(frame.skin());
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 2);
    let pts = bare(&frame);
    assert!(pts.iter().all(|p| (dist(*p, [0.0; 3]) - 7.0).abs() < 1e-6));
    // the poles are single points
    for pole in [[0.0, 0.0, 7.0], [0.0, 0.0, -7.0]] {
        assert_eq!(pts.iter().filter(|p| near(**p, pole, 1e-6)).count(), 1);
    }
    let v = volume(&pts, &frame.skin().triangles);
    let exact = 4.0 / 3.0 * PI * 343.0;
    // the facets of circumradius at most res cut a cap of at most res^2 / 2 R off the surface
    assert!(v < exact && exact - v <= 4.0 * PI * 49.0 * res * res / (2.0 * 7.0));

    // a torus has two seams, one round each way, and the Euler number of a ring surface is 0
    let torus = sf_kernel::torus(10.0, 3.0, [0.0; 3], Z).unwrap();
    let frame = BrepFrame::new(torus, 3.0).unwrap();
    let t = topology(frame.skin());
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 0);
}

fn plate_with_hole(width: f64) -> Shape {
    let plate = the_box(width, 40.0, 10.0);
    let hole = sf_kernel::cylinder(5.0, 10.0, [width / 2.0, 20.0, 0.0], Z).unwrap();
    sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap()
}

#[test]
fn a_hole_in_the_top_is_a_trimmed_face_and_the_skin_still_closes() {
    init();
    let shape = plate_with_hole(60.0);
    let frame = BrepFrame::new(shape.clone(), 4.0).unwrap();
    let t = topology(frame.skin());
    assert!(t.closed);
    // a plate with a through hole is a ring: Euler number 0
    assert_eq!(t.euler(), 0);
    let pts = bare(&frame);
    // nothing of the skin is inside the hole
    assert!(pts.iter().all(|p| {
        let d = (p[0] - 30.0).hypot(p[1] - 20.0);
        !(d < 5.0 - 1e-6 && p[2] > 1e-9 && p[2] < 10.0 - 1e-9)
            && !(d < 5.0 - 1e-6 && (p[2] < 1e-9 || p[2] > 10.0 - 1e-9))
    }));
    assert!(pts.iter().all(|&p| is_on_surface(&shape, p)));
}

#[test]
fn a_removed_face_turns_the_anchors_on_it_loose() {
    init();
    let mut frame = BrepFrame::new(plate_with_hole(60.0), 4.0).unwrap();
    let before = bare(&frame);
    // a stroke in the wall of the hole, at mid height on the side facing +x
    let mut layer = Layer::new("wall", StretchMode::AbsoluteDepth);
    layer.stroke(
        frame.skin(),
        &frame,
        Brush {
            centre: [35.0, 20.0, 5.0],
            radius: 4.0,
            depth: -1.0,
        },
    );
    assert!(layer.offset_count() > 0);
    // the anchors strictly inside the wall: on the cylinder of radius 5, between the plates
    let inside_wall = |p: V3| {
        ((p[0] - 30.0).hypot(p[1] - 20.0) - 5.0).abs() < 1e-6 && p[2] > 1e-6 && p[2] < 10.0 - 1e-6
    };
    let wall_anchors: Vec<usize> = (0..before.len())
        .filter(|&k| inside_wall(before[k]))
        .collect();
    assert!(!wall_anchors.is_empty());
    // the hole is filled: the same plate without it
    let lost = frame.replace_shape(the_box(60.0, 40.0, 10.0)).unwrap();
    assert_eq!(lost.len(), 1, "only the wall of the hole has gone");
    let loose = layer.update_loose(frame.skin(), &frame);
    assert!(loose > 0);
    let loose_list = layer.loose_anchors();
    for a in &loose_list {
        assert!(
            inside_wall(before[a[0] as usize]),
            "{a:?} is not in the wall"
        );
    }
    // every stroked anchor strictly in the wall is loose; those on the rim are welded to the
    // top or bottom and stay attached
    for a in &layer.offset_anchors_for_test(frame.skin(), &before, &inside_wall) {
        assert!(layer.is_loose(*a));
    }
    // a place exists exactly when a face it belongs to is still there: the points strictly in
    // the wall have no place, the rims (welded to the top and bottom) keep theirs
    for (k, a) in frame.skin().anchors.iter().enumerate() {
        assert_eq!(
            frame.exists_at(frame.skin().param(*a)),
            !inside_wall(before[k]),
            "{:?}",
            before[k]
        );
    }
    // loose offsets are skipped: the evaluated skin is the bare skin there
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let now = bare(&frame);
    for a in &loose_list {
        let k = a[0] as usize;
        assert!(near(shown[k], now[k], 1e-12));
    }
    // the loose ones can be re-attached to the nearest live anchor, as for any frame
    let moved = layer.reattach_all(frame.skin(), &frame);
    assert_eq!(moved, loose_list.len());
    assert!(layer.loose_anchors().is_empty());
    // and the hole comes back: the anchors are found again
    frame.replace_shape(plate_with_hole(60.0)).unwrap();
    assert!(frame.lost_faces().is_empty());
    assert!(
        wall_anchors
            .iter()
            .all(|&k| frame.exists_at(frame.skin().param(frame.skin().anchors[k])))
    );
}

trait OffsetAnchors {
    fn offset_anchors_for_test(
        &self,
        skin: &sf_sculpt::Skin,
        before: &[V3],
        inside_wall: &dyn Fn(V3) -> bool,
    ) -> Vec<[u32; 3]>;
}

impl OffsetAnchors for Layer {
    /// The anchors strictly in the wall that carry an offset: those the stroke reached
    /// (worked out from the brush: centre (35, 20, 5), radius 4).
    fn offset_anchors_for_test(
        &self,
        skin: &sf_sculpt::Skin,
        before: &[V3],
        inside_wall: &dyn Fn(V3) -> bool,
    ) -> Vec<[u32; 3]> {
        skin.anchors
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                inside_wall(before[*k]) && dist(before[*k], [35.0, 20.0, 5.0]) < 4.0 - 1e-9
            })
            .map(|(_, a)| *a)
            .collect()
    }
}

#[test]
fn the_skin_of_a_box_has_exactly_the_volume_of_the_box_before_and_after_a_change() {
    init();
    let mut frame = BrepFrame::new(the_box(40.0, 30.0, 10.0), 5.0).unwrap();
    let v = |f: &BrepFrame| volume(&bare(f), &f.skin().triangles);
    // a box has flat faces only, so the skin is the box
    assert!((v(&frame) - 40.0 * 30.0 * 10.0).abs() < 1e-6);
    assert!((area(frame.skin(), &bare(&frame)) - 2.0 * (1200.0 + 400.0 + 300.0)).abs() < 1e-6);
    frame.replace_shape(the_box(60.0, 30.0, 10.0)).unwrap();
    assert!((v(&frame) - 60.0 * 30.0 * 10.0).abs() < 1e-6);
}

#[test]
fn a_bump_on_the_side_of_a_cylinder_keeps_its_depth_when_the_cylinder_grows_taller() {
    init();
    let mut frame =
        BrepFrame::new(sf_kernel::cylinder(5.0, 10.0, [0.0; 3], Z).unwrap(), 2.0).unwrap();
    let before = bare(&frame);
    let mut layer = Layer::new("dent", StretchMode::AbsoluteDepth);
    layer.stroke(
        frame.skin(),
        &frame,
        Brush {
            centre: [5.0, 0.0, 5.0],
            radius: 3.0,
            depth: 1.0,
        },
    );
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    assert!(shown.iter().zip(&before).any(|(s, b)| dist(*s, *b) > 0.5));
    let lost = frame
        .replace_shape(sf_kernel::cylinder(5.0, 20.0, [0.0; 3], Z).unwrap())
        .unwrap();
    assert!(lost.is_empty());
    let tall = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    for ((b, s), t) in before.iter().zip(&shown).zip(&tall) {
        // every height doubles and the radial push stays what it was
        let push = [s[0] - b[0], s[1] - b[1], s[2] - b[2]];
        let want = [b[0] + push[0], b[1] + push[1], 2.0 * b[2] + push[2]];
        assert!(near(*t, want, 1e-9), "{b:?} {s:?} -> {t:?}");
    }
}

#[test]
fn the_blend_of_a_fillet_follows_when_the_radius_changes() {
    init();
    let round = |r: f64| {
        let b = the_box(20.0, 20.0, 20.0);
        let e = b
            .edges()
            .unwrap()
            .iter()
            .position(|e| near(e.centre().unwrap(), [20.0, 20.0, 10.0], 1e-6))
            .unwrap();
        sf_kernel::fillet(&b, &[e], r).unwrap()
    };
    let mut frame = BrepFrame::new(round(3.0), 2.0).unwrap();
    let before = bare(&frame);
    let lost = frame.replace_shape(round(5.0)).unwrap();
    assert!(lost.is_empty(), "the blend is found again by its kind");
    let after = bare(&frame);
    let mut on_blend = 0;
    for (b, a) in before.iter().zip(&after) {
        let (dx, dy) = (b[0] - 17.0, b[1] - 17.0);
        if dx > -1e-9 && dy > -1e-9 && (dx.hypot(dy) - 3.0).abs() < 1e-9 && b[2] > 1e-9 {
            // a point of the blend (or of its edges): the same turn round the new axis at
            // (15, 15), at the same height, now 5 from it
            let turn = dy.atan2(dx);
            let want = [15.0 + 5.0 * turn.cos(), 15.0 + 5.0 * turn.sin(), b[2]];
            assert!(near(*a, want, 1e-9), "{b:?} -> {a:?} want {want:?}");
            on_blend += 1;
        }
    }
    assert!(on_blend >= 8, "{on_blend} points on the blend");
}

#[test]
fn a_place_on_a_face_gives_back_its_point_and_the_nearest_place_of_a_point() {
    init();
    let frame = BrepFrame::new(the_box(40.0, 30.0, 10.0), 5.0).unwrap();
    let p = frame.param_of([12.0, 7.0, 25.0]);
    // the nearest point of the box to a point above the top face is straight below it
    assert!(near(frame.at(p), [12.0, 7.0, 10.0], 1e-9));
    assert!(near(frame.normal_at(p), [0.0, 0.0, 1.0], 1e-9));
    assert!(frame.exists_at(p));
    // a place that is not an anchor's is looked at again after the body changes
    let mut wide = BrepFrame::new(the_box(40.0, 30.0, 10.0), 5.0).unwrap();
    let r = wide.param_of([12.0, 7.0, 25.0]);
    assert!(near(wide.at(r), [12.0, 7.0, 10.0], 1e-9));
    wide.replace_shape(the_box(60.0, 30.0, 10.0)).unwrap();
    assert!(
        near(wide.at(r), [18.0, 7.0, 10.0], 1e-9),
        "{:?}",
        wide.at(r)
    );
    // a point far outside the +x side
    let q = frame.param_of([100.0, 20.0, 5.0]);
    assert!(near(frame.at(q), [40.0, 20.0, 5.0], 1e-9));
    assert!(near(frame.normal_at(q), [1.0, 0.0, 0.0], 1e-9));
    // the tangents of a plane face span the face: one unit of the normalised parameter is the
    // whole side of the face's parameter box
    let [tu, tv] = frame.raw_tangents(p);
    let len = |a: V3| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let mut sides = [len(tu), len(tv)];
    sides.sort_by(f64::total_cmp);
    assert!((sides[0] - 30.0).abs() < 1e-6 && (sides[1] - 40.0).abs() < 1e-6);
    assert!(frame.raw_tangents(p)[0].iter().all(|c| c.is_finite()));
}

#[test]
fn bad_input_is_refused_with_a_message() {
    init();
    assert!(BrepFrame::new(the_box(1.0, 1.0, 1.0), 0.0).is_err());
    assert!(BrepFrame::new(the_box(1.0, 1.0, 1.0), f64::NAN).is_err());
    assert!(BrepFrame::new(Shape::null(), 1.0).is_err());
}

#[test]
fn a_brush_made_after_a_change_is_placed_on_the_changed_body() {
    init();
    let mut frame = BrepFrame::new(the_box(40.0, 30.0, 10.0), 5.0).unwrap();
    // one stroke at the middle of the top, so the place is looked at once
    let mut first = Layer::new("a", StretchMode::AbsoluteDepth);
    let brush = |x: f64| Brush {
        centre: [x, 15.0, 10.0],
        radius: 6.0,
        depth: 2.0,
    };
    first.stroke(frame.skin(), &frame, brush(20.0));
    frame.replace_shape(the_box(60.0, 30.0, 10.0)).unwrap();
    // the same relative place on the wider box is x = 30: a stroke there must lift the points
    // round x = 30, not those round the old x = 20
    let mut second = Layer::new("b", StretchMode::AbsoluteDepth);
    second.stroke(frame.skin(), &frame, brush(30.0));
    let pts = bare(&frame);
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&second));
    let mut lifted = 0;
    for (b, s) in pts.iter().zip(&shown) {
        let top = (b[2] - 10.0).abs() < 1e-9;
        let lift = if top {
            2.0 * falloff(dist(*b, [30.0, 15.0, 10.0]), 6.0)
        } else {
            0.0
        };
        assert!(near(*s, [b[0], b[1], b[2] + lift], 1e-9), "{b:?} {s:?}");
        lifted += usize::from(lift > 0.0);
    }
    assert!(lifted >= 3);
}

#[test]
fn a_box_that_becomes_a_cylinder_keeps_the_caps_and_loses_the_four_sides() {
    init();
    let mut frame = BrepFrame::new(the_box(20.0, 20.0, 10.0), 5.0).unwrap();
    let lost = frame
        .replace_shape(sf_kernel::cylinder(10.0, 10.0, [10.0, 10.0, 0.0], Z).unwrap())
        .unwrap();
    // the top and bottom (normals up and down) are found; no flat face looks along x or y now
    assert_eq!(lost.len(), 4, "{lost:?}");
    for f in 0..frame.face_count() {
        let reference = frame.face_reference(f).unwrap();
        let n = reference.normal.unwrap();
        assert_eq!(frame.face_exists(f), n[2].abs() > 0.5, "face {f} {n:?}");
        // a place on a face that has gone does not exist either
        let place = frame.param_on_face(f, 0.123, 0.377);
        assert_eq!(frame.exists_at(place), frame.face_exists(f));
    }
}

#[test]
fn two_old_faces_never_end_up_on_the_same_new_face() {
    init();
    // a block with a smaller block on top: two faces look up (z = 10 and z = 15)
    let block = the_box(20.0, 20.0, 10.0);
    let step = sf_kernel::box_shape(10.0, 10.0, 5.0, [0.0, 0.0, 10.0], false).unwrap();
    let stepped = sf_kernel::boolean(&block, &step, BoolOp::Join).unwrap();
    let mut frame = BrepFrame::new(stepped, 5.0).unwrap();
    let ups = (0..frame.face_count())
        .filter(|&f| {
            frame
                .face_reference(f)
                .unwrap()
                .normal
                .is_some_and(|n| n[2] > 0.5)
        })
        .count();
    assert_eq!(ups, 2);
    // the step is removed: one face looks up now, and only one old face may claim it
    frame.replace_shape(the_box(20.0, 20.0, 10.0)).unwrap();
    let live: Vec<&Shape> = (0..frame.face_count())
        .filter_map(|f| frame.face_shape(f))
        .collect();
    for (i, a) in live.iter().enumerate() {
        for b in &live[i + 1..] {
            assert!(!a.same_as(b), "two old faces claim one new face");
        }
    }
    assert!(live.len() <= 6);
}

#[test]
fn a_rotated_torus_far_from_the_origin_still_welds_into_one_surface() {
    init();
    let torus = sf_kernel::torus(10.0, 3.0, [0.0; 3], Z).unwrap();
    let turned = sf_kernel::rotate(&torus, [0.0; 3], [1.0, 2.0, 3.0], 37.0).unwrap();
    let moved = sf_kernel::translate(&turned, [1000.0, -2000.0, 3000.0]).unwrap();
    let frame = BrepFrame::new(moved, 3.0).unwrap();
    let t = topology(frame.skin());
    assert!(t.closed, "worst edge use {}", t.worst_edge_use);
    assert_eq!(t.euler(), 0);
}

#[test]
fn a_sphere_can_be_skinned_finely_and_no_edge_is_longer_than_asked() {
    init();
    // a skin finer than about 3 mm on a sphere of radius 25 used to fail near the poles: the
    // middle of the (u, v) of an edge across a pole is on the far side of the sphere
    let sphere = sf_kernel::sphere(25.0, [0.0; 3]).unwrap();
    for res in [3.0, 2.0, 1.0] {
        let frame = BrepFrame::new(sphere.clone(), res).unwrap();
        let t = topology(frame.skin());
        assert!(t.closed, "res {res}: worst edge use {}", t.worst_edge_use);
        assert_eq!(t.euler(), 2, "res {res}");
        let pts = bare(&frame);
        assert!(
            pts.iter().all(|p| (dist(*p, [0.0; 3]) - 25.0).abs() < 1e-6),
            "res {res}: a point is off the sphere"
        );
        let longest = frame
            .skin()
            .triangles
            .iter()
            .flat_map(|t| (0..3).map(move |k| (t[k] as usize, t[(k + 1) % 3] as usize)))
            .map(|(a, b)| dist(pts[a], pts[b]))
            .fold(0.0, f64::max);
        assert!(longest <= res * (1.0 + 1e-9), "res {res}: edge {longest}");
        // the finer the skin the nearer its volume to the sphere's, and never over it
        let v = volume(&pts, &frame.skin().triangles);
        let exact = 4.0 / 3.0 * PI * 25.0_f64.powi(3);
        assert!(
            v < exact && exact - v <= 4.0 * PI * 625.0 * res * res / (2.0 * 25.0),
            "res {res}"
        );
    }
}

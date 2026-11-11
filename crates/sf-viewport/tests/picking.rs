#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Picking: which face, edge and body is under a pixel, against a plain CPU z-buffer written
//! for the test and sharing nothing with the shader.

mod common;

use common::*;
use sf_render::StandardView::*;
use sf_viewport::{Element, Pick};

const SIZE: (u32, u32) = (640, 480);

fn models() -> Vec<(String, Vec<sf_viewport::Body>)> {
    let mut m: Vec<(String, Vec<sf_viewport::Body>)> = solids()
        .into_iter()
        .map(|(n, b)| (n.to_owned(), b))
        .collect();
    m.push(("bucket".into(), vec![bucket()]));
    m.push(("excavator".into(), excavator().clone()));
    m
}

#[test]
fn the_id_picture_agrees_with_the_cpu_z_buffer_and_random_pixels_pick_the_same_face() {
    let gpu = software();
    let mut total = 0usize;
    let mut agree = 0usize;
    let mut sampled = 0usize;
    let mut right = 0usize;
    for (name, bodies) in models() {
        let mut vp = viewport(&gpu);
        vp.sync(&bodies);
        for (view, perspective) in [(Iso, true), (Front, false), (Right, true)] {
            let (_, cam) = camera_for(&bodies, view, perspective, SIZE);
            let reference = reference_ids(&bodies, &cam, SIZE);
            let ids = vp.id_image(SIZE, &cam);
            // whole picture: pixels the GPU gave to an edge line are not about faces
            for (i, want) in reference.who.iter().enumerate() {
                let [b, e] = ids[i];
                if b != 0 && e >> 30 == 2 {
                    continue;
                }
                total += 1;
                let got = (b != 0).then(|| (b - 1, e & 0x3fff_ffff));
                agree += usize::from(got == *want);
            }
            // 40 random pixels well inside a face of the reference
            let mut rng = Lcg(7 + sampled as u64);
            let mut found = 0;
            let mut tries = 0;
            while found < 40 && tries < 20_000 {
                tries += 1;
                let (x, y) = (
                    rng.below(u64::from(SIZE.0)) as u32,
                    rng.below(u64::from(SIZE.1)) as u32,
                );
                let at = |x: u32, y: u32| reference.who[(y * SIZE.0 + x) as usize];
                let Some(here) = at(x, y) else { continue };
                if x < 3 || y < 3 || x + 3 >= SIZE.0 || y + 3 >= SIZE.1 {
                    continue;
                }
                let interior = (-2i32..=2).all(|dy| {
                    (-2i32..=2)
                        .all(|dx| at((x as i32 + dx) as u32, (y as i32 + dy) as u32) == Some(here))
                });
                if !interior {
                    continue;
                }
                found += 1;
                sampled += 1;
                let got = vp.pick(SIZE, &cam, x, y, 0);
                let want = Pick {
                    body: here.0,
                    element: Element::Face(here.1),
                };
                if got == Some(want) {
                    right += 1;
                } else {
                    println!("{name} {view:?} ({x},{y}): got {got:?}, want {want:?}");
                }
            }
            assert!(found >= 20, "{name} {view:?}: only {found} interior pixels");
        }
    }
    let whole = agree as f64 / total as f64;
    let sample = right as f64 / sampled as f64;
    println!(
        "id picture: {agree}/{total} pixels equal ({whole:.4}); random interior pixels: {right}/{sampled} ({sample:.4})"
    );
    assert!(whole >= 0.99, "whole picture {whole}");
    assert!(sample >= 0.99, "random pixels {sample}");
}

#[test]
fn aiming_at_an_edge_gives_that_edge() {
    let gpu = software();
    let bodies = excavator().clone();
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, true, SIZE);
    let reference = reference_ids(&bodies, &cam, SIZE);
    let proj = Projector::new(&cam, SIZE);
    // every edge as segments on the screen, to leave out aims where another edge passes close
    let mut segments: Vec<(u32, usize, [f64; 4])> = Vec::new();
    for b in &bodies {
        for (ei, pts) in b.edges.iter().enumerate() {
            for w in pts.windows(2) {
                if let (Some(p), Some(q)) = (proj.project(w[0]), proj.project(w[1])) {
                    segments.push((b.id, ei, [p.0, p.1, q.0, q.1]));
                }
            }
        }
    }
    let near_other = |x: f64, y: f64, body: u32, edge: usize| {
        segments.iter().any(|(b, e, s)| {
            if *b == body && *e == edge {
                return false;
            }
            let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (((x - s[0]) * dx + (y - s[1]) * dy) / len2).clamp(0.0, 1.0)
            };
            let (cx, cy) = (s[0] + t * dx, s[1] + t * dy);
            (cx - x).hypot(cy - y) < 3.0
        })
    };
    let (mut tried, mut got_edge, mut right) = (0, 0, 0);
    let mut rng = Lcg(99);
    let mut guard = 0;
    while tried < 150 && guard < 100_000 {
        guard += 1;
        let b = &bodies[rng.below(bodies.len() as u64) as usize];
        if b.edges.is_empty() {
            continue;
        }
        let ei = rng.below(b.edges.len() as u64) as usize;
        let pts = &b.edges[ei];
        if pts.len() < 2 {
            continue;
        }
        let k = rng.below(pts.len() as u64 - 1) as usize;
        let mid = [0, 1, 2].map(|i| (pts[k][i] + pts[k + 1][i]) / 2.0);
        let Some((x, y, z)) = proj.project(mid) else {
            continue;
        };
        if x < 3.0 || y < 3.0 || x > f64::from(SIZE.0) - 4.0 || y > f64::from(SIZE.1) - 4.0 {
            continue;
        }
        let i = (y as u32 * SIZE.0 + x as u32) as usize;
        // in front of everything the reference drew there, with room for rounding
        if z > reference.depth[i] + 0.0001 * cam.far {
            continue;
        }
        if near_other(x, y, b.id, ei) {
            continue;
        }
        tried += 1;
        let got = vp.pick(SIZE, &cam, x as u32, y as u32, 2);
        if let Some(Pick {
            element: Element::Edge(_),
            ..
        }) = got
        {
            got_edge += 1;
        }
        if got
            == Some(Pick {
                body: b.id,
                element: Element::Edge(ei as u32),
            })
        {
            right += 1;
        } else if std::env::var("SF_DEBUG").is_ok() {
            let exact = vp.pick(SIZE, &cam, x as u32, y as u32, 0);
            println!(
                "wanted body {} edge {ei} at ({x:.1},{y:.1}) z {z:.1} ref depth {:.1}: got {got:?}, exact pixel {exact:?}",
                b.id, reference.depth[i]
            );
        }
    }
    println!("edges: {tried} aimed at, {got_edge} gave an edge, {right} the right one");
    assert!(tried >= 100);
    assert!(got_edge as f64 / tried as f64 >= 0.9, "{got_edge}/{tried}");
    assert!(right as f64 / tried as f64 >= 0.95, "{right}/{tried}");
}

#[test]
fn nothing_is_picked_where_nothing_is_and_outside_the_picture() {
    let gpu = software();
    let bodies = solids().remove(0).1;
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, false, SIZE);
    assert_eq!(vp.pick(SIZE, &cam, 2, 2, 2), None);
    assert_eq!(vp.pick(SIZE, &cam, SIZE.0, 5, 2), None);
    assert!(vp.pick(SIZE, &cam, SIZE.0 / 2, SIZE.1 / 2, 2).is_some());
}

#[test]
fn a_pointer_a_little_beside_an_edge_still_gets_it_within_the_radius_and_not_without() {
    let gpu = software();
    let bodies = excavator().clone();
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, true, SIZE);
    let reference = reference_ids(&bodies, &cam, SIZE);
    let proj = Projector::new(&cam, SIZE);
    let mut segments: Vec<(u32, usize, [f64; 4])> = Vec::new();
    for b in &bodies {
        for (ei, pts) in b.edges.iter().enumerate() {
            for w in pts.windows(2) {
                if let (Some(p), Some(q)) = (proj.project(w[0]), proj.project(w[1])) {
                    segments.push((b.id, ei, [p.0, p.1, q.0, q.1]));
                }
            }
        }
    }
    let distance = |x: f64, y: f64, s: &[f64; 4]| {
        let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((x - s[0]) * dx + (y - s[1]) * dy) / len2).clamp(0.0, 1.0)
        };
        (s[0] + t * dx - x).hypot(s[1] + t * dy - y)
    };
    let (mut tried, mut with_radius, mut without) = (0, 0, 0);
    let mut rng = Lcg(5);
    let mut guard = 0;
    while tried < 100 && guard < 200_000 {
        guard += 1;
        let (body, ei, s) = segments[rng.below(segments.len() as u64) as usize];
        let len = (s[2] - s[0]).hypot(s[3] - s[1]);
        if len < 12.0 {
            continue;
        }
        // a point two pixels to the side of the middle of the segment
        let (mx, my) = ((s[0] + s[2]) / 2.0, (s[1] + s[3]) / 2.0);
        let (nx, ny) = (-(s[3] - s[1]) / len, (s[2] - s[0]) / len);
        let (ax, ay) = (mx + 2.0 * nx, my + 2.0 * ny);
        if ax < 8.0 || ay < 8.0 || ax > f64::from(SIZE.0) - 9.0 || ay > f64::from(SIZE.1) - 9.0 {
            continue;
        }
        // the segment must be the nearest thing in the neighbourhood, and not hidden: in
        // front of what the reference has at the pixel it crosses
        if segments
            .iter()
            .any(|(b, e, o)| (*b, *e) != (body, ei) && distance(ax, ay, o) < 7.0)
        {
            continue;
        }
        let mid3 = {
            let b = &bodies[body as usize];
            let pts = &b.edges[ei];
            // the polyline segment whose projection is `s`
            let k = pts
                .windows(2)
                .position(|w| {
                    proj.project(w[0])
                        .is_some_and(|p| (p.0 - s[0]).abs() < 1e-9 && (p.1 - s[1]).abs() < 1e-9)
                })
                .unwrap();
            [0, 1, 2].map(|i| (pts[k][i] + pts[k + 1][i]) / 2.0)
        };
        let (px, py, pz) = proj.project(mid3).unwrap();
        let i = (py as u32 * SIZE.0 + px as u32) as usize;
        if pz > reference.depth[i] + 0.0001 * cam.far {
            continue;
        }
        tried += 1;
        let want = Pick {
            body,
            element: Element::Edge(ei as u32),
        };
        if vp.pick(SIZE, &cam, ax as u32, ay as u32, 3) == Some(want) {
            with_radius += 1;
        }
        if vp.pick(SIZE, &cam, ax as u32, ay as u32, 0) == Some(want) {
            without += 1;
        }
    }
    println!(
        "edges aimed at from 2 px away: {tried}; right with radius 3: {with_radius}; right with radius 0: {without}"
    );
    assert!(tried >= 50, "{tried}");
    assert!(
        with_radius as f64 / tried as f64 >= 0.9,
        "{with_radius}/{tried}"
    );
    assert!(
        without as f64 / tried as f64 <= 0.2,
        "{without}/{tried}: radius 0 should miss a line 2 px away"
    );
}

#[test]
fn outside_the_picture_nothing_is_picked_even_when_the_model_fills_it() {
    let gpu = software();
    let bodies = solids().remove(0).1;
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (mut orbit, _) = camera_for(&bodies, Front, false, SIZE);
    orbit.distance *= 0.2; // close enough that the box covers every pixel
    let cam = orbit.camera_for(sf_viewport::bounds_of(&bodies));
    assert!(vp.pick(SIZE, &cam, 100, 100, 0).is_some());
    assert_eq!(vp.pick(SIZE, &cam, SIZE.0, 100, 0), None);
    assert_eq!(vp.pick(SIZE, &cam, 100, SIZE.1, 0), None);
    assert!(vp.pick(SIZE, &cam, SIZE.0 - 1, SIZE.1 - 1, 0).is_some());
}

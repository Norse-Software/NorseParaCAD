#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Picking on the processor in a perspective view: a pointer on any place of an edge that is seen
//! picks that edge, also in the middle of an edge that leans away from the eye (whose depth does
//! not go straight across the screen). Checked against the orthographic view too. (F13.5c.)

mod common;

use common::*;
use sf_render::StandardView::Iso;
use sf_viewport::{Element, pick_cpu};

const SIZE: (u32, u32) = (600, 400);

#[test]
fn every_seen_place_of_every_edge_of_a_box_picks_that_edge_in_both_projections() {
    let (_, bodies) = solids().into_iter().find(|(n, _)| *n == "box").unwrap();
    for perspective in [true, false] {
        let (orbit, cam) = camera_for(&bodies, Iso, perspective, SIZE);
        let reference = reference_ids(&bodies, &cam, SIZE);
        let (w, h) = (f64::from(SIZE.0), f64::from(SIZE.1));
        let mut checked = 0;
        for (k, e) in bodies[0].edges.iter().enumerate() {
            let (a, b) = (e[0], e[e.len() - 1]);
            for t in [0.2, 0.35, 0.5, 0.65, 0.8] {
                let p = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
                let (x, y, z) = orbit.project(p, w, h).unwrap();
                // behind the box: every pixel round it has something nearer
                let hidden = (-1i32..=1).all(|dy| {
                    (-1i32..=1).all(|dx| {
                        let i = ((y as i32 + dy) as u32 * SIZE.0 + (x as i32 + dx) as u32) as usize;
                        z > reference.depth[i] + 0.0001 * cam.far
                    })
                });
                if hidden {
                    continue;
                }
                checked += 1;
                let got = pick_cpu(bodies.iter(), &orbit, w, h, x, y, 3.0);
                assert_eq!(
                    got.map(|g| g.element),
                    Some(Element::Edge(k as u32)),
                    "perspective {perspective}: edge {k} at {t} of the way ({x:.1}, {y:.1})"
                );
            }
        }
        assert!(checked >= 40, "only {checked} places seen");
    }
}

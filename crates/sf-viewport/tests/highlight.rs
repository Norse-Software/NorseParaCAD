#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several things selected at once are all lit: two edges of a box show the colour of a selected
//! edge where they are drawn while the others keep the plain edge colour, and a mark far down a
//! long list (past the sixteen the view once had room for) is drawn too. (F13.5c.)

mod common;

use common::*;
use sf_render::StandardView::Iso;
use sf_viewport::{Element, Highlight, Mark};

const SIZE: (u32, u32) = (400, 300);

/// The colour of a selected edge, orange: much red, some green, hardly any blue.
fn orange(p: [u8; 3]) -> bool {
    p[0] > 200 && (70..170).contains(&p[1]) && p[2] < 60
}

/// The plain edge colour is blue; the body is orange-brown, whose red is above its blue.
fn plain_edge(p: [u8; 3]) -> bool {
    p[2] > p[0]
}

/// The edges of the box whose middles are seen (no face in front of them), with where on the
/// picture the middle is.
fn visible_middles(
    bodies: &[sf_viewport::Body],
    cam: &sf_render::Camera,
) -> Vec<(usize, (i32, i32))> {
    let proj = Projector::new(cam, SIZE);
    let reference = reference_ids(bodies, cam, SIZE);
    let mut out = Vec::new();
    for (k, e) in bodies[0].edges.iter().enumerate() {
        let (a, b) = (e[0], e[e.len() - 1]);
        let mid = [0, 1, 2].map(|i| (a[i] + b[i]) / 2.0);
        let (x, y, z) = proj.project(mid).unwrap();
        let hidden = (-1i32..=1).all(|dy| {
            (-1i32..=1).all(|dx| {
                let i = ((y as i32 + dy) as u32 * SIZE.0 + (x as i32 + dx) as u32) as usize;
                z > reference.depth[i] + 0.0001 * cam.far
            })
        });
        if !hidden {
            out.push((k, (x as i32, y as i32)));
        }
    }
    out
}

fn any_near(pic: &[[u8; 3]], (x, y): (i32, i32), f: impl Fn([u8; 3]) -> bool) -> bool {
    (-1i32..=1).any(|dy| {
        (-1i32..=1).any(|dx| f(pic[((y + dy) as u32 * SIZE.0 + (x + dx) as u32) as usize]))
    })
}

fn selected_edge(body: u32, k: usize) -> Highlight {
    Highlight {
        body,
        element: Some(Element::Edge(k as u32)),
        mark: Mark::Selected,
    }
}

#[test]
fn two_selected_edges_are_both_lit_and_the_rest_are_not() {
    let gpu = software();
    let (_, bodies) = solids().into_iter().find(|(n, _)| *n == "box").unwrap();
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, false, SIZE);
    let seen = visible_middles(&bodies, &cam);
    assert!(seen.len() >= 6, "{} edges seen", seen.len());
    let id = bodies[0].id;
    let (a, b) = (seen[0], seen[seen.len() - 1]);
    vp.set_highlights(&[selected_edge(id, a.0), selected_edge(id, b.0)]);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    dump("two-edges", &pic, SIZE);
    for (k, at) in &seen {
        let lit = *k == a.0 || *k == b.0;
        if lit {
            assert!(any_near(&pic, *at, orange), "edge {k} at {at:?} is not lit");
        } else {
            assert!(
                any_near(&pic, *at, plain_edge) && !any_near(&pic, *at, orange),
                "edge {k} at {at:?} should be plain"
            );
        }
    }
    // with nothing selected, no edge is lit
    vp.set_highlights(&[]);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    for (k, at) in &seen {
        assert!(
            !any_near(&pic, *at, orange),
            "edge {k} lit with nothing selected"
        );
    }
}

#[test]
fn a_mark_far_down_a_long_list_is_still_drawn() {
    let gpu = software();
    let (_, bodies) = solids().into_iter().find(|(n, _)| *n == "box").unwrap();
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, false, SIZE);
    let seen = visible_middles(&bodies, &cam);
    let (k, at) = seen[0];
    // forty marks of a body that is not there, then the edge
    let mut marks: Vec<Highlight> = (0..40).map(|n| selected_edge(999, n)).collect();
    marks.push(selected_edge(bodies[0].id, k));
    vp.set_highlights(&marks);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    assert!(any_near(&pic, at, orange), "the 41st mark is not drawn");
    // every edge of the box selected at once, after twenty marks of nothing: all are lit
    let mut marks: Vec<Highlight> = (0..20).map(|n| selected_edge(999, n)).collect();
    marks.extend((0..bodies[0].edges.len()).map(|e| selected_edge(bodies[0].id, e)));
    assert!(marks.len() > 16);
    vp.set_highlights(&marks);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    for (k, at) in &seen {
        assert!(any_near(&pic, *at, orange), "edge {k} at {at:?} is not lit");
    }
}

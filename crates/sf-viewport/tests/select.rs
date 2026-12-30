#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Select other (everything under the pointer, front to back) and window and crossing selection.
//! The bodies are made by hand, seen straight from above with a parallel camera, so where each
//! corner lands in the picture is worked out here from the camera's numbers alone (the picture is
//! `view_height` tall at a scale of `H / view_height` pixels per millimetre, centred on the
//! target), not by the code under test.

use sf_kernel::mesh::FaceMesh;
use sf_viewport::select::{Grain, Mode, next_after, picks_under, window_select};
use sf_viewport::{Body, Element, OrbitCamera, Pick, pick_cpu};

const W: f64 = 600.0;
const H: f64 = 400.0;

/// A flat square from (x0, y0) to (x1, y1) at height z, as one face, with its four sides as edges.
fn square(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> (FaceMesh, Vec<Vec<[f64; 3]>>) {
    let c = [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
    let face = FaceMesh {
        deflection: 0.0,
        positions: c.iter().flatten().copied().collect(),
        normals: [[0.0, 0.0, 1.0]; 4].iter().flatten().copied().collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let edges = (0..4).map(|k| vec![c[k], c[(k + 1) % 4]]).collect();
    (face, edges)
}

/// A body of two squares one above the other (a slab with no sides): face 0 on top at `top`,
/// face 1 below at `bottom`; edges 0 to 3 round the top, 4 to 7 round the bottom.
fn slab(id: u32, x0: f64, y0: f64, x1: f64, y1: f64, top: f64, bottom: f64) -> Body {
    let (f0, e0) = square(x0, y0, x1, y1, top);
    let (f1, e1) = square(x0, y0, x1, y1, bottom);
    Body {
        id,
        name: format!("slab {id}"),
        colour: [200, 200, 200],
        revision: 1,
        faces: vec![Some(f0), Some(f1)],
        edges: e0.into_iter().chain(e1).collect(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// From above, parallel, the target at (10, 10, 0), 100 mm from it.
fn top_camera(perspective: bool) -> OrbitCamera {
    OrbitCamera {
        perspective,
        target: [10.0, 10.0, 0.0],
        towards: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        distance: 100.0,
        ..OrbitCamera::default()
    }
}

/// Where a point of the world is in the picture of the camera from above, worked out by hand:
/// x to the right, y up the world is up the picture, `H / view_height` pixels per millimetre.
fn px(c: &OrbitCamera, x: f64, y: f64) -> (f64, f64) {
    let s = H / c.view_height();
    (
        W / 2.0 + (x - c.target[0]) * s,
        H / 2.0 - (y - c.target[1]) * s,
    )
}

fn pick(body: u32, e: Element) -> Pick {
    Pick { body, element: e }
}

/// Slab 1 (0..20 square, 10 high, top at z 10) over slab 2 (5..15, top at -5, bottom at -8).
fn stack() -> Vec<Body> {
    vec![
        slab(1, 0.0, 0.0, 20.0, 20.0, 10.0, 0.0),
        slab(2, 5.0, 5.0, 15.0, 15.0, -5.0, -8.0),
    ]
}

#[test]
fn everything_under_the_pointer_comes_front_to_back() {
    for perspective in [false, true] {
        let (b, c) = (stack(), top_camera(perspective));
        // the middle: four faces one under the other, no edge near
        let (x, y) = px(&c, 10.0, 10.0);
        let got = picks_under(&b, &c, W, H, x, y, 6.0);
        assert_eq!(
            got,
            vec![
                pick(1, Element::Face(0)),
                pick(1, Element::Face(1)),
                pick(2, Element::Face(0)),
                pick(2, Element::Face(1)),
            ],
            "perspective {perspective}"
        );
        // the first is what a click picks
        assert_eq!(
            pick_cpu(&b, &c, W, H, x, y, 6.0),
            Some(got[0]),
            "perspective {perspective}"
        );
    }
}

#[test]
fn an_edge_comes_before_the_face_it_bounds_and_hidden_edges_are_listed_too() {
    let (b, c) = (stack(), top_camera(false));
    // on the left side of slab 1 (x = 0), at y = 10: the top's edge 3 (from (0,20) to (0,0)) and
    // the bottom's edge 7 lie there one under the other; slab 2 is far away (5 mm is many pixels)
    let (x, y) = px(&c, 0.0, 10.0);
    let got = picks_under(&b, &c, W, H, x + 1.0, y, 6.0);
    assert_eq!(
        got,
        vec![
            pick(1, Element::Edge(3)),
            pick(1, Element::Face(0)),
            pick(1, Element::Edge(7)),
            pick(1, Element::Face(1)),
        ]
    );
    // just outside the slab: only the two edges, the top one first
    let got = picks_under(&b, &c, W, H, x - 2.0, y, 6.0);
    assert_eq!(
        got,
        vec![pick(1, Element::Edge(3)), pick(1, Element::Edge(7))]
    );
    // further out than the reach: nothing
    assert!(picks_under(&b, &c, W, H, x - 7.0, y, 6.0).is_empty());
}

#[test]
fn the_first_under_the_pointer_is_what_a_click_picks_across_the_picture() {
    // a differential check against the click's own pick, over a grid of pixels in both projections
    for perspective in [false, true] {
        let (b, c) = (stack(), top_camera(perspective));
        let mut compared = 0;
        for i in 0..30 {
            for j in 0..20 {
                let (x, y) = (i as f64 * 20.0 + 3.0, j as f64 * 20.0 + 7.0);
                let first = picks_under(&b, &c, W, H, x, y, 4.0).first().copied();
                let click = pick_cpu(&b, &c, W, H, x, y, 4.0);
                // the click takes the edge nearest in pixels; the list puts the nearest in depth
                // first: they agree whenever the click finds a face or nothing
                if !matches!(click.map(|p| p.element), Some(Element::Edge(_))) {
                    assert_eq!(first, click, "at {x}, {y}, perspective {perspective}");
                    compared += 1;
                } else {
                    assert!(matches!(first.map(|p| p.element), Some(Element::Edge(_))));
                }
            }
        }
        assert!(compared > 500, "{compared}");
    }
}

#[test]
fn clicking_again_steps_to_the_next_and_round() {
    let list = [1, 2, 3];
    assert_eq!(next_after(&list, None), Some(1));
    assert_eq!(next_after(&list, Some(1)), Some(2));
    assert_eq!(next_after(&list, Some(3)), Some(1));
    // something not under the pointer starts again at the front
    assert_eq!(next_after(&list, Some(9)), Some(1));
    assert_eq!(next_after::<i32>(&[], Some(1)), None);
}

#[test]
fn left_to_right_is_a_window_right_to_left_a_crossing() {
    assert_eq!(Mode::from_drag(10.0, 50.0), Mode::Window);
    assert_eq!(Mode::from_drag(50.0, 10.0), Mode::Crossing);
}

/// The rectangle round the world square (x0, y0) to (x1, y1), as pixel corners.
fn rect(c: &OrbitCamera, x0: f64, y0: f64, x1: f64, y1: f64) -> [f64; 4] {
    let (a, b) = px(c, x0, y0);
    let (p, q) = px(c, x1, y1);
    [a, b, p, q]
}

#[test]
fn a_window_takes_what_is_wholly_inside_a_crossing_also_what_it_cuts() {
    // slab 1 0..20, slab 2 5..15 under it; a third slab 30..40 to the right
    let mut b = stack();
    b.push(slab(3, 30.0, 0.0, 40.0, 10.0, 2.0, 1.0));
    let c = top_camera(false);
    // round slab 2 with 1 mm to spare, inside slab 1
    let r = rect(&c, 4.0, 4.0, 16.0, 16.0);
    let faces = |m| window_select(&b, &c, W, H, r, m, Grain::Faces);
    assert_eq!(
        faces(Mode::Window),
        vec![(2, Some(Element::Face(0))), (2, Some(Element::Face(1)))]
    );
    // the crossing also has slab 1's two faces, which reach out past the rectangle
    assert_eq!(
        faces(Mode::Crossing),
        vec![
            (1, Some(Element::Face(0))),
            (1, Some(Element::Face(1))),
            (2, Some(Element::Face(0))),
            (2, Some(Element::Face(1))),
        ]
    );
    // edges: slab 2's eight lie inside; slab 1's sides are all outside the rectangle, and none
    // of them crosses it either
    let edges = |m| window_select(&b, &c, W, H, r, m, Grain::Edges);
    let two: Vec<_> = (0..8).map(|k| (2, Some(Element::Edge(k)))).collect();
    assert_eq!(edges(Mode::Window), two);
    assert_eq!(edges(Mode::Crossing), two);
    // whole bodies
    let bodies = |r, m| window_select(&b, &c, W, H, r, m, Grain::Bodies);
    assert_eq!(bodies(r, Mode::Window), vec![(2, None)]);
    assert_eq!(bodies(r, Mode::Crossing), vec![(1, None), (2, None)]);
    // a rectangle round everything, drawn from its other corner: every body
    let all = rect(&c, 45.0, 25.0, -5.0, -5.0);
    assert_eq!(
        bodies(all, Mode::Window),
        vec![(1, None), (2, None), (3, None)]
    );
}

#[test]
fn a_crossing_takes_an_edge_its_side_cuts_though_no_corner_is_inside() {
    let b = vec![slab(1, 0.0, 0.0, 20.0, 20.0, 10.0, 0.0)];
    let c = top_camera(false);
    // a thin rectangle across the middle of the slab, wider than it: it cuts the left and right
    // sides (edges 1 and 3 on top, 5 and 7 below) and holds no corner
    let r = rect(&c, -2.0, 9.0, 22.0, 11.0);
    let edges = |m| window_select(&b, &c, W, H, r, m, Grain::Edges);
    assert!(edges(Mode::Window).is_empty());
    assert_eq!(
        edges(Mode::Crossing),
        [1, 3, 5, 7].map(|k| (1, Some(Element::Edge(k)))).to_vec()
    );
    // a rectangle in the middle of the face that touches no edge: the face is crossed (it holds
    // the rectangle though none of its corners is inside), nothing lies wholly inside
    let mid = rect(&c, 8.0, 8.0, 12.0, 12.0);
    assert_eq!(
        window_select(&b, &c, W, H, mid, Mode::Crossing, Grain::Faces),
        vec![(1, Some(Element::Face(0))), (1, Some(Element::Face(1)))]
    );
    assert!(window_select(&b, &c, W, H, mid, Mode::Window, Grain::Faces).is_empty());
    assert!(window_select(&b, &c, W, H, mid, Mode::Crossing, Grain::Edges).is_empty());
}

#[test]
fn a_crossing_misses_a_triangle_beside_the_rectangle_across_its_long_side() {
    // a right triangle with corners (0,0), (20,0), (0,20): its long side runs from (20,0) to
    // (0,20). A rectangle from (12,12) to (16,16) lies beyond that side (x + y > 20 everywhere in
    // it) though inside the triangle's box: only the triangle's own sides can tell
    let corners = [[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [0.0, 20.0, 0.0]];
    let body = Body {
        id: 4,
        name: "wedge".into(),
        colour: [1, 2, 3],
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: corners.iter().flatten().copied().collect(),
            normals: [[0.0, 0.0, 1.0]; 3].iter().flatten().copied().collect(),
            indices: vec![0, 1, 2],
        })],
        edges: vec![],
        surface: None,
        face_surfaces: Default::default(),
    };
    let c = top_camera(false);
    let beyond = rect(&c, 12.0, 12.0, 16.0, 16.0);
    let b = [body];
    assert!(window_select(&b, &c, W, H, beyond, Mode::Crossing, Grain::Faces).is_empty());
    // moved over the long side (8 + 8 < 20 < 12 + 12) it touches
    let over = rect(&c, 8.0, 8.0, 12.0, 12.0);
    assert_eq!(
        window_select(&b, &c, W, H, over, Mode::Crossing, Grain::Faces),
        vec![(4, Some(Element::Face(0)))]
    );
}

#[test]
fn what_is_behind_the_eye_is_never_wholly_inside() {
    // in perspective, a slab that reaches up past the eye (at z 100) cannot be in a window
    let b = vec![slab(1, 0.0, 0.0, 20.0, 20.0, 150.0, 0.0)];
    let c = top_camera(true);
    let everything = [-1e4, -1e4, 1e4, 1e4];
    assert!(window_select(&b, &c, W, H, everything, Mode::Window, Grain::Bodies).is_empty());
    // nor are the edges round its top, behind the eye; the four round the bottom are
    assert_eq!(
        window_select(&b, &c, W, H, everything, Mode::Window, Grain::Edges),
        (4..8)
            .map(|k| (1, Some(Element::Edge(k))))
            .collect::<Vec<_>>()
    );
    // the bottom face, in front of the eye, is
    assert_eq!(
        window_select(&b, &c, W, H, everything, Mode::Window, Grain::Faces),
        vec![(1, Some(Element::Face(1)))]
    );
}

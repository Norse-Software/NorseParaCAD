#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Picking on the processor, for a window with no graphics card: a body made by hand with one
//! square face and two edges close together, seen from above in a picture of 600 x 400 pixels.

use sf_kernel::mesh::FaceMesh;
use sf_viewport::{Body, Element, OrbitCamera, Pick, pick_cpu};

fn square() -> Body {
    let corners = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
    ];
    Body {
        id: 7,
        name: "square".into(),
        colour: [200, 200, 200],
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: corners.iter().flatten().copied().collect(),
            normals: [[0.0, 0.0, 1.0]; 4].iter().flatten().copied().collect(),
            indices: vec![0, 1, 2, 0, 2, 3],
        })],
        // two edges 0.03 apart: under two pixels at this scale
        edges: vec![
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            vec![[0.0, 0.03, 0.0], [10.0, 0.03, 0.0]],
        ],
        surface: None,
        face_surfaces: Default::default(),
    }
}

fn camera() -> OrbitCamera {
    OrbitCamera {
        perspective: false,
        target: [5.0, 5.0, 0.0],
        towards: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        ..OrbitCamera::default()
    }
}

const W: f64 = 600.0;
const H: f64 = 400.0;

fn at(c: &OrbitCamera, p: [f64; 3]) -> (f64, f64) {
    let (x, y, _) = c.project(p, W, H).unwrap();
    (x, y)
}

#[test]
fn the_nearest_edge_within_the_radius_wins_then_the_face_then_nothing() {
    let (b, c) = (square(), camera());
    let bodies = [&b];
    // exactly on the second edge: it is the nearest, though the first is within three pixels too
    let (x, y) = at(&c, [5.0, 0.03, 0.0]);
    let (_, y0) = at(&c, [5.0, 0.0, 0.0]);
    assert!(
        (y - y0).abs() < 3.0 && (y - y0).abs() > 0.5,
        "{} px apart",
        (y - y0).abs()
    );
    assert_eq!(
        pick_cpu(bodies, &c, W, H, x, y, 3.0),
        Some(Pick {
            body: 7,
            element: Element::Edge(1)
        })
    );
    // exactly on the first
    let (x, y) = at(&c, [5.0, 0.0, 0.0]);
    assert_eq!(
        pick_cpu(bodies, &c, W, H, x, y, 3.0),
        Some(Pick {
            body: 7,
            element: Element::Edge(0)
        })
    );
    // in the middle of the face, far from both edges
    let (x, y) = at(&c, [5.0, 5.0, 0.0]);
    assert_eq!(
        pick_cpu(bodies, &c, W, H, x, y, 3.0),
        Some(Pick {
            body: 7,
            element: Element::Face(0)
        })
    );
    // a radius of nothing takes no edge, even one pixel from it
    let (x, y) = at(&c, [5.0, 0.0, 0.0]);
    assert_eq!(
        pick_cpu(bodies, &c, W, H, x, y - 1.0, 0.0),
        Some(Pick {
            body: 7,
            element: Element::Face(0)
        })
    );
    // two bodies one above the other: the one nearer the eye is under the pointer
    let mut above = square();
    above.id = 8;
    above.edges.clear();
    for p in above.faces[0].as_mut().unwrap().positions.chunks_mut(3) {
        p[2] = 5.0;
    }
    let (x, y) = at(&c, [5.0, 5.0, 0.0]);
    for order in [[&b, &above], [&above, &b]] {
        assert_eq!(
            pick_cpu(order, &c, W, H, x, y, 3.0),
            Some(Pick {
                body: 8,
                element: Element::Face(0)
            })
        );
    }
    // beside the body: nothing
    let (x, y) = at(&c, [30.0, 5.0, 0.0]);
    assert_eq!(pick_cpu(bodies, &c, W, H, x, y, 3.0), None);
}

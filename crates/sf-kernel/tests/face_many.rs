#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The face questions asked for many places in one call (perf track D) give the answers of the
//! one-place questions to the bit: `face_eval_many` is `face_eval`, `face_project_many` is
//! `face_project`, `face_contains_many` is `contains_point`, on flat, curved, holed and blended
//! faces. A place `face_inside_uv_many` puts inside a face is a point on that face.

use sf_kernel::{BoolOp, Shape};

fn bodies() -> Vec<Shape> {
    let block = sf_kernel::box_shape(100.0, 80.0, 60.0, [0.0; 3], false).unwrap();
    let hole = sf_kernel::cylinder(15.0, 80.0, [50.0, 40.0, -10.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::boolean(&block, &hole, BoolOp::Cut).unwrap();
    let ball = sf_kernel::sphere(40.0, [0.0; 3]).unwrap();
    let blended = sf_kernel::fillet_variable(&block, &[0], 4.0, 12.0).unwrap();
    vec![holed, ball, blended]
}

/// Places over a face's parameter box, a little beyond it too (outside the trimmed area).
fn places(face: &Shape) -> Vec<[f64; 2]> {
    let [u0, u1, v0, v1] = face.face_uv_bounds().unwrap();
    let mut out = Vec::new();
    for i in 0..=12 {
        for j in 0..=12 {
            let s = -0.05 + 1.1 * f64::from(i) / 12.0;
            let t = -0.05 + 1.1 * f64::from(j) / 12.0;
            out.push([u0 + s * (u1 - u0), v0 + t * (v1 - v0)]);
        }
    }
    out
}

#[test]
fn many_places_at_once_are_the_places_one_by_one_to_the_bit() {
    let mut faces = 0;
    for body in bodies() {
        for face in body.faces().unwrap() {
            faces += 1;
            let uv = places(&face);
            let many = face.face_eval_many(&uv).unwrap();
            assert_eq!(many.len(), uv.len());
            for (p, e) in uv.iter().zip(&many) {
                assert_eq!(*e, face.face_eval(p[0], p[1]).unwrap(), "eval at {p:?}");
            }
            // points on, off and near the face
            let points: Vec<[f64; 3]> = many
                .iter()
                .map(|e| e.point)
                .chain(many.iter().map(|e| {
                    [
                        e.point[0] + 3.0 * e.normal[0],
                        e.point[1] + 3.0 * e.normal[1] + 1.0,
                        e.point[2] + 3.0 * e.normal[2],
                    ]
                }))
                .collect();
            let projected = face.face_project_many(&points).unwrap();
            for (p, q) in points.iter().zip(&projected) {
                assert_eq!(*q, face.face_project(*p).ok(), "projection of {p:?}");
            }
            if face.face_is_planar().unwrap() {
                let inside = face.face_contains_many(&points).unwrap();
                for (p, i) in points.iter().zip(&inside) {
                    assert_eq!(*i, face.contains_point(*p).unwrap(), "contains {p:?}");
                }
            }
            let inside = face.face_inside_uv_many(&uv).unwrap();
            for ((p, e), i) in uv.iter().zip(&many).zip(&inside) {
                if *i {
                    let q = face.face_project(e.point).unwrap();
                    assert!(q.distance <= 1e-9, "{p:?} inside but {} away", q.distance);
                }
            }
            assert!(inside.iter().any(|i| *i), "no place inside the face");
        }
    }
    assert!(faces > 10);
}

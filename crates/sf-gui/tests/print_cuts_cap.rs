#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The cut face of the "Show cuts" view (`printview::cap_faces`): the section of closed meshes at a
//! height, filled with the even-odd rule. A plate with a slit through the middle has the area of the
//! plate less the slit's; a hole (an inner surface the plane runs through) is a hole in the cap; a
//! height over the body or in a gap gives nothing; a face lying exactly at the height makes no cap
//! of its own. Pure geometry, no window.

use sf_gui::printview::cap_faces;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::Body;

/// The twelve triangles of the box `lo` to `hi` (outside facing out, or in when `inward`).
fn cuboid(lo: [f64; 3], hi: [f64; 3], inward: bool) -> FaceMesh {
    let mut positions = Vec::new();
    for k in 0..8 {
        for c in 0..3 {
            positions.push(if (k >> c) & 1 == 1 { hi[c] } else { lo[c] });
        }
    }
    // corner k has bit 0 for x, 1 for y, 2 for z
    let quads: [[u32; 4]; 6] = [
        [0, 2, 3, 1], // z low
        [4, 5, 7, 6], // z high
        [0, 1, 5, 4], // y low
        [2, 6, 7, 3], // y high
        [0, 4, 6, 2], // x low
        [1, 3, 7, 5], // x high
    ];
    let mut indices = Vec::new();
    for q in quads {
        let (a, b, c, d) = (q[0], q[1], q[2], q[3]);
        if inward {
            indices.extend([a, c, b, a, d, c]);
        } else {
            indices.extend([a, b, c, a, c, d]);
        }
    }
    FaceMesh {
        deflection: 0.0,
        normals: vec![0.0; positions.len()],
        positions,
        indices,
    }
}

fn body(id: u32, faces: Vec<FaceMesh>) -> Body {
    Body {
        id,
        name: format!("b{id}"),
        colour: [200; 3],
        revision: 1,
        faces: faces.into_iter().map(Some).collect(),
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// The area of the cap (the triangles' sum) and the heights its corners have.
fn area(cap: &FaceMesh) -> (f64, Vec<f64>) {
    let p = |k: u32| {
        let o = k as usize * 3;
        [cap.positions[o], cap.positions[o + 1], cap.positions[o + 2]]
    };
    let mut a = 0.0;
    for t in cap.indices.as_chunks::<3>().0.iter() {
        let (u, v, w) = (p(t[0]), p(t[1]), p(t[2]));
        a += 0.5 * ((v[0] - u[0]) * (w[1] - u[1]) - (w[0] - u[0]) * (v[1] - u[1])).abs();
    }
    let mut zs: Vec<f64> = cap
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| c[2])
        .collect();
    zs.dedup();
    (a, zs)
}

#[test]
fn the_cut_face_is_the_section_less_what_the_plane_runs_through() {
    // a plate 40 x 40 x 10, and a slit 0.6 wide, 30 long, from 0.5 to 1.0 high inside it
    let plate = body(1, vec![cuboid([0.0; 3], [40.0, 40.0, 10.0], false)]);
    let slit = |lo: [f64; 3], hi: [f64; 3]| cuboid(lo, hi, true);
    let slit_x = slit([5.0, 19.7, 0.5], [35.0, 20.3, 1.0]);
    let cut = body(
        2,
        vec![cuboid([0.0; 3], [40.0, 40.0, 10.0], false), slit_x.clone()],
    );
    // 1. above the slits: the whole plate
    let (a, zs) = area(&cap_faces(std::slice::from_ref(&cut), 3.0).unwrap());
    assert!((a - 1600.0).abs() < 1e-6, "{a}");
    assert!(zs.iter().all(|z| (*z - 3.0).abs() < 1e-12), "{zs:?}");
    // 2. at the slit's middle: the plate less the slit, 30 x 0.6 = 18
    let (a, _) = area(&cap_faces(std::slice::from_ref(&cut), 0.75).unwrap());
    assert!((a - (1600.0 - 18.0)).abs() < 1e-6, "{a}");
    // 3. under the slit: whole again
    let (a, _) = area(&cap_faces(std::slice::from_ref(&cut), 0.25).unwrap());
    assert!((a - 1600.0).abs() < 1e-6, "{a}");
    // 4. over the body, or under it: nothing to cut
    assert!(cap_faces(std::slice::from_ref(&cut), 10.5).is_none());
    assert!(cap_faces(std::slice::from_ref(&cut), -0.5).is_none());
    // 5. exactly at the slit's floor (0.5): a face lying in the plane is not cut, and the slit's floor
    //    counts as solid there, as the slicer does for a slit whose floor is on its slice plane
    let (a, _) = area(&cap_faces(&[cut], 0.5).unwrap());
    assert!((a - 1600.0).abs() < 1e-6, "{a}");
    // 6. two bodies side by side: their areas add
    let far = body(3, vec![cuboid([50.0, 0.0, 0.0], [60.0, 10.0, 4.0], false)]);
    let (a, _) = area(&cap_faces(&[plate, far], 2.0).unwrap());
    assert!((a - 1700.0).abs() < 1e-6, "{a}");
}

#[test]
fn a_hole_is_a_hole_and_an_island_in_a_hole_is_filled() {
    // a ring: 40 x 40 with a 20 x 20 hole (an inner shell turned in), and a 6 x 6 island in the hole
    let ring = body(
        1,
        vec![
            cuboid([0.0, 0.0, 0.0], [40.0, 40.0, 5.0], false),
            cuboid([10.0, 10.0, -1.0], [30.0, 30.0, 6.0], true),
        ],
    );
    let island = body(2, vec![cuboid([17.0, 17.0, 0.0], [23.0, 23.0, 5.0], false)]);
    let (a, _) = area(&cap_faces(std::slice::from_ref(&ring), 2.0).unwrap());
    assert!((a - (1600.0 - 400.0)).abs() < 1e-6, "{a}");
    let (a, _) = area(&cap_faces(&[ring, island], 2.0).unwrap());
    assert!((a - (1600.0 - 400.0 + 36.0)).abs() < 1e-6, "{a}");
}

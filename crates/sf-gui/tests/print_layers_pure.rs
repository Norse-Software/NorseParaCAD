#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The arithmetic of the layer view without a window: the cut of a face at a height (the area
//! below and the area above add up to the face, every new corner is on the plane), and the
//! bodies the layer view makes of a plate: per piece the part under the layer, its cut face (light,
//! in the piece's own colour, at the top of the layer, the footprint's area) and the ghost above.

use sf_gui::printlayers::{
    CAP_FROM, GHOST_FROM, GHOST_OPACITY, LayerView, clip_face, layer_at, layered, y_of,
};
use sf_kernel::mesh::FaceMesh;
use sf_viewport::Body;

fn tri_area(p: &[f64], i: [u32; 3]) -> f64 {
    let v = |k: u32| {
        let o = k as usize * 3;
        [p[o], p[o + 1], p[o + 2]]
    };
    let (a, b, c) = (v(i[0]), v(i[1]), v(i[2]));
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let x = [
        u[1] * w[2] - u[2] * w[1],
        u[2] * w[0] - u[0] * w[2],
        u[0] * w[1] - u[1] * w[0],
    ];
    0.5 * (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt()
}

fn area(f: &FaceMesh) -> f64 {
    f.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| tri_area(&f.positions, *t))
        .sum()
}

/// One face of a box, as two triangles with the normal `n`.
fn quad(c: [[f64; 3]; 4], n: [f64; 3]) -> FaceMesh {
    FaceMesh {
        deflection: 0.0,
        positions: c.iter().flatten().copied().collect(),
        normals: (0..4).flat_map(|_| n).collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// A box a x b x c with its corner at `o`, six faces.
fn boxed(id: u32, name: &str, colour: [u8; 3], o: [f64; 3], s: [f64; 3]) -> Body {
    let p = |x: f64, y: f64, z: f64| [o[0] + x * s[0], o[1] + y * s[1], o[2] + z * s[2]];
    let faces = vec![
        quad(
            [p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.)],
            [0., 0., -1.],
        ),
        quad(
            [p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)],
            [0., 0., 1.],
        ),
        quad(
            [p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)],
            [0., -1., 0.],
        ),
        quad(
            [p(0., 1., 0.), p(1., 1., 0.), p(1., 1., 1.), p(0., 1., 1.)],
            [0., 1., 0.],
        ),
        quad(
            [p(0., 0., 0.), p(0., 1., 0.), p(0., 1., 1.), p(0., 0., 1.)],
            [-1., 0., 0.],
        ),
        quad(
            [p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)],
            [1., 0., 0.],
        ),
    ];
    Body {
        id,
        name: name.to_owned(),
        colour,
        revision: 1,
        faces: faces.into_iter().map(Some).collect(),
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

#[test]
fn a_face_cut_at_a_height_splits_into_two_parts_that_add_up_and_meet_on_the_plane() {
    // a wall 10 wide, 8 high (z 1 to 9) in the plane y = 0, cut at z = 4: 30 under, 50 over
    let wall = quad(
        [[0., 0., 1.], [10., 0., 1.], [10., 0., 9.], [0., 0., 9.]],
        [0., -1., 0.],
    );
    let low = clip_face(&wall, 4.0, true).unwrap();
    let high = clip_face(&wall, 4.0, false).unwrap();
    assert!((area(&low) - 30.0).abs() < 1e-9, "{}", area(&low));
    assert!((area(&high) - 50.0).abs() < 1e-9, "{}", area(&high));
    assert!((area(&low) + area(&high) - area(&wall)).abs() < 1e-9);
    assert!(
        low.positions
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[2] <= 4.0 + 1e-12)
    );
    assert!(
        high.positions
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[2] >= 4.0 - 1e-12)
    );
    // the normals come along, unit length
    for n in low.normals.as_chunks::<3>().0 {
        assert!((n[1] + 1.0).abs() < 1e-9);
    }
    // a face wholly on one side stays as it is or goes
    assert!(clip_face(&wall, 0.5, true).is_none());
    assert!((area(&clip_face(&wall, 0.5, false).unwrap()) - 80.0).abs() < 1e-9);
    assert!((area(&clip_face(&wall, 20.0, true).unwrap()) - 80.0).abs() < 1e-9);
    assert!(clip_face(&wall, 20.0, false).is_none());
    // a level face on the plane is printed: it is under the layer and not above it (not in the
    // ghost, also when the layer's top is off by a rounding)
    let floor = quad(
        [[0., 0., 6.], [10., 0., 6.], [10., 5., 6.], [0., 5., 6.]],
        [0., 0., 1.],
    );
    assert!((area(&clip_face(&floor, 6.0, true).unwrap()) - 50.0).abs() < 1e-9);
    for z in [6.0, 6.0 - 1e-9, 6.0 + 1e-9] {
        assert!(clip_face(&floor, z, false).is_none(), "on the plane at {z}");
    }
    // a hair under the plane it is still above it
    assert!((area(&clip_face(&floor, 6.0 - 1e-3, false).unwrap()) - 50.0).abs() < 1e-9);
    // the wall cut at its top edge: nothing above
    assert!(clip_face(&wall, 9.0, false).is_none());
    // a slanted triangle: z from 0 to 10 over 10 mm in x, cut half way, the lower half is a
    // quarter of its area
    let tri = FaceMesh {
        deflection: 0.0,
        positions: vec![0., 0., 0., 10., 0., 0., 10., 0., 10.],
        normals: vec![0., -1., 0., 0., -1., 0., 0., -1., 0.],
        indices: vec![0, 1, 2],
    };
    // the plane z = 5: under it the part with corners (0,0,0) (10,0,0) (10,0,5) (5,0,5)
    let low = clip_face(&tri, 5.0, true).unwrap();
    assert!((area(&low) - (50.0 - 12.5)).abs() < 1e-9, "{}", area(&low));
    assert!((area(&clip_face(&tri, 5.0, false).unwrap()) - 12.5).abs() < 1e-9);
}

#[test]
fn the_layer_view_draws_each_piece_under_the_layer_with_its_light_cut_face_and_a_ghost_above() {
    let red = [214, 40, 40];
    let blue = [29, 112, 184];
    // a model 40 x 30 x 20 and a support 6 x 6 x 8 beside it, in its own colour
    let bodies = vec![
        boxed(1, "Model", red, [100., 100., 0.], [40., 30., 20.]),
        boxed(0x7000_0001, "Support", blue, [150., 100., 0.], [6., 6., 8.]),
    ];
    // layer 25 of 0.2: 4.8 to 5.0, sampled at 4.9
    let lv = LayerView {
        bottom: 4.8,
        top: 5.0,
        mid: 4.9,
        ghost: true,
    };
    let out = layered(bodies.clone(), &lv, 7);
    let caps: Vec<&Body> = out.iter().filter(|b| b.id >= CAP_FROM).collect();
    let ghosts: Vec<&Body> = out
        .iter()
        .filter(|b| (GHOST_FROM..CAP_FROM).contains(&b.id))
        .collect();
    let solids: Vec<&Body> = out.iter().filter(|b| b.id < GHOST_FROM).collect();
    // the model and the support are both cut by a layer at 5; the support is 8 high
    assert_eq!((caps.len(), ghosts.len(), solids.len()), (2, 2, 2));
    let lighter = |c: [u8; 3]| c.map(|v| (u16::from(v) + (255 - u16::from(v)) * 45 / 100) as u8);
    let cap_of = |colour: [u8; 3]| {
        caps.iter()
            .find(|c| c.colour == lighter(colour))
            .unwrap_or_else(|| panic!("no cut face in the light of {colour:?}"))
    };
    let model_cap = cap_of(red);
    let support_cap = cap_of(blue);
    // each cut face is the footprint of its piece at the top of the layer
    let flat = |b: &Body| {
        b.faces.iter().flatten().all(|f| {
            f.positions
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| (p[2] - 5.0).abs() < 1e-12)
        })
    };
    assert!(flat(model_cap) && flat(support_cap));
    let total = |b: &Body| b.faces.iter().flatten().map(area).sum::<f64>();
    assert!(
        (total(model_cap) - 1200.0).abs() < 1e-6,
        "{}",
        total(model_cap)
    );
    assert!((total(support_cap) - 36.0).abs() < 1e-6);
    // the part under the layer is the side walls up to 5 and the floor; the ghost is above
    for b in &solids {
        for f in b.faces.iter().flatten() {
            assert!(
                f.positions
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .all(|p| p[2] <= 5.0 + 1e-12)
            );
        }
    }
    for g in &ghosts {
        assert!(g.surface.as_ref().unwrap().opacity == GHOST_OPACITY);
        for f in g.faces.iter().flatten() {
            assert!(
                f.positions
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .all(|p| p[2] >= 5.0 - 1e-12)
            );
        }
    }
    // the model's sides above: 2 (40 + 30) x 15 = 2100 plus the top 1200
    let ghost_model = ghosts.iter().find(|g| g.colour == red).unwrap();
    assert!((total(ghost_model) - (2100.0 + 1200.0)).abs() < 1e-6);
    // the solid model under the layer: sides 2 (40 + 30) x 5 = 700 plus the floor 1200
    let solid_model = solids.iter().find(|b| b.id == 1).unwrap();
    assert!((total(solid_model) - 1900.0).abs() < 1e-6);
    // without the ghost there is none; a layer above a piece leaves it whole and without a cut face
    let off = layered(bodies.clone(), &LayerView { ghost: false, ..lv }, 7);
    assert!(off.iter().all(|b| !(GHOST_FROM..CAP_FROM).contains(&b.id)));
    let high = layered(
        bodies.clone(),
        &LayerView {
            bottom: 9.8,
            top: 10.0,
            mid: 9.9,
            ghost: true,
        },
        7,
    );
    let caps: Vec<&Body> = high.iter().filter(|b| b.id >= CAP_FROM).collect();
    assert_eq!(
        caps.len(),
        1,
        "the support ends at 8: no cut face of it at 10"
    );
    assert_eq!(caps[0].colour, lighter(red));
    // the support is whole under the layer and has no ghost
    let sup = high.iter().find(|b| b.id == 0x7000_0001).unwrap();
    assert!(
        (sup.faces.iter().flatten().map(area).sum::<f64>() - (2.0 * 36.0 + 4.0 * 48.0)).abs()
            < 1e-6
    );
    // the layer whose top is the support's top (8): the support is whole and printed, its top
    // face is not a ghost (it would lie on the solid top face and the cut face)
    let at_top = layered(
        bodies,
        &LayerView {
            bottom: 7.8,
            top: 8.0,
            mid: 7.9,
            ghost: true,
        },
        7,
    );
    let ghosts: Vec<&Body> = at_top
        .iter()
        .filter(|b| (GHOST_FROM..CAP_FROM).contains(&b.id))
        .collect();
    assert_eq!(ghosts.len(), 1, "only the model is above 8");
    assert_eq!(ghosts[0].colour, red);
    // (its top face is not in the solid part: the cut face lies on it, and two solid faces on
    // one place fight in the picture; the cut face is the printed top)
    let sup = at_top.iter().find(|b| b.id == 0x7000_0001).unwrap();
    assert!((sup.faces.iter().flatten().map(area).sum::<f64>() - (36.0 + 4.0 * 48.0)).abs() < 1e-6);
}

#[test]
fn the_track_maps_the_pointer_to_the_layer_and_back() {
    let (top, bottom) = (150.0f32, 850.0f32);
    assert_eq!(layer_at(bottom, top, bottom, 100), 1);
    assert_eq!(layer_at(top, top, bottom, 100), 100);
    assert_eq!(layer_at(bottom + 90.0, top, bottom, 100), 1);
    assert_eq!(layer_at(top - 90.0, top, bottom, 100), 100);
    assert_eq!(layer_at(500.0, top, bottom, 1), 1);
    // the middle of 100 layers: fraction 0.5 of 99 steps is 49.5: layer 51 (rounded half up)
    assert_eq!(layer_at(500.0, top, bottom, 100), 51);
    // each layer's handle position picks that layer
    for n in [1usize, 2, 17, 50, 99, 100] {
        assert_eq!(layer_at(y_of(n, top, bottom, 100), top, bottom, 100), n);
    }
    // one layer is 7.07 px: a pointer 3 px away from a layer's mark still picks it
    assert_eq!(
        layer_at(y_of(40, top, bottom, 100) + 3.0, top, bottom, 100),
        40
    );
}

/// At the top layer of a body the cut face lies at the body's top: the solid part must not carry
/// the top face as well (two solid faces on one place fight in the picture); a body's floor on the
/// plane (layer 1 of a hanging piece) is still printed, and with no cut face nothing is dropped.
#[test]
fn the_solid_top_face_is_left_out_where_the_cut_face_lies_on_it() {
    let red = [214, 40, 40];
    let b = boxed(1, "Solid1", red, [0.0, 0.0, 0.0], [40.0, 30.0, 20.0]);
    let total = |b: &Body| b.faces.iter().flatten().map(area).sum::<f64>();
    let lv = |top: f64| LayerView {
        bottom: top - 0.2,
        top,
        mid: top - 0.1,
        ghost: true,
    };
    let at_top = layered(vec![b.clone()], &lv(20.0), 7);
    assert!(at_top.iter().any(|x| x.id >= CAP_FROM), "a cut face");
    let solid = at_top.iter().find(|x| x.id == 1).unwrap();
    // sides 2 (40 + 30) x 20 and the floor 1200, no top
    assert!(
        (total(solid) - (2800.0 + 1200.0)).abs() < 1e-6,
        "{}",
        total(solid)
    );
    // a layer in the middle: the same solid (sides to 10, floor)
    let mid = layered(vec![b], &lv(10.0), 7);
    let solid = mid.iter().find(|x| x.id == 1).unwrap();
    assert!((total(solid) - (1400.0 + 1200.0)).abs() < 1e-6);
}

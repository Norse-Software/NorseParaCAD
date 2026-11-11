#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The GPU picture against the CPU renderer's: where things are (the silhouette) and how they
//! are lit. The CPU renderer is the reference; the two share the camera and the lighting.

mod common;

use common::*;
use sf_render::StandardView::*;

const SIZE: (u32, u32) = (400, 300);

/// A pixel counts as covered when it is more than about a third covered: both renderers
/// smooth the edge of a shape (the GPU by multisampling, the CPU by drawing twice as large),
/// so a pixel the edge crosses is a blend, and "not white" would count blends by how each
/// renderer happens to blend them. The darkest-to-white mean of a full pixel of these
/// colours is under 190; a third of the way to white is about 210.
fn differs(p: [u8; 3]) -> bool {
    (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3 < 210
}

/// Overlap of the two covered areas, as intersection over union.
fn overlap(a: &[[u8; 3]], b: &[[u8; 3]]) -> f64 {
    let (mut both, mut either) = (0usize, 0usize);
    for (p, q) in a.iter().zip(b) {
        let (x, y) = (differs(*p), differs(*q));
        both += usize::from(x && y);
        either += usize::from(x || y);
    }
    both as f64 / either.max(1) as f64
}

fn covered(a: &[[u8; 3]]) -> usize {
    a.iter().filter(|p| differs(**p)).count()
}

/// Mean difference per channel (0..255) over pixels that both pictures cover well inside.
fn mean_shading_difference(a: &[[u8; 3]], b: &[[u8; 3]]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for (p, q) in a.iter().zip(b) {
        if differs(*p) && differs(*q) {
            for k in 0..3 {
                sum += (f64::from(p[k]) - f64::from(q[k])).abs();
            }
            n += 3;
        }
    }
    sum / n.max(1) as f64
}

#[test]
fn the_silhouette_of_every_model_is_where_the_cpu_renderer_put_it() {
    let gpu = software();
    let mut models: Vec<(String, Vec<sf_viewport::Body>)> = solids()
        .into_iter()
        .map(|(n, b)| (n.to_owned(), b))
        .collect();
    models.push(("bucket".into(), vec![bucket()]));
    models.push(("excavator".into(), excavator().clone()));
    let mut worst = (1.0_f64, String::new());
    let mut shading = 0.0_f64;
    let mut checked = 0;
    for (name, bodies) in &models {
        let mut vp = viewport(&gpu);
        vp.set_show_edges(false);
        vp.sync(bodies);
        for (view, perspective) in [
            (Iso, true),
            (Front, false),
            (Top, false),
            (Right, true),
            (Left, true),
        ] {
            let (_, cam) = camera_for(bodies, view, perspective, SIZE);
            let cpu = cpu_picture(bodies, &cam, SIZE);
            let gpu_img = gpu_picture(&mut vp, &cam, SIZE);
            assert!(
                covered(&cpu) > 500,
                "{name} {view:?}: the CPU picture is empty"
            );
            let o = overlap(&cpu, &gpu_img);
            dump(&format!("{name}-{view:?}-cpu"), &cpu, SIZE);
            dump(&format!("{name}-{view:?}-gpu"), &gpu_img, SIZE);
            let label = format!("{name} {view:?} perspective={perspective}");
            if o < worst.0 {
                worst = (o, label.clone());
            }
            assert!(o >= 0.98, "{label}: overlap {o:.4}");
            let d = mean_shading_difference(&cpu, &gpu_img);
            shading = shading.max(d);
            checked += 1;
        }
    }
    println!(
        "silhouettes: {checked} pictures, worst overlap {:.4} ({}), worst mean shading difference {shading:.2}/255",
        worst.0, worst.1
    );
    assert!(shading < 12.0, "lighting differs: {shading}");
}

#[test]
fn a_face_seen_from_the_side_it_faces_is_lit_like_the_cpu_renderer_lights_it() {
    let gpu = software();
    let bodies = solids().remove(0).1;
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Top, false, SIZE);
    let cpu = cpu_picture(&bodies, &cam, SIZE);
    let gpu_img = gpu_picture(&mut vp, &cam, SIZE);
    // the middle of the top face
    let i = (SIZE.1 / 2 * SIZE.0 + SIZE.0 / 2) as usize;
    for k in 0..3 {
        let (a, b) = (i32::from(cpu[i][k]), i32::from(gpu_img[i][k]));
        assert!((a - b).abs() <= 3, "channel {k}: cpu {a}, gpu {b}");
    }
}

fn one_triangle(normal: [f64; 3]) -> sf_viewport::Body {
    sf_viewport::Body {
        id: 0,
        name: "sheet".into(),
        colour: [200, 120, 60],
        revision: 1,
        faces: vec![Some(sf_kernel::mesh::FaceMesh {
            deflection: 0.0,
            positions: vec![-10.0, -10.0, 0.0, 10.0, -10.0, 0.0, 0.0, 10.0, 0.0],
            normals: [normal, normal, normal].concat(),
            indices: vec![0, 1, 2],
        })],
        edges: vec![],
        surface: None,
        face_surfaces: Default::default(),
    }
}

#[test]
fn an_open_surface_is_lit_on_the_side_that_faces_the_eye_whichever_way_its_normal_points() {
    let gpu = software();
    for normal in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.3, 0.2, 0.9]] {
        let bodies = vec![one_triangle(normal)];
        let mut vp = viewport(&gpu);
        vp.set_show_edges(false);
        vp.sync(&bodies);
        // looking at it from above and from below
        for view in [Top, Bottom] {
            let (_, cam) = camera_for(&bodies, view, false, SIZE);
            let cpu = cpu_picture(&bodies, &cam, SIZE);
            let g = gpu_picture(&mut vp, &cam, SIZE);
            let i = (SIZE.1 * 6 / 10 * SIZE.0 + SIZE.0 / 2) as usize;
            assert!(differs(cpu[i]), "the CPU picture has the sheet there");
            for k in 0..3 {
                let (a, b) = (i32::from(cpu[i][k]), i32::from(g[i][k]));
                assert!(
                    (a - b).abs() <= 3,
                    "{normal:?} {view:?} channel {k}: cpu {a}, gpu {b}"
                );
            }
        }
    }
}

#[test]
fn every_visible_edge_of_a_solid_is_drawn_on_top_of_its_faces() {
    let gpu = software();
    for (name, bodies) in solids() {
        let mut vp = viewport(&gpu);
        vp.sync(&bodies);
        let (_, cam) = camera_for(&bodies, Iso, false, SIZE);
        let proj = Projector::new(&cam, SIZE);
        let reference = reference_ids(&bodies, &cam, SIZE);
        let pic = gpu_picture(&mut vp, &cam, SIZE);
        let (mut checked, mut drawn) = (0, 0);
        for e in &bodies[0].edges {
            for w in e.windows(2) {
                let mid = [0, 1, 2].map(|i| (w[0][i] + w[1][i]) / 2.0);
                let (x, y, z) = proj.project(mid).unwrap();
                // behind the model: every pixel round it has something nearer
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
                // the edge colour is blue; the body is orange, whose red is above its blue
                let seen = (-1i32..=1).any(|dy| {
                    (-1i32..=1).any(|dx| {
                        let p = pic
                            [((y as i32 + dy) as u32 * SIZE.0 + (x as i32 + dx) as u32) as usize];
                        p[2] > p[0]
                    })
                });
                drawn += usize::from(seen);
            }
        }
        println!("{name}: {drawn} of {checked} visible edge segments drawn");
        assert!(checked >= 6, "{name}: only {checked} visible segments");
        assert_eq!(drawn, checked, "{name}");
    }
}

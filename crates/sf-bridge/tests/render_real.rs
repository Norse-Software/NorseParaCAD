#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The window's camera and surfaces handed to the realistic renderer: its rays are the orbit
//! camera's own, and a face's surface becomes the material the viewport would draw.

use std::collections::BTreeMap;
use std::sync::Arc;

use sf_bridge::render_real::{material_of, trace_camera, trace_scene};
use sf_kernel::mesh::FaceMesh;
use sf_render::{Mapping, primary_ray};
use sf_viewport::{Body, OrbitCamera, Projection, Surface, TextureImage};

fn close(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

#[test]
fn the_traced_rays_are_the_window_cameras_rays() {
    for perspective in [true, false] {
        let mut cam = OrbitCamera {
            target: [3.0, -4.0, 5.0],
            distance: 120.0,
            towards: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            perspective,
            fov_deg: 35.0,
        };
        cam.set_angles(0.7, 0.4);
        let traced = trace_camera(&cam);
        for (px, py) in [(0.0, 0.0), (400.0, 300.0), (799.0, 12.5), (123.4, 567.8)] {
            let (o1, d1) = cam.ray(px, py, 800.0, 600.0);
            let (o2, d2) = primary_ray(&traced, px, py, 800.0, 600.0);
            assert!(
                close(o1, o2, 1e-9) && close(d1, d2, 1e-12),
                "{px},{py}: {o1:?} {d1:?} vs {o2:?} {d2:?}"
            );
        }
    }
}

#[test]
fn surfaces_become_the_materials_the_viewport_draws() {
    let tex = Arc::new(TextureImage {
        id: 1,
        width: 1,
        height: 1,
        rgba: vec![10, 20, 30, 255],
    });
    // no surface: the body's colour, matt and solid
    let m = material_of([1, 2, 3], None);
    assert_eq!(
        (m.colour, m.gloss, m.opacity, m.texture.is_none()),
        ([1, 2, 3], 0.0, 1.0, true)
    );
    // a texture without a colour is shown as it is (white tint), with one it is tinted
    let s = Surface {
        texture: Some(tex.clone()),
        projection: Projection::Cylindrical,
        scale_mm: 7.0,
        rotation_deg: 15.0,
        offset_mm: [1.0, 2.0],
        gloss: 0.5,
        metallic: 0.25,
        opacity: 0.75,
        ..Surface::default()
    };
    let m = material_of([1, 2, 3], Some(&s));
    assert_eq!(m.colour, [255; 3]);
    assert_eq!(m.mapping, Mapping::Cylindrical);
    assert_eq!(
        (m.scale_mm, m.rotation_deg, m.offset_mm),
        (7.0, 15.0, [1.0, 2.0])
    );
    assert_eq!((m.gloss, m.metallic, m.opacity), (0.5, 0.25, 0.75));
    assert_eq!(m.texture.as_ref().unwrap().rgba, vec![10, 20, 30, 255]);
    let m = material_of(
        [1, 2, 3],
        Some(&Surface {
            colour: Some([9, 8, 7]),
            ..s.clone()
        }),
    );
    assert_eq!(m.colour, [9, 8, 7]);
    // a broken texture is left out, and then the body's colour shows
    let bad = Arc::new(TextureImage {
        id: 2,
        width: 4,
        height: 4,
        rgba: vec![0; 3],
    });
    let m = material_of(
        [1, 2, 3],
        Some(&Surface {
            texture: Some(bad),
            ..Surface::default()
        }),
    );
    assert!(m.texture.is_none());
    assert_eq!(m.colour, [1, 2, 3]);

    // a face with its own surface gets its own material; the rest share the body's
    let face = || {
        Some(FaceMesh {
            deflection: 0.0,
            positions: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            normals: [0.0, 0.0, 1.0].repeat(3),
            indices: vec![0, 1, 2],
        })
    };
    let body = Body {
        id: 0,
        name: "b".into(),
        colour: [50, 60, 70],
        revision: 1,
        faces: vec![face(), None, face()],
        edges: vec![],
        surface: Some(Surface {
            colour: Some([200, 0, 0]),
            ..Surface::default()
        }),
        face_surfaces: BTreeMap::from([(
            2,
            Surface {
                colour: Some([0, 0, 200]),
                ..Surface::default()
            },
        )]),
    };
    let scene = trace_scene([&body]);
    assert_eq!(scene.triangles.len(), 2);
    let colour_of = |t: usize| scene.materials[scene.triangles[t].material as usize].colour;
    assert_eq!(colour_of(0), [200, 0, 0]);
    assert_eq!(colour_of(1), [0, 0, 200]);
}

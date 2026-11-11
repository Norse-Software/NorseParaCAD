//! The window's bodies and camera handed to the realistic renderer (`sf_render::trace`): the same
//! surfaces the viewport draws, turned into its materials, and the orbit camera as the
//! renderer's camera, so a traced picture shows what the window shows.

use sf_render::{Camera, Mapping, Material, Texture, TraceScene};
use sf_viewport::{Body, OrbitCamera, Projection, Surface};

fn mapping(p: Projection) -> Mapping {
    match p {
        Projection::Planar => Mapping::Planar,
        Projection::Box => Mapping::Box,
        Projection::Cylindrical => Mapping::Cylindrical,
    }
}

/// A surface as the viewport draws it: its colour replaces the body's, a texture is tinted by
/// that colour (white when the surface names none).
pub fn material_of(body_colour: [u8; 3], s: Option<&Surface>) -> Material {
    let Some(s) = s else {
        return Material::plain(body_colour);
    };
    let texture = s.texture.as_deref().filter(|t| t.is_valid()).map(|t| {
        std::sync::Arc::new(Texture {
            width: t.width,
            height: t.height,
            rgba: t.rgba.clone(),
        })
    });
    let colour = match (s.colour, texture.is_some()) {
        (Some(c), _) => c,
        (None, true) => [255; 3],
        (None, false) => body_colour,
    };
    Material {
        colour,
        texture,
        mapping: mapping(s.projection),
        scale_mm: s.scale_mm,
        rotation_deg: s.rotation_deg,
        offset_mm: s.offset_mm,
        gloss: f64::from(s.gloss),
        metallic: f64::from(s.metallic),
        opacity: f64::from(s.opacity),
    }
}

/// The bodies as one scene to trace: each face with its own surface, else its body's.
pub fn trace_scene<'a>(bodies: impl IntoIterator<Item = &'a Body>) -> TraceScene {
    let mut scene = TraceScene::default();
    for b in bodies {
        let own = scene.add_material(material_of(b.colour, b.surface.as_ref()));
        for (k, face) in b.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            let m = match b.face_surfaces.get(&(k as u32)) {
                Some(s) => scene.add_material(material_of(b.colour, Some(s))),
                None => own,
            };
            scene.add_mesh(&face.positions, &face.normals, &face.indices, m);
        }
    }
    scene
}

/// The window's camera as the renderer's: its primary rays are the orbit camera's `ray`.
pub fn trace_camera(cam: &OrbitCamera) -> Camera {
    cam.camera(1.0, 2.0)
}

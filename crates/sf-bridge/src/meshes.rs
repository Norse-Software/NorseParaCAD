//! The reference meshes of a part (`feature.add_mesh`) in its scene: a body for each, after the
//! solid bodies, drawn, picked, hidden and cut in the view as they are. It has faces and no
//! edges, and its number says that it is not a solid, so a window does not point features at it.

use sf_part::meshref::{COLOUR, MeshBody};
use sf_viewport::Body;

/// The number of the first reference mesh in a scene. The solid bodies count from zero, and what
/// a window draws besides the part (the print bed, supports) is numbered from 0x7000_0000.
pub const MESH_ID: u32 = 0x6000_0000;
/// How many numbers there are for them.
const MOST: u32 = 0x1000_0000;

/// Whether a body of a scene is a reference mesh.
pub fn is_mesh(id: u32) -> bool {
    (MESH_ID..MESH_ID + MOST).contains(&id)
}

/// The number of the body that draws the mesh of this feature. It belongs to the feature, not to
/// the place in the list, so a hidden mesh stays the hidden one when another is taken away.
pub fn mesh_id(feature: i64) -> Option<u32> {
    let at = u32::try_from(feature).ok().filter(|f| *f < MOST)?;
    Some(MESH_ID + at)
}

/// The bodies of the meshes.
pub(crate) fn bodies(meshes: &[MeshBody]) -> Vec<Body> {
    meshes
        .iter()
        .filter_map(|m| {
            Some(Body {
                id: mesh_id(m.feature)?,
                name: m.name.clone(),
                colour: COLOUR,
                revision: 0,
                faces: m.placed()?.faces().into_iter().map(Some).collect(),
                edges: Vec::new(),
                surface: None,
                face_surfaces: Default::default(),
            })
        })
        .collect()
}

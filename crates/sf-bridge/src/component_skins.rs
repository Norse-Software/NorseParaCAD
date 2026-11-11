//! The sculpts of the parts an assembly places, in the assembly's scene: a component whose part
//! has sculpts is drawn as the skins of those sculpts, placed where the component sits. The body
//! keeps its number, name and (unless the part has a look of its own) colour, so the tree, the
//! selection and picking by component work as for any other component.

use sf_core::session::Session;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::Body;

/// Replace the faces of every component that has sculpt skins by the skins (and by the bodies of
/// the part that no skin covers).
pub fn show(session: &mut Session, doc: &str, bodies: &mut [Body]) {
    let Ok(displays) = sf_assembly::commands::skin_displays(session, Some(doc)) else {
        return;
    };
    for d in displays {
        let Some(b) = bodies.iter_mut().find(|b| b.name == d.name) else {
            continue;
        };
        let mut faces: Vec<Option<FaceMesh>> = d
            .skins
            .iter()
            .map(|s| {
                Some(FaceMesh {
                    deflection: 0.0,
                    positions: s.mesh.positions.clone(),
                    normals: s.mesh.normals.clone(),
                    indices: s.mesh.indices.clone(),
                })
            })
            .collect();
        let mut edges = Vec::new();
        if let Some(rest) = &d.rest
            && let Ok(r) = Body::from_shape(b.id, &b.name, b.colour, 0, rest)
        {
            faces.extend(r.faces);
            edges = r.edges;
        }
        b.faces = faces;
        b.edges = edges;
        if let Some(c) = d.colour {
            b.colour = c;
        }
    }
}

//! Edges, faces and sketches flattened into a document.

use std::path::Path;

use sf_kernel::{EdgeKind, Shape};
use sf_sketch::{Plane, Sketch};

use crate::document::{DEFLECTION, DxfDocument};

fn flat(plane: &Plane, p: [f64; 3]) -> [f64; 2] {
    plane.to_2d(p)
}

/// Emit one edge, keeping circles and arcs as true DXF primitives and anything else as points.
pub fn write_edge(document: &mut DxfDocument, edge: &Shape, plane: &Plane, layer: &str) {
    let Ok(g) = edge.edge_geometry_within(DEFLECTION) else {
        return;
    };
    match g.kind {
        EdgeKind::Line => {
            document.line(flat(plane, g.first), flat(plane, g.last), layer);
            return;
        }
        EdgeKind::Circle => {
            // only a circle lying in the face's plane can stay a DXF circle
            let along: f64 = (0..3).map(|i| g.axis[i] * plane.normal[i]).sum();
            if (along.abs() - 1.0).abs() < 1e-6 {
                let centre = flat(plane, g.centre);
                if ((g.last_parameter - g.first_parameter) - 2.0 * std::f64::consts::PI).abs()
                    < 1e-6
                {
                    document.circle(centre, g.radius, layer);
                } else {
                    let (start, end) = (flat(plane, g.first), flat(plane, g.last));
                    let mut a0 = (start[1] - centre[1])
                        .atan2(start[0] - centre[0])
                        .to_degrees();
                    let mut a1 = (end[1] - centre[1]).atan2(end[0] - centre[0]).to_degrees();
                    // a DXF arc always runs anticlockwise. The curve runs anticlockwise about its
                    // own axis from its first end to its last, so when that axis points away
                    // from the viewer the ends are written the other way round. (The old program
                    // went by the edge's orientation instead, which writes the long way round
                    // the circle for a face seen from behind.)
                    if along < 0.0 {
                        std::mem::swap(&mut a0, &mut a1);
                    }
                    document.arc(centre, g.radius, a0, a1, layer);
                }
                return;
            }
        }
        EdgeKind::Other => {}
    }
    // anything else - splines, ellipses, skewed circles - is approximated
    if g.samples.len() >= 2 {
        let points: Vec<[f64; 2]> = g.samples.iter().map(|p| flat(plane, *p)).collect();
        document.polyline(&points, false, layer);
        return;
    }
    document.line(flat(plane, g.first), flat(plane, g.last), layer);
}

/// A flat face laid onto its own plane, the origin at the middle of the face.
pub fn face_document(face: &Shape) -> Result<DxfDocument, String> {
    let not_flat = || "that face is not flat, so it cannot go to DXF".to_owned();
    let p = face
        .face_plane()
        .map_err(|e| e.to_string())?
        .ok_or_else(not_flat)?;
    let plane = Plane::new(p.origin, p.normal, p.xdir, "Face").map_err(|_| not_flat())?;
    // put the origin at the middle of the face, so the DXF is centred
    let centre = face.centre().map_err(|e| e.to_string())?;
    let [u, v] = plane.to_2d(centre);
    let plane =
        Plane::new(plane.to_3d(u, v), plane.normal, plane.xdir, "Face").map_err(|_| not_flat())?;
    let mut document = DxfDocument::new();
    for edge in face.edges().map_err(|e| e.to_string())? {
        write_edge(&mut document, &edge, &plane, "0");
    }
    if document.is_empty() {
        return Err("that face produced no curves to export".to_owned());
    }
    Ok(document)
}

pub fn face_to_dxf(face: &Shape, path: &Path) -> Result<std::path::PathBuf, String> {
    face_document(face)?.save(path).map_err(|e| e.to_string())
}

/// A whole sketch flat, for when the profile is 2D already. Construction geometry is left out.
pub fn sketch_document(sketch: &Sketch) -> Result<DxfDocument, String> {
    let mut document = DxfDocument::new();
    for (id, e) in &sketch.entities {
        if e.construction {
            continue;
        }
        let at = |i: usize| {
            e.points
                .get(i)
                .and_then(|p| sketch.points.get(p))
                .map(|p| [p.x, p.y])
        };
        match (e.kind.as_str(), at(0), at(1)) {
            ("line", Some(a), Some(b)) => document.line(a, b, "0"),
            ("circle", Some(c), _) => document.circle(c, e.radius, "0"),
            ("arc", Some(c), _) => {
                if let Some((a0, a1)) = sketch.arc_angles(*id) {
                    document.arc(c, e.radius, a0.to_degrees(), a1.to_degrees(), "0");
                }
            }
            _ => document.polyline(&sketch.entity_polyline(*id, 64), false, "0"),
        }
    }
    if document.is_empty() {
        return Err("the sketch has nothing to export".to_owned());
    }
    Ok(document)
}

pub fn sketch_to_dxf(sketch: &Sketch, path: &Path) -> Result<std::path::PathBuf, String> {
    sketch_document(sketch)?
        .save(path)
        .map_err(|e| e.to_string())
}

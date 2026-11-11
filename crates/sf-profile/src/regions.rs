//! The regions a sketch's curves bound, and the profile an extrude would use.

use std::cmp::Ordering;

use sf_kernel::{KernelError, Shape};
use sf_sketch::Sketch;

use crate::faces::sketch_faces;
use crate::wires::sketch_edge;

/// Every smallest closed region the curves bound.
///
/// This is a real planar decomposition, not a walk over closed loops: a sheet
/// covering the sketch is split by every curve, and the pieces that do not reach
/// the sheet's border are the enclosed regions. Three overlapping circles come
/// back as seven separately selectable areas.
pub fn sketch_regions_faces(sketch: &Sketch) -> Vec<Shape> {
    let mut faces = curve_regions(sketch);
    faces.extend(crate::faces::text_faces(sketch));
    faces
}

fn curve_regions(sketch: &Sketch) -> Vec<Shape> {
    let curves: Vec<Shape> = sketch
        .entities
        .values()
        .filter(|e| !e.construction)
        .filter_map(|e| sketch_edge(sketch, e.id))
        .collect();
    if curves.is_empty() {
        return vec![];
    }

    // a rectangle in the plane comfortably bigger than the sketch
    let [umin, vmin, umax, vmax] = sketch.bounds();
    let margin = 1.6;
    let du = (umax - umin).max(1.0) * margin;
    let dv = (vmax - vmin).max(1.0) * margin;
    let (cu, cv) = ((umin + umax) / 2.0, (vmin + vmax) / 2.0);
    let corners = [
        (cu - du, cv - dv),
        (cu + du, cv - dv),
        (cu + du, cv + dv),
        (cu - du, cv + dv),
    ];
    let points: Vec<[f64; 3]> = corners
        .iter()
        .map(|&(u, v)| sketch.plane.to_3d(u, v))
        .collect();
    let Ok(host) = sf_kernel::polygon_face(&points) else {
        return vec![];
    };

    let refs: Vec<&Shape> = curves.iter().collect();
    let Ok(split) = sf_kernel::split_face(&host, &refs) else {
        return vec![];
    };
    let Ok(pieces) = split.faces() else {
        return vec![];
    };

    let touches_border = |face: &Shape| {
        face.vertices().unwrap_or_default().iter().any(|v| {
            let Ok(c) = v.centre() else { return false };
            let [u, w] = sketch.plane.to_2d(c);
            ((u - cu).abs() - du).abs() < 1e-6 || ((w - cv).abs() - dv).abs() < 1e-6
        })
    };

    // what a sheet left over outside the sketch looks like is a piece touching the border
    let mut kept: Vec<(Shape, [f64; 4])> = Vec::new();
    for face in pieces {
        let area = face.area().unwrap_or(0.0);
        if area < 1e-9 || touches_border(&face) {
            continue;
        }
        let c = face.centre().unwrap_or([0.0; 3]);
        kept.push((
            face,
            [round6(-area), round6(c[0]), round6(c[1]), round6(c[2])],
        ));
    }
    // a fixed order, so a region keeps its place between rebuilds: largest first,
    // then by where it is (equal ones keep the order the split gave them)
    kept.sort_by(|a, b| {
        a.1.iter()
            .zip(&b.1)
            .map(|(x, y)| x.partial_cmp(y).unwrap_or(Ordering::Equal))
            .find(|o| *o != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    });
    kept.into_iter().map(|(f, _)| f).collect()
}

/// Round to six places the way a decimal rounding does, so nearly equal sort
/// keys compare equal.
fn round6(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap_or(x)
}

/// One closed region of a sketch.
#[derive(Debug, Clone)]
pub struct Region {
    pub index: usize,
    pub face: Shape,
    /// A point that lies on the region, in sketch coordinates. A crescent's
    /// centre of mass falls outside it, so this is not always the centroid.
    pub centre: [f64; 2],
    /// The centre of mass, in sketch coordinates.
    pub centroid: [f64; 2],
    pub area: f64,
}

/// A point that really lies on a face, in sketch coordinates: the centre of mass
/// when that is on the face, otherwise one found by looking over the face.
fn inside_point(face: &Shape, sketch: &Sketch) -> [f64; 2] {
    let centre = sketch.plane.to_2d(face.centre().unwrap_or([0.0; 3]));
    if let Ok(true) = face.contains_point(sketch.plane.to_3d(centre[0], centre[1])) {
        return centre;
    }
    match face.interior_point() {
        Ok(Some(p)) => sketch.plane.to_2d(p),
        _ => centre,
    }
}

/// Every closed region of a sketch, each with a point that is on it, so it can be
/// told apart from the others and hit. When the curves give no regions the
/// closed loops stand in for them.
pub fn sketch_regions(sketch: &Sketch) -> Vec<Region> {
    let mut faces = sketch_regions_faces(sketch);
    if faces.is_empty() {
        faces = sketch_faces(sketch);
    }
    faces
        .into_iter()
        .enumerate()
        .map(|(index, face)| Region {
            index,
            centre: inside_point(&face, sketch),
            centroid: sketch.plane.to_2d(face.centre().unwrap_or([0.0; 3])),
            area: face.area().unwrap_or(0.0),
            face,
        })
        .collect()
}

/// The material a sketch contributes: its faces, or only the chosen regions. One
/// face is the profile; several are bundled.
pub fn sketch_profile(sketch: &Sketch, regions: Option<&[Region]>) -> Result<Shape, KernelError> {
    let faces: Vec<Shape> = match regions {
        Some(r) => r.iter().map(|r| r.face.clone()).collect(),
        None => sketch_faces(sketch),
    };
    match faces.len() {
        0 => Err(KernelError(format!(
            "sketch '{}' has no closed profile",
            sketch.name
        ))),
        1 => Ok(faces.into_iter().next().expect("one face")),
        _ => {
            let refs: Vec<&Shape> = faces.iter().collect();
            Ok(sf_kernel::compound(&refs))
        }
    }
}

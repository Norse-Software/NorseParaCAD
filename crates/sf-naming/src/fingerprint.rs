use sf_kernel::{KernelError, Shape};

use crate::shape_ref::RefKind;

/// Round to six places, the way Python's `round(x, 6)` does: correctly, and halves
/// to the even digit.
pub(crate) fn round6(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap_or(x)
}

/// What a face, edge or corner is like, rounded as it is kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint {
    pub kind: RefKind,
    pub index: usize,
    pub centre: [f64; 3],
    pub size: f64,
    pub geom: String,
    /// For a flat face: which way it looks, outwards.
    pub normal: Option<[f64; 3]>,
}

/// The outward normal of a flat face, rounded; `None` for any other face.
pub(crate) fn face_normal(face: &Shape) -> Option<[f64; 3]> {
    let plane = face.face_plane().ok().flatten()?;
    let mult = if face.is_reversed() { -1.0 } else { 1.0 };
    Some(plane.normal.map(|c| round6(c * mult)))
}

impl Fingerprint {
    /// Describe a sub-shape well enough to find it again after a rebuild.
    pub fn of(shape: &Shape, kind: RefKind, index: usize) -> Result<Fingerprint, KernelError> {
        let centre = shape.centre()?.map(round6);
        let (size, geom, normal) = match kind {
            RefKind::Edge => (
                shape.length()?,
                shape.curve_type()?.as_str().to_owned(),
                None,
            ),
            RefKind::Face => (
                shape.area()?,
                shape.surface_type()?.as_str().to_owned(),
                face_normal(shape),
            ),
            RefKind::Vertex => (0.0, "vertex".to_owned(), None),
        };
        Ok(Fingerprint {
            kind,
            index,
            centre,
            size: round6(size),
            geom,
            normal,
        })
    }
}

/// A kind of surface or curve as a plain word. The old program wrote
/// OpenCASCADE's names, like `GeomAbs_SurfaceType.GeomAbs_Plane`; those are turned
/// into the plain ones, and anything else is left as it is.
pub fn normalise_geom(text: &str) -> String {
    let Some((_, name)) = text.split_once(".GeomAbs_") else {
        return text.to_owned();
    };
    match name {
        "Line" | "Circle" | "Ellipse" | "Hyperbola" | "Parabola" | "Plane" | "Cylinder"
        | "Cone" | "Sphere" | "Torus" => name.to_ascii_lowercase(),
        "BezierCurve" | "BezierSurface" => "bezier".to_owned(),
        "BSplineCurve" | "BSplineSurface" => "bspline".to_owned(),
        "OffsetCurve" | "OffsetSurface" => "offset".to_owned(),
        "OtherCurve" | "OtherSurface" => "other".to_owned(),
        "SurfaceOfRevolution" => "revolution".to_owned(),
        "SurfaceOfExtrusion" => "extrusion".to_owned(),
        _ => text.to_owned(),
    }
}

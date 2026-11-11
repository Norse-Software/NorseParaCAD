//! Frames: what a constraint can attach to, made from a picked face, edge or corner, and
//! which pairs of them each kind of constraint can drive.

use sf_kernel::{CurveType, Kind, Shape, SurfaceGeometry};

use crate::model::{ANGLE, AXIS, CIRCLE, FLUSH, Frame, INSERT, MATE, PLANE, POINT, TANGENT};
use crate::placement::V3;

fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    v.map(|c| c / n)
}

/// Slide an axis anchor along to the nearest point to `point`. A cylinder's stored axis can
/// be anchored anywhere, often far outside the face that was picked; anchoring it beside
/// the face keeps offsets readable.
fn project_onto_axis(point: V3, origin: V3, direction: V3) -> V3 {
    let t: f64 = (0..3).map(|i| (point[i] - origin[i]) * direction[i]).sum();
    [0, 1, 2].map(|i| origin[i] + t * direction[i])
}

fn frame(kind: &str, origin: V3, direction: V3, radius: f64, label: &str) -> Frame {
    Frame {
        kind: kind.to_owned(),
        origin,
        direction,
        radius,
        label: label.to_owned(),
        ..Frame::default()
    }
}

/// Describe a picked face, edge or corner as a constraint frame. `None` for geometry nothing
/// can be mated to (a spline face, a free-form edge, a sphere): better than inventing a
/// frame that would solve wrongly.
pub fn frame_from_shape(shape: &Shape) -> Option<Frame> {
    if shape.is_null() {
        return None;
    }
    match shape.kind()? {
        Kind::Face => {
            let centre = shape.centre().ok()?;
            match shape.surface_geometry().ok()? {
                SurfaceGeometry::Plane { normal, .. } => {
                    // the surface's own normal; a reversed face points the other way, and
                    // "which way does this face look" is the whole basis of a mate
                    let n = if shape.is_reversed() {
                        normal.map(|c| -c)
                    } else {
                        normal
                    };
                    Some(frame(PLANE, centre, unit(n), 0.0, "planar face"))
                }
                SurfaceGeometry::Cylinder {
                    origin,
                    axis,
                    radius,
                } => {
                    let d = unit(axis);
                    Some(frame(
                        AXIS,
                        project_onto_axis(centre, origin, d),
                        d,
                        radius,
                        "cylindrical face",
                    ))
                }
                SurfaceGeometry::Cone {
                    origin,
                    axis,
                    ref_radius,
                    ..
                } => {
                    let d = unit(axis);
                    Some(frame(
                        AXIS,
                        project_onto_axis(centre, origin, d),
                        d,
                        ref_radius,
                        "conical face",
                    ))
                }
                _ => None,
            }
        }
        Kind::Edge => {
            let g = shape.edge_geometry().ok()?;
            match shape.curve_type().ok()? {
                CurveType::Circle => Some(frame(
                    CIRCLE,
                    g.centre,
                    unit(g.axis),
                    g.radius,
                    "circular edge",
                )),
                CurveType::Line => {
                    // the line runs from where its parameter starts to where it ends
                    let d = unit([0, 1, 2].map(|i| g.last[i] - g.first[i]));
                    Some(frame(
                        AXIS,
                        project_onto_axis(shape.centre().ok()?, g.first, d),
                        d,
                        0.0,
                        "straight edge",
                    ))
                }
                _ => None,
            }
        }
        Kind::Vertex => Some(frame(
            POINT,
            shape.centre().ok()?,
            [0.0, 0.0, 1.0],
            0.0,
            "vertex",
        )),
        _ => None,
    }
}

/// What a kind is called to a person.
pub fn kind_label(kind: &str) -> &str {
    match kind {
        MATE => "Mate",
        FLUSH => "Flush",
        ANGLE => "Angle",
        TANGENT => "Tangent",
        INSERT => "Insert",
        other => crate::kinds_more::label(other).unwrap_or(other),
    }
}

/// Whether this pairing is one the solver knows how to drive.
pub fn compatible(a: Option<&Frame>, b: Option<&Frame>, kind: &str) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if let Some(yes) = crate::kinds_more::compatible(a, b, kind) {
        return yes;
    }
    match kind {
        INSERT => a.axial() && b.axial(),
        ANGLE => a.kind != POINT && b.kind != POINT,
        TANGENT => {
            (a.axial() && b.kind == PLANE)
                || (a.kind == PLANE && b.axial())
                || (a.axial() && b.axial())
        }
        // mate and flush cope with every combination except a corner under flush, which
        // has nothing to align
        FLUSH => a.kind != POINT && b.kind != POINT,
        _ => true,
    }
}

/// One line saying what this constraint will actually do.
pub fn describe(kind: &str, a: Option<&Frame>, b: Option<&Frame>) -> String {
    let label = |f: Option<&Frame>| f.map_or("?", |f| f.label.as_str()).to_owned();
    if !compatible(a, b, kind) {
        return format!(
            "{} does not apply to a {} and a {}.",
            kind_label(kind),
            label(a),
            label(b)
        );
    }
    let (Some(a), Some(b)) = (a, b) else {
        return String::new();
    };
    if let Some(d) = crate::kinds_more::describe(kind, a, b) {
        return d;
    }
    match kind {
        INSERT => "Axes collinear, circles held apart by the offset.".to_owned(),
        ANGLE => "A fixed angle between the two directions.".to_owned(),
        TANGENT => "The round face rolls against the other, touching.".to_owned(),
        _ if a.axial() && b.axial() => {
            "Axes made collinear; the part can still slide along them.".to_owned()
        }
        _ if a.kind == PLANE && b.kind == PLANE => if kind == MATE {
            "Faces turned towards each other."
        } else {
            "Faces turned the same way."
        }
        .to_owned(),
        _ => format!(
            "{} between a {} and a {}.",
            kind_label(kind),
            a.label,
            b.label
        ),
    }
}

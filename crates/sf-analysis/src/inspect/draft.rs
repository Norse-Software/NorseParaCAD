//! Draft analysis: the angle every face makes to a pull direction.
//!
//! **draft angle = 90 degrees - angle(outward normal, pull direction)**. A wall parallel to the
//! pull has 0 degrees of draft, a face that looks straight along the pull has 90, a face that looks
//! against it has -90 (an undercut for that pull). With `two_sided` the pull works both ways, so
//! the angle is taken to the nearer of the pull and its opposite and a face never has less than 0.

use super::{Surface, V3, dot, node_normal, unit};
use sf_core::command::CommandError;
use sf_kernel::SurfaceType;

/// The draft angle of a surface with outward normal `normal` for the pull `pull`, in degrees.
/// Neither vector has to have length 1. A vector without length gives NaN.
pub fn draft_deg(normal: V3, pull: V3, two_sided: bool) -> f64 {
    let (Some(n), Some(p)) = (unit(normal), unit(pull)) else {
        return f64::NAN;
    };
    let angle = dot(n, p).clamp(-1.0, 1.0).acos().to_degrees();
    if two_sided {
        90.0 - angle.min(180.0 - angle)
    } else {
        90.0 - angle
    }
}

/// A pull direction from a word: `x`, `y`, `z`, optionally with `+` or `-` in front.
pub fn axis_of(text: &str) -> Option<V3> {
    let t = text.trim().to_lowercase();
    let (sign, axis) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(&t)),
    };
    match axis {
        "x" => Some([sign, 0.0, 0.0]),
        "y" => Some([0.0, sign, 0.0]),
        "z" => Some([0.0, 0.0, sign]),
        _ => None,
    }
}

/// How one face stands against the pull.
#[derive(Debug, Clone)]
pub struct FaceDraft {
    pub face: usize,
    pub lowest: f64,
    pub highest: f64,
    /// Where the lowest draft is.
    pub at: V3,
}

pub struct DraftResult {
    pub faces: Vec<Option<FaceDraft>>,
    /// The draft angle at every node of the overlay (faces in order, nodes one after another).
    pub node_values: Vec<Option<f64>>,
}

/// The draft of every node of every face.
pub fn analyse(surface: &Surface, pull: V3, two_sided: bool) -> Result<DraftResult, CommandError> {
    let mut faces = Vec::new();
    let mut node_values = Vec::new();
    for (fi, f) in surface.faces.iter().enumerate() {
        let Some(m) = &f.uv else {
            faces.push(None);
            continue;
        };
        let flat_normal = if f.kind == SurfaceType::Plane {
            Some(node_normal(f, 0)?)
        } else {
            None
        };
        let mut best: Option<FaceDraft> = None;
        for (k, n) in m.nodes.iter().enumerate() {
            let normal = match flat_normal {
                Some(v) => v,
                None => node_normal(f, k)?,
            };
            let d = draft_deg(normal, pull, two_sided);
            node_values.push(d.is_finite().then_some(d));
            if !d.is_finite() {
                continue;
            }
            match &mut best {
                None => {
                    best = Some(FaceDraft {
                        face: fi,
                        lowest: d,
                        highest: d,
                        at: n.point,
                    });
                }
                Some(b) => {
                    if d < b.lowest {
                        b.lowest = d;
                        b.at = n.point;
                    }
                    b.highest = b.highest.max(d);
                }
            }
        }
        faces.push(best);
    }
    Ok(DraftResult { faces, node_values })
}

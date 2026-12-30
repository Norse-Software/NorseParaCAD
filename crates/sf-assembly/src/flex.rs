//! The flexible solve of a sub-assembly (F13.8c): the parent's constraints reach into a flexible
//! copy and move the parts inside it, through the copy's own joints.
//!
//! A constraint the parent puts on a face or an edge of a flexible copy holds on to the part
//! inside the copy that the piece belongs to (`inner` in the attachment: the inner component and
//! the piece on its own part). Where that piece is in the copy depends on how far the copy's
//! joints (revolute, slider, cylindrical) stand. When the parent's constraints are not met with
//! the joints where they are, the joint values of the copy are solved for too: each try poses the
//! copy (the sub-assembly rebuilt with those values, its own constraints solved), finds the
//! pieces again and solves the parent; the values that leave the least are kept on the copy
//! (`joint_values`, as `assembly.flexible` writes them), within the joints' limits. Only that copy
//! moves; the sub-assembly's file and its other copies stay as they are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use sf_kernel::Shape;
use sf_part::commands::PartShape;

use crate::frames::frame_from_shape;
use crate::joint::{CYLINDRICAL, REVOLUTE, SLIDER};
use crate::library::{Library, scope_of};
use crate::model::{Assembly, Attachment, Frame};
use crate::pattern::flipped;
use crate::placement::{Placement, V3};
use crate::rebuild::{Rebuild, frame_lookup, rebuild};
use crate::solver::{ResolvedConstraint, SATISFIED, residual_rows, solve};

/// A drivable joint of a flexible copy: its name, its limits, where it stands (degrees, or mm for
/// a slider).
#[derive(Debug, Clone)]
pub(crate) struct FlexJoint {
    pub name: String,
    pub limits: Option<[f64; 2]>,
    pub value: f64,
}

/// A flexible copy as it stands: the sub-assembly's file, and what it is built from.
pub(crate) struct FlexCopy {
    pub path: PathBuf,
    /// The variant of the sub-assembly it is placed as.
    pub variant: Option<String>,
    pub file: Assembly,
    pub scope: HashMap<String, f64>,
    pub joints: Vec<FlexJoint>,
}

impl FlexCopy {
    pub(crate) fn read(
        path: &Path,
        variant: Option<String>,
        values: &Map<String, Value>,
    ) -> Option<FlexCopy> {
        let doc = crate::variants::read_variant(path, variant.as_deref()).ok()?;
        if doc.kind != sf_core::model::DocKind::Assembly {
            return None;
        }
        let file = Assembly::from_model(&doc.model);
        let joints = file
            .joints
            .iter()
            .filter(|j| matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL))
            .map(|j| {
                let slide = j.kind == SLIDER;
                FlexJoint {
                    name: j.name.clone(),
                    limits: if slide {
                        j.slide_limits.or(j.limits)
                    } else {
                        j.limits
                    },
                    value: values
                        .get(&j.name)
                        .and_then(Value::as_f64)
                        .unwrap_or(if slide { j.slide } else { j.value }),
                }
            })
            .collect();
        Some(FlexCopy {
            path: path.to_path_buf(),
            variant,
            file,
            scope: scope_of(&doc.model),
            joints,
        })
    }

    /// The values of the joints as `joint_values` keeps them.
    pub(crate) fn values_of(&self, x: &[f64]) -> Map<String, Value> {
        self.joints
            .iter()
            .zip(x)
            .map(|(j, v)| (j.name.clone(), json!(v)))
            .collect()
    }
}

/// The copy posed at these values: the sub-assembly with its components where its own solve puts
/// them, and what its rebuild found (the bodies of the inner components).
pub(crate) fn posed(
    library: &mut Library,
    copy: &FlexCopy,
    values: &Map<String, Value>,
    depth: usize,
) -> Option<(Assembly, Rebuild)> {
    let mut sub = copy.file.clone();
    crate::subasm::posed(&mut sub, values).ok()?;
    let built = rebuild(
        &mut sub,
        &copy.scope,
        copy.path.parent().unwrap_or(Path::new("")),
        library,
        depth + 1,
    );
    Some((sub, built))
}

fn frame_placed(f: &Frame, flips: [bool; 3], p: &Placement) -> Frame {
    let mut g = f.clone();
    g.origin = p.apply_point(flipped(f.origin, flips));
    g.direction = p.apply_direction(flipped(f.direction, flips));
    g
}

fn close(a: V3, b: V3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5)
}

/// The inner component and piece of a copy a parent's attachment lies on, found by where the
/// piece is: the piece of an inner part that, placed in the copy, has the attachment's frame.
pub(crate) fn find_inner(att: &Attachment, sub: &Assembly, built: &Rebuild) -> Option<Attachment> {
    let edge = att.kind == "edge";
    for o in sub
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        let Some(shape) = built.state(o.id).and_then(|s| s.shape.clone()) else {
            continue;
        };
        let Ok(part) = PartShape::from_shape(shape) else {
            continue;
        };
        let pool = if edge {
            &part.edge_pool
        } else {
            &part.face_pool
        };
        for (k, piece) in pool.iter().enumerate() {
            let Some(f) = frame_from_shape(piece) else {
                continue;
            };
            let placed = frame_placed(&f, o.reflect(), &o.placement);
            let d = (0..3)
                .map(|i| placed.direction[i] * att.frame.direction[i])
                .sum::<f64>();
            if placed.kind == att.frame.kind
                && close(placed.origin, att.frame.origin)
                && (d > 1.0 - 1e-6 || (att.frame.kind != crate::model::PLANE && d < -1.0 + 1e-6))
                && (placed.radius - att.frame.radius).abs() < 1e-6
            {
                let reference = sf_naming::ShapeRef::capture(
                    piece,
                    if edge {
                        sf_naming::RefKind::Edge
                    } else {
                        sf_naming::RefKind::Face
                    },
                    k,
                    None,
                )
                .ok()?;
                return Some(Attachment {
                    occurrence: o.id,
                    kind: att.kind.clone(),
                    reference: Some(reference),
                    frame: f,
                    extra: Default::default(),
                });
            }
        }
    }
    None
}

/// The frame, in the copy's own coordinates, of an inner attachment with the copy posed.
pub(crate) fn inner_frame(
    inner: &mut Attachment,
    sub: &Assembly,
    built: &Rebuild,
) -> Option<Frame> {
    let o = sub.occurrence(inner.occurrence)?;
    let shape = built.state(o.id)?.shape.clone()?;
    let f = frame_lookup(inner, &shape).0?;
    Some(frame_placed(&f, o.reflect(), &o.placement))
}

/// A parent constraint's side that lies inside a flexible copy.
pub(crate) struct InnerSide {
    /// Which of the resolved constraints, and which side (0 for `a`).
    pub resolved: usize,
    pub side: usize,
    pub copy: i64,
    pub flips: [bool; 3],
    pub inner: Attachment,
}

/// Solve the joints of the flexible copies the parent's constraints reach into: the values that
/// leave the parent's constraints least unmet. Returns the values found per copy (only for copies
/// whose values changed), with the resolved constraints' frames brought to them.
pub(crate) fn solve_joints(
    library: &mut Library,
    copies: &HashMap<i64, FlexCopy>,
    sides: &[InnerSide],
    resolved: &mut [ResolvedConstraint],
    placements: &HashMap<i64, Placement>,
    free: &[i64],
    depth: usize,
) -> HashMap<i64, Map<String, Value>> {
    // the unknowns: every drivable joint of every copy reached into
    let mut vars: Vec<(i64, usize)> = Vec::new();
    for (id, c) in copies {
        if sides.iter().any(|s| s.copy == *id) {
            for k in 0..c.joints.len() {
                vars.push((*id, k));
            }
        }
    }
    vars.sort_unstable();
    if vars.is_empty() {
        return HashMap::new();
    }
    let start: Vec<f64> = vars
        .iter()
        .map(|(id, k)| copies[id].joints[*k].value)
        .collect();
    let clamp = |x: &mut [f64]| {
        for (v, (id, k)) in x.iter_mut().zip(&vars) {
            if let Some([lo, hi]) = copies[id].joints[*k].limits {
                *v = v.clamp(lo, hi);
            }
        }
    };
    // the frames of the inner sides at these values, put into a copy of the constraints
    let frames_at = |library: &mut Library, x: &[f64]| -> Option<Vec<ResolvedConstraint>> {
        let mut out = resolved.to_vec();
        for (id, c) in copies {
            if !sides.iter().any(|s| s.copy == *id) {
                continue;
            }
            let vals: Vec<f64> = vars
                .iter()
                .zip(x)
                .filter(|((cid, _), _)| cid == id)
                .map(|(_, v)| *v)
                .collect();
            let (sub, built) = posed(library, c, &c.values_of(&vals), depth)?;
            for s in sides.iter().filter(|s| s.copy == *id) {
                let mut inner = s.inner.clone();
                let mut f = inner_frame(&mut inner, &sub, &built)?;
                f.origin = flipped(f.origin, s.flips);
                f.direction = flipped(f.direction, s.flips);
                let target = &mut out[s.resolved];
                let keep = if s.side == 0 {
                    &target.frame_a
                } else {
                    &target.frame_b
                };
                f.extra = keep.extra.clone();
                if s.side == 0 {
                    target.frame_a = f;
                } else {
                    target.frame_b = f;
                }
            }
        }
        Some(out)
    };
    let rows_at =
        |library: &mut Library, x: &[f64]| -> Option<(Vec<f64>, Vec<ResolvedConstraint>)> {
            let cs = frames_at(library, x)?;
            let mut p = placements.clone();
            solve(&mut p, &cs, free, 60);
            Some((residual_rows(&p, &cs), cs))
        };
    let Some((mut r, mut best_cs)) = rows_at(library, &start) else {
        return HashMap::new();
    };
    let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    let mut x = start.clone();
    let mut lambda = 1e-3;
    for _ in 0..30 {
        // well inside what the solver calls met, so the joint's value is as exact as the rest
        if cost(&r) < (SATISFIED * 1e-4).powi(2) {
            break;
        }
        // the slope of every residual by every joint, a small step each way
        let n = x.len();
        let mut jac = nalgebra::DMatrix::<f64>::zeros(r.len(), n);
        let mut usable = true;
        for k in 0..n {
            let h = 1e-4 * x[k].abs().max(1.0);
            let mut xp = x.clone();
            xp[k] += h;
            let Some((rp, _)) = rows_at(library, &xp) else {
                usable = false;
                break;
            };
            if rp.len() != r.len() {
                usable = false;
                break;
            }
            for i in 0..r.len() {
                jac[(i, k)] = (rp[i] - r[i]) / h;
            }
        }
        if !usable {
            break;
        }
        let rv = nalgebra::DVector::from_vec(r.clone());
        let jt = jac.transpose();
        let mut improved = false;
        for _ in 0..8 {
            let a = &jt * &jac + nalgebra::DMatrix::<f64>::identity(n, n) * lambda;
            let Some(step) = a.lu().solve(&(-(&jt * &rv))) else {
                lambda *= 10.0;
                continue;
            };
            let mut xn: Vec<f64> = x.iter().zip(step.iter()).map(|(a, b)| a + b).collect();
            clamp(&mut xn);
            if let Some((rn, cs)) = rows_at(library, &xn)
                && cost(&rn) < cost(&r)
            {
                x = xn;
                r = rn;
                best_cs = cs;
                lambda = (lambda / 10.0).max(1e-9);
                improved = true;
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    if x == start {
        return HashMap::new();
    }
    resolved.clone_from_slice(&best_cs);
    let mut out = HashMap::new();
    for (id, c) in copies {
        let vals: Vec<f64> = vars
            .iter()
            .zip(&x)
            .filter(|((cid, _), _)| cid == id)
            .map(|(_, v)| *v)
            .collect();
        if !vals.is_empty() {
            out.insert(*id, c.values_of(&vals));
        }
    }
    out
}

/// The body of the copy posed at the values found.
pub(crate) fn body_at(
    library: &mut Library,
    copy: &FlexCopy,
    values: &Map<String, Value>,
    depth: usize,
) -> Option<Shape> {
    library
        .shape_posed(&copy.path, depth, values, copy.variant.as_deref())
        .ok()
        .flatten()
}

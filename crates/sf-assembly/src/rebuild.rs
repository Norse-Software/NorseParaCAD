//! Rebuilding an assembly: load the bodies, find again the geometry the constraints hold on
//! to, solve, place.
//!
//! Each step degrades rather than fails: a part that is missing marks its occurrence and the
//! rest still builds, a constraint whose face has been modelled away is marked and skipped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};

use crate::frames::{compatible, describe, frame_from_shape};
use crate::library::{ComponentError, Library};
use serde_json::Value;

use crate::model::{Assembly, Attachment, Frame, POINT};
use crate::pattern::flipped;
use crate::placement::Placement;
use crate::solver::{ResolvedConstraint, solve};

/// How far a found frame's direction may have turned in the part's own coordinates and still
/// be taken for the same geometry.
pub const DIRECTION_TOLERANCE: f64 = 0.9;
/// How far its radius may have changed, relative.
pub const RADIUS_TOLERANCE: f64 = 0.25;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyReport {
    pub ok: bool,
    /// How many ways the free components can still move.
    pub dof: usize,
    pub placed: usize,
    /// The components whose file was not found.
    pub missing: Vec<String>,
    pub errors: Vec<String>,
    /// The constraints that held on to geometry which could not be found again after a change
    /// (a part made much bigger or smaller, say): the frame they stored stands, so the assembly
    /// may report itself built with such a constraint holding the parts to where they were.
    pub stale: Vec<String>,
    pub solver: String,
}

impl AssemblyReport {
    pub fn message(&self) -> String {
        if let Some(first) = self.missing.first() {
            return format!("{} component(s) missing - {first}", self.missing.len());
        }
        if let Some(first) = self.errors.first() {
            return first.clone();
        }
        if self.placed == 0 {
            return "Empty assembly - place a component to begin".to_owned();
        }
        let how = if self.solver.is_empty() {
            "placed"
        } else {
            &self.solver
        };
        format!("{} component(s), {how}", self.placed)
    }
}

/// What a rebuild found out about one occurrence.
#[derive(Debug, Clone, Default)]
pub struct OccurrenceState {
    pub id: i64,
    pub error: String,
    /// What in the variant it is placed as needs a look: a feature that did not build, or that is
    /// built on one the variant turns off.
    pub notes: Vec<String>,
    /// The component's body in its own coordinates.
    pub shape: Option<Shape>,
    /// The work planes, axes and points of its part, in the same coordinates.
    pub work: Option<std::rc::Rc<crate::datum::WorkSet>>,
}

/// What a rebuild made. The assembly it was given has its placements, and the frames and
/// references of its attachments, brought up to date.
pub struct Rebuild {
    pub report: AssemblyReport,
    pub occurrences: Vec<OccurrenceState>,
    /// The error of each constraint that has one, by id.
    pub constraint_errors: HashMap<i64, String>,
    /// Everything that is visible, each part where it sits, as one shape.
    pub shape: Option<Shape>,
    /// The file each body in `shape` came from, in its order.
    pub members: Vec<Option<PathBuf>>,
}

impl Rebuild {
    pub fn state(&self, id: i64) -> Option<&OccurrenceState> {
        self.occurrences.iter().find(|o| o.id == id)
    }
}

/// What a component is called to a person: its name, else its label, else its file.
pub fn label_of(o: &crate::model::Occurrence) -> String {
    [&o.name, &o.reference.label, &o.reference.name]
        .into_iter()
        .find(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "Component".to_owned())
}

/// The file of an occurrence: where its reference points from `base`, or (for an assembly
/// that has never been saved, whose references are absolute) as it stands.
pub fn component_path(o: &crate::model::Occurrence, base: &Path) -> Option<PathBuf> {
    if base.as_os_str().is_empty() {
        let p = PathBuf::from(&o.reference.path);
        return (!o.reference.path.is_empty() && p.exists()).then_some(p);
    }
    o.reference.resolve(base)
}

/// A component's body where it sits: turned about its own origin, then shifted.
pub fn placed(shape: &Shape, p: &Placement) -> Result<Shape, sf_kernel::KernelError> {
    let theta = p.rotation.iter().map(|c| c * c).sum::<f64>().sqrt();
    let turned = if theta > 1e-12 {
        let axis = p.rotation.map(|c| c / theta);
        sf_kernel::rotate(shape, [0.0; 3], axis, theta.to_degrees())?
    } else {
        shape.clone()
    };
    sf_kernel::translate(&turned, p.position)
}

/// An occurrence's body where it sits: flipped along the axes it is mirrored in, turned about
/// its own origin, then shifted. The flip is done in the part's own coordinates, before the
/// placement, which is what makes a mirrored copy a placement and a flip rather than a
/// second file.
pub fn placed_occurrence(
    shape: &Shape,
    o: &crate::model::Occurrence,
) -> Result<Shape, sf_kernel::KernelError> {
    let mask = o.reflect();
    let mut body = shape.clone();
    for (k, flip) in mask.iter().enumerate() {
        if *flip {
            let mut normal = [0.0; 3];
            normal[k] = 1.0;
            let mut xdir = [0.0; 3];
            xdir[(k + 1) % 3] = 1.0;
            body = sf_kernel::mirror(&body, [0.0; 3], normal, xdir)?;
        }
    }
    placed(&body, &o.placement)
}

/// Whether a frame found again is plausibly the one that was stored.
fn same_sort(cached: &Frame, found: &Frame) -> bool {
    if cached.kind.is_empty() {
        return true; // nothing to compare against yet
    }
    if cached.kind != found.kind {
        return false;
    }
    if cached.radius > 1e-9
        && (found.radius - cached.radius).abs() > RADIUS_TOLERANCE * cached.radius
    {
        return false;
    }
    if cached.kind == POINT {
        return true;
    }
    let dot: f64 = (0..3)
        .map(|i| cached.direction[i] * found.direction[i])
        .sum();
    dot > DIRECTION_TOLERANCE
}

/// Re-fingerprint a reference from what it actually bound to. Without it a face that creeps a
/// little on every edit eventually drifts outside the match tolerance and the reference is
/// lost for good.
fn refresh(reference: &mut ShapeRef, shape: &Shape, found: &Shape) {
    let pool = if reference.kind == RefKind::Edge {
        shape.edges()
    } else {
        shape.faces()
    };
    let Ok(pool) = pool else { return };
    if let Some(i) = pool.iter().position(|c| c.same_as(found))
        && let Ok(fresh) = ShapeRef::capture(found, reference.kind, i, None)
    {
        reference.index = i;
        reference.centre = fresh.centre;
        reference.size = fresh.size;
        reference.geom = fresh.geom;
        reference.resolved = true;
    }
}

/// The constrained geometry on the body as it stands now.
///
/// The fingerprint match is tried first. When it misses (a face that moved further than the
/// naming tolerance allows, which a part getting thicker does easily), the stored frame is
/// kept, and so it is when what was found is no longer the same sort of thing: same kind,
/// same radius, still facing the same way in the part's own coordinates. That check is what
/// keeps a wrong match from quietly mating the wrong face.
pub fn frame_for(attachment: &mut Attachment, shape: &Shape) -> Option<Frame> {
    frame_lookup(attachment, shape).0
}

/// [`frame_for`], and whether the stored frame had to stand because the geometry it was made
/// from could not be found again (or no longer is the same sort of thing).
pub fn frame_lookup(attachment: &mut Attachment, shape: &Shape) -> (Option<Frame>, bool) {
    let cached = attachment.frame.clone();
    // nothing to find it by: what was stored stands
    let Some(reference) = attachment.reference.as_mut() else {
        return (Some(cached), false);
    };
    let found = match reference.resolve(shape) {
        Ok(Some(found)) => found,
        _ => return (Some(cached), true),
    };
    let Some(frame) = frame_from_shape(&found) else {
        return (Some(cached), true);
    };
    if !same_sort(&cached, &frame) {
        return (Some(cached), true);
    }
    attachment.frame = frame.clone();
    if let Some(reference) = attachment.reference.as_mut() {
        refresh(reference, shape, &found);
    }
    (Some(frame), false)
}

/// The density of the material an assembly is made of, in g/cm3, as the file keeps it. A file
/// that says nothing is the stand-in material, which weighs 1.
pub fn density_of(model: &serde_json::Map<String, serde_json::Value>) -> f64 {
    model
        .get("density")
        .and_then(serde_json::Value::as_f64)
        .map_or(1.0, |d| d.max(0.0))
}

/// The mass in grams of a body whose volume is in cubic millimetres.
pub fn mass_g(volume_mm3: f64, density: f64) -> f64 {
    volume_mm3 / 1000.0 * density
}

/// Load the bodies, re-find the constrained geometry, solve, place.
pub fn rebuild(
    asm: &mut Assembly,
    scope: &HashMap<String, f64>,
    base: &Path,
    library: &mut Library,
    depth: usize,
) -> Rebuild {
    let mut report = AssemblyReport::default();
    let mut states: Vec<OccurrenceState> = Vec::new();

    for o in &asm.occurrences {
        let mut state = OccurrenceState {
            id: o.id,
            ..OccurrenceState::default()
        };
        if o.suppressed {
            states.push(state);
            continue;
        }
        let label = label_of(o);
        let Some(path) = component_path(o, base) else {
            state.error = format!(
                "file not found: {}",
                if o.reference.path.is_empty() {
                    "(no path)"
                } else {
                    &o.reference.path
                }
            );
            report.missing.push(label);
            states.push(state);
            continue;
        };
        // a flexible copy of a sub-assembly stands in a pose of its own
        let values = crate::subasm::joint_values(o);
        let variant = crate::variants::variant_of(o);
        // an adaptive part stands at the sizes the assembly found for it
        let adapted = crate::adaptive::values_of(o);
        let shape = if adapted.is_empty() {
            library.shape_posed(&path, depth, &values, variant.as_deref())
        } else {
            library.shape_adapted(&path, variant.as_deref(), &adapted)
        };
        match shape {
            Ok(shape) => state.shape = shape,
            Err(ComponentError(text)) => {
                state.error = text.clone();
                report.errors.push(format!("{label}: {text}"));
            }
        }
        if variant.is_some() {
            state.notes = library.take_notes();
        }
        state.work = library.work_geometry(&path, variant.as_deref(), &adapted);
        states.push(state);
    }
    let index_of = |states: &[OccurrenceState], id: i64| states.iter().position(|s| s.id == id);

    // the flexible copies of sub-assemblies, which the constraints may reach into
    let mut copies: HashMap<i64, crate::flex::FlexCopy> = HashMap::new();
    for o in asm.occurrences.iter().filter(|o| !o.suppressed) {
        if crate::subasm::flexible(o)
            && let Some(p) = component_path(o, base)
            && let Some(c) = crate::flex::FlexCopy::read(
                &p,
                crate::variants::variant_of(o),
                &crate::subasm::joint_values(o),
            )
        {
            copies.insert(o.id, c);
        }
    }
    let mut posed_now: HashMap<i64, Option<(Assembly, Rebuild)>> = HashMap::new();
    let mut inner_sides: Vec<crate::flex::InnerSide> = Vec::new();
    // the adaptive parts, whose sizes the constraints may set
    let adapt_copies: HashMap<i64, crate::adaptive::AdaptCopy> = asm
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && crate::adaptive::adaptive(o))
        .filter_map(|o| Some((o.id, crate::adaptive::AdaptCopy::read(o, base)?)))
        .collect();
    let mut adapt_sides: Vec<crate::adaptive::AdaptSide> = Vec::new();

    // the constraints: find each one's geometry on the body as it is now
    let mut constraint_errors: HashMap<i64, String> = HashMap::new();
    let mut resolved: Vec<ResolvedConstraint> = Vec::new();
    for ci in 0..asm.constraints.len() {
        if asm.constraints[ci].suppressed {
            continue;
        }
        let mut pending: Vec<(usize, i64, [bool; 3], Attachment)> = Vec::new();
        let mut adapt_pending: Vec<(usize, i64, [bool; 3], Attachment)> = Vec::new();
        let id = asm.constraints[ci].id;
        let name = asm.constraints[ci].name.clone();
        let kind = asm.constraints[ci].kind.clone();
        let mut frames: Vec<Option<Frame>> = Vec::new();
        let mut broken = false;
        for side in 0..2 {
            let occ_id = if side == 0 {
                asm.constraints[ci].a.occurrence
            } else {
                asm.constraints[ci].b.occurrence
            };
            // held by the assembly's own origin: it stands where it stands
            let att = if side == 0 {
                &mut asm.constraints[ci].a
            } else {
                &mut asm.constraints[ci].b
            };
            if crate::datum::on_assembly(att) {
                match crate::datum::lookup(att, None, None) {
                    Ok(f) => frames.push(Some(f)),
                    Err(e) => {
                        report.errors.push(format!("{name}: {e}"));
                        constraint_errors.insert(id, e);
                        broken = true;
                        break;
                    }
                }
                continue;
            }
            let occurrence = asm.occurrences.iter().find(|o| o.id == occ_id);
            let flips = occurrence.map_or([false; 3], |o| o.reflect());
            let Some(occurrence) = occurrence.filter(|o| !o.suppressed) else {
                constraint_errors.insert(id, "a component it uses is not here".to_owned());
                broken = true;
                break;
            };
            let label = label_of(occurrence);
            let values_now = crate::subasm::joint_values(occurrence);
            let Some(shape) = index_of(&states, occ_id).and_then(|i| states[i].shape.clone())
            else {
                constraint_errors.insert(id, format!("{label} has no body"));
                broken = true;
                break;
            };
            let attachment = if side == 0 {
                &mut asm.constraints[ci].a
            } else {
                &mut asm.constraints[ci].b
            };
            // a plane, an axis or a point of the component that is not on its body
            if crate::datum::name_of(attachment).is_some() {
                let work = index_of(&states, occ_id).and_then(|i| states[i].work.as_ref());
                match crate::datum::lookup(attachment, Some(occurrence), work) {
                    Ok(mut f) => {
                        f.origin = flipped(f.origin, flips);
                        f.direction = flipped(f.direction, flips);
                        frames.push(Some(f));
                    }
                    Err(e) => {
                        report.errors.push(format!("{name}: {e}"));
                        constraint_errors.insert(id, e);
                        broken = true;
                        break;
                    }
                }
                continue;
            }
            // found on the part as it is drawn in its file; a mirrored copy stands flipped. The
            // edge a path or a cam follows is a curve, made again from the edge.
            let (frame, kept) = if side == 0 && crate::path_cam::follows(&kind) {
                crate::path_cam::curve_lookup(attachment, &shape)
            } else if let Some(copy) = copies.get(&occ_id) {
                // a flexible copy: the piece of the part inside it, where the copy's joints put it
                let built = posed_now
                    .entry(occ_id)
                    .or_insert_with(|| crate::flex::posed(library, copy, &values_now, depth));
                let inner = built.as_ref().and_then(|(sub, b)| {
                    let mut inner = match attachment.extra.get("inner") {
                        Some(v) => Attachment::from_json(v),
                        None => crate::flex::find_inner(attachment, sub, b)?,
                    };
                    let f = crate::flex::inner_frame(&mut inner, sub, b)?;
                    Some((inner, f))
                });
                match inner {
                    Some((inner, f)) => {
                        attachment.extra.insert("inner".into(), inner.to_json());
                        attachment.frame = f.clone();
                        pending.push((side, occ_id, flips, inner));
                        (Some(f), false)
                    }
                    None => frame_lookup(attachment, &shape),
                }
            } else {
                frame_lookup(attachment, &shape)
            };
            if kept && !report.stale.contains(&name) {
                report.stale.push(name.clone());
            }
            if adapt_copies.contains_key(&occ_id) && !(side == 0 && crate::path_cam::follows(&kind))
            {
                adapt_pending.push((side, occ_id, flips, attachment.clone()));
            }
            frames.push(frame.map(|mut f| {
                f.origin = flipped(f.origin, flips);
                f.direction = flipped(f.direction, flips);
                crate::path_cam::flip_frame(&mut f, flips);
                f
            }));
        }
        if broken {
            continue;
        }
        if frames.iter().any(Option::is_none) {
            let e = "the geometry it held on to is gone".to_owned();
            report.errors.push(format!("{name}: {e}"));
            constraint_errors.insert(id, e);
            continue;
        }
        let (mut fa, mut fb) = (
            frames[0].clone().unwrap_or_default(),
            frames[1].clone().unwrap_or_default(),
        );
        let c = &asm.constraints[ci];
        if !compatible(Some(&fa), Some(&fb), &c.kind) {
            let e = describe(&c.kind, Some(&fa), Some(&fb));
            report.errors.push(format!("{name}: {e}"));
            constraint_errors.insert(id, e);
            continue;
        }
        // what the kinds of F13.8b need beyond the two frames (a third plane, a starting pose)
        let flips_of = |occ: i64| asm.occurrence(occ).map_or([false; 3], |o| o.reflect());
        let flips = [flips_of(c.a.occurrence), flips_of(c.b.occurrence)];
        let decorated = crate::kinds_more::decorate(c, &mut fa, &mut fb, flips, &mut |att| {
            if crate::datum::on_assembly(att) {
                return Some((crate::datum::lookup(att, None, None).ok()?, [false; 3]));
            }
            let o = asm
                .occurrences
                .iter()
                .find(|o| o.id == att.occurrence && !o.suppressed)?;
            let state = &states[index_of(&states, o.id)?];
            if crate::datum::name_of(att).is_some() {
                let f = crate::datum::lookup(att, Some(o), state.work.as_ref()).ok()?;
                return Some((f, o.reflect()));
            }
            let shape = state.shape.clone()?;
            Some((frame_lookup(att, &shape).0?, o.reflect()))
        });
        match decorated {
            Err(e) => {
                report.errors.push(format!("{name}: {e}"));
                constraint_errors.insert(id, e);
                continue;
            }
            Ok(Some(mid)) => {
                asm.constraints[ci]
                    .extra
                    .insert("mid".into(), mid.to_json());
            }
            Ok(None) => {}
        }
        let c = &asm.constraints[ci];
        let offset =
            sf_core::expr::evaluate(if c.offset.is_empty() { "0" } else { &c.offset }, scope)
                .unwrap_or(0.0);
        if c.kind == crate::path_cam::PATH && !(-1e-9..=1.0 + 1e-9).contains(&offset) {
            let e = format!("the place along the path is {offset}; it must be from 0 to 1");
            report.errors.push(format!("{name}: {e}"));
            constraint_errors.insert(id, e);
            continue;
        }
        for (side, copy, flips, attachment) in adapt_pending {
            adapt_sides.push(crate::adaptive::AdaptSide {
                resolved: resolved.len(),
                side,
                copy,
                flips,
                attachment,
            });
        }
        for (side, copy, flips, inner) in pending {
            inner_sides.push(crate::flex::InnerSide {
                resolved: resolved.len(),
                side,
                copy,
                flips,
                inner,
            });
        }
        // an insert whose way round was read from the material (`crate::seat`)
        let (offset, flip) = crate::seat::solved_as(c, offset);
        resolved.push(ResolvedConstraint {
            id,
            kind: c.kind.clone(),
            occ_a: c.a.occurrence,
            occ_b: c.b.occurrence,
            frame_a: fa,
            frame_b: fb,
            offset,
            flip,
        });
    }

    // solve
    let active: Vec<usize> = (0..asm.occurrences.len())
        .filter(|&i| !asm.occurrences[i].suppressed)
        .collect();
    let with_shape: std::collections::HashSet<i64> = states
        .iter()
        .filter(|s| s.shape.is_some())
        .map(|s| s.id)
        .collect();
    let has_shape = |id: i64| with_shape.contains(&id);
    let mut placements: HashMap<i64, Placement> = active
        .iter()
        .filter(|&&i| has_shape(asm.occurrences[i].id))
        .map(|&i| (asm.occurrences[i].id, asm.occurrences[i].placement.clone()))
        .collect();
    // the assembly's own origin, which constraints may hold to and nothing moves
    placements.insert(crate::datum::ASSEMBLY, Placement::default());
    // the copies of a pattern stand where the pattern puts them, not where a solver would
    let driven = crate::pattern::copy_ids(asm);
    let free: Vec<i64> = active
        .iter()
        .filter(|&&i| {
            has_shape(asm.occurrences[i].id)
                && !asm.occurrences[i].grounded
                && !driven.contains(&asm.occurrences[i].id)
        })
        .map(|&i| asm.occurrences[i].id)
        .collect();
    // the parent's constraints move the parts inside flexible copies through their joints
    if !inner_sides.is_empty() {
        let found = crate::flex::solve_joints(
            library,
            &copies,
            &inner_sides,
            &mut resolved,
            &placements,
            &free,
            depth,
        );
        for (id, values) in found {
            let copy = &copies[&id];
            if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
                o.extra
                    .insert("joint_values".into(), Value::Object(values.clone()));
            }
            if let Some(k) = index_of(&states, id) {
                states[k].shape = crate::flex::body_at(library, copy, &values, depth);
            }
        }
    }
    // the constraints on adaptive parts set the parts' sizes when moving them is not enough
    if !adapt_sides.is_empty() {
        let found = crate::adaptive::solve_sizes(
            library,
            &adapt_copies,
            &adapt_sides,
            &mut resolved,
            &placements,
            &free,
        );
        for (id, a) in found {
            if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
                crate::adaptive::keep_values(o, &a.values);
            }
            if let Some(k) = index_of(&states, id) {
                states[k].shape = a.shape;
            }
        }
    }
    let solved = solve(&mut placements, &resolved, &free, 60);
    let poses: HashMap<i64, (crate::placement::V3, crate::placement::M3)> = placements
        .iter()
        .map(|(id, p)| (*id, (p.position, p.matrix())))
        .collect();
    crate::kinds_more::remember(asm, &resolved, &poses);
    for &i in &active {
        if let Some(p) = placements.get(&asm.occurrences[i].id) {
            asm.occurrences[i].placement = p.clone();
        }
    }
    crate::pattern::place_copies(asm);
    for c in &asm.constraints {
        if solved.unsatisfied.contains(&c.id) && !constraint_errors.contains_key(&c.id) {
            constraint_errors.insert(c.id, "cannot be satisfied with the others".to_owned());
        }
    }

    // each visible part where it sits
    let mut bodies: Vec<Shape> = Vec::new();
    let mut members: Vec<Option<PathBuf>> = Vec::new();
    for &i in &active {
        let o = &asm.occurrences[i];
        if !o.visible {
            continue;
        }
        let Some(shape) = index_of(&states, o.id).and_then(|k| states[k].shape.as_ref()) else {
            continue;
        };
        if let Ok(moved) = placed_occurrence(shape, o) {
            bodies.push(moved);
            members.push(component_path(o, base));
        }
    }
    let shape =
        (!bodies.is_empty()).then(|| sf_kernel::compound(&bodies.iter().collect::<Vec<_>>()));

    report.placed = active
        .iter()
        .filter(|&&i| has_shape(asm.occurrences[i].id))
        .count();
    report.dof = solved.dof;
    report.solver = solved.message.clone();
    report.ok = report.missing.is_empty() && report.errors.is_empty() && solved.ok;
    Rebuild {
        report,
        occurrences: states,
        constraint_errors,
        shape,
        members,
    }
}

//! Joint commands: `assembly.joint` makes the constraints a movement is made of and
//! remembers what they are for; `assembly.drive_joint` moves by that movement;
//! `assembly.joints` says where each stands.
//!
//! How each kind is made, from the constraints the solver has:
//!
//! | joint | pairs | constraints | moves |
//! |---|---|---|---|
//! | `fixed` | axes and/or flat faces, enough to hold everything | insert (axes), mate or flush (faces) | nothing |
//! | `revolute` | two axes | insert | a turn about the axis |
//! | `slider` | two axes, two flat faces | mate (axes collinear), mate or flush (faces) | a slide along the axis |
//! | `cylindrical` | two axes | mate (axes collinear) | a turn and a slide |
//! | `ball` | two pieces (their points) | mate on two points | a turn about the point (3 ways) |
//! | `planar` | two flat faces | mate | two slides and a turn |
//!
//! A constraint's distance is what the pieces measure apart when the joint is made, unless
//! one is given, so making a joint on parts that already sit right moves nothing.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{
    Built, Ref, Side, assembly_id, attach, built, compute_asm, effect, find_occurrence, finite3,
    invalid, load, settle, store,
};
use crate::frames::{describe, kind_label};
use crate::joint::{
    BALL, CYLINDRICAL, FIXED, JOINT_KINDS, Joint, PLANAR, REVOLUTE, SLIDER, nominal_dof,
};
use crate::model::{Assembly, Attachment, Constraint, FLUSH, Frame, INSERT, MATE, PLANE, POINT};
use crate::pattern::flipped;
use crate::placement::{Placement, V3};
use crate::rebuild::label_of;

const MODULE: &str = "assembly";

// ------------------------------------------------------------------ inputs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum JointKind {
    /// No movement. Needs enough pairs to hold everything: two axes and a flat face pair, or three flat face pairs.
    Fixed,
    /// A turn about one axis. Pair: two axes (a pin and its hole).
    Revolute,
    /// A slide along one axis. Pairs: two axes, and two flat faces parallel to the axis to stop it turning.
    Slider,
    /// A turn and a slide about and along one axis. Pair: two axes.
    Cylindrical,
    /// A turn about a point, any way. Pair: a point on each (`point`), or any piece (its own point is used).
    Ball,
    /// Slides in a plane and a turn about its normal. Pair: two flat faces.
    Planar,
}

impl JointKind {
    fn as_str(self) -> &'static str {
        match self {
            JointKind::Fixed => FIXED,
            JointKind::Revolute => REVOLUTE,
            JointKind::Slider => SLIDER,
            JointKind::Cylindrical => CYLINDRICAL,
            JointKind::Ball => BALL,
            JointKind::Planar => PLANAR,
        }
    }
}

/// One side of a joint: a face or an edge picked as in assembly.constrain, or a point.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct JointSide {
    /// The component, by id or name.
    occurrence: Ref,
    face: Option<crate::commands::PickFace>,
    edge: Option<crate::commands::PickEdge>,
    /// Or a point, in the part's own coordinates (for a ball joint).
    point: Option<[f64; 3]>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PairInput {
    a: JointSide,
    b: JointSide,
}

/// A range, in the units of what it limits.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Limits {
    min: f64,
    max: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct JointInput {
    doc: Option<String>,
    kind: JointKind,
    /// What the first component holds on to. It is the one that stays (when it is grounded).
    a: JointSide,
    /// What the second holds on to: it is the one that moves.
    b: JointSide,
    /// More pairs of pieces on the same two components, for the kinds that need them.
    also: Option<Vec<PairInput>>,
    /// The range of the movement from where the joint is made: degrees for revolute and
    /// cylindrical (the turn), millimetres for slider.
    limits: Option<Limits>,
    /// A cylindrical joint's slide range, millimetres.
    slide_limits: Option<Limits>,
    /// The distance between the two pieces along the axis (revolute) or the normal (planar).
    /// What they measure apart now when left out.
    offset: Option<f64>,
    /// A name. `Revolute:1`, `Slider:1` ... when left out.
    name: Option<String>,
}

/// Which of the joint's two ranges a pair of limits given by a person fills in: the first is
/// the joint's own movement (a turn, or a slide for a slider), the second a cylindrical
/// joint's slide.
#[allow(clippy::type_complexity)]
fn route_limits(
    kind: JointKind,
    limits: Option<&Limits>,
    slide: Option<&Limits>,
) -> Result<(Option<[f64; 2]>, Option<[f64; 2]>), CommandError> {
    match kind {
        JointKind::Revolute | JointKind::Cylindrical => {
            if slide.is_some() && kind == JointKind::Revolute {
                return Err(invalid(
                    "`slide_limits` is for a cylindrical joint's slide; a revolute joint only turns (use `limits`, degrees).",
                ));
            }
            Ok((
                limits
                    .map(|l| check_limits("limits", l, "degrees"))
                    .transpose()?,
                slide
                    .map(|l| check_limits("slide_limits", l, "mm"))
                    .transpose()?,
            ))
        }
        JointKind::Slider => {
            if slide.is_some() {
                return Err(invalid(
                    "A slider has one movement: give its range as `limits` (millimetres).",
                ));
            }
            Ok((
                None,
                limits
                    .map(|l| check_limits("limits", l, "mm"))
                    .transpose()?,
            ))
        }
        other => {
            if limits.is_some() || slide.is_some() {
                return Err(invalid(format!(
                    "A {} joint has no single movement to limit: `limits` is for revolute, slider and cylindrical joints.",
                    other.as_str()
                )));
            }
            Ok((None, None))
        }
    }
}

fn check_limits(what: &str, l: &Limits, unit: &str) -> Result<[f64; 2], CommandError> {
    if !l.min.is_finite() || !l.max.is_finite() || l.min > l.max {
        return Err(invalid(format!(
            "`{what}` needs min and max with min not above max (in {unit})."
        )));
    }
    if l.min > 1e-9 || l.max < -1e-9 {
        return Err(invalid(format!(
            "`{what}` must include 0: the joint starts at 0, the position it is made in (got {} to {} {unit}).",
            l.min, l.max
        )));
    }
    Ok([l.min, l.max])
}

// ------------------------------------------------------------------ geometry

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// An attachment's frame in the world: where it is and which way it points, given where its
/// component stands (flips included).
fn world(asm: &Assembly, att: &Attachment) -> Option<(V3, V3)> {
    let o = asm.occurrence(att.occurrence)?;
    let flips = o.reflect();
    Some((
        o.placement.apply_point(flipped(att.frame.origin, flips)),
        o.placement
            .apply_direction(flipped(att.frame.direction, flips)),
    ))
}

pub(crate) fn name_of(asm: &Assembly, id: i64) -> String {
    asm.occurrence(id).map_or_else(|| "?".to_owned(), label_of)
}

pub(crate) fn number(v: f64) -> String {
    // a plain decimal, which the expression reader takes back exactly
    let t = format!("{v}");
    if t.contains('e') || t.contains("inf") || t.contains("NaN") {
        format!("{v:.9}")
    } else {
        t
    }
}

/// A joint side as an attachment on the assembly as it stands.
fn side_attachment(
    asm: &Assembly,
    now: &Built,
    side: &JointSide,
    as_point: bool,
) -> Result<Attachment, CommandError> {
    if let Some(p) = side.point {
        if side.face.is_some() || side.edge.is_some() {
            return Err(invalid(
                "Each side takes one of `face`, `edge` and `point`, not several.",
            ));
        }
        finite3("`point`", p)?;
        let at = find_occurrence(asm, &side.occurrence)?;
        return Ok(Attachment {
            occurrence: asm.occurrences[at].id,
            kind: "point".to_owned(),
            reference: None,
            frame: Frame {
                kind: POINT.to_owned(),
                origin: p,
                label: "point".to_owned(),
                ..Frame::default()
            },
            extra: Default::default(),
        });
    }
    let plain = Side {
        occurrence: side.occurrence.clone(),
        face: side.face.clone(),
        edge: side.edge.clone(),
        datum: None,
    };
    let mut att = attach(asm, now, &plain)?;
    if as_point {
        // a ball joint holds the piece's own point, wherever it is
        att.frame = Frame {
            kind: POINT.to_owned(),
            origin: att.frame.origin,
            label: "point".to_owned(),
            ..Frame::default()
        };
        att.reference = None;
    }
    Ok(att)
}

/// One constraint of a joint, planned: its distance and flip are measured when it is made
/// unless they are given.
struct Step {
    kind: &'static str,
    a: Attachment,
    b: Attachment,
    offset: Option<f64>,
}

fn joint_part_name(jname: &str, index: usize, kind: &str) -> String {
    format!("{jname} {}:{}", kind_label(kind), index + 1)
}

fn constraint_for(
    asm: &mut Assembly,
    name: String,
    kind: &str,
    a: Attachment,
    b: Attachment,
    offset: f64,
    flip: bool,
) -> i64 {
    let id = asm.new_id();
    asm.constraints.push(Constraint {
        id,
        kind: kind.to_owned(),
        name,
        a,
        b,
        offset: number(offset),
        flip,
        suppressed: false,
        extra: Default::default(),
    });
    id
}

/// How many ways `b` can still move against `a` under the joint's constraints alone.
fn joint_dof(
    session: &mut Session,
    doc: &str,
    asm: &Assembly,
    j: &Joint,
) -> Result<usize, CommandError> {
    let mut iso = Assembly::new();
    iso.occurrences = asm
        .occurrences
        .iter()
        .filter(|o| o.id == j.a || o.id == j.b)
        .cloned()
        .collect();
    iso.constraints = asm
        .constraints
        .iter()
        .filter(|c| j.constraints.contains(&c.id) && !c.suppressed)
        .cloned()
        .collect();
    let free = iso.occurrences.iter().filter(|o| !o.grounded).count();
    let built = compute_asm(session, doc, iso)?;
    if free == 0 {
        return Ok(nominal_dof(&j.kind));
    }
    Ok(built.rebuild.report.dof.saturating_sub(6 * (free - 1)))
}

/// The joint's axis in the world: a point on it and its direction, from the first
/// constraint's first side, where the first component stands now.
pub(crate) fn joint_axis(asm: &Assembly, j: &Joint) -> Option<(V3, V3)> {
    let c = asm.constraint(*j.constraints.first()?)?;
    world(asm, &c.a)
}

fn plan(
    kind: JointKind,
    pairs: &[(Attachment, Attachment)],
    asm: &Assembly,
    offset: Option<f64>,
) -> Result<Vec<Step>, CommandError> {
    let label = |a: &Attachment| a.frame.label.clone();
    let nm = |a: &Attachment| name_of(asm, a.occurrence);
    let need_axes = |a: &Attachment, b: &Attachment| -> Result<(), CommandError> {
        if a.frame.axial() && b.frame.axial() {
            Ok(())
        } else {
            Err(CommandError::new(
                "cannot_pair",
                format!(
                    "A {} joint holds two axes (cylindrical faces, circular or straight edges); {} has a {} and {} a {}.",
                    kind.as_str(),
                    nm(a),
                    label(a),
                    nm(b),
                    label(b)
                ),
            )
            .with_hint("Pick the round face of the pin and of its hole, or two circular edges."))
        }
    };
    let need_planes = |a: &Attachment, b: &Attachment| -> Result<(), CommandError> {
        if a.frame.kind == PLANE && b.frame.kind == PLANE {
            Ok(())
        } else {
            Err(CommandError::new(
                "cannot_pair",
                format!(
                    "This pair of a {} joint must be two flat faces; {} has a {} and {} a {}.",
                    kind.as_str(),
                    nm(a),
                    label(a),
                    nm(b),
                    label(b)
                ),
            ))
        }
    };
    let (a0, b0) = (&pairs[0].0, &pairs[0].1);
    if offset.is_some() && !matches!(kind, JointKind::Revolute | JointKind::Planar) {
        return Err(invalid(format!(
            "`offset` is used by revolute and planar joints; a {} joint keeps what its pieces measure apart.",
            kind.as_str()
        )));
    }
    let mut steps = Vec::new();
    match kind {
        JointKind::Revolute => {
            need_axes(a0, b0)?;
            steps.push(Step {
                kind: INSERT,
                a: a0.clone(),
                b: b0.clone(),
                offset,
            });
        }
        JointKind::Cylindrical => {
            need_axes(a0, b0)?;
            steps.push(Step {
                kind: MATE,
                a: a0.clone(),
                b: b0.clone(),
                offset: None,
            });
        }
        JointKind::Slider => {
            need_axes(a0, b0)?;
            let Some((a1, b1)) = pairs.get(1) else {
                return Err(invalid(
                    "A slider joint needs a second pair, two flat faces parallel to the axis, to stop it turning: give it in `also`.",
                ));
            };
            need_planes(a1, b1)?;
            steps.push(Step {
                kind: MATE,
                a: a0.clone(),
                b: b0.clone(),
                offset: None,
            });
            steps.push(Step {
                kind: FLUSH,
                a: a1.clone(),
                b: b1.clone(),
                offset: None,
            });
        }
        JointKind::Planar => {
            need_planes(a0, b0)?;
            steps.push(Step {
                kind: MATE,
                a: a0.clone(),
                b: b0.clone(),
                offset,
            });
        }
        JointKind::Ball => {
            steps.push(Step {
                kind: MATE,
                a: a0.clone(),
                b: b0.clone(),
                offset: None,
            });
        }
        JointKind::Fixed => {
            let mut axes = 0;
            for (a, b) in pairs {
                if a.frame.axial() && b.frame.axial() {
                    // the first pair of axes is an insert; another one only adds the
                    // collinearity the first already has
                    steps.push(Step {
                        kind: if axes == 0 { INSERT } else { MATE },
                        a: a.clone(),
                        b: b.clone(),
                        offset: None,
                    });
                    axes += 1;
                } else if a.frame.kind == PLANE && b.frame.kind == PLANE {
                    steps.push(Step {
                        kind: FLUSH,
                        a: a.clone(),
                        b: b.clone(),
                        offset: None,
                    });
                } else {
                    return Err(CommandError::new(
                        "cannot_pair",
                        format!(
                            "A fixed joint takes pairs of two axes or of two flat faces; {} has a {} and {} a {}.",
                            nm(a),
                            label(a),
                            nm(b),
                            label(b)
                        ),
                    ));
                }
            }
        }
    }
    Ok(steps)
}

fn joint(session: &mut Session, i: JointInput) -> CommandResult {
    let (doc, now) = built(session, i.doc.as_deref())?;
    let asm = now.assembly.clone();
    let kind = i.kind;

    let ia = find_occurrence(&asm, &i.a.occurrence)?;
    let ib = find_occurrence(&asm, &i.b.occurrence)?;
    let (ida, idb) = (asm.occurrences[ia].id, asm.occurrences[ib].id);
    if ida == idb {
        return Err(invalid(format!(
            "A joint holds two different components; both sides are `{}`.",
            asm.occurrences[ia].name
        )));
    }
    if asm.occurrences[ia].grounded && asm.occurrences[ib].grounded {
        return Err(invalid(format!(
            "`{}` and `{}` are both grounded, so nothing can move to meet the joint.",
            asm.occurrences[ia].name, asm.occurrences[ib].name
        ))
        .with_hint("Release one of them with assembly.ground."));
    }

    let as_point = kind == JointKind::Ball;
    let mut pairs = vec![(
        side_attachment(&asm, &now, &i.a, as_point)?,
        side_attachment(&asm, &now, &i.b, as_point)?,
    )];
    for p in i.also.iter().flatten() {
        let (a, b) = (
            side_attachment(&asm, &now, &p.a, as_point)?,
            side_attachment(&asm, &now, &p.b, as_point)?,
        );
        if a.occurrence != ida || b.occurrence != idb {
            return Err(invalid(format!(
                "Every pair of a joint is between the same two components: `a` is `{}` and `b` is `{}`.",
                asm.occurrences[ia].name, asm.occurrences[ib].name
            )));
        }
        pairs.push((a, b));
    }
    if pairs.len() > 1 && !matches!(kind, JointKind::Slider | JointKind::Fixed) {
        return Err(invalid(format!(
            "A {} joint takes one pair; `also` is for slider and fixed joints.",
            kind.as_str()
        )));
    }
    if kind == JointKind::Fixed && pairs.len() < 2 {
        return Err(invalid(
            "A fixed joint needs more than one pair to hold everything: give the others in `also` (two axes and a flat face pair, or three flat face pairs).",
        ));
    }

    let (limits, slide_limits) = route_limits(kind, i.limits.as_ref(), i.slide_limits.as_ref())?;

    let steps = plan(kind, &pairs, &asm, i.offset)?;

    let jname = match &i.name {
        Some(n) if n.trim().is_empty() => return Err(invalid("`name` must not be empty.")),
        Some(n) if asm.joints.iter().any(|j| &j.name == n) => {
            return Err(CommandError::new(
                "name_taken",
                format!("A joint is already called `{n}`."),
            ));
        }
        Some(n) => n.clone(),
        None => {
            let mut k = asm
                .joints
                .iter()
                .filter(|j| j.kind == kind.as_str())
                .count()
                + 1;
            let label = kind_title(kind.as_str());
            while asm.joints.iter().any(|j| j.name == format!("{label}:{k}")) {
                k += 1;
            }
            format!("{label}:{k}")
        }
    };

    // make the constraints one at a time, measuring each against the pose the ones before it
    // left, so what is not asked for (a distance, which way round) stays as it is
    let mut work = asm.clone();
    let mut ids = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let cur = compute_asm(session, &doc, work.clone())?;
        let mut here = cur.assembly.clone();
        let (oa, da) = world(&here, &step.a).ok_or_else(|| invalid("A component is missing."))?;
        let (ob, db) = world(&here, &step.b).ok_or_else(|| invalid("A component is missing."))?;
        let mut kind_now = step.kind;
        let facing = dot(da, db);
        // a joint between parts that are already turned the right way is made by a shift
        // alone: handed to the solver, the cheapest way to close a gap can be a small turn
        // about the part's own origin, which the joint would then keep
        let parallel = facing.abs() > 1.0 - 1e-9;
        let t = sub(ob, oa);
        let mut flip = false;
        let mut offset = step.offset;
        let mut shift: Option<V3> = None;
        if step.a.frame.kind == PLANE && step.b.frame.kind == PLANE {
            if facing.abs() < 0.9 {
                return Err(CommandError::new(
                    "not_parallel",
                    format!(
                        "The faces held by the joint `{jname}` are not parallel: {} and {} are {:.0} degrees apart.",
                        name_of(&here, step.a.occurrence),
                        name_of(&here, step.b.occurrence),
                        facing.clamp(-1.0, 1.0).acos().to_degrees()
                    ),
                )
                .with_hint("Turn one of the components so the faces are roughly parallel first (assembly.move)."));
            }
            kind_now = if facing < 0.0 { MATE } else { FLUSH };
            let o = offset.unwrap_or_else(|| dot(t, da));
            offset = Some(o);
            if parallel {
                shift = Some(da.map(|c| c * (o - dot(t, da))));
            }
        } else if step.a.frame.kind == POINT {
            if parallel || step.b.frame.kind == POINT {
                shift = Some(t.map(|c| -c));
            }
        } else if step.kind == INSERT {
            flip = facing > 0.0;
            let o = match offset {
                Some(o) => o,
                None if parallel => dot(t, da),
                None => {
                    // not lined up: measured along the axis once the axes are collinear; the
                    // components stay where that left them, and the real constraint starts
                    // from there
                    let mut probe = cur.assembly.clone();
                    constraint_for(
                        &mut probe,
                        joint_part_name(&jname, index, MATE),
                        MATE,
                        step.a.clone(),
                        step.b.clone(),
                        0.0,
                        false,
                    );
                    let met = compute_asm(session, &doc, probe)?;
                    let (pa, pda) = world(&met.assembly, &step.a)
                        .ok_or_else(|| invalid("A component is missing."))?;
                    let (pb, _) = world(&met.assembly, &step.b)
                        .ok_or_else(|| invalid("A component is missing."))?;
                    let along = dot(sub(pb, pa), pda);
                    here = met.assembly.clone();
                    here.constraints.pop();
                    along
                }
            };
            offset = Some(o);
            if parallel {
                shift = Some([0, 1, 2].map(|k| da[k] * o - t[k]));
            }
        } else if step.a.frame.axial() && step.b.frame.axial() && parallel {
            let along = dot(t, da);
            shift = Some([0, 1, 2].map(|k| -(t[k] - da[k] * along)));
        }
        if let Some(d) = shift {
            let moves_b = here
                .occurrence(step.b.occurrence)
                .is_some_and(|o| !o.grounded);
            let (id, d) = if moves_b {
                (step.b.occurrence, d)
            } else {
                (step.a.occurrence, d.map(|c| -c))
            };
            if let Some(o) = here.occurrences.iter_mut().find(|o| o.id == id) {
                o.placement = o.placement.translated(d);
            }
        }
        let id = constraint_for(
            &mut here,
            joint_part_name(&jname, index, kind_now),
            kind_now,
            step.a.clone(),
            step.b.clone(),
            offset.unwrap_or(0.0),
            flip,
        );
        ids.push(id);
        work = here;
    }

    let jid = work.new_id();
    let joint = Joint {
        id: jid,
        name: jname.clone(),
        kind: kind.as_str().to_owned(),
        a: ida,
        b: idb,
        constraints: ids,
        limits,
        slide_limits,
        value: 0.0,
        slide: 0.0,
        extra: Default::default(),
    };
    let dof = {
        let mut probe = work.clone();
        probe.joints.push(joint.clone());
        // the whole of it, as it will be stored
        let fin = compute_asm(session, &doc, probe)?;
        joint_dof(session, &doc, &fin.assembly, &joint)?
    };
    if kind == JointKind::Fixed && dof > 0 {
        return Err(CommandError::new(
            "not_fixed",
            format!(
                "These pairs leave `{}` free to move in {dof} way(s) against `{}`; a fixed joint must leave none.",
                name_of(&work, idb),
                name_of(&work, ida)
            ),
        )
        .with_hint("Add pairs in `also`: two axes and a flat face pair, or three flat face pairs on faces facing different ways."));
    }
    let broken = {
        let fin = compute_asm(session, &doc, work.clone())?;
        let failed: Vec<String> = fin
            .assembly
            .constraints
            .iter()
            .filter(|c| joint.constraints.contains(&c.id))
            .filter_map(|c| {
                fin.rebuild
                    .constraint_errors
                    .get(&c.id)
                    .map(|e| format!("{}: {e}", c.name))
            })
            .collect();
        failed
    };
    if let Some(first) = broken.first() {
        return Err(CommandError::new(
            "cannot_satisfy",
            format!(
                "The joint `{jname}` cannot be made between `{}` and `{}`: {first}",
                name_of(&work, ida),
                name_of(&work, idb)
            ),
        )
        .with_hint("Check that the pieces fit what the joint holds, and that the other constraints leave room."));
    }
    work.joints.push(joint);
    store(session, &doc, &work)?;
    let after = settle(session, &doc)?;
    let mut out = effect(
        &after,
        json!({"joint": jid, "name": jname, "kind": kind.as_str(), "dof": dof,
               "constraints": after.assembly.joints.last().map(|j| j.constraints.clone())}),
    );
    if dof != nominal_dof(kind.as_str()) {
        out = out.with_warning(format!(
            "The joint `{jname}` leaves {dof} degree(s) of freedom where a {} joint has {}.",
            kind.as_str(),
            nominal_dof(kind.as_str())
        ));
    }
    Ok(out)
}

fn kind_title(kind: &str) -> String {
    let mut c = kind.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

// ------------------------------------------------------------------ finding and saying

pub(crate) fn find_joint(asm: &Assembly, which: &Ref) -> Result<usize, CommandError> {
    asm.joints
        .iter()
        .position(|j| match which {
            Ref::Id(i) => j.id == *i,
            Ref::Name(n) => &j.name == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = asm
                .joints
                .iter()
                .map(|j| format!("{} ({})", j.id, j.name))
                .collect();
            CommandError::new("unknown_joint", format!("There is no joint `{which}`.")).with_hint(
                if names.is_empty() {
                    "This assembly has no joints; make one with assembly.joint.".to_owned()
                } else {
                    format!("The joints are: {}.", names.join(", "))
                },
            )
        })
}

pub(crate) fn intact(asm: &Assembly, j: &Joint) -> Result<(), String> {
    for id in &j.constraints {
        match asm.constraint(*id) {
            None => {
                return Err(format!(
                    "a constraint of the joint (number {id}) has been removed"
                ));
            }
            Some(c) if c.suppressed => {
                return Err(format!("its constraint `{}` is suppressed", c.name));
            }
            Some(_) => {}
        }
    }
    for id in [j.a, j.b] {
        if asm.occurrence(id).is_none() {
            return Err("a component of the joint is gone".to_owned());
        }
    }
    Ok(())
}

pub(crate) fn joints_brief(asm: &Assembly) -> Vec<Value> {
    asm.joints
        .iter()
        .map(|j| {
            json!({"id": j.id, "name": j.name, "kind": j.kind, "a": name_of(asm, j.a),
                   "b": name_of(asm, j.b), "value": j.value, "slide": j.slide})
        })
        .collect()
}

fn joint_json(
    session: &mut Session,
    doc: &str,
    asm: &Assembly,
    j: &Joint,
) -> Result<Value, CommandError> {
    let problem = intact(asm, j).err();
    let dof = if problem.is_none() {
        joint_dof(session, doc, asm, j)?
    } else {
        nominal_dof(&j.kind)
    };
    let mut v = json!({
        "id": j.id, "name": j.name, "kind": j.kind, "a": name_of(asm, j.a), "b": name_of(asm, j.b),
        "value": j.value, "slide": j.slide, "limits": j.limits, "slide_limits": j.slide_limits,
        "dof": dof, "nominal_dof": nominal_dof(&j.kind), "intact": problem.is_none(),
        "constraints": j.constraints.iter()
            .filter_map(|id| asm.constraint(*id))
            .map(|c| json!({"id": c.id, "name": c.name, "kind": c.kind,
                            "does": describe(&c.kind, Some(&c.a.frame), Some(&c.b.frame))}))
            .collect::<Vec<_>>(),
    });
    if let Some(p) = problem {
        v["problem"] = json!(p);
    }
    if matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL)
        && let Some((point, direction)) = joint_axis(asm, j)
    {
        v["axis"] = json!({"point": point, "direction": direction});
    }
    Ok(v)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct JointsInput {
    doc: Option<String>,
}

fn joints(session: &mut Session, i: JointsInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let asm = b.assembly.clone();
    let mut list = Vec::new();
    for j in &asm.joints {
        list.push(joint_json(session, &doc, &asm, j)?);
    }
    Ok(Output::new(json!({"doc": doc, "joints": list})))
}

// ------------------------------------------------------------------ driving

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DriveInput {
    doc: Option<String>,
    /// The joint, by id or name.
    joint: Ref,
    /// Revolute and cylindrical: the turn in degrees from where the joint was made
    /// (counter-clockwise about the joint's axis, which assembly.joints reports). Slider: the
    /// slide in millimetres along that axis.
    value: f64,
    /// Cylindrical only: the slide, millimetres. Left as it is when left out.
    slide: Option<f64>,
}

fn drive_joint(session: &mut Session, i: DriveInput) -> CommandResult {
    let (doc, now) = built(session, i.doc.as_deref())?;
    let asm = now.assembly.clone();
    let at = find_joint(&asm, &i.joint)?;
    let j = asm.joints[at].clone();
    if let Err(why) = intact(&asm, &j) {
        return Err(CommandError::new(
            "joint_broken",
            format!("The joint `{}` cannot be driven: {why}.", j.name),
        )
        .with_hint("Remove it with assembly.remove_joint and make it again."));
    }
    if !i.value.is_finite() || i.slide.is_some_and(|s| !s.is_finite()) {
        return Err(invalid("`value` must be a number."));
    }
    let kind = j.kind.as_str();
    if !matches!(kind, REVOLUTE | SLIDER | CYLINDRICAL) {
        return Err(CommandError::new(
            "not_drivable",
            format!(
                "The joint `{}` is a {kind} joint: it has no single value to drive.",
                j.name
            ),
        )
        .with_hint("Only revolute, slider and cylindrical joints are driven."));
    }
    if i.slide.is_some() && kind != CYLINDRICAL {
        return Err(invalid(format!(
            "`slide` is for cylindrical joints; `{}` is a {kind} joint.",
            j.name
        )));
    }
    let (turn, slide) = match kind {
        REVOLUTE => (Some(i.value), None),
        SLIDER => (None, Some(i.value)),
        _ => (Some(i.value), i.slide),
    };
    let check = |what: &str, v: f64, r: Option<[f64; 2]>, unit: &str| match r {
        Some([lo, hi]) if v < lo - 1e-9 || v > hi + 1e-9 => Err(CommandError::new(
            "outside_limits",
            format!(
                "The joint `{}` between `{}` and `{}` cannot go to {v} {unit}: its limits for the {what} are {lo} to {hi} {unit}.",
                j.name,
                name_of(&asm, j.a),
                name_of(&asm, j.b),
            ),
        )),
        _ => Ok(()),
    };
    if let Some(t) = turn {
        check("turn", t, j.limits, "degrees")?;
    }
    if let Some(s) = slide {
        check("slide", s, j.slide_limits, "mm")?;
    }
    let name = j.name.clone();
    // (a joint that turns a gear or a rack moves in steps, holding the driven component)
    let after = crate::drive_commands::move_joint(session, &doc, asm, at, turn, slide)?;
    let (value, slide) = (
        after.assembly.joints[at].value,
        after.assembly.joints[at].slide,
    );
    Ok(effect(
        &after,
        json!({"joint": name, "value": value, "slide": slide}),
    ))
}

/// Move a joint's second component by the joint's turn and slide to these values, and note them
/// in the joint. Nothing is solved.
pub(crate) fn pose_joint(
    asm: &mut Assembly,
    at: usize,
    turn: Option<f64>,
    slide: Option<f64>,
) -> Result<(), CommandError> {
    let j = asm.joints[at].clone();
    let Some((point, axis)) = joint_axis(asm, &j) else {
        return Err(invalid("The joint has no axis to move along."));
    };
    let ib = asm
        .occurrences
        .iter()
        .position(|o| o.id == j.b)
        .ok_or_else(|| invalid("A component of the joint is gone."))?;
    let mut p: Placement = asm.occurrences[ib].placement.clone();
    if let Some(t) = turn {
        let w = axis.map(|c| c * (t - j.value).to_radians());
        p = p.rotated(w, Some(point));
    }
    if let Some(s) = slide {
        let d = axis.map(|c| c * (s - j.slide));
        p = p.translated(d);
    }
    asm.occurrences[ib].placement = p.clone();
    if asm.occurrences[ib].grounded {
        asm.occurrences[ib].grounded_placement = Some(p);
    }
    if let Some(t) = turn {
        asm.joints[at].value = t;
    }
    if let Some(s) = slide {
        asm.joints[at].slide = s;
    }
    Ok(())
}

// ------------------------------------------------------------------ editing

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetJointInput {
    doc: Option<String>,
    joint: Ref,
    name: Option<String>,
    /// The new range of the turn (degrees), or of the slide (millimetres) for a slider.
    limits: Option<Limits>,
    /// The new range of a cylindrical joint's slide, millimetres.
    slide_limits: Option<Limits>,
    /// True to take both ranges away.
    #[serde(default)]
    clear_limits: bool,
}

fn set_joint(session: &mut Session, i: SetJointInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_joint(&asm, &i.joint)?;
    if i.name.is_none() && i.limits.is_none() && i.slide_limits.is_none() && !i.clear_limits {
        return Err(invalid(
            "Give something to change: `name`, `limits`, `slide_limits` or `clear_limits`.",
        ));
    }
    if let Some(n) = &i.name {
        if n.trim().is_empty() {
            return Err(invalid("`name` must not be empty."));
        }
        if asm
            .joints
            .iter()
            .enumerate()
            .any(|(k, j)| k != at && &j.name == n)
        {
            return Err(CommandError::new(
                "name_taken",
                format!("Another joint is already called `{n}`."),
            ));
        }
    }
    let kind = asm.joints[at].kind.clone();
    let (value, slide) = (asm.joints[at].value, asm.joints[at].slide);
    let kind_enum = match kind.as_str() {
        REVOLUTE => JointKind::Revolute,
        SLIDER => JointKind::Slider,
        CYLINDRICAL => JointKind::Cylindrical,
        BALL => JointKind::Ball,
        PLANAR => JointKind::Planar,
        _ => JointKind::Fixed,
    };
    let (new_limits, new_slide) =
        route_limits(kind_enum, i.limits.as_ref(), i.slide_limits.as_ref())?;
    for (r, v, what, unit) in [
        (new_limits, value, "turn", "degrees"),
        (new_slide, slide, "slide", "mm"),
    ] {
        if let Some(r) = r
            && (v < r[0] - 1e-9 || v > r[1] + 1e-9)
        {
            return Err(invalid(format!(
                "The joint is at {v} {unit} ({what}), outside the new limits {} to {}.",
                r[0], r[1]
            )));
        }
    }
    let j = &mut asm.joints[at];
    if i.clear_limits {
        j.limits = None;
        j.slide_limits = None;
    }
    if new_limits.is_some() {
        j.limits = new_limits;
    }
    if new_slide.is_some() {
        j.slide_limits = new_slide;
    }
    if let Some(n) = &i.name {
        j.name = n.clone();
    }
    let name = j.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"joint": name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveJointInput {
    doc: Option<String>,
    joint: Ref,
    /// Keep the constraints the joint made (they stay as plain constraints). Dropped with it when left out.
    #[serde(default)]
    keep_constraints: bool,
}

fn remove_joint(session: &mut Session, i: RemoveJointInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_joint(&asm, &i.joint)?;
    let gone = asm.joints.remove(at);
    if !i.keep_constraints {
        asm.constraints
            .retain(|c| !gone.constraints.contains(&c.id));
    }
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"removed": gone.name})))
}

pub fn register(r: &mut CommandRegistry) {
    debug_assert_eq!(JOINT_KINDS.len(), 6);
    r.add(MODULE, "assembly.joint", CommandKind::Write,
        "Make a joint between two components: fixed, revolute (a pin in a hole: turns), slider (slides along an axis), cylindrical (turns and slides), ball (turns every way about a point) or planar (slides on a face). Each side is a face, an edge (or, for a ball, a `point`) picked as in assembly.constrain; the second component moves. The joint is made of the ordinary constraints that give that movement and remembers its kind, limits and value, so assembly.drive_joint can move it. Distances are what the pieces measure apart now unless `offset` is given. Revolute and cylindrical take `limits` ({min, max} degrees), slider and cylindrical `slide_limits` (mm), both relative to the pose the joint is made in. Slider and fixed take more pairs in `also`.",
        joint);
    r.add(MODULE, "assembly.drive_joint", CommandKind::Write,
        "Move a joint to a value: degrees for revolute (and cylindrical), millimetres for slider (`slide` for a cylindrical joint's slide), measured from where the joint was made. The second component is moved by that turn or slide and the constraints stay satisfied. A value outside the joint's limits is refused.",
        drive_joint);
    r.add(MODULE, "assembly.joints", CommandKind::Read,
        "List the joints: kind, the two components, current value (and slide), limits, the degrees of freedom the joint leaves (`dof`, against `nominal_dof` for its kind), whether its constraints are intact, and the axis it moves about or along.",
        joints);
    r.add(
        MODULE,
        "assembly.set_joint",
        CommandKind::Write,
        "Rename a joint or change or clear its limits.",
        set_joint,
    );
    r.add(
        MODULE,
        "assembly.remove_joint",
        CommandKind::Write,
        "Take a joint away, with the constraints it made unless keep_constraints is true.",
        remove_joint,
    );
    r.mark_destructive("assembly.remove_joint");
}

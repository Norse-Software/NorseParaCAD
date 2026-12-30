//! Driving (F13.8b): a constraint's distance or angle, a joint, or a parameter of the assembly
//! stepped from one value to another, the assembly solved at every step, and (when asked) every
//! step checked for components running into each other, stopping at the first that does. The
//! contact set says which components are checked against each other.
//!
//! A joint whose component turns a gear or a rack is moved a little at a time with that component
//! held, so the solver turns the gear rather than turning the joint back.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::params::ParameterTable;
use sf_core::session::Session;
use sf_kernel::BoolOp;

use crate::commands::{
    Built, Ref, assembly_id, built, compute_asm, effect, find_constraint, find_occurrence, invalid,
    load, placed_parts, placement_json, session_scope, settle, store,
};
use crate::joint::{CYLINDRICAL, REVOLUTE, SLIDER};
use crate::joint_commands::{find_joint, intact, number, pose_joint};
use crate::kinds_more::is_motion;
use crate::model::{Assembly, Occurrence};

const MODULE: &str = "assembly";
/// The most a geared joint is turned between two solves, degrees: well under half a turn, so the
/// count of whole turns cannot slip.
pub const GEAR_STEP_DEG: f64 = 30.0;
/// The most steps a drive takes.
pub const MAX_STEPS: usize = 720;

/// Whether a component is in the contact set.
pub fn in_contact_set(o: &Occurrence) -> bool {
    o.extra
        .get("contact_set")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn geared(asm: &Assembly, id: i64) -> bool {
    asm.constraints
        .iter()
        .any(|c| !c.suppressed && is_motion(&c.kind) && c.uses(id))
}

/// Solve with one component held where it stands; it is free again in what comes back.
fn solve_holding(
    session: &mut Session,
    doc: &str,
    mut asm: Assembly,
    hold: i64,
) -> Result<Assembly, CommandError> {
    let was = asm.occurrence(hold).is_some_and(|o| o.grounded);
    if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == hold) {
        o.grounded = true;
    }
    let mut out = compute_asm(session, doc, asm)?.assembly;
    if let Some(o) = out.occurrences.iter_mut().find(|o| o.id == hold) {
        o.grounded = was;
    }
    Ok(out)
}

/// A joint moved to a turn and a slide, without storing: plainly when nothing is geared to its
/// component, else in steps of at most [`GEAR_STEP_DEG`] with the component held at each.
fn joint_steps(
    session: &mut Session,
    doc: &str,
    mut asm: Assembly,
    at: usize,
    turn: Option<f64>,
    slide: Option<f64>,
) -> Result<Assembly, CommandError> {
    let j = asm.joints[at].clone();
    if !geared(&asm, j.b) {
        pose_joint(&mut asm, at, turn, slide)?;
        return compute_asm(session, doc, asm).map(|b| b.assembly);
    }
    let dt = turn.map_or(0.0, |t| t - j.value);
    let n = ((dt.abs() / GEAR_STEP_DEG).ceil() as usize).max(1);
    for k in 1..=n {
        let f = k as f64 / n as f64;
        pose_joint(
            &mut asm,
            at,
            turn.map(|t| j.value + (t - j.value) * f),
            slide.map(|s| j.slide + (s - j.slide) * f),
        )?;
        asm = solve_holding(session, doc, asm, j.b)?;
    }
    Ok(asm)
}

/// Move a joint and keep it: what `assembly.drive_joint` does.
pub(crate) fn move_joint(
    session: &mut Session,
    doc: &str,
    asm: Assembly,
    at: usize,
    turn: Option<f64>,
    slide: Option<f64>,
) -> Result<Built, CommandError> {
    let moved = joint_steps(session, doc, asm, at, turn, slide)?;
    store(session, doc, &moved)?;
    settle(session, doc)
}

// ------------------------------------------------------------------ collisions

/// The pairs of components that overlap by more than `tolerance` cubic millimetres: among the
/// contact set when `among` is given, else every pair with at least one of `moving` in it. Pairs
/// in `ignore` (overlapping before the drive began) are left out.
fn collisions(
    b: &Built,
    among: Option<&[i64]>,
    moving: &[i64],
    ignore: &[(i64, i64)],
    tolerance: f64,
) -> Vec<(i64, i64, String, String, f64)> {
    let parts = placed_parts(b);
    let boxes: Vec<_> = parts
        .iter()
        .map(|(_, _, s)| s.bounding_box().ok().flatten())
        .collect();
    let mut out = Vec::new();
    for x in 0..parts.len() {
        for y in x + 1..parts.len() {
            let (ia, ib) = (parts[x].0, parts[y].0);
            let wanted = match among {
                Some(set) => set.contains(&ia) && set.contains(&ib),
                None => moving.contains(&ia) || moving.contains(&ib),
            };
            if !wanted || ignore.contains(&(ia, ib)) {
                continue;
            }
            if let (Some(p), Some(q)) = (&boxes[x], &boxes[y])
                && (0..3).any(|k| p.max[k] < q.min[k] || q.max[k] < p.min[k])
            {
                continue;
            }
            let volume = sf_kernel::boolean(&parts[x].2, &parts[y].2, BoolOp::Intersect)
                .ok()
                .and_then(|c| c.properties().ok())
                .map_or(0.0, |p| p.volume);
            if volume > tolerance {
                out.push((ia, ib, parts[x].1.clone(), parts[y].1.clone(), volume));
            }
        }
    }
    out
}

fn moved_ids(start: &Assembly, now: &Assembly) -> Vec<i64> {
    now.occurrences
        .iter()
        .filter(|o| {
            start.occurrence(o.id).is_some_and(|s| {
                (0..3).any(|k| {
                    (s.placement.position[k] - o.placement.position[k]).abs() > 1e-6
                        || (s.placement.rotation[k] - o.placement.rotation[k]).abs() > 1e-9
                })
            })
        })
        .map(|o| o.id)
        .collect()
}

// ------------------------------------------------------------------ what is driven

enum Driven {
    Constraint(usize),
    Joint(usize),
    Parameter(String),
}

fn parameter_value(session: &Session, doc: &str, name: &str) -> Result<f64, CommandError> {
    session_scope(session, doc)?
        .get(name)
        .copied()
        .ok_or_else(|| {
            CommandError::new(
                "unknown_parameter",
                format!("The assembly has no parameter `{name}`."),
            )
            .with_hint(
                "Make one with param.set on the assembly, and use it in a constraint's offset.",
            )
        })
}

fn set_parameter(session: &mut Session, doc: &str, name: &str, v: f64) -> Result<(), CommandError> {
    let model = &mut session.document_mut(Some(doc))?.model;
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut t = ParameterTable::from_json(&list);
    t.set_expression(name, &number(v))
        .map_err(|e| invalid(e.to_string()))?;
    model.insert("parameters".into(), Value::Array(t.to_json()));
    Ok(())
}

/// The assembly with the driven thing at `v`, solved, not stored.
fn at_value(
    session: &mut Session,
    doc: &str,
    asm: &Assembly,
    what: &Driven,
    v: f64,
) -> Result<Built, CommandError> {
    let mut asm = asm.clone();
    match what {
        Driven::Constraint(at) => {
            asm.constraints[*at].offset = number(v);
            compute_asm(session, doc, asm)
        }
        Driven::Parameter(name) => {
            set_parameter(session, doc, name, v)?;
            compute_asm(session, doc, asm)
        }
        Driven::Joint(at) => {
            let kind = asm.joints[*at].kind.clone();
            let (turn, slide) = if kind == SLIDER {
                (None, Some(v))
            } else {
                (Some(v), None)
            };
            let moved = joint_steps(session, doc, asm, *at, turn, slide)?;
            // the solve once more, plainly: what is reported is the assembly as it is
            compute_asm(session, doc, moved)
        }
    }
}

// ------------------------------------------------------------------ the command

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DriveInput {
    doc: Option<String>,
    /// Drive a constraint's offset (distance in mm, angle in degrees, ratio of a gear), by id or name.
    constraint: Option<Ref>,
    /// Or a joint (revolute and cylindrical: the turn in degrees; slider: the slide in mm).
    joint: Option<Ref>,
    /// Or a parameter of the assembly (which constraint offsets can use, keeping their expressions).
    parameter: Option<String>,
    /// Where to start. Where it stands now when left out.
    from: Option<f64>,
    /// Where to end.
    to: f64,
    /// In how many steps (each solved and, with `collision`, checked). 10 when left out.
    steps: Option<usize>,
    /// Stop at the first step where components run into each other, and stay at the step before.
    #[serde(default)]
    collision: bool,
    /// Check only the components in the contact set against each other (see assembly.contact_set).
    #[serde(default)]
    contact_set: bool,
    /// Overlaps smaller than this many cubic millimetres do not count. 0.001 when left out.
    tolerance_mm3: Option<f64>,
}

fn drive(session: &mut Session, i: DriveInput) -> CommandResult {
    let (doc, now) = built(session, i.doc.as_deref())?;
    let start = now.assembly.clone();
    let chosen = [
        i.constraint.is_some(),
        i.joint.is_some(),
        i.parameter.is_some(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if chosen != 1 {
        return Err(invalid(
            "Give exactly one of `constraint`, `joint` and `parameter` to drive.",
        ));
    }
    let scope = session_scope(session, &doc)?;
    let (what, here, label) = if let Some(c) = &i.constraint {
        let at = find_constraint(&start, c)?;
        let c = &start.constraints[at];
        let here =
            sf_core::expr::evaluate(if c.offset.is_empty() { "0" } else { &c.offset }, &scope)
                .unwrap_or(0.0);
        (Driven::Constraint(at), here, c.name.clone())
    } else if let Some(j) = &i.joint {
        let at = find_joint(&start, j)?;
        let j = &start.joints[at];
        if let Err(why) = intact(&start, j) {
            return Err(CommandError::new(
                "joint_broken",
                format!("The joint `{}` cannot be driven: {why}.", j.name),
            ));
        }
        if !matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL) {
            return Err(CommandError::new(
                "not_drivable",
                format!(
                    "The joint `{}` is a {} joint: it has no single value to drive.",
                    j.name, j.kind
                ),
            ));
        }
        let here = if j.kind == SLIDER { j.slide } else { j.value };
        (Driven::Joint(at), here, j.name.clone())
    } else {
        let name = i.parameter.clone().unwrap_or_default();
        let here = parameter_value(session, &doc, &name)?;
        (Driven::Parameter(name.clone()), here, name)
    };
    let from = i.from.unwrap_or(here);
    let steps = i.steps.unwrap_or(10);
    if !from.is_finite() || !i.to.is_finite() {
        return Err(invalid("`from` and `to` must be numbers."));
    }
    if steps == 0 || steps > MAX_STEPS {
        return Err(invalid(format!("`steps` must be 1 to {MAX_STEPS}.")));
    }
    if let Driven::Joint(at) = &what {
        let j = &start.joints[*at];
        let range = if j.kind == SLIDER {
            j.slide_limits.or(j.limits)
        } else {
            j.limits
        };
        if let Some([lo, hi]) = range
            && (from.min(i.to) < lo - 1e-9 || from.max(i.to) > hi + 1e-9)
        {
            return Err(CommandError::new(
                "outside_limits",
                format!(
                    "The joint `{}` is limited to {lo} to {hi}; it cannot be driven from {from} to {}.",
                    j.name, i.to
                ),
            ));
        }
    }
    let tolerance = i.tolerance_mm3.unwrap_or(1e-3);
    let among: Option<Vec<i64>> = i.contact_set.then(|| {
        start
            .occurrences
            .iter()
            .filter(|o| in_contact_set(o))
            .map(|o| o.id)
            .collect()
    });
    if among.as_ref().is_some_and(|s| s.len() < 2) {
        return Err(CommandError::new(
            "contact_set_empty",
            "The contact set has fewer than two components: there is nothing to check.",
        )
        .with_hint("Put components in it with assembly.contact_set."));
    }

    // where it starts (the overlaps already there do not stop it)
    let mut last = at_value(session, &doc, &start, &what, from)?;
    let ignore: Vec<(i64, i64)> = if i.collision {
        let all: Vec<i64> = start.occurrences.iter().map(|o| o.id).collect();
        collisions(&last, among.as_deref(), &all, &[], tolerance)
            .iter()
            .map(|c| (c.0, c.1))
            .collect()
    } else {
        Vec::new()
    };
    let mut reached = from;
    let mut frames = Vec::new();
    let mut stopped = Value::Null;
    let mut failed = Value::Null;
    for k in 1..=steps {
        let v = from + (i.to - from) * k as f64 / steps as f64;
        let b = at_value(session, &doc, &last.assembly, &what, v)?;
        if !b.rebuild.report.ok {
            failed = json!({"value": v, "message": b.rebuild.report.message()});
            break;
        }
        if i.collision {
            let moving = moved_ids(&last.assembly, &b.assembly);
            if let Some(c) = collisions(&b, among.as_deref(), &moving, &ignore, tolerance).first() {
                stopped = json!({"value": v, "a": c.2, "b": c.3, "volume": c.4});
                break;
            }
        }
        let moved = moved_ids(&start, &b.assembly);
        frames.push(json!({
            "value": v,
            "components": b.assembly.occurrences.iter()
                .filter(|o| moved.contains(&o.id))
                .map(|o| json!({"name": o.name, "placement": placement_json(&o.placement)}))
                .collect::<Vec<_>>(),
        }));
        reached = v;
        last = b;
    }
    // keep the last good step
    if let Driven::Parameter(name) = &what {
        set_parameter(session, &doc, name, reached)?;
    }
    let mut keep = last.assembly.clone();
    if let Driven::Constraint(at) = &what {
        keep.constraints[*at].offset = number(reached);
    }
    store(session, &doc, &keep)?;
    let after = settle(session, &doc)?;
    let mut out = effect(
        &after,
        json!({"driven": label, "from": from, "to": i.to, "reached": reached,
               "steps": steps, "frames": frames, "stopped": stopped, "failed": failed}),
    );
    if !stopped.is_null() {
        out = out.with_warning(format!(
            "Stopped at {}: {} runs into {}.",
            stopped["value"],
            stopped["a"].as_str().unwrap_or("?"),
            stopped["b"].as_str().unwrap_or("?")
        ));
    }
    if !failed.is_null() {
        out = out.with_warning(format!(
            "Stopped at {}: the assembly cannot be solved there.",
            failed["value"]
        ));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ContactInput {
    doc: Option<String>,
    /// The components, by id or name.
    components: Vec<Ref>,
    /// True to put them in the contact set, false to take them out.
    #[serde(default = "yes")]
    on: bool,
}

fn yes() -> bool {
    true
}

fn contact_set(session: &mut Session, i: ContactInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    if i.components.is_empty() {
        return Err(invalid("Name at least one component."));
    }
    for c in &i.components {
        let at = find_occurrence(&asm, c)?;
        let o = &mut asm.occurrences[at];
        if i.on {
            o.extra.insert("contact_set".into(), json!(true));
        } else {
            o.extra.remove("contact_set");
        }
    }
    let set: Vec<String> = asm
        .occurrences
        .iter()
        .filter(|o| in_contact_set(o))
        .map(|o| o.name.clone())
        .collect();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"contact_set": set})))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.drive", CommandKind::Write,
        "Drive a constraint's offset, a joint or a parameter of the assembly from one value to another in steps, solving the assembly at each (a simple animation of the value: `frames` says where each moving component is at each step). With `collision`, every step is checked for components running into each other (only the contact set with `contact_set`), and the drive stops at the first that does and stays at the step before, saying which pair and how much they overlap. A gear or rack on a driven joint turns along with it. The value reached is kept (for a constraint, its offset becomes that number; drive a parameter to keep an expression). Example: {\"constraint\": \"Gap\", \"from\": 20, \"to\": -10, \"steps\": 30, \"collision\": true}",
        drive);
    r.add(MODULE, "assembly.contact_set", CommandKind::Write,
        "Put components in the contact set (or take them out with on: false): assembly.drive with contact_set checks only these against each other for collisions. Example: {\"components\": [\"plate:1\", \"block:1\"]}",
        contact_set);
    crate::motion_commands::register(r);
}

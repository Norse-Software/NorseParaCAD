//! Motion study commands: `assembly.motion_set` keeps a study (joints driven by laws of time,
//! points to follow) in the assembly; `assembly.simulate` runs it and gives the table (time,
//! every joint's turn and slide and their rates, each point's position, velocity and speed);
//! `assembly.motion_export` writes that table as CSV; `assembly.motion_at` puts the assembly
//! where the study has it at a time.
//!
//! How a step is made: each driver's joint is measured from where its two components stand, its
//! second component is turned (or slid) about the joint's axis by what is missing to the law's
//! value, and held there while the solver places everything else. A closed loop (four bars, a
//! slider and crank) is closed by the solver at every step; the steps are cut finer when a driver
//! would turn more than [`SUBSTEP_DEG`] between two, so the loop stays the way it was closed.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::bom_table::to_csv;
use crate::commands::{Built, built, compute_asm, effect, invalid, settle, store};
use crate::joint::{CYLINDRICAL, Joint, REVOLUTE, SLIDER};
use crate::joint_commands::intact;
use crate::model::{Assembly, Attachment};
use crate::motion::{
    Quantity, SUBSTEP_DEG, Study, cell, dot, rate, square_to, transpose, turn_about, unwrap_deg,
};
use crate::pattern::flipped;
use crate::placement::{Placement, V3, apply};

const MODULE: &str = "assembly";
/// Where an assembly keeps its motion study.
pub const MOTION_KEY: &str = "motion";

// ------------------------------------------------------------------ joints measured

/// What a joint is measured against: a direction square to its axis, fixed in each of its two
/// components as they stood at the start, and the slide between its two pieces then.
#[derive(Debug, Clone)]
struct Gauge {
    at: usize,
    /// Whether the first constraint's first side is on the joint's second component.
    swapped: bool,
    ua: V3,
    ub: V3,
    slide0: f64,
    turn_base: f64,
    slide_base: f64,
}

fn attachment_world(asm: &Assembly, att: &Attachment) -> Option<(V3, V3)> {
    let o = asm.occurrence(att.occurrence)?;
    let flips = o.reflect();
    Some((
        o.placement.apply_point(flipped(att.frame.origin, flips)),
        o.placement
            .apply_direction(flipped(att.frame.direction, flips)),
    ))
}

/// The axis of a joint in the world (a point on it and its direction) and the origin of the
/// piece on its second component, from the joint's first constraint.
fn axis_of(asm: &Assembly, j: &Joint, swapped: bool) -> Option<(V3, V3, V3)> {
    let c = asm.constraint(*j.constraints.first()?)?;
    let (sa, sb) = if swapped { (&c.b, &c.a) } else { (&c.a, &c.b) };
    let (oa, da) = attachment_world(asm, sa)?;
    let (ob, _) = attachment_world(asm, sb)?;
    Some((oa, da, ob))
}

fn rot(asm: &Assembly, id: i64) -> Option<[[f64; 3]; 3]> {
    asm.occurrence(id).map(|o| o.placement.matrix())
}

impl Gauge {
    fn new(asm: &Assembly, at: usize) -> Option<Gauge> {
        let j = &asm.joints[at];
        if !matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL) || intact(asm, j).is_err() {
            return None;
        }
        let c = asm.constraint(*j.constraints.first()?)?;
        let swapped = c.a.occurrence == j.b;
        let (oa, axis, ob) = axis_of(asm, j, swapped)?;
        let u = square_to(axis);
        let ua = apply(&transpose(&rot(asm, j.a)?), u);
        let ub = apply(&transpose(&rot(asm, j.b)?), u);
        let d = [0, 1, 2].map(|k| ob[k] - oa[k]);
        Some(Gauge {
            at,
            swapped,
            ua,
            ub,
            slide0: dot(d, axis),
            turn_base: j.value,
            slide_base: j.slide,
        })
    }

    /// The turn (degrees, before unwrapping: base -180 to base +180) and the slide (mm).
    fn measure(&self, asm: &Assembly) -> Option<(f64, f64)> {
        let j = &asm.joints[self.at];
        let (oa, axis, ob) = axis_of(asm, j, self.swapped)?;
        let ua = apply(&rot(asm, j.a)?, self.ua);
        let ub = apply(&rot(asm, j.b)?, self.ub);
        let turn = self.turn_base + turn_about(axis, ua, ub).to_degrees();
        let d = [0, 1, 2].map(|k| ob[k] - oa[k]);
        let slide = self.slide_base + dot(d, axis) - self.slide0;
        Some((turn, slide))
    }
}

/// Every joint's turn and slide, unwrapped against the last ones.
fn measure_all(gauges: &[Gauge], asm: &Assembly, last: &[(f64, f64)]) -> Vec<(f64, f64)> {
    gauges
        .iter()
        .enumerate()
        .map(|(k, g)| {
            let (t, s) = g.measure(asm).unwrap_or((f64::NAN, f64::NAN));
            let prev = last.get(k).map_or(g.turn_base, |p| p.0);
            (unwrap_deg(prev, t), s)
        })
        .collect()
}

// ------------------------------------------------------------------ one run

/// A driver ready to run: which joint (its place in the assembly and among the gauges) and which
/// of its values.
struct Ready {
    joint: usize,
    gauge: usize,
    quantity: Quantity,
}

/// What a run gives.
pub(crate) struct Run {
    pub times: Vec<f64>,
    /// The joints measured, with their kinds.
    pub joints: Vec<(String, String)>,
    /// Per row: each joint's (turn, slide).
    pub values: Vec<Vec<(f64, f64)>>,
    /// Per row: each point in the world.
    pub points: Vec<Vec<V3>>,
    /// Per row: each component's placement and the joints' noted values.
    pub poses: Vec<Pose>,
    /// Where and why it stopped, when it could not go on.
    pub failed: Option<(f64, String)>,
}

#[derive(Clone)]
pub(crate) struct Pose {
    placements: Vec<(i64, Placement)>,
    joints: Vec<(f64, f64)>,
}

fn resolve(asm: &Assembly, study: &Study, gauges: &[Gauge]) -> Result<Vec<Ready>, CommandError> {
    let mut out = Vec::new();
    for d in &study.drivers {
        let Some(at) = asm.joints.iter().position(|j| j.name == d.joint) else {
            let names: Vec<&str> = asm.joints.iter().map(|j| j.name.as_str()).collect();
            return Err(CommandError::new(
                "unknown_joint",
                format!("There is no joint `{}` to drive.", d.joint),
            )
            .with_hint(if names.is_empty() {
                "Make one with assembly.joint.".to_owned()
            } else {
                format!("The joints are: {}.", names.join(", "))
            }));
        };
        let j = &asm.joints[at];
        if let Err(why) = intact(asm, j) {
            return Err(CommandError::new(
                "joint_broken",
                format!("The joint `{}` cannot be driven: {why}.", j.name),
            ));
        }
        let quantity = match (j.kind.as_str(), d.quantity) {
            (REVOLUTE, None | Some(Quantity::Turn)) => Quantity::Turn,
            (SLIDER, None | Some(Quantity::Slide)) => Quantity::Slide,
            (CYLINDRICAL, Some(q)) => q,
            (CYLINDRICAL, None) => Quantity::Turn,
            (REVOLUTE | SLIDER, Some(q)) => {
                return Err(invalid(format!(
                    "The joint `{}` is a {} joint: it has no {}.",
                    j.name,
                    j.kind,
                    if q == Quantity::Turn { "turn" } else { "slide" }
                )));
            }
            (kind, _) => {
                return Err(CommandError::new(
                    "not_drivable",
                    format!(
                        "The joint `{}` is a {kind} joint: it has no single value to drive.",
                        j.name
                    ),
                )
                .with_hint("Drive revolute, slider and cylindrical joints."));
            }
        };
        let gauge = gauges
            .iter()
            .position(|g| g.at == at)
            .ok_or_else(|| invalid(format!("The joint `{}` cannot be measured.", j.name)))?;
        out.push(Ready {
            joint: at,
            gauge,
            quantity,
        });
    }
    for p in &study.points {
        if !asm.occurrences.iter().any(|o| o.name == p.occurrence) {
            return Err(CommandError::new(
                "unknown_component",
                format!("There is no component `{}` to follow.", p.occurrence),
            ));
        }
    }
    Ok(out)
}

/// Turn or slide a joint's second component so the joint stands at `target`, from `now`.
fn pose(asm: &mut Assembly, g: &Gauge, quantity: Quantity, now: (f64, f64), target: f64) {
    let j = asm.joints[g.at].clone();
    let Some((oa, axis, _)) = axis_of(asm, &j, g.swapped) else {
        return;
    };
    let Some(ib) = asm.occurrences.iter().position(|o| o.id == j.b) else {
        return;
    };
    let p = asm.occurrences[ib].placement.clone();
    let moved = match quantity {
        Quantity::Turn => p.rotated(axis.map(|c| c * (target - now.0).to_radians()), Some(oa)),
        Quantity::Slide => p.translated(axis.map(|c| c * (target - now.1))),
    };
    asm.occurrences[ib].placement = moved.clone();
    if asm.occurrences[ib].grounded {
        asm.occurrences[ib].grounded_placement = Some(moved);
    }
    match quantity {
        Quantity::Turn => asm.joints[g.at].value = target,
        Quantity::Slide => asm.joints[g.at].slide = target,
    }
}

/// Solve with these components held where they stand; their own grounding comes back as it was.
fn solve_held(
    session: &mut Session,
    doc: &str,
    mut asm: Assembly,
    held: &[i64],
) -> Result<Built, CommandError> {
    let was: HashMap<i64, bool> = asm.occurrences.iter().map(|o| (o.id, o.grounded)).collect();
    for o in &mut asm.occurrences {
        if held.contains(&o.id) {
            o.grounded = true;
        }
    }
    let mut b = compute_asm(session, doc, asm)?;
    for o in &mut b.assembly.occurrences {
        if let Some(g) = was.get(&o.id) {
            o.grounded = *g;
        }
    }
    Ok(b)
}

fn point_world(asm: &Assembly, name: &str, p: [f64; 3]) -> V3 {
    asm.occurrences
        .iter()
        .find(|o| o.name == name)
        .map_or([f64::NAN; 3], |o| {
            o.placement.apply_point(flipped(p, o.reflect()))
        })
}

/// Run a study from the assembly as it stands, up to row `upto` (all when `None`).
pub(crate) fn run(
    session: &mut Session,
    doc: &str,
    start: &Assembly,
    study: &Study,
    upto: Option<usize>,
) -> Result<Run, CommandError> {
    study.check().map_err(invalid)?;
    let gauges: Vec<Gauge> = (0..start.joints.len())
        .filter_map(|at| Gauge::new(start, at))
        .collect();
    let ready = resolve(start, study, &gauges)?;
    let times = study.times();
    let last_row = upto.unwrap_or(times.len() - 1).min(times.len() - 1);
    let mut out = Run {
        times: Vec::new(),
        joints: gauges
            .iter()
            .map(|g| {
                (
                    start.joints[g.at].name.clone(),
                    start.joints[g.at].kind.clone(),
                )
            })
            .collect(),
        values: Vec::new(),
        points: Vec::new(),
        poses: Vec::new(),
        failed: None,
    };
    let mut asm = start.clone();
    let mut last = measure_all(&gauges, &asm, &[]);
    let mut prev_t: Option<f64> = None;
    for &t in times.iter().take(last_row + 1) {
        // how finely to go from the last row to this one
        let pieces = match prev_t {
            None => {
                // the start: each driver from where it stands to its value at 0
                ready
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.quantity == Quantity::Turn)
                    .map(|(k, r)| (study.drivers[k].law.value(0.0) - last[r.gauge].0).abs())
                    .fold(0.0, f64::max)
            }
            Some(p) => {
                // the largest turn between the two rows, looked at finely
                let mut most: f64 = 0.0;
                for (k, r) in ready.iter().enumerate() {
                    if r.quantity != Quantity::Turn {
                        continue;
                    }
                    let law = &study.drivers[k].law;
                    let a = law.value(p);
                    for s in 1..=8 {
                        let v = law.value(p + (t - p) * s as f64 / 8.0);
                        most = most.max((v - a).abs());
                    }
                }
                most
            }
        };
        let n = ((pieces / SUBSTEP_DEG).ceil() as usize).max(1);
        for s in 1..=n {
            let f = s as f64 / n as f64;
            let mut held = Vec::new();
            for (k, r) in ready.iter().enumerate() {
                let law = &study.drivers[k].law;
                let target = match prev_t {
                    // from where it stands to the law's value at 0, in even pieces
                    None => {
                        let now = match r.quantity {
                            Quantity::Turn => last[r.gauge].0,
                            Quantity::Slide => last[r.gauge].1,
                        };
                        now + (law.value(0.0) - now) * (1.0 / (n - s + 1) as f64)
                    }
                    Some(p) => law.value(p + (t - p) * f),
                };
                // the joints moved by the drivers before this one have moved its components
                if k > 0 {
                    let b = solve_held(session, doc, asm.clone(), &held)?;
                    asm = b.assembly;
                }
                let now = gauges[r.gauge]
                    .measure(&asm)
                    .map(|(tt, ss)| (unwrap_deg(last[r.gauge].0, tt), ss))
                    .unwrap_or(last[r.gauge]);
                pose(&mut asm, &gauges[r.gauge], r.quantity, now, target);
                held.push(asm.joints[r.joint].b);
            }
            let b = solve_held(session, doc, asm.clone(), &held)?;
            if !b.rebuild.report.ok {
                out.failed = Some((t, b.rebuild.report.message()));
                return Ok(out);
            }
            asm = b.assembly;
            last = measure_all(&gauges, &asm, &last);
        }
        prev_t = Some(t);
        out.times.push(t);
        out.values.push(last.clone());
        out.points.push(
            study
                .points
                .iter()
                .map(|p| point_world(&asm, &p.occurrence, p.point))
                .collect(),
        );
        out.poses.push(Pose {
            placements: asm
                .occurrences
                .iter()
                .map(|o| (o.id, o.placement.clone()))
                .collect(),
            joints: {
                // every joint that can be measured says where it is measured to be
                let mut js: Vec<(f64, f64)> =
                    asm.joints.iter().map(|j| (j.value, j.slide)).collect();
                for (g, v) in gauges.iter().zip(&last) {
                    js[g.at] = *v;
                }
                js
            },
        });
    }
    Ok(out)
}

// ------------------------------------------------------------------ the table

/// The quantities of a joint kind that go in the table.
fn shows(kind: &str) -> (bool, bool) {
    match kind {
        REVOLUTE => (true, false),
        SLIDER => (false, true),
        _ => (true, true),
    }
}

fn column(rows: &[Vec<V3>], p: usize, k: usize) -> Vec<f64> {
    rows.iter().map(|r| r[p][k]).collect()
}

/// The answer of `assembly.simulate`, and the CSV table.
fn table(study: &Study, r: &Run) -> (Value, Vec<String>, Vec<Vec<String>>) {
    let step = study.duration / study.steps.max(1) as f64;
    let mut header = vec!["time (s)".to_owned()];
    let mut cols: Vec<Vec<f64>> = vec![r.times.clone()];
    let mut joints = Vec::new();
    for (k, (name, kind)) in r.joints.iter().enumerate() {
        let turn: Vec<f64> = r.values.iter().map(|v| v[k].0).collect();
        let slide: Vec<f64> = r.values.iter().map(|v| v[k].1).collect();
        let (t_rate, s_rate) = (rate(&turn, step), rate(&slide, step));
        let (has_turn, has_slide) = shows(kind);
        let mut j = json!({"name": name, "kind": kind});
        if has_turn {
            header.push(format!("{name} turn (deg)"));
            header.push(format!("{name} turn rate (deg/s)"));
            cols.push(turn.clone());
            cols.push(t_rate.clone());
            j["turn"] = json!(turn);
            j["turn_rate"] = json!(t_rate);
        }
        if has_slide {
            header.push(format!("{name} slide (mm)"));
            header.push(format!("{name} slide rate (mm/s)"));
            cols.push(slide.clone());
            cols.push(s_rate.clone());
            j["slide"] = json!(slide);
            j["slide_rate"] = json!(s_rate);
        }
        joints.push(j);
    }
    let mut points = Vec::new();
    for (p, tracked) in study.points.iter().enumerate() {
        let name = study.point_name(p);
        let pos: Vec<Vec<f64>> = (0..3).map(|k| column(&r.points, p, k)).collect();
        let vel: Vec<Vec<f64>> = pos.iter().map(|c| rate(c, step)).collect();
        let speed: Vec<f64> = (0..r.times.len())
            .map(|i| (0..3).map(|k| vel[k][i] * vel[k][i]).sum::<f64>().sqrt())
            .collect();
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            header.push(format!("{name} {axis} (mm)"));
            cols.push(pos[k].clone());
        }
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            header.push(format!("{name} v{axis} (mm/s)"));
            cols.push(vel[k].clone());
        }
        header.push(format!("{name} speed (mm/s)"));
        cols.push(speed.clone());
        let rows = |c: &[Vec<f64>]| -> Vec<[f64; 3]> {
            (0..r.times.len())
                .map(|i| [c[0][i], c[1][i], c[2][i]])
                .collect()
        };
        points.push(json!({"name": name, "occurrence": tracked.occurrence,
            "point": tracked.point, "position": rows(&pos), "velocity": rows(&vel),
            "speed": speed}));
    }
    let drivers: Vec<Value> = study
        .drivers
        .iter()
        .map(|d| {
            json!({"joint": d.joint,
                   "values": r.times.iter().map(|t| d.law.value(*t)).collect::<Vec<_>>()})
        })
        .collect();
    let rows: Vec<Vec<String>> = (0..r.times.len())
        .map(|i| cols.iter().map(|c| cell(c[i])).collect())
        .collect();
    let failed = r
        .failed
        .as_ref()
        .map_or(Value::Null, |(t, m)| json!({"time": t, "message": m}));
    (
        json!({"times": r.times, "joints": joints, "points": points, "drivers": drivers,
               "rows": r.times.len(), "columns": header, "failed": failed}),
        header,
        rows,
    )
}

// ------------------------------------------------------------------ keeping a run

/// The last run of each assembly, so moving through it (`assembly.motion_at`) does not run it
/// again.
#[derive(Default)]
struct MotionCache {
    runs: HashMap<String, (String, Vec<Pose>)>,
}

/// What a run depends on: the study and where everything stood when it began.
fn run_key(study: &Study, start: &Assembly) -> String {
    let places: Vec<Value> = start
        .occurrences
        .iter()
        .map(|o| json!([o.id, o.placement.position, o.placement.rotation, o.grounded]))
        .collect();
    let joints: Vec<Value> = start
        .joints
        .iter()
        .map(|j| json!([j.id, j.value, j.slide, j.constraints]))
        .collect();
    json!({"study": study, "places": places, "joints": joints, "n": start.constraints.len()})
        .to_string()
}

fn remember(session: &mut Session, doc: &str, key: String, poses: &[Pose]) {
    session
        .ext::<MotionCache>()
        .runs
        .insert(doc.to_owned(), (key, poses.to_vec()));
}

// ------------------------------------------------------------------ the study kept

/// The study an assembly keeps, if any.
pub fn stored_study(model: &serde_json::Map<String, Value>) -> Option<Study> {
    serde_json::from_value(model.get(MOTION_KEY)?.clone()).ok()
}

fn study_of(session: &Session, doc: &str, given: Option<Study>) -> Result<Study, CommandError> {
    if let Some(s) = given {
        return Ok(s);
    }
    let (_, entry) = session.entry(Some(doc))?;
    stored_study(&entry.doc.model).ok_or_else(|| {
        CommandError::new(
            "no_study",
            "This assembly has no motion study: give `study`, or keep one with assembly.motion_set.",
        )
    })
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The study to keep. Leave out with `clear` to take it away.
    study: Option<Study>,
    /// True to take the study away.
    #[serde(default)]
    clear: bool,
}

fn motion_set(session: &mut Session, i: SetInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let model = &mut session.document_mut(Some(&doc))?.model;
    if i.clear {
        model.remove(MOTION_KEY);
        return Ok(Output::new(json!({"doc": doc, "study": Value::Null})));
    }
    let Some(study) = i.study else {
        return Err(invalid("Give `study`, or `clear: true`."));
    };
    study.check().map_err(invalid)?;
    let gauges: Vec<Gauge> = (0..b.assembly.joints.len())
        .filter_map(|at| Gauge::new(&b.assembly, at))
        .collect();
    resolve(&b.assembly, &study, &gauges)?;
    let v = serde_json::to_value(&study).map_err(|e| invalid(e.to_string()))?;
    session
        .document_mut(Some(&doc))?
        .model
        .insert(MOTION_KEY.into(), v.clone());
    Ok(Output::new(json!({"doc": doc, "study": v})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    doc: Option<String>,
}

fn motion_get(session: &mut Session, i: GetInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let (_, entry) = session.entry(Some(&doc))?;
    let study = stored_study(&entry.doc.model);
    let drivable: Vec<Value> = b
        .assembly
        .joints
        .iter()
        .filter(|j| matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL))
        .map(|j| json!({"name": j.name, "kind": j.kind, "value": j.value, "slide": j.slide}))
        .collect();
    Ok(Output::new(
        json!({"doc": doc, "study": study, "joints": drivable}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SimulateInput {
    doc: Option<String>,
    /// The study to run. The one the assembly keeps when left out.
    study: Option<Study>,
    /// True to have the table as CSV text in the answer (`csv`) too.
    #[serde(default)]
    csv: bool,
}

fn simulate(session: &mut Session, i: SimulateInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let study = study_of(session, &doc, i.study)?;
    let start = b.assembly.clone();
    let r = run(session, &doc, &start, &study, None)?;
    remember(session, &doc, run_key(&study, &start), &r.poses);
    let (mut out, header, rows) = table(&study, &r);
    out["doc"] = json!(doc);
    out["duration"] = json!(study.duration);
    out["steps"] = json!(study.steps);
    if i.csv {
        out["csv"] = json!(to_csv(&header, &rows, ','));
    }
    let mut o = Output::new(out);
    if let Some((t, m)) = &r.failed {
        o = o.with_warning(format!(
            "The motion stopped at {} s: the assembly cannot be solved there ({m}).",
            cell(*t)
        ));
    }
    Ok(o)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    doc: Option<String>,
    /// The file, inside the project folder. `.csv` is added if missing.
    path: String,
    study: Option<Study>,
    #[serde(default)]
    overwrite: bool,
}

fn motion_export(session: &mut Session, i: ExportInput) -> CommandResult {
    let mut p = session.resolve_path(&i.path, true)?;
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
        let mut t = p.into_os_string();
        t.push(".csv");
        p = t.into();
    }
    if p.exists() && !i.overwrite {
        return Err(
            CommandError::new("file_exists", format!("{} already exists.", p.display()))
                .with_hint("Choose another name, or set overwrite: true."),
        );
    }
    let (doc, b) = built(session, i.doc.as_deref())?;
    let study = study_of(session, &doc, i.study)?;
    let start = b.assembly.clone();
    let r = run(session, &doc, &start, &study, None)?;
    remember(session, &doc, run_key(&study, &start), &r.poses);
    let (_, header, rows) = table(&study, &r);
    let text = to_csv(&header, &rows, ',');
    std::fs::write(&p, text.as_bytes())
        .map_err(|e| CommandError::new("file_error", format!("{}: {e}", p.display())))?;
    let mut o = Output::new(json!({"doc": doc, "path": p.display().to_string(),
        "rows": rows.len(), "columns": header.len(), "bytes": text.len()}));
    if let Some((t, _)) = &r.failed {
        o = o.with_warning(format!(
            "The motion stopped at {} s; the table ends there.",
            cell(*t)
        ));
    }
    Ok(o)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AtInput {
    doc: Option<String>,
    /// The time, seconds: the row nearest it is used.
    time: f64,
    study: Option<Study>,
}

fn motion_at(session: &mut Session, i: AtInput) -> CommandResult {
    if !i.time.is_finite() {
        return Err(invalid("`time` must be a number."));
    }
    let (doc, b) = built(session, i.doc.as_deref())?;
    let study = study_of(session, &doc, i.study)?;
    study.check().map_err(invalid)?;
    let start = b.assembly.clone();
    let times = study.times();
    let step = study.duration / study.steps as f64;
    let row = ((i.time.clamp(0.0, study.duration) / step).round() as usize).min(times.len() - 1);
    let key = run_key(&study, &start);
    let cached = session
        .ext::<MotionCache>()
        .runs
        .get(&doc)
        .filter(|(k, poses)| *k == key && poses.len() > row)
        .map(|(_, poses)| poses[row].clone());
    let pose = match cached {
        Some(p) => p,
        None => {
            let r = run(session, &doc, &start, &study, Some(row))?;
            if let Some((t, m)) = r.failed {
                return Err(CommandError::new(
                    "cannot_solve",
                    format!(
                        "The motion stops at {} s, before {} s: {m}",
                        cell(t),
                        cell(times[row])
                    ),
                ));
            }
            r.poses
                .last()
                .cloned()
                .ok_or_else(|| invalid("The motion has no rows."))?
        }
    };
    let mut asm = start;
    for (id, p) in &pose.placements {
        if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == *id) {
            o.placement = p.clone();
            if o.grounded {
                o.grounded_placement = Some(p.clone());
            }
        }
    }
    for (j, (v, s)) in asm.joints.iter_mut().zip(&pose.joints) {
        j.value = *v;
        j.slide = *s;
    }
    store(session, &doc, &asm)?;
    let after = settle(session, &doc)?;
    Ok(effect(&after, json!({"time": times[row], "row": row})))
}

#[rustfmt::skip]
pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.motion_set", CommandKind::Write,
        "Keep a motion study in the assembly: joints driven by laws of time (constant rate, harmonic, ramp, smooth ramp, table), how long and in how many steps, and points of components to follow. Revolute joints are driven in degrees, sliders in mm; a cylindrical joint takes `quantity` turn or slide. `clear: true` takes it away. Example: {\"study\": {\"drivers\": [{\"joint\": \"Crank\", \"law\": {\"kind\": \"constant\", \"rate\": 360}}], \"duration\": 1, \"steps\": 72, \"points\": [{\"occurrence\": \"rod:1\", \"point\": [80, 5, 2.5], \"name\": \"Pin\"}]}}",
        motion_set);
    r.add(MODULE, "assembly.motion", CommandKind::Read,
        "The motion study the assembly keeps (null when none) and the joints that can be driven, with where they stand. Example: {}",
        motion_get);
    r.add(MODULE, "assembly.simulate", CommandKind::Read,
        "Run a motion study (the one kept, or `study`) from the assembly as it stands: at every step the drivers' joints are set by their laws and the assembly is solved, closed loops included (four bars, slider and crank). Answers the times, every drivable joint's turn and slide and their rates, each followed point's position, velocity and speed (rates by central differences), and `failed` when it cannot be solved past a time. Nothing is changed. Example: {\"csv\": true}",
        simulate);
    r.add(MODULE, "assembly.motion_export", CommandKind::Session,
        "Run the motion study and write its table to a CSV file (time, joints' turns and slides with rates, points' x, y, z, velocities and speed). Example: {\"path\": \"motion.csv\"}",
        motion_export);
    r.add(MODULE, "assembly.motion_at", CommandKind::Write,
        "Put the assembly where the motion study has it at a time (the nearest row): every component placed and the joints' values set. Example: {\"time\": 0.25}",
        motion_at);
}

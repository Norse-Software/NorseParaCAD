//! Bolted connections: a bolt, washers and a nut put in a hole that goes through the components of
//! an assembly (or a bolt into a threaded hole), with the size the hole is made for and the
//! shortest standard length that does it.
//!
//! `assembly.bolt_propose` says what it would be, and where every number is from;
//! `assembly.bolt_add` makes the parts with the catalogue, places them and holds them with insert
//! constraints, in one undo step. The assembly keeps a record of each connection (`bolted` in its
//! model: the hole, what was chosen, the parts), so `assembly.bolt_check` can measure the hole
//! again and say when the bolt no longer fits it, and `assembly.bolt_update` can put it right.
//! A file without connections has no `bolted` key and reads as before.
//!
//! The hole is read in `bolt_hole`, the numbers are worked out in `bolt_plan`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sf_catalog::standard::{self as cat, Standard};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{BBox, BoolOp, Shape};
use sf_naming::{RefKind, ShapeRef};
use sf_part::commands::PartShape;

use crate::bolt_hole::{Axis, Scene, cross, dot, scene};
use crate::bolt_plan::{self as bolt, Bore, NONE, Piece, Plan, TOUCH, Wish, mm};
use crate::commands::{
    Built, Ref, Side, assembly_id, attach, base_dir, built, compute_asm, effect, invalid,
    refuse_copy, store,
};
use crate::frames::frame_from_shape;
use crate::library::read_document;
use crate::model::{Assembly, Attachment, CIRCLE, ComponentRef, Constraint, INSERT, Occurrence};
use crate::placement::{Placement, V3};
use crate::rebuild::{component_path, frame_for, label_of, placed_occurrence};

const MODULE: &str = "assembly";
/// The key of the assembly's model that holds the connections.
pub const KEY: &str = "bolted";
/// The most holes one command fills.
const MOST: usize = 200;
/// How far a part of a connection may stand from where it belongs, mm.
const MOVED: f64 = 0.05;

// ------------------------------------------------------------------ the record

/// One part of a connection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Member {
    /// `bolt`, `washer`, `nut_washer` or `nut`.
    role: String,
    occurrence: i64,
    constraint: i64,
}

/// A connection as the assembly keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    id: i64,
    name: String,
    /// The wall of the hole, held the way a constraint holds a face.
    hole: Value,
    /// Which way the head looks, in the coordinates of the component with the hole.
    head: V3,
    kind: String,
    /// `none` for no washer.
    washer: String,
    nut_washer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nut: Option<String>,
    /// What was asked for and not worked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protrusion: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    engagement: Option<f64>,
    /// What was clamped when the bolt was chosen, mm.
    clamped: f64,
    parts: Vec<Member>,
    /// What this version does not know.
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Record {
    fn wish(&self) -> Wish {
        Wish {
            kind: Some(self.kind.clone()),
            size: self.size.clone(),
            length: self.length,
            washer: Some(self.washer.clone()),
            nut_washer: Some(self.nut_washer.clone()),
            nut: self.nut.clone(),
            protrusion: self.protrusion,
            engagement: self.engagement,
        }
    }

    fn part(&self, role: &str) -> Option<&Member> {
        self.parts.iter().find(|p| p.role == role)
    }
}

/// The connections of an assembly whose bolt is still there, and the entries that cannot be read
/// (kept as they are when the list is written again).
fn records(model: &Map<String, Value>, asm: &Assembly) -> (Vec<Record>, Vec<Value>) {
    let mut out = Vec::new();
    let mut strange = Vec::new();
    for v in model
        .get(KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match serde_json::from_value::<Record>(v.clone()) {
            Ok(r) => {
                if r.part("bolt")
                    .is_some_and(|b| asm.occurrence(b.occurrence).is_some())
                {
                    out.push(r);
                }
            }
            Err(_) => strange.push(v.clone()),
        }
    }
    (out, strange)
}

fn keep(
    session: &mut Session,
    doc: &str,
    records: &[Record],
    strange: &[Value],
) -> Result<(), CommandError> {
    let mut list: Vec<Value> = records
        .iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .collect();
    list.extend(strange.iter().cloned());
    let model = &mut session.document_mut(Some(doc))?.model;
    if list.is_empty() {
        model.remove(KEY);
    } else {
        model.insert(KEY.into(), Value::Array(list));
    }
    Ok(())
}

// ------------------------------------------------------------------ what is asked for

/// What a command may say about the connection; what is left out is chosen by the program.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Choice {
    /// The bolt or screw: `iso4017` (hex head, thread to the head), `iso4014` (hex head, plain
    /// shank), `iso4762` (socket head cap), `iso7380-1` (button head), `iso1207` or `iso1580`
    /// (slotted). The first of 4017, 4014 and 4762 that fits when left out.
    kind: Option<String>,
    /// The thread size (`M8`). The size whose ISO 273 clearance hole the hole is when left out; a
    /// threaded hole decides it.
    size: Option<String>,
    /// The nominal length, one the size is made in. The shortest that is long enough when left out.
    length: Option<f64>,
    /// The washer under the head: `iso7089` (normal, the default), `iso7090`, `iso7091`,
    /// `iso7092` (small), `iso7093-1` (large), `iso7094`, `din127` (spring), or `none`.
    washer: Option<String>,
    /// The washer under the nut, as `washer`.
    nut_washer: Option<String>,
    /// The nut: `iso4032` (the default), `iso4033`, `iso4035` (thin), `iso7040` (locking) or
    /// `en1661` (flange).
    nut: Option<String>,
    /// How many pitches of thread must stand out of the nut, at least. 2 when left out.
    protrusion: Option<f64>,
    /// For a threaded hole: how much thread must be held, at least, in bolt diameters. By the
    /// part's material when left out (1 in steel, 1.5 in cast iron, 2 in light alloys).
    engagement: Option<f64>,
}

impl Choice {
    fn wish(&self) -> Wish {
        Wish {
            kind: self.kind.clone(),
            size: self.size.clone(),
            length: self.length,
            washer: self.washer.clone(),
            nut_washer: self.nut_washer.clone(),
            nut: self.nut.clone(),
            protrusion: self.protrusion,
            engagement: self.engagement,
        }
    }

    fn says_something(&self) -> bool {
        self.wish() != Wish::default()
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HoleInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// The holes: for each the component and the round face inside the hole, or the circle at its
    /// end (`{"occurrence": "plate:1", "face": {"index": 6}}`), picked as assembly.constrain picks.
    holes: Vec<Side>,
    /// Also every other hole of the same component that is as wide, as deep and parallel. Those
    /// that cannot take a bolt are left out and named in `skipped`.
    #[serde(default)]
    alike: bool,
    /// Put the head at the other end.
    #[serde(default)]
    flip: bool,
    /// What to use; everything left out is chosen.
    #[serde(default)]
    choice: Choice,
    /// assembly.bolt_add: also give each connection's full account, as assembly.bolt_propose does
    /// (`proposal`), and what can be chosen instead (`choices`).
    #[serde(default)]
    detail: bool,
}

// ------------------------------------------------------------------ one hole worked out

/// Which end the head goes to.
#[derive(Debug, Clone, Copy)]
enum Head {
    /// The end the hole was picked at (an edge), or the picked component's side.
    Picked { edge: Option<f64>, flip: bool },
    /// This way, in the assembly.
    Way(V3),
}

/// A hole and what goes in it. The axis looks towards the head.
struct Found {
    axis: Axis,
    comp: i64,
    /// A place in the hole of `comp`.
    at: f64,
    bore: Bore,
    plan: Plan,
    /// Components with a hole on the axis that do not lie against the stack, and how far off.
    beyond: Vec<(String, f64)>,
    warnings: Vec<String>,
}

/// Something that can be in the way.
struct Obstacle {
    id: i64,
    name: String,
    shape: Shape,
    bbox: BBox,
}

fn obstacles(b: &Built) -> Vec<Obstacle> {
    b.assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed)
        .filter_map(|o| {
            let shape = placed_occurrence(b.rebuild.state(o.id)?.shape.as_ref()?, o).ok()?;
            let bbox = shape.bounding_box().ok().flatten()?;
            Some(Obstacle {
                id: o.id,
                name: label_of(o),
                shape,
                bbox,
            })
        })
        .collect()
}

/// Which way the head goes: `true` when the axis has to be turned round.
fn turned(bore: &Bore, axis: &Axis, comp: i64, at: f64, head: Head) -> (bool, Option<String>) {
    let (lo, hi) = (bore.lo(), bore.hi());
    if let Some(i) = bore.threaded() {
        // the bolt comes from the side of the parts with the plain holes
        let s = &bore.spans[i];
        let above = bore.spans.iter().filter(|x| x.lo >= s.hi - TOUCH).count();
        let below = bore.spans.iter().filter(|x| x.hi <= s.lo + TOUCH).count();
        let turn = if s.occurrence != comp && above > 0 && below > 0 {
            bore.spans
                .iter()
                .any(|x| x.occurrence == comp && x.hi <= s.lo + TOUCH)
        } else {
            below > above
        };
        let note = matches!(head, Head::Picked { flip: true, .. }).then(|| {
            format!(
                "The head stays on this side: the bolt goes into the thread in `{}`.",
                s.name
            )
        });
        return (turn, note);
    }
    match head {
        Head::Way(d) => (dot(d, axis.dir) < 0.0, None),
        Head::Picked { edge, flip } => {
            let mid = 0.5 * (lo + hi);
            let near = edge.or_else(|| {
                bore.spans
                    .iter()
                    .find(|s| s.occurrence == comp && s.lo - TOUCH <= at && at <= s.hi + TOUCH)
                    .map(|s| 0.5 * (s.lo + s.hi))
            });
            let down = match near {
                Some(t) if (t - mid).abs() > TOUCH => t < mid,
                _ => {
                    // no side of its own: up, or the way of the largest part of the axis
                    let k = (0..3)
                        .rev()
                        .max_by(|a, b| {
                            let (x, y) = (axis.dir[*a].abs(), axis.dir[*b].abs());
                            if (x - y).abs() < 1e-9 {
                                a.cmp(b)
                            } else {
                                x.total_cmp(&y)
                            }
                        })
                        .unwrap_or(2);
                    axis.dir[k] < 0.0
                }
            };
            (down != flip, None)
        }
    }
}

/// What stands in the assembly, as a hole is worked out in it.
struct Ground<'a> {
    /// The components, without the parts of the connections.
    scene: &'a Scene,
    /// Everything that can be in the way.
    around: Vec<&'a Obstacle>,
    /// The connection each part of one belongs to.
    in_use: &'a HashMap<i64, String>,
}

fn work_out(
    ground: &Ground,
    mut axis: Axis,
    comp: i64,
    mut at: f64,
    head: Head,
    wish: &Wish,
) -> Result<Found, CommandError> {
    let scene = ground.scene;
    let (mut bore, beyond) = scene.bore(&axis, comp, at)?;
    let (turn, note) = turned(&bore, &axis, comp, at, head);
    if turn {
        axis.dir = axis.dir.map(|c| -c);
        at = -at;
        bore = bore.turned();
    }
    let plan = bolt::plan(&bore, wish)?;
    let mut warnings = plan.warnings.clone();
    warnings.extend(note);

    // the seats must be flat faces square to the hole
    let ids: Vec<i64> = bore.spans.iter().map(|s| s.occurrence).collect();
    let hole = plan
        .numbers
        .iter()
        .find(|n| n.what == "hole")
        .map_or(0.0, |n| n.value / 2.0);
    let down = axis.dir.map(|c| -c);
    let mut seats = vec![(
        plan.head_seat,
        axis.dir,
        plan.washer.as_ref().unwrap_or(&plan.bolt),
        if plan.washer.is_some() {
            "washer under the head"
        } else {
            "head"
        },
    )];
    if let (Some((t, _)), Some(nut)) = (plan.nut_seat, &plan.nut) {
        seats.push((
            t,
            down,
            plan.nut_washer.as_ref().unwrap_or(nut),
            if plan.nut_washer.is_some() {
                "washer under the nut"
            } else {
                "nut"
            },
        ));
    }
    for (t, out, piece, who) in seats {
        if scene.rests(&ids, &axis, t, 0.5 * (hole + piece.bearing), out) < 0.5 {
            return Err(CommandError::new(
                "no_seat",
                format!("The face the {who} should rest on is not flat and square to the hole."),
            )
            .with_hint("Make a flat seat (a counterbore) at that end of the hole."));
        }
        if scene.rests(&ids, &axis, t, 0.98 * piece.bearing, out) < 1.0 {
            warnings.push(format!(
                "The {who} ({} mm wide) reaches past the edge of the face it rests on.",
                mm(2.0 * piece.bearing)
            ));
        }
    }
    clear(&plan, &bore, &axis, ground)?;
    Ok(Found {
        axis,
        comp,
        at,
        bore,
        plan,
        beyond,
        warnings,
    })
}

/// Where the pieces stand along the axis: role, from, to, radius, and the piece in words.
fn room(plan: &Plan) -> Vec<(&'static str, f64, f64, f64)> {
    let mut out = Vec::new();
    let mut top = plan.head_seat;
    if let Some(w) = &plan.washer {
        out.push(("washer under the head", top, top + w.height, w.room));
        top += w.height;
    }
    out.push((
        "head of the bolt",
        top,
        top + plan.bolt.height,
        plan.bolt.room,
    ));
    let d = sf_standards::Thread::find(&plan.bolt.size).map_or(0.0, |t| t.major);
    out.push(("bolt", top - plan.bolt.length.unwrap_or(0.0), top, d / 2.0));
    if let (Some((mut t, _)), Some(n)) = (plan.nut_seat, &plan.nut) {
        if let Some(w) = &plan.nut_washer {
            out.push(("washer under the nut", t - w.height, t, w.room));
            t -= w.height;
        }
        out.push(("nut", t - n.height, t, n.room));
    }
    out
}

/// Whether anything stands where the pieces go.
fn clear(plan: &Plan, bore: &Bore, axis: &Axis, ground: &Ground) -> Result<(), CommandError> {
    // the shank goes through the holes of the stack, whose widths are checked already
    let stack: HashSet<i64> = bore.spans.iter().map(|s| s.occurrence).collect();
    for (who, lo, hi, r) in room(plan) {
        let (h, r) = (hi - lo - 0.02, r - 0.01);
        if h <= 0.0 || r <= 0.0 {
            continue;
        }
        let Ok(tool) = sf_kernel::cylinder(r, h, axis.at(lo + 0.01), axis.dir) else {
            continue;
        };
        let Some(tb) = tool.bounding_box().ok().flatten() else {
            continue;
        };
        for o in &ground.around {
            if who == "bolt" && stack.contains(&o.id) {
                continue;
            }
            if (0..3).any(|k| tb.max[k] < o.bbox.min[k] || o.bbox.max[k] < tb.min[k]) {
                continue;
            }
            let common = sf_kernel::boolean(&tool, &o.shape, BoolOp::Intersect)
                .ok()
                .and_then(|s| s.properties().ok())
                .map_or(0.0, |p| p.volume);
            if common <= 0.01 {
                continue;
            }
            if let Some(c) = ground.in_use.get(&o.id) {
                return Err(CommandError::new(
                    "hole_in_use",
                    format!("`{}` of the connection `{c}` is where the {who} goes.", o.name),
                )
                .with_hint("Change that connection with assembly.bolt_update, or take its parts out first."));
            }
            return Err(CommandError::new(
                "in_the_way",
                format!("`{}` is in the way: the {who} would run into it.", o.name),
            )
            .with_hint("Move it, give it a hole on the same axis, or put the head at the other end (`flip`). A thread cut as geometry is not read as a threaded hole: note it instead."));
        }
    }
    Ok(())
}

/// The connection each part belongs to, by the part's id.
fn members(records: &[Record]) -> HashMap<i64, String> {
    records
        .iter()
        .flat_map(|r| r.parts.iter().map(|p| (p.occurrence, r.name.clone())))
        .collect()
}

/// The holes asked for, worked out: those that can take a bolt, and those left out with the
/// reason (only holes found by `alike` are left out; one that was picked must work).
struct Asked {
    doc: String,
    now: Rc<Built>,
    scene: Scene,
    records: Vec<Record>,
    strange: Vec<Value>,
    found: Vec<Found>,
    skipped: Vec<Value>,
}

fn ask(session: &mut Session, i: &HoleInput) -> Result<Asked, CommandError> {
    if i.holes.is_empty() || i.holes.len() > MOST {
        return Err(invalid(format!("Give one to {MOST} holes in `holes`.")));
    }
    let doc = assembly_id(session, i.doc.as_deref())?;
    let (_, now) = built(session, Some(&doc))?;
    let (records, strange) = records(&session.entry(Some(&doc))?.1.doc.model, &now.assembly);
    let in_use = members(&records);
    let theirs: HashSet<i64> = in_use.keys().copied().collect();
    let scene = scene(session, &now, &theirs);
    let around = obstacles(&now);
    let ground = Ground {
        scene: &scene,
        around: around.iter().collect(),
        in_use: &in_use,
    };
    let wish = i.choice.wish();
    let mut found: Vec<Found> = Vec::new();
    let mut skipped = Vec::new();
    let same = |f: &[Found], axis: &Axis, comp: i64| {
        f.iter().any(|x| {
            x.comp == comp && x.axis.off(axis.origin) < TOUCH && {
                let c = cross(x.axis.dir, axis.dir);
                dot(c, c) < 1e-6
            }
        })
    };
    for side in &i.holes {
        let a = attach(&now.assembly, &now, side)?;
        if let Some(c) = in_use.get(&a.occurrence) {
            return Err(CommandError::new(
                "not_a_hole",
                format!("That is a part of the connection `{c}`, not a hole."),
            )
            .with_hint("Change that connection with assembly.bolt_update."));
        }
        if !a.frame.axial() || a.frame.label == "straight edge" {
            return Err(CommandError::new(
                "not_a_hole",
                format!("That is a {}, not a hole.", a.frame.label),
            )
            .with_hint("Pick the round face inside the hole, or the circle at its end."));
        }
        let Some(c) = scene.comp(a.occurrence) else {
            return Err(CommandError::new("no_body", "That component has no body."));
        };
        let o = now
            .assembly
            .occurrence(a.occurrence)
            .ok_or_else(|| invalid("That component is not in the assembly."))?;
        let axis = Axis {
            origin: o
                .placement
                .apply_point(crate::pattern::flipped(a.frame.origin, o.reflect())),
            dir: c.outside_direction(a.frame.direction),
        };
        let head = Head::Picked {
            edge: (a.frame.kind == CIRCLE).then_some(0.0),
            flip: i.flip,
        };
        let more = if i.alike {
            scene.alike(a.occurrence, &axis, 0.0)
        } else {
            Vec::new()
        };
        for (n, ax) in std::iter::once(axis).chain(more).enumerate() {
            if same(&found, &ax, a.occurrence) {
                continue;
            }
            match work_out(&ground, ax, a.occurrence, 0.0, head, &wish) {
                Ok(f) => found.push(f),
                Err(e) if n > 0 => skipped.push(json!({
                    "component": o.name, "at": ax.origin.map(tidy), "code": e.code,
                    "why": e.message,
                })),
                Err(e) => return Err(e),
            }
            if found.len() > MOST {
                return Err(invalid(format!("That is more than {MOST} holes.")));
            }
        }
    }
    // two connections whose washers or heads would overlap
    for x in 0..found.len() {
        for y in x + 1..found.len() {
            let wide = |f: &Found| room(&f.plan).iter().map(|r| r.3).fold(0.0, f64::max);
            let need = wide(&found[x]) + wide(&found[y]);
            let off = found[x].axis.off(found[y].axis.origin);
            let c = cross(found[x].axis.dir, found[y].axis.dir);
            if dot(c, c) < 1e-6 && off < need - TOUCH {
                return Err(CommandError::new(
                    "in_the_way",
                    format!(
                        "Two of the holes are {} mm apart, and their washers or heads need {} mm.",
                        mm(off),
                        mm(need)
                    ),
                )
                .with_hint(
                    "Take smaller washers (`iso7092`) or none, or a socket head cap screw.",
                ));
            }
        }
    }
    Ok(Asked {
        doc,
        now,
        scene,
        records,
        strange,
        found,
        skipped,
    })
}

// ------------------------------------------------------------------ what is said

/// A coordinate without the noise of the model.
fn tidy(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

fn piece_json(p: &Piece) -> Value {
    let (_, name, standard) = cat::kind_names(&p.kind).unwrap_or(("", "", ""));
    json!({"kind": p.kind, "name": name, "standard": standard, "size": p.size,
           "length": p.length, "title": p.title()})
}

fn found_json(f: &Found) -> Value {
    let p = &f.plan;
    let stack: Vec<Value> = {
        let mut order: Vec<usize> = (0..f.bore.spans.len()).collect();
        order.sort_by(|a, b| f.bore.spans[*b].hi.total_cmp(&f.bore.spans[*a].hi));
        order
            .into_iter()
            .map(|i| {
                let s = &f.bore.spans[i];
                let r = f
                    .bore
                    .stretches
                    .iter()
                    .filter(|w| w.span == i)
                    .map(|w| w.r_lo.min(w.r_hi))
                    .fold(f64::INFINITY, f64::min);
                let mut v = json!({"component": s.name, "thickness": tidy(s.hi - s.lo),
                                   "hole": tidy(2.0 * r)});
                if let Some(t) = &s.thread {
                    v["thread"] = json!({"designation": t.designation, "depth": tidy(t.hi - t.lo)});
                }
                v
            })
            .collect()
    };
    let mut out = json!({
        "component": f.bore.spans.iter().find(|s| s.occurrence == f.comp).map(|s| s.name.clone()),
        "at": f.axis.at(p.head_seat).map(tidy), "towards_head": f.axis.dir.map(tidy),
        "stack": stack, "clamped": tidy(p.grip),
        "bolt": piece_json(&p.bolt), "size": p.bolt.size, "length": p.bolt.length,
        "washer": p.washer.as_ref().map(piece_json),
        "nut_washer": p.nut_washer.as_ref().map(piece_json),
        "nut": p.nut.as_ref().map(piece_json),
        "needed": tidy(p.needed),
        "numbers": p.numbers.iter().map(|n| {
            let mut v = n.to_json();
            v["value"] = json!(tidy(n.value));
            v
        }).collect::<Vec<_>>(),
    });
    if let Some(m) = p.most {
        out["most"] = json!(tidy(m));
    }
    if let Some(x) = p.stands_out {
        out["stands_out"] = json!(tidy(x));
    }
    if let Some((i, deep)) = p.into {
        out["into"] = json!({"component": f.bore.spans[i].name, "held": tidy(deep)});
    }
    if let Some((name, gap)) = f.beyond.first() {
        out["not_touching"] = json!({"component": name, "gap": tidy(*gap)});
    }
    if !f.warnings.is_empty() {
        out["warnings"] = json!(f.warnings);
    }
    out
}

/// How many of each part the holes take.
fn counted(found: &[Found]) -> Vec<Value> {
    let mut order: Vec<(String, usize)> = Vec::new();
    for f in found {
        let p = &f.plan;
        for piece in [
            Some(&p.bolt),
            p.washer.as_ref(),
            p.nut_washer.as_ref(),
            p.nut.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let t = piece.title();
            match order.iter_mut().find(|x| x.0 == t) {
                Some(x) => x.1 += 1,
                None => order.push((t, 1)),
            }
        }
    }
    order
        .into_iter()
        .map(|(t, n)| json!({"title": t, "quantity": n}))
        .collect()
}

/// What can be chosen for a hole: the sizes that fit it, and the kinds.
fn choices(f: &Found) -> Value {
    let kinds = |ids: &[&str]| -> Vec<Value> {
        ids.iter()
            .filter_map(|k| cat::kind_names(k))
            .map(|(id, name, standard)| json!({"kind": id, "name": name, "standard": standard}))
            .collect()
    };
    let p = &f.plan;
    let hole = p
        .numbers
        .iter()
        .find(|n| n.what == "hole")
        .map_or(0.0, |n| n.value);
    let sizes: Vec<String> = if p.into.is_some() {
        vec![p.bolt.size.clone()]
    } else {
        // every size that goes in the hole, the largest first
        cat::sizes_of(&p.bolt.kind)
            .into_iter()
            .rev()
            .filter(|s| sf_standards::Thread::find(s).is_some_and(|t| t.major <= hole + 1e-6))
            .collect()
    };
    let lengths: Vec<f64> = cat::lengths_of(&p.bolt.kind, &p.bolt.size)
        .into_iter()
        .filter(|l| *l >= p.needed - 1e-4 && p.most.is_none_or(|m| *l <= m + 1e-4))
        .collect();
    json!({"kinds": kinds(&bolt::HEADS), "washers": kinds(&bolt::WASHERS),
           "nuts": kinds(&bolt::NUTS), "sizes": sizes,
           "fitting_sizes": if p.into.is_some() { vec![p.bolt.size.clone()] }
                            else { bolt::fitting_sizes(&p.bolt.kind, hole) },
           "lengths": lengths})
}

fn propose(session: &mut Session, i: HoleInput) -> CommandResult {
    let a = ask(session, &i)?;
    let first = a.found.first().map(choices);
    let mut out = Output::new(json!({
        "doc": a.doc,
        "connections": a.found.iter().map(found_json).collect::<Vec<_>>(),
        "parts": counted(&a.found), "skipped": a.skipped, "choices": first,
    }));
    for w in a.found.iter().flat_map(|f| f.warnings.iter()) {
        if !out.warnings.contains(w) {
            out = out.with_warning(w.clone());
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ placing

/// The turn that takes a part's Z axis to `d`.
fn stand(d: V3) -> V3 {
    let c = d[2].clamp(-1.0, 1.0);
    let axis = [-d[1], d[0], 0.0];
    let s = (axis[0] * axis[0] + axis[1] * axis[1]).sqrt();
    if s < 1e-12 {
        return if c > 0.0 {
            [0.0; 3]
        } else {
            [std::f64::consts::PI, 0.0, 0.0]
        };
    }
    let angle = s.atan2(c);
    axis.map(|x| x / s * angle)
}

/// The circular edge of a catalogue part round its own axis at height `z`: its number.
fn own_ring(shape: &Shape, z: f64) -> Option<usize> {
    let part = PartShape::from_shape(shape.clone()).ok()?;
    part.edge_pool
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let f = frame_from_shape(e).filter(|f| f.kind == CIRCLE)?;
            (f.origin[0].hypot(f.origin[1]) < TOUCH && (f.origin[2] - z).abs() < TOUCH)
                .then_some((i, f.radius))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

/// One part to stand in the assembly.
struct Standing {
    role: &'static str,
    piece: Piece,
    /// Where its origin goes, and the way its Z axis looks.
    at: V3,
    way: V3,
    /// What it rests on: a component's hole edge at this place along the axis, or the part of the
    /// connection with this role, at its far side.
    on: Rest,
}

enum Rest {
    Component { occurrence: i64, t: f64 },
    Part { role: &'static str, height: f64 },
}

fn standing(f: &Found) -> Vec<Standing> {
    let p = &f.plan;
    let up = f.axis.dir;
    let down = up.map(|c| -c);
    let seat = |span: usize, t: f64| Rest::Component {
        occurrence: f.bore.spans[span].occurrence,
        t,
    };
    let mut out = Vec::new();
    let mut top = p.head_seat;
    let mut on = seat(p.head_span, top);
    if let Some(w) = &p.washer {
        out.push(Standing {
            role: "washer",
            piece: w.clone(),
            at: f.axis.at(top),
            way: up,
            on,
        });
        top += w.height;
        on = Rest::Part {
            role: "washer",
            height: w.height,
        };
    }
    out.push(Standing {
        role: "bolt",
        piece: p.bolt.clone(),
        at: f.axis.at(top),
        way: up,
        on,
    });
    if let (Some((mut t, span)), Some(n)) = (p.nut_seat, &p.nut) {
        let mut on = seat(span, t);
        if let Some(w) = &p.nut_washer {
            out.push(Standing {
                role: "nut_washer",
                piece: w.clone(),
                at: f.axis.at(t),
                way: down,
                on,
            });
            t -= w.height;
            on = Rest::Part {
                role: "nut_washer",
                height: w.height,
            };
        }
        out.push(Standing {
            role: "nut",
            piece: n.clone(),
            at: f.axis.at(t),
            way: down,
            on,
        });
    }
    out
}

/// Puts connections in the assembly: the files made once each, the parts placed (or, for a
/// connection that is there, changed), the constraints made.
struct Work<'a> {
    session: &'a mut Session,
    doc: &'a str,
    base: PathBuf,
    asm: Assembly,
    files: HashMap<String, PathBuf>,
}

impl Work<'_> {
    fn file(&mut self, p: &Piece) -> Result<PathBuf, CommandError> {
        let title = p.title();
        if let Some(f) = self.files.get(&title) {
            return Ok(f.clone());
        }
        let want = Standard {
            kind: p.kind.clone(),
            size: p.size.clone(),
            length: p.length,
            thread: "cosmetic".to_owned(),
        };
        let beside = self.base.join("part");
        let f = crate::standard::file_for(self.session, self.doc, &beside, &want)?;
        self.files.insert(title, f.clone());
        Ok(f)
    }

    /// Stand the parts of a connection where they belong, without constraints yet.
    fn place(&mut self, f: &Found, record: &mut Record) -> Result<Vec<Standing>, CommandError> {
        let parts = standing(f);
        // what the connection no longer has goes
        let gone: Vec<Member> = record
            .parts
            .iter()
            .filter(|m| !parts.iter().any(|p| p.role == m.role))
            .cloned()
            .collect();
        for m in gone {
            refuse_copy(&self.asm, m.occurrence, "be taken out")?;
            if let Some(p) = self.asm.patterns.iter().find(|p| p.source == m.occurrence) {
                return Err(CommandError::new(
                    "pattern_source",
                    format!(
                        "A part this change takes out is the source of the pattern `{}`.",
                        p.name
                    ),
                )
                .with_hint("Remove the pattern first (assembly.remove_pattern)."));
            }
            self.asm.occurrences.retain(|o| o.id != m.occurrence);
            self.asm.constraints.retain(|c| !c.uses(m.occurrence));
            record.parts.retain(|x| x.role != m.role);
        }
        for p in &parts {
            let file = self.file(&p.piece)?;
            let stem = file
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let reference = ComponentRef {
                path: sf_io::paths::relative_path(&file, &self.base),
                name: file
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                label: stem.clone(),
                ..ComponentRef::default()
            };
            let placement = Placement::new(p.at, stand(p.way));
            let there = record
                .part(p.role)
                .map(|m| m.occurrence)
                .filter(|id| self.asm.occurrence(*id).is_some());
            if let Some(id) = there {
                self.change(id, &reference, &stem, placement);
                continue;
            }
            let id = self.asm.new_id();
            let name = self.asm.unique_name(&stem);
            self.asm.occurrences.push(Occurrence {
                id,
                reference,
                name,
                placement,
                grounded_placement: None,
                grounded: false,
                suppressed: false,
                visible: true,
                extra: Map::new(),
            });
            let constraint = self.asm.new_id();
            record.parts.retain(|m| m.role != p.role);
            record.parts.push(Member {
                role: p.role.to_owned(),
                occurrence: id,
                constraint,
            });
        }
        Ok(parts)
    }

    /// Another file (and place) for a part that is there, and the file for the copies of its
    /// patterns.
    fn change(&mut self, id: i64, to: &ComponentRef, stem: &str, placement: Placement) {
        let mut which = vec![id];
        for p in self.asm.patterns.iter().filter(|p| p.source == id) {
            which.extend(p.copies.iter().copied());
        }
        for k in 0..self.asm.occurrences.len() {
            let o = &self.asm.occurrences[k];
            if !which.contains(&o.id) {
                continue;
            }
            let old = o.reference.label.clone();
            let rename = old != stem && !old.is_empty() && o.name.starts_with(&format!("{old}:"));
            let fresh = rename.then(|| self.asm.unique_name(stem));
            let o = &mut self.asm.occurrences[k];
            o.reference.path = to.path.clone();
            o.reference.name = to.name.clone();
            o.reference.label = to.label.clone();
            if let Some(n) = fresh {
                o.name = n;
            }
            if o.id == id {
                o.suppressed = false;
                o.placement = Placement {
                    extra: o.placement.extra.clone(),
                    ..placement.clone()
                };
                if o.grounded {
                    o.grounded_placement = Some(o.placement.clone());
                }
            }
        }
    }

    /// Hold the parts of a connection: each by an insert of its lower rim on what it rests on.
    fn hold(
        &mut self,
        scene: &Scene,
        tried: &Built,
        f: &Found,
        record: &Record,
        parts: &[Standing],
    ) -> Result<(), CommandError> {
        let lost = |what: &str| {
            CommandError::new(
                "no_seat",
                format!("There is no circular edge on {what} to hold the parts by."),
            )
            .with_hint("The hole must end in a circle where the head, the washer or the nut rests.")
        };
        for p in parts {
            let Some(m) = record.part(p.role) else {
                continue;
            };
            let edge = |id: i64, height: f64| {
                tried
                    .rebuild
                    .state(id)
                    .and_then(|s| s.shape.as_ref())
                    .and_then(|s| own_ring(s, height))
                    .ok_or_else(|| lost("the catalogue part"))
            };
            let (on, on_edge) = match p.on {
                Rest::Component { occurrence, t } => {
                    refuse_copy(&self.asm, occurrence, "hold a bolted connection")?;
                    let k = scene
                        .comp(occurrence)
                        .and_then(|c| c.ring(&f.axis, t))
                        .ok_or_else(|| lost("the face of the hole"))?;
                    (occurrence, k)
                }
                Rest::Part { role, height } => {
                    let id = record.part(role).map_or(0, |m| m.occurrence);
                    (id, edge(id, height)?)
                }
            };
            let side = |id: i64, k: usize| -> Result<Attachment, CommandError> {
                let side: Side =
                    serde_json::from_value(json!({"occurrence": id, "edge": {"index": k}}))
                        .map_err(|e| invalid(e.to_string()))?;
                attach(&self.asm, tried, &side)
            };
            let a = side(on, on_edge)?;
            let b = side(m.occurrence, edge(m.occurrence, 0.0)?)?;
            let way = |x: &Attachment| {
                self.asm.occurrence(x.occurrence).map_or([0.0; 3], |o| {
                    o.placement
                        .apply_direction(crate::pattern::flipped(x.frame.direction, o.reflect()))
                })
            };
            let flip = dot(way(&a), way(&b)) > 0.0;
            let old = self.asm.constraint(m.constraint).cloned();
            let mut c = Constraint {
                id: m.constraint,
                kind: INSERT.to_owned(),
                name: old.as_ref().map_or_else(
                    || format!("{} {}", record.name, p.role.replace('_', " ")),
                    |o| o.name.clone(),
                ),
                a,
                b,
                offset: "0".to_owned(),
                flip,
                suppressed: old.as_ref().is_some_and(|o| o.suppressed),
                extra: old.map(|o| o.extra).unwrap_or_default(),
            };
            // `flip` is measured on the pieces' own directions here
            c.extra.remove(crate::seat::KEY);
            match self.asm.constraints.iter_mut().find(|x| x.id == c.id) {
                Some(x) => *x = c,
                None => self.asm.constraints.push(c),
            }
        }
        Ok(())
    }
}

/// The wall of the hole, to find it by later.
fn anchor(scene: &Scene, f: &Found) -> Result<Value, CommandError> {
    let made = scene.comp(f.comp).and_then(|c| {
        let k = c.wall_face(&f.axis, f.at)?;
        let face = &c.part.face_pool[k];
        Some(Attachment {
            occurrence: f.comp,
            kind: "face".to_owned(),
            reference: ShapeRef::capture(face, RefKind::Face, k, None).ok(),
            frame: frame_from_shape(face)?,
            extra: Map::new(),
        })
    });
    made.map(|a| a.to_json())
        .ok_or_else(|| CommandError::new("not_a_hole", "The hole has no wall to find it by."))
}

/// Fill in what a record says from what was worked out.
fn write_down(record: &mut Record, scene: &Scene, f: &Found) -> Result<(), CommandError> {
    let word = |p: &Option<Piece>| p.as_ref().map_or(NONE.to_owned(), |w| w.kind.clone());
    record.hole = anchor(scene, f)?;
    record.head = scene
        .comp(f.comp)
        .map_or(f.axis.dir, |c| c.inside_direction(f.axis.dir));
    record.kind = f.plan.bolt.kind.clone();
    record.washer = word(&f.plan.washer);
    if let Some(n) = &f.plan.nut {
        record.nut = Some(n.kind.clone());
        record.nut_washer = word(&f.plan.nut_washer);
    }
    record.clamped = tidy(f.plan.grip);
    Ok(())
}

/// Place and hold a list of connections; the assembly is written only when it all works.
fn put_in(
    session: &mut Session,
    doc: &str,
    asm: Assembly,
    scene: &Scene,
    work: Vec<(Found, Record)>,
) -> Result<(Built, Vec<(Found, Record)>), CommandError> {
    let base = base_dir(session, doc)?;
    let mut w = Work {
        session,
        doc,
        base,
        asm,
        files: HashMap::new(),
    };
    let mut placed = Vec::new();
    for (f, mut r) in work {
        write_down(&mut r, scene, &f)?;
        let parts = w.place(&f, &mut r)?;
        placed.push((f, r, parts));
    }
    // the bodies of the new parts, to hold them by; what the old constraints ask for waits
    let ours: HashSet<i64> = placed
        .iter()
        .flat_map(|(_, r, _)| r.parts.iter().map(|p| p.constraint))
        .collect();
    let mut loose = w.asm.clone();
    loose.constraints.retain(|c| !ours.contains(&c.id));
    let tried = compute_asm(w.session, doc, loose)?;
    for (_, r, _) in &placed {
        for m in &r.parts {
            let bad = tried
                .rebuild
                .state(m.occurrence)
                .filter(|s| s.shape.is_none());
            if let Some(s) = bad {
                return Err(CommandError::new(
                    "no_body",
                    format!("A catalogue part has no body: {}", s.error),
                ));
            }
        }
    }
    for (f, r, parts) in &placed {
        w.hold(scene, &tried, f, r, parts)?;
    }
    let asm = w.asm;
    let done = compute_asm(session, doc, asm)?;
    if let Some((id, e)) = done
        .rebuild
        .constraint_errors
        .iter()
        .find(|(id, _)| ours.contains(id))
    {
        let name = done
            .assembly
            .constraint(*id)
            .map_or_else(String::new, |c| c.name.clone());
        return Err(CommandError::new(
            "constraint_does_not_fit",
            format!("The parts cannot be held in place: `{name}` {e}. Nothing was changed."),
        ));
    }
    store(session, doc, &done.assembly)?;
    Ok((done, placed.into_iter().map(|(f, r, _)| (f, r)).collect()))
}

fn connection_json(b: &Built, f: &Found, r: &Record, detail: bool) -> Value {
    let parts: Vec<Value> = r
        .parts
        .iter()
        .map(|m| {
            json!({"role": m.role, "component": b.assembly.occurrence(m.occurrence).map(|o| o.name.clone()),
                   "constraint": b.assembly.constraint(m.constraint).map(|c| c.name.clone())})
        })
        .collect();
    let mut v = json!({"id": r.id, "name": r.name, "title": f.plan.bolt.title(),
                       "size": f.plan.bolt.size, "length": f.plan.bolt.length,
                       "clamped": tidy(f.plan.grip), "parts": parts});
    if !f.warnings.is_empty() {
        v["warnings"] = json!(f.warnings);
    }
    if detail {
        v["proposal"] = found_json(f);
    }
    v
}

fn add(session: &mut Session, i: HoleInput) -> CommandResult {
    let a = ask(session, &i)?;
    let (doc, now) = (a.doc, a.now);
    // the ids of the records come from the assembly's own count, like those of its parts
    let mut numbered = now.assembly.clone();
    let mut names: HashSet<String> = a.records.iter().map(|r| r.name.clone()).collect();
    let mut work = Vec::new();
    let quantity = counted(&a.found);
    for f in a.found {
        let mut n = 1;
        while names.contains(&format!("Bolted:{n}")) {
            n += 1;
        }
        let name = format!("Bolted:{n}");
        names.insert(name.clone());
        let record = Record {
            id: numbered.new_id(),
            name,
            hole: Value::Null,
            head: [0.0; 3],
            kind: String::new(),
            washer: NONE.to_owned(),
            nut_washer: i.choice.nut_washer.clone().unwrap_or(NONE.to_owned()),
            nut: i.choice.nut.clone(),
            size: i.choice.size.clone(),
            length: i.choice.length,
            protrusion: i.choice.protrusion,
            engagement: i.choice.engagement,
            clamped: 0.0,
            parts: Vec::new(),
            extra: Map::new(),
        };
        work.push((f, record));
    }
    let (done, made) = put_in(session, &doc, numbered, &a.scene, work)?;
    let mut list = a.records;
    let said: Vec<Value> = made
        .iter()
        .map(|(f, r)| connection_json(&done, f, r, i.detail))
        .collect();
    let other = made.first().filter(|_| i.detail).map(|(f, _)| choices(f));
    list.extend(made.into_iter().map(|(_, r)| r));
    keep(session, &doc, &list, &a.strange)?;
    let mut told = json!({"connections": said, "parts": quantity, "skipped": a.skipped});
    if let Some(c) = other {
        told["choices"] = c;
    }
    let out = effect(&done, told);
    Ok(with_warnings(out, &said))
}

/// The warnings of the connections, each said once.
fn with_warnings(mut out: Output, said: &[Value]) -> Output {
    for w in said
        .iter()
        .filter_map(|v| v["warnings"].as_array())
        .flatten()
        .filter_map(Value::as_str)
    {
        if !out.warnings.iter().any(|x| x == w) {
            out = out.with_warning(w);
        }
    }
    out
}

// ------------------------------------------------------------------ looking after them

/// How a connection stands against the hole as it is now.
struct State {
    /// `ok`, or what is wrong.
    code: &'static str,
    says: String,
    /// The bolt there is, and what the hole asks for now.
    now: Option<Standard>,
    found: Option<Found>,
}

/// The hole of a record as it is now: its axis (as the record has the head) and a place in it.
fn anchored(b: &Built, scene: &Scene, r: &Record) -> Result<(Axis, i64, V3), CommandError> {
    let mut hole = Attachment::from_json(&r.hole);
    let gone = || {
        CommandError::new(
            "hole_gone",
            format!("The hole of `{}` is not there any more.", r.name),
        )
        .with_hint("Take the parts of the connection out (assembly.remove) and make a new one.")
    };
    let c = scene.comp(hole.occurrence).ok_or_else(gone)?;
    let o = b.assembly.occurrence(hole.occurrence).ok_or_else(gone)?;
    let shape = b
        .rebuild
        .state(o.id)
        .and_then(|s| s.shape.as_ref())
        .ok_or_else(gone)?;
    let frame = frame_for(&mut hole, shape)
        .filter(|f| f.axial())
        .ok_or_else(gone)?;
    let head = c.outside_direction(r.head);
    let dir = c.outside_direction(frame.direction);
    // the axis of the face, looking the way of the head
    let dir = if dot(dir, head) < 0.0 {
        dir.map(|x| -x)
    } else {
        dir
    };
    let axis = Axis {
        origin: o
            .placement
            .apply_point(crate::pattern::flipped(frame.origin, o.reflect())),
        dir,
    };
    if c.wall_face(&axis, 0.0).is_none() {
        return Err(gone());
    }
    Ok((axis, o.id, head))
}

/// The catalogue part a member is now.
fn standard_of(b: &Built, id: i64) -> Option<Standard> {
    let o = b.assembly.occurrence(id)?;
    let file = component_path(o, &b.base)?;
    cat::identify(&read_document(&file).ok()?.model)
}

/// Work a record out again, with `wish` in place of what it keeps when given. The length asked for
/// when it was made is let go when it no longer does.
fn again(
    b: &Built,
    ground: &Ground,
    r: &Record,
    wish: &Wish,
    flip: bool,
) -> Result<Found, CommandError> {
    let (axis, comp, head) = anchored(b, ground.scene, r)?;
    let own: HashSet<i64> = r.parts.iter().map(|p| p.occurrence).collect();
    let others = Ground {
        around: (ground.around.iter().copied())
            .filter(|o| !own.contains(&o.id))
            .collect(),
        ..*ground
    };
    let head = Head::Way(if flip { head.map(|c| -c) } else { head });
    work_out(&others, axis, comp, 0.0, head, wish)
}

fn state_of(b: &Built, ground: &Ground, r: &Record) -> State {
    let now = r.part("bolt").and_then(|m| standard_of(b, m.occurrence));
    // the length is judged against the shortest that does it
    let wish = Wish {
        length: None,
        ..r.wish()
    };
    let found = match again(b, ground, r, &wish, false) {
        Ok(f) => f,
        Err(e) => {
            return State {
                code: "broken",
                says: e.message.clone(),
                now,
                found: None,
            };
        }
    };
    let (code, says) = verdict(b, r, now.as_ref(), &found);
    State {
        code,
        says,
        now,
        found: Some(found),
    }
}

/// What is wrong with a connection, the worst first.
fn verdict(b: &Built, r: &Record, now: Option<&Standard>, f: &Found) -> (&'static str, String) {
    let Some(now) = now else {
        return (
            "incomplete",
            "Its bolt is not a part of the catalogue any more.".to_owned(),
        );
    };
    let parts = standing(f);
    for p in &parts {
        let there = r
            .part(p.role)
            .and_then(|m| b.assembly.occurrence(m.occurrence))
            .is_some_and(|o| !o.suppressed);
        if !there {
            return (
                "incomplete",
                format!("The {} is not there.", p.role.replace('_', " ")),
            );
        }
    }
    if now.size != f.plan.bolt.size {
        return (
            "wrong_size",
            format!(
                "The bolt is {} and the hole takes {}.",
                now.size, f.plan.bolt.size
            ),
        );
    }
    if let Some((code, says)) = bolt::misfit(&f.plan, now.length.unwrap_or(0.0))
        && !(code == "longer_than_needed" && r.length == now.length)
    {
        return (code, says);
    }
    for p in &parts {
        let Some(o) = r
            .part(p.role)
            .and_then(|m| b.assembly.occurrence(m.occurrence))
        else {
            continue;
        };
        let off = (0..3)
            .map(|k| (o.placement.position[k] - p.at[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let way = o.placement.apply_direction([0.0, 0.0, 1.0]);
        if off > MOVED || dot(way, p.way) < 0.999 {
            return (
                "moved",
                format!(
                    "`{}` stands {} mm from where it belongs.",
                    label_of(o),
                    mm(off)
                ),
            );
        }
    }
    ("ok", "Fits.".to_owned())
}

/// The connections of an assembly, looked at.
struct Looked {
    records: Vec<Record>,
    states: Vec<State>,
    scene: Scene,
    around: Vec<Obstacle>,
}

/// Every connection of the assembly with how it stands.
fn states(session: &mut Session, doc: &str, b: &Built) -> Result<Looked, CommandError> {
    let (list, _) = records(&session.entry(Some(doc))?.1.doc.model, &b.assembly);
    let in_use = members(&list);
    let theirs: HashSet<i64> = in_use.keys().copied().collect();
    let scene = scene(session, b, &theirs);
    let around = obstacles(b);
    let ground = Ground {
        scene: &scene,
        around: around.iter().collect(),
        in_use: &in_use,
    };
    let states = list.iter().map(|r| state_of(b, &ground, r)).collect();
    Ok(Looked {
        records: list,
        states,
        scene,
        around,
    })
}

fn state_json(b: &Built, r: &Record, s: &State) -> Value {
    let parts: Vec<Value> = r
        .parts
        .iter()
        .map(|m| {
            json!({"role": m.role,
                        "component": b.assembly.occurrence(m.occurrence).map(|o| o.name.clone())})
        })
        .collect();
    let mut v = json!({
        "id": r.id, "name": r.name, "state": s.code, "fits": s.code == "ok", "says": s.says,
        "title": s.now.as_ref().and_then(|n| cat::file_title(&n.kind, &n.size, n.length)),
        "size": s.now.as_ref().map(|n| n.size.clone()),
        "length": s.now.as_ref().and_then(|n| n.length),
        "clamped_when_made": r.clamped, "parts": parts,
        "choice": {"kind": r.kind, "size": r.size, "length": r.length, "washer": r.washer,
                   "nut_washer": r.nut_washer, "nut": r.nut, "protrusion": r.protrusion,
                   "engagement": r.engagement},
    });
    if let Some(f) = &s.found {
        v["clamped"] = json!(tidy(f.plan.grip));
        v["needed"] = json!(tidy(f.plan.needed));
        v["should_be"] = json!({"title": f.plan.bolt.title(), "size": f.plan.bolt.size,
                                "length": f.plan.bolt.length});
        if !f.warnings.is_empty() {
            v["warnings"] = json!(f.warnings);
        }
    }
    v
}

/// What `assembly.info` says of the connections: nothing for an assembly without any.
pub(crate) fn brief(session: &mut Session, doc: &str, b: &Built) -> Option<Vec<Value>> {
    if !session.entry(Some(doc)).ok()?.1.doc.model.contains_key(KEY) {
        return None;
    }
    let Looked {
        records: list,
        states,
        ..
    } = states(session, doc, b).ok()?;
    (!list.is_empty()).then(|| {
        list.iter()
            .zip(&states)
            .map(|(r, s)| {
                let v = state_json(b, r, s);
                json!({"id": v["id"], "name": v["name"], "state": v["state"], "says": v["says"],
                       "title": v["title"], "should_be": v["should_be"]["title"]})
            })
            .collect()
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
}

fn check(session: &mut Session, i: CheckInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let none = {
        let (_, e) = session.entry(Some(&doc))?;
        !e.doc.model.contains_key(KEY)
    };
    if none {
        // nothing to rebuild for
        return Ok(Output::new(
            json!({"doc": doc, "connections": [], "wrong": 0}),
        ));
    }
    let (_, b) = built(session, Some(&doc))?;
    let Looked {
        records: list,
        states,
        ..
    } = states(session, &doc, &b)?;
    let said: Vec<Value> = list
        .iter()
        .zip(&states)
        .map(|(r, s)| state_json(&b, r, s))
        .collect();
    let wrong = states.iter().filter(|s| s.code != "ok").count();
    let mut out = Output::new(json!({"doc": doc, "connections": said, "wrong": wrong}));
    for (r, s) in list.iter().zip(&states).filter(|(_, s)| s.code != "ok") {
        out = out.with_warning(format!("{}: {}", r.name, s.says));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// The connection, by id or name (`Bolted:1`). All that no longer fit when left out.
    connection: Option<Ref>,
    /// What to use instead (another kind, size, washer ...); what is left out stays as it is, and
    /// the length is worked out again.
    #[serde(default)]
    choice: Choice,
    /// Put the head at the other end.
    #[serde(default)]
    flip: bool,
    /// Also give each connection's full account, as assembly.bolt_propose does (`proposal`), and
    /// what can be chosen instead (`choices`).
    #[serde(default)]
    detail: bool,
}

fn update(session: &mut Session, i: UpdateInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let (_, b) = built(session, Some(&doc))?;
    let (_, strange) = records(&session.entry(Some(&doc))?.1.doc.model, &b.assembly);
    let Looked {
        records: mut list,
        states,
        scene,
        around,
    } = states(session, &doc, &b)?;
    if list.is_empty() {
        return Err(
            CommandError::new("no_connections", "The assembly has no bolted connections.")
                .with_hint("Make one with assembly.bolt_add."),
        );
    }
    let changing = i.choice.says_something() || i.flip;
    let which: Vec<usize> = match &i.connection {
        Some(c) => {
            let at = list
                .iter()
                .position(|r| match c {
                    Ref::Id(id) => r.id == *id,
                    Ref::Name(n) => &r.name == n,
                })
                .ok_or_else(|| {
                    let names: Vec<String> = list.iter().map(|r| r.name.clone()).collect();
                    CommandError::new(
                        "unknown_connection",
                        format!("There is no bolted connection `{c}`."),
                    )
                    .with_hint(format!("The connections are: {}.", names.join(", ")))
                })?;
            vec![at]
        }
        None => (0..list.len())
            .filter(|k| changing || states[*k].code != "ok")
            .collect(),
    };
    let in_use = members(&list);
    let ground = Ground {
        scene: &scene,
        around: around.iter().collect(),
        in_use: &in_use,
    };
    let mut work = Vec::new();
    let mut before = Vec::new();
    let mut failed = Vec::new();
    for k in &which {
        let r = &list[*k];
        let c = &i.choice;
        let kept = r.wish();
        // another size or kind has other lengths, so a length asked for goes with the old one
        let same_bolt = c.kind.is_none() && c.size.is_none();
        let mut wish = Wish {
            kind: c.kind.clone().or(kept.kind),
            size: c.size.clone().or(kept.size),
            length: c.length.or(kept.length.filter(|_| same_bolt)),
            washer: c.washer.clone().or(kept.washer),
            nut_washer: c.nut_washer.clone().or(kept.nut_washer),
            nut: c.nut.clone().or(kept.nut),
            protrusion: c.protrusion.or(kept.protrusion),
            engagement: c.engagement.or(kept.engagement),
        };
        let mut got = again(&b, &ground, r, &wish, i.flip);
        if c.length.is_none()
            && got
                .as_ref()
                .is_err_and(|e| e.code == "too_short" || e.code == "too_long")
        {
            wish.length = None;
            got = again(&b, &ground, r, &wish, i.flip);
        }
        match got {
            Ok(f) => {
                let mut r = r.clone();
                r.size = wish.size.clone();
                r.length = wish.length;
                r.protrusion = wish.protrusion;
                r.engagement = wish.engagement;
                r.nut = wish.nut.clone();
                if let Some(w) = &wish.nut_washer {
                    r.nut_washer = w.clone();
                }
                before.push(
                    states[*k]
                        .now
                        .as_ref()
                        .and_then(|n| cat::file_title(&n.kind, &n.size, n.length)),
                );
                work.push((f, r));
            }
            Err(e) if i.connection.is_none() => {
                failed.push(json!({"name": r.name, "code": e.code, "why": e.message}));
            }
            Err(e) => return Err(e),
        }
    }
    if work.is_empty() {
        if let Some(f) = failed.first() {
            return Err(CommandError::new(
                "nothing_updated",
                format!(
                    "No connection could be put right. {}: {}",
                    f["name"].as_str().unwrap_or(""),
                    f["why"].as_str().unwrap_or("")
                ),
            ));
        }
        return Ok(effect(
            &b,
            json!({"updated": [], "failed": [], "note": "Every connection fits."}),
        ));
    }
    let (done, made) = put_in(session, &doc, b.assembly.clone(), &scene, work)?;
    let other = made.first().filter(|_| i.detail).map(|(f, _)| choices(f));
    let mut said = Vec::new();
    for ((f, r), was) in made.into_iter().zip(before) {
        let mut v = connection_json(&done, &f, &r, i.detail);
        v["was"] = json!(was);
        said.push(v);
        if let Some(x) = list.iter_mut().find(|x| x.id == r.id) {
            *x = r;
        }
    }
    keep(session, &doc, &list, &strange)?;
    let mut told = json!({"updated": said, "failed": failed});
    if let Some(c) = other {
        told["choices"] = c;
    }
    let mut out = effect(&done, told);
    for f in &failed {
        out = out.with_warning(format!(
            "{} was left as it is: {}",
            f["name"].as_str().unwrap_or(""),
            f["why"].as_str().unwrap_or("")
        ));
    }
    Ok(with_warnings(out, &said))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.bolt_propose", CommandKind::Read,
        "Work out the bolted connection for one or more holes without changing anything: the coaxial holes through the components that lie on each other (`stack`), what is clamped, the bolt, washers and nut (or a bolt into a threaded hole) with the size whose ISO 273 clearance hole it is, and the shortest standard length that leaves `protrusion` pitches of thread out of the nut (or holds `engagement` diameters in the thread). `numbers` lists every measure used with its source and how far it is checked (`verified`); `choices` the sizes, kinds and lengths that can be asked for instead. Refused with the reason when no size fits, the holes are not on one axis, a seat is not flat or something is in the way. Threads cut as geometry are not read as threads. Example: {\"holes\": [{\"occurrence\": \"plate:1\", \"face\": {\"near\": [23, 20, 5]}}], \"alike\": true}",
        propose);
    r.add(MODULE, "assembly.bolt_add", CommandKind::Write,
        "Put the bolted connection of assembly.bolt_propose (same input) in the assembly, for every hole given, in one undo step: the parts are made by the catalogue and saved beside the assembly (a file that is there already is used again), placed, and held by insert constraints. The assembly remembers each connection (`Bolted:1`), so assembly.bolt_check can tell when it no longer fits. The parts list counts the parts like any others. All or nothing, but holes found by `alike` that cannot take a bolt are left out and named in `skipped`. Example: {\"holes\": [{\"occurrence\": \"plate:1\", \"face\": {\"near\": [23, 20, 5]}}], \"choice\": {\"size\": \"M6\"}}",
        add);
    r.mark_writes_files("assembly.bolt_add");
    r.add(MODULE, "assembly.bolt_check", CommandKind::Read,
        "Measure the holes of the bolted connections again and say how each stands: `state` is `ok`, `too_short`, `too_long` (it would pass the end of the thread), `longer_than_needed`, `wrong_size`, `moved`, `incomplete` or `broken` (the hole is gone, the holes are off axis, something is in the way), with the bolt there is (`title`) and the one it should be (`should_be`). Run it after a part has changed thickness; assembly.info names the states too. Example: {}",
        check);
    r.add(MODULE, "assembly.bolt_update", CommandKind::Write,
        "Put bolted connections right after the parts changed: the hole is measured again, and the bolt (and washers and nut) changed to the size and length it takes now, on the same constraints and with the same component ids, in one undo step. All connections that no longer fit when `connection` is left out. Give `choice` or `flip` to change a connection: another kind, size, washer, nut, or the head at the other end. Example: {\"connection\": \"Bolted:1\", \"choice\": {\"washer\": \"none\"}}",
        update);
    r.mark_writes_files("assembly.bolt_update");
}

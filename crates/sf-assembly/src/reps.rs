//! Representations of an assembly: named design views (which components are shown, and in what
//! colour), position representations (named sets of constraint and joint values: a lid `Open` and
//! `Closed`), and levels of detail (each component drawn in full, simplified or as its box).
//!
//! They are kept in the assembly's file under `representations`, beside what the assembly is; the
//! one of each kind that is active is applied to the occurrences (visibility, colour, the values
//! the constraints and joints are driven to) or, for a level of detail, to what is drawn. `Master`
//! is the assembly as it is edited: activating it shows every component in its own colour, puts
//! back the values the constraints and joints had before a position was activated, and draws
//! everything in full. The parts list does not change with any of them.

use std::collections::HashMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::Shape;

use crate::commands::{
    Ref, assembly_id, effect, find_constraint, find_occurrence, invalid, load, settle, store,
};
use crate::model::Assembly;

const MODULE: &str = "assembly";
/// The representation that is the assembly as it is edited.
pub const MASTER: &str = "Master";
/// The levels of detail a component can be drawn at.
pub const LEVELS: [&str; 3] = ["Full", "Simplified", "Box"];
/// The holes a simplified component has filled, when its level of detail says nothing: up to this
/// diameter (mm).
pub const SIMPLIFIED_HOLE_LIMIT: f64 = 10.0;

/// The three kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RepKind {
    /// Which components are shown, and in what colour.
    DesignView,
    /// The values the constraints (their offsets) and joints are driven to.
    Position,
    /// How much of each component is drawn: `Full`, `Simplified` (small holes filled) or `Box`.
    Lod,
}

impl RepKind {
    fn key(self) -> &'static str {
        match self {
            RepKind::DesignView => "views",
            RepKind::Position => "positions",
            RepKind::Lod => "lods",
        }
    }
    fn active_key(self) -> &'static str {
        match self {
            RepKind::DesignView => "view",
            RepKind::Position => "position",
            RepKind::Lod => "lod",
        }
    }
    fn words(self) -> &'static str {
        match self {
            RepKind::DesignView => "design view",
            RepKind::Position => "position representation",
            RepKind::Lod => "level of detail",
        }
    }
}

// ------------------------------------------------------------------ the store

fn reps(model: &Map<String, Value>) -> Map<String, Value> {
    model
        .get("representations")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn list(r: &Map<String, Value>, k: RepKind) -> Vec<Value> {
    r.get(k.key())
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn find<'a>(l: &'a mut [Value], name: &str) -> Option<&'a mut Value> {
    l.iter_mut().find(|v| v["name"].as_str() == Some(name))
}

/// The one of a kind that is active (`Master` when none is).
pub fn active(model: &Map<String, Value>, k: RepKind) -> String {
    reps(model)
        .get("active")
        .and_then(|a| a.get(k.active_key()))
        .and_then(Value::as_str)
        .unwrap_or(MASTER)
        .to_owned()
}

fn read_reps(session: &Session, doc: &str) -> Result<Map<String, Value>, CommandError> {
    Ok(reps(&session.entry(Some(doc))?.1.doc.model))
}

fn write_reps(session: &mut Session, doc: &str, r: Map<String, Value>) -> Result<(), CommandError> {
    let model = &mut session.document_mut(Some(doc))?.model;
    if r.values().all(|v| match v {
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.values().all(|x| x.is_null() || x == MASTER),
        _ => true,
    }) {
        model.remove("representations");
    } else {
        model.insert("representations".into(), Value::Object(r));
    }
    Ok(())
}

fn unknown(k: RepKind, name: &str, r: &Map<String, Value>) -> CommandError {
    let names: Vec<String> = list(r, k)
        .iter()
        .filter_map(|v| v["name"].as_str().map(str::to_owned))
        .collect();
    CommandError::new(
        "unknown_representation",
        format!("There is no {} `{name}`.", k.words()),
    )
    .with_hint(if names.is_empty() {
        format!(
            "Make one with assembly.representation_create; `{MASTER}` is the assembly as it is."
        )
    } else {
        format!("They are: {MASTER}, {}.", names.join(", "))
    })
}

// ------------------------------------------------------------------ applying them

/// A colour as `#rrggbb` (a name of the appearance library is turned into its colour).
fn colour_text(c: &str) -> Option<String> {
    let [r, g, b] = sf_core::materials::colour_of("Generic", c)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Show and colour the components as a design view says (all shown, in their own colours, for
/// `Master`).
fn apply_view(asm: &mut Assembly, view: Option<&Value>) {
    for o in &mut asm.occurrences {
        let entry = view.and_then(|v| v["components"].get(o.id.to_string()));
        o.visible = entry
            .and_then(|e| e.get("visible"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        match entry.and_then(|e| e.get("colour")).and_then(Value::as_str) {
            Some(c) => {
                o.extra.insert("colour".into(), json!(c));
            }
            None => {
                o.extra.remove("colour");
            }
        }
    }
}

/// What a position drives: constraint offsets by id, joint values by id.
fn current_values(asm: &Assembly) -> Value {
    let constraints: Map<String, Value> = asm
        .constraints
        .iter()
        .map(|c| (c.id.to_string(), json!(c.offset)))
        .collect();
    let joints: Map<String, Value> = asm
        .joints
        .iter()
        .map(|j| {
            (
                j.id.to_string(),
                json!({"value": j.value, "slide": j.slide}),
            )
        })
        .collect();
    json!({"constraints": constraints, "joints": joints})
}

/// Drive the constraints and joints to the values of a position (or of `values`, the master's).
fn apply_values(asm: &mut Assembly, values: &Value) -> Result<(), CommandError> {
    if let Some(cs) = values["constraints"].as_object() {
        for (id, v) in cs {
            if let Some(c) = asm.constraints.iter_mut().find(|c| c.id.to_string() == *id)
                && let Some(t) = v
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| v.as_f64().map(|x| x.to_string()))
            {
                c.offset = t;
            }
        }
    }
    if let Some(js) = values["joints"].as_object() {
        for (id, v) in js {
            let Some(at) = asm.joints.iter().position(|j| j.id.to_string() == *id) else {
                continue;
            };
            let turn = v.get("value").and_then(Value::as_f64);
            let slide = v.get("slide").and_then(Value::as_f64);
            crate::joint_commands::pose_joint(asm, at, turn, slide)?;
        }
    }
    Ok(())
}

/// The level of detail each component is drawn at in the active one (none listed: `Full`), and
/// the hole limit of a simplified one.
pub fn levels(model: &Map<String, Value>) -> (HashMap<i64, String>, f64) {
    let r = reps(model);
    let name = active(model, RepKind::Lod);
    let mut out = HashMap::new();
    let mut limit = SIMPLIFIED_HOLE_LIMIT;
    if name != MASTER
        && let Some(l) = list(&r, RepKind::Lod)
            .iter()
            .find(|v| v["name"].as_str() == Some(name.as_str()))
    {
        if let Some(h) = l["hole_limit"].as_f64() {
            limit = h;
        }
        if let Some(cs) = l["components"].as_object() {
            for (id, lvl) in cs {
                if let (Ok(id), Some(lvl)) = (id.parse::<i64>(), lvl.as_str()) {
                    out.insert(id, lvl.to_owned());
                }
            }
        }
    }
    (out, limit)
}

/// A body drawn as its box: the box of the body in its own coordinates, placed where it is.
pub fn box_of(shape: &Shape) -> Option<Shape> {
    let bb = shape.bounding_box().ok().flatten()?;
    let size = [0, 1, 2].map(|k| (bb.max[k] - bb.min[k]).max(1e-3));
    sf_kernel::box_shape(size[0], size[1], size[2], bb.min, false).ok()
}

/// A body simplified: its round holes up to `limit` across filled (the faces of each taken away
/// and the faces around grown to close it). The body as it is when no hole could be filled.
pub fn simplified(shape: &Shape, limit: f64) -> (Shape, usize) {
    let holes = crate::simplify::small_holes(shape, limit);
    crate::simplify::fill_holes(shape, &holes)
}

/// The file a component is built from, and the variant it is placed as.
pub(crate) type LodFile = (PathBuf, Option<String>);

/// What is drawn of a component at a level of detail, in its own coordinates. Kept per file and
/// level, so a camera move does not simplify again.
#[derive(Default)]
pub(crate) struct LodCache {
    /// By file and variant, level and limit.
    done: HashMap<(LodFile, String, u64), (std::time::SystemTime, Shape)>,
}

impl LodCache {
    pub(crate) fn shape_at(
        &mut self,
        file: Option<LodFile>,
        shape: &Shape,
        level: &str,
        limit: f64,
    ) -> Shape {
        let made = || match level {
            "Box" => box_of(shape).unwrap_or_else(|| shape.clone()),
            "Simplified" => simplified(shape, limit).0,
            _ => shape.clone(),
        };
        if level == "Full" {
            return shape.clone();
        }
        let Some(file) = file else {
            return made();
        };
        let stamp = std::fs::metadata(&file.0)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        let key = (file, level.to_owned(), limit.to_bits());
        if let Some((s, sh)) = self.done.get(&key)
            && *s == stamp
        {
            return sh.clone();
        }
        let sh = made();
        self.done.insert(key, (stamp, sh.clone()));
        sh
    }
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    doc: Option<String>,
    /// `design_view`, `position` or `lod`.
    kind: RepKind,
    /// Its name: `Inside`, `Open`, `Light`.
    name: String,
    /// Make it the active one at once. True when left out.
    activate: Option<bool>,
}

fn create(session: &mut Session, i: CreateInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let name = i.name.trim().to_owned();
    if name.is_empty() {
        return Err(invalid("A representation needs a name."));
    }
    if name.eq_ignore_ascii_case(MASTER) {
        return Err(invalid(format!(
            "`{MASTER}` is the assembly as it is edited; give the new one another name."
        )));
    }
    let mut r = read_reps(session, &doc)?;
    let mut l = list(&r, i.kind);
    if find(&mut l, &name).is_some() {
        return Err(CommandError::new(
            "name_taken",
            format!("There is a {} `{name}` already.", i.kind.words()),
        ));
    }
    let asm = load(session, &doc)?;
    let entry = match i.kind {
        // the components as they are shown now
        RepKind::DesignView => {
            let comps: Map<String, Value> = asm
                .occurrences
                .iter()
                .map(|o| {
                    let mut e = json!({"visible": o.visible});
                    if let Some(c) = o.extra.get("colour") {
                        e["colour"] = c.clone();
                    }
                    (o.id.to_string(), e)
                })
                .collect();
            json!({"name": name, "components": comps})
        }
        // nothing driven yet: as the assembly is, until set gives it values
        RepKind::Position => json!({"name": name, "constraints": {}, "joints": {}}),
        RepKind::Lod => json!({"name": name, "components": {}}),
    };
    l.push(entry);
    r.insert(i.kind.key().into(), Value::Array(l));
    write_reps(session, &doc, r)?;
    if i.activate.unwrap_or(true) {
        return activate_named(session, &doc, i.kind, &name, json!({"created": name}));
    }
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"created": name, "kind": i.kind})))
}

/// Make one active and apply it.
fn activate_named(
    session: &mut Session,
    doc: &str,
    k: RepKind,
    name: &str,
    extra: Value,
) -> CommandResult {
    let mut r = read_reps(session, doc)?;
    let mut l = list(&r, k);
    let entry = if name == MASTER {
        None
    } else {
        Some(
            find(&mut l, name)
                .cloned()
                .ok_or_else(|| unknown(k, name, &r))?,
        )
    };
    let mut asm = load(session, doc)?;
    let was = active(&session.entry(Some(doc))?.1.doc.model, k);
    match k {
        RepKind::DesignView => apply_view(&mut asm, entry.as_ref()),
        RepKind::Position => {
            // the values of the assembly as it is edited are kept while another is active
            if was == MASTER {
                r.insert("master".into(), current_values(&asm));
            } else if let Some(m) = r.get("master").cloned() {
                // from one position to another: back to the master's values first, so what the
                // first drove and the second does not is as the assembly has it
                apply_values(&mut asm, &m)?;
            }
            match &entry {
                Some(e) => apply_values(&mut asm, e)?,
                // the master's values were put back above
                None => {
                    r.remove("master");
                }
            }
        }
        RepKind::Lod => {}
    }
    r.insert(k.key().into(), Value::Array(l));
    let mut act = r
        .get("active")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    act.insert(k.active_key().into(), json!(name));
    r.insert("active".into(), Value::Object(act));
    store(session, doc, &asm)?;
    write_reps(session, doc, r)?;
    let b = settle(session, doc)?;
    let mut out = extra;
    out["active"] = json!(name);
    out["kind"] = json!(k);
    Ok(effect(&b, out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ActivateInput {
    doc: Option<String>,
    kind: RepKind,
    /// The one to make active; `Master` for the assembly as it is edited.
    name: String,
}

fn activate(session: &mut Session, i: ActivateInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let name = if i.name.eq_ignore_ascii_case(MASTER) {
        MASTER.to_owned()
    } else {
        i.name
    };
    activate_named(session, &doc, i.kind, &name, json!({}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    kind: RepKind,
    /// The representation to change (not `Master`).
    name: String,
    /// A design view or level of detail: the component, by id or name.
    component: Option<Ref>,
    /// A design view: whether the component is shown.
    visible: Option<bool>,
    /// A design view: the colour it is drawn in (`#rrggbb` or a name of the appearance library);
    /// an empty text for its own colour.
    colour: Option<String>,
    /// A level of detail: `Full`, `Simplified` or `Box`.
    level: Option<String>,
    /// A level of detail: the largest hole (diameter, mm) a simplified component has filled.
    hole_limit: Option<f64>,
    /// A position: the constraint whose value it drives, by id or name.
    constraint: Option<Ref>,
    /// A position: the joint whose value it drives, by name.
    joint: Option<String>,
    /// A position: the value (the constraint's offset as a number or expression; a joint's turn in
    /// degrees, or its slide in mm for a slider).
    value: Option<Value>,
}

fn set(session: &mut Session, i: SetInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    if i.name.eq_ignore_ascii_case(MASTER) {
        return Err(invalid(format!(
            "`{MASTER}` is the assembly itself: change it with the other commands, or make a representation to change."
        )));
    }
    let mut r = read_reps(session, &doc)?;
    let mut l = list(&r, i.kind);
    if find(&mut l, &i.name).is_none() {
        return Err(unknown(i.kind, &i.name, &r));
    }
    let asm = load(session, &doc)?;
    let e = find(&mut l, &i.name).ok_or_else(|| invalid("gone"))?;
    let changed: Value;
    match i.kind {
        RepKind::DesignView | RepKind::Lod => {
            if i.constraint.is_some() || i.joint.is_some() || i.value.is_some() {
                return Err(invalid(
                    "`constraint`, `joint` and `value` are for a position representation.",
                ));
            }
            // a level of detail's hole limit alone
            if i.kind == RepKind::Lod && i.component.is_none() && i.level.is_none() {
                let h = i
                    .hole_limit
                    .ok_or_else(|| invalid("Give `component` and `level`, or `hole_limit`."))?;
                if !h.is_finite() || h <= 0.0 {
                    return Err(invalid("`hole_limit` must be a diameter above 0 mm."));
                }
                e["hole_limit"] = json!(h);
                let name = i.name.clone();
                r.insert(i.kind.key().into(), Value::Array(l));
                write_reps(session, &doc, r)?;
                let b = settle(session, &doc)?;
                return Ok(effect(
                    &b,
                    json!({"name": name, "kind": i.kind, "changed": {"hole_limit": h}}),
                ));
            }
            let at = find_occurrence(
                &asm,
                i.component
                    .as_ref()
                    .ok_or_else(|| invalid("Give `component`: the one to change."))?,
            )?;
            let o = &asm.occurrences[at];
            if !e["components"].is_object() {
                e["components"] = json!({});
            }
            let slot = e["components"]
                .as_object_mut()
                .ok_or_else(|| invalid("bad"))?
                .entry(o.id.to_string())
                .or_insert_with(|| json!({}));
            if i.kind == RepKind::DesignView {
                if i.level.is_some() || i.hole_limit.is_some() {
                    return Err(invalid(
                        "`level` and `hole_limit` are for a level of detail.",
                    ));
                }
                if i.visible.is_none() && i.colour.is_none() {
                    return Err(invalid("Give `visible`, `colour` or both."));
                }
                if let Some(v) = i.visible {
                    slot["visible"] = json!(v);
                }
                if let Some(c) = &i.colour {
                    if c.trim().is_empty() {
                        if let Some(m) = slot.as_object_mut() {
                            m.remove("colour");
                        }
                    } else {
                        let hex = colour_text(c).ok_or_else(|| {
                            CommandError::new(
                                "unknown_colour",
                                format!("`{c}` is not a colour."),
                            )
                            .with_hint("Give #rrggbb, or a name of the appearance library (see part.appearance_list).")
                        })?;
                        slot["colour"] = json!(hex);
                    }
                }
                changed = json!({"component": o.name, "visible": slot.get("visible"), "colour": slot.get("colour")});
            } else {
                if i.visible.is_some() || i.colour.is_some() {
                    return Err(invalid("`visible` and `colour` are for a design view."));
                }
                if let Some(h) = i.hole_limit {
                    if !h.is_finite() || h <= 0.0 {
                        return Err(invalid("`hole_limit` must be a diameter above 0 mm."));
                    }
                    e["hole_limit"] = json!(h);
                }
                let level = i.level.as_deref().unwrap_or("");
                let Some(level) = LEVELS.iter().find(|l| l.eq_ignore_ascii_case(level)) else {
                    return Err(CommandError::new(
                        "unknown_level",
                        format!("`{level}` is not a level of detail."),
                    )
                    .with_hint("The levels are Full, Simplified and Box."));
                };
                e["components"][o.id.to_string()] = json!(level);
                changed = json!({"component": o.name, "level": level});
            }
        }
        RepKind::Position => {
            if i.component.is_some()
                || i.visible.is_some()
                || i.colour.is_some()
                || i.level.is_some()
            {
                return Err(invalid(
                    "A position representation holds constraint and joint values: give `constraint` or `joint`, and `value`.",
                ));
            }
            let v = i.value.clone().ok_or_else(|| {
                invalid("Give `value`: what the constraint or joint is driven to.")
            })?;
            match (&i.constraint, &i.joint) {
                (Some(c), None) => {
                    let at = find_constraint(&asm, c)?;
                    let c = &asm.constraints[at];
                    let text = match &v {
                        Value::Number(n) => n.to_string(),
                        Value::String(s) if !s.trim().is_empty() => s.trim().to_owned(),
                        _ => {
                            return Err(invalid(
                                "A constraint's value is a number or an expression.",
                            ));
                        }
                    };
                    let scope = crate::commands::session_scope(session, &doc)?;
                    if sf_core::expr::evaluate(&text, &scope).is_err() {
                        return Err(CommandError::new(
                            "bad_expression",
                            format!(
                                "`{text}` cannot be worked out with the assembly's parameters."
                            ),
                        ));
                    }
                    if !e["constraints"].is_object() {
                        e["constraints"] = json!({});
                    }
                    e["constraints"][c.id.to_string()] = json!(text);
                    changed = json!({"constraint": c.name, "value": text});
                }
                (None, Some(name)) => {
                    let Some(j) = asm.joints.iter().find(|j| &j.name == name) else {
                        let names: Vec<&str> = asm.joints.iter().map(|j| j.name.as_str()).collect();
                        return Err(CommandError::new(
                            "unknown_joint",
                            format!("There is no joint `{name}`."),
                        )
                        .with_hint(format!("The joints are: {}.", names.join(", "))));
                    };
                    let x = v
                        .as_f64()
                        .ok_or_else(|| invalid("A joint's value is a number."))?;
                    let slider = j.kind == crate::joint::SLIDER;
                    let range = if slider {
                        j.slide_limits.or(j.limits)
                    } else {
                        j.limits
                    };
                    if !x.is_finite()
                        || range.is_some_and(|[lo, hi]| x < lo - 1e-9 || x > hi + 1e-9)
                    {
                        return Err(CommandError::new(
                            "outside_limits",
                            format!("`{name}` cannot stand at {x}: its limits are {range:?}."),
                        ));
                    }
                    if !e["joints"].is_object() {
                        e["joints"] = json!({});
                    }
                    let key = j.id.to_string();
                    let mut slot = e["joints"].get(&key).cloned().unwrap_or_else(|| json!({}));
                    slot[if slider { "slide" } else { "value" }] = json!(x);
                    e["joints"][key] = slot;
                    changed = json!({"joint": name, "value": x});
                }
                _ => return Err(invalid("Give one of `constraint` and `joint`.")),
            }
        }
    }
    let name = i.name.clone();
    r.insert(i.kind.key().into(), Value::Array(l));
    let is_active = active(&session.entry(Some(&doc))?.1.doc.model, i.kind) == name;
    write_reps(session, &doc, r)?;
    if is_active {
        // the one in front changes in front: applied again
        let mut asm = load(session, &doc)?;
        let r = read_reps(session, &doc)?;
        let mut l = list(&r, i.kind);
        let e = find(&mut l, &name).cloned();
        match i.kind {
            RepKind::DesignView => apply_view(&mut asm, e.as_ref()),
            RepKind::Position => {
                if let Some(e) = &e {
                    apply_values(&mut asm, e)?;
                }
            }
            RepKind::Lod => {}
        }
        store(session, &doc, &asm)?;
    }
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"name": name, "kind": i.kind, "changed": changed, "active": is_active}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NameInput {
    doc: Option<String>,
    kind: RepKind,
    /// The representation.
    name: String,
}

fn delete(session: &mut Session, i: NameInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    if i.name.eq_ignore_ascii_case(MASTER) {
        return Err(invalid(format!("`{MASTER}` cannot be deleted.")));
    }
    let r = read_reps(session, &doc)?;
    if !list(&r, i.kind)
        .iter()
        .any(|v| v["name"].as_str() == Some(i.name.as_str()))
    {
        return Err(unknown(i.kind, &i.name, &r));
    }
    // the active one gives way to Master first, so what it applied is taken back
    if active(&session.entry(Some(&doc))?.1.doc.model, i.kind) == i.name {
        activate_named(session, &doc, i.kind, MASTER, json!({}))?;
    }
    let mut r = read_reps(session, &doc)?;
    let mut l = list(&r, i.kind);
    l.retain(|v| v["name"].as_str() != Some(i.name.as_str()));
    r.insert(i.kind.key().into(), Value::Array(l));
    write_reps(session, &doc, r)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"deleted": i.name, "kind": i.kind})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
}

/// Every representation, with what it holds in words a person reads, and the active ones.
pub fn listing(model: &Map<String, Value>, asm: &Assembly) -> Value {
    let r = reps(model);
    let occ = |id: &str| {
        asm.occurrences
            .iter()
            .find(|o| o.id.to_string() == id)
            .map_or_else(|| id.to_owned(), |o| o.name.clone())
    };
    let con = |id: &str| {
        asm.constraints
            .iter()
            .find(|c| c.id.to_string() == id)
            .map_or_else(|| id.to_owned(), |c| c.name.clone())
    };
    let joint = |id: &str| {
        asm.joints
            .iter()
            .find(|j| j.id.to_string() == id)
            .map_or_else(|| id.to_owned(), |j| j.name.clone())
    };
    let named = |m: &Value, f: &dyn Fn(&str) -> String| -> Value {
        Value::Object(
            m.as_object()
                .map(|o| o.iter().map(|(k, v)| (f(k), v.clone())).collect())
                .unwrap_or_default(),
        )
    };
    let views: Vec<Value> = list(&r, RepKind::DesignView)
        .iter()
        .map(|v| json!({"name": v["name"], "components": named(&v["components"], &occ)}))
        .collect();
    let positions: Vec<Value> = list(&r, RepKind::Position)
        .iter()
        .map(|v| {
            json!({"name": v["name"], "constraints": named(&v["constraints"], &con),
                   "joints": named(&v["joints"], &joint)})
        })
        .collect();
    let lods: Vec<Value> = list(&r, RepKind::Lod)
        .iter()
        .map(|v| {
            json!({"name": v["name"], "components": named(&v["components"], &occ),
                   "hole_limit": v.get("hole_limit").cloned().unwrap_or(json!(SIMPLIFIED_HOLE_LIMIT))})
        })
        .collect();
    json!({
        "design_views": views, "positions": positions, "lods": lods,
        "active": {"design_view": active(model, RepKind::DesignView),
                   "position": active(model, RepKind::Position),
                   "lod": active(model, RepKind::Lod)},
        "levels": LEVELS,
    })
}

fn list_cmd(session: &mut Session, i: ListInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let asm = load(session, &doc)?;
    let model = session.entry(Some(&doc))?.1.doc.model.clone();
    let mut v = listing(&model, &asm);
    v["doc"] = json!(doc);
    Ok(Output::new(v))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.representation_list", CommandKind::Read,
        "List the representations of an assembly: design views (which components are shown, and their colours), position representations (the values they drive constraints and joints to) and levels of detail (Full, Simplified or Box per component), by name, and the active one of each kind (`Master` is the assembly as it is edited).",
        list_cmd);
    r.add(MODULE, "assembly.representation_create", CommandKind::Write,
        "Make a representation of an assembly and (unless activate is false) make it active. A design view starts as the components are shown now; a position starts with the constraint and joint values as they are; a level of detail starts with every component in full. Change it with assembly.representation_set. Kept in the file. Example: {\"kind\": \"position\", \"name\": \"Open\"}",
        create);
    r.add(MODULE, "assembly.representation_set", CommandKind::Write,
        "Change one entry of a representation: a design view's `visible` or `colour` of a `component`; a level of detail's `level` (Full, Simplified, Box) of a `component`, or its `hole_limit`; a position's `value` of a `constraint` (its offset) or `joint` (degrees, or mm for a slider). When it is active the assembly follows at once. The parts list never changes. Example: {\"kind\": \"position\", \"name\": \"Open\", \"constraint\": \"Distance:1\", \"value\": 40}",
        set);
    r.add(MODULE, "assembly.representation_activate", CommandKind::Write,
        "Make a representation the active one of its kind and apply it: a design view shows and colours the components, a position drives the constraints and joints to its values (Master puts back the values they had before), a level of detail draws each component in full, simplified (small round holes filled) or as its box. Example: {\"kind\": \"design_view\", \"name\": \"Inside\"}",
        activate);
    r.add(
        MODULE,
        "assembly.representation_delete",
        CommandKind::Write,
        "Delete a representation. When it is the active one, Master is made active first.",
        delete,
    );
}

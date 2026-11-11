//! The exploded-view commands: `explode.*`. A view is data in the assembly's model (see
//! [`crate::explode`]); these commands edit it, and read it back as poses for a picture.
//! Nothing here changes where the components are assembled.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{Ref, assembly_id, built, invalid, load, placement_json};
use crate::explode::{
    AutoMode, Direction, Explosion, Explosions, Spin, Step, auto_steps, play, validate_step,
};
use crate::model::Assembly;
use crate::placement::{Placement, rotation_matrix};

const MODULE: &str = "explode";

fn explosions(session: &Session, doc: &str) -> Result<Explosions, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    Ok(Explosions::from_model(&entry.doc.model))
}

fn store(session: &mut Session, doc: &str, ex: &Explosions) -> Result<(), CommandError> {
    ex.write_into(&mut session.document_mut(Some(doc))?.model);
    Ok(())
}

fn find(ex: &Explosions, which: &Ref) -> Result<usize, CommandError> {
    ex.list
        .iter()
        .position(|e| match which {
            Ref::Id(i) => e.id == *i,
            Ref::Name(n) => &e.name == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = ex
                .list
                .iter()
                .map(|e| format!("{} ({})", e.id, e.name))
                .collect();
            let hint = if names.is_empty() {
                "This assembly has no exploded views; make one with explode.new.".to_owned()
            } else {
                format!("The exploded views are: {}.", names.join(", "))
            };
            CommandError::new(
                "unknown_explosion",
                format!("There is no exploded view `{which}`."),
            )
            .with_hint(hint)
        })
}

fn find_step(e: &Explosion, step: i64) -> Result<usize, CommandError> {
    e.steps.iter().position(|s| s.id == step).ok_or_else(|| {
        let ids: Vec<String> = e.sorted().iter().map(|s| s.id.to_string()).collect();
        CommandError::new(
            "unknown_step",
            format!("The view `{}` has no step {step}.", e.name),
        )
        .with_hint(format!("Its steps are: {}.", ids.join(", ")))
    })
}

fn step_json(s: &Step) -> Value {
    s.to_json()
}

fn explosion_json(e: &Explosion) -> Value {
    json!({
        "id": e.id, "name": e.name, "step_count": e.steps.len(),
        "steps": e.sorted().iter().map(|s| step_json(s)).collect::<Vec<_>>(),
    })
}

fn named_unique(ex: &Explosions, name: &str, except: Option<usize>) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(invalid("`name` must not be empty."));
    }
    if ex
        .list
        .iter()
        .enumerate()
        .any(|(k, e)| Some(k) != except && e.name == name)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("An exploded view is already called `{name}`."),
        ));
    }
    Ok(())
}

fn direction_of(v: &Value) -> Result<Direction, CommandError> {
    Direction::parse(v).map_err(invalid)
}

fn spin_of(v: &Value) -> Result<Spin, CommandError> {
    Spin::from_json(v).map_err(invalid)
}

fn checked(asm: &Assembly, step: &Step) -> Result<(), CommandError> {
    validate_step(asm, step).map_err(|m| {
        let code = if m.starts_with("There is no component") {
            "unknown_occurrence"
        } else {
            "invalid_input"
        };
        CommandError::new(code, m)
    })
}

// ------------------------------------------------------------------ editing

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// What the view is called. `Exploded view N` when left out.
    name: Option<String>,
}

fn new_view(session: &mut Session, i: NewInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let name = match i.name {
        Some(n) => n,
        None => {
            let mut k = ex.list.len() + 1;
            while ex
                .list
                .iter()
                .any(|e| e.name == format!("Exploded view {k}"))
            {
                k += 1;
            }
            format!("Exploded view {k}")
        }
    };
    named_unique(&ex, &name, None)?;
    let id = ex.new_id();
    ex.list.push(Explosion::new(id, &name));
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "explosion": id, "name": name}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddStepInput {
    doc: Option<String>,
    /// The exploded view, by id or name.
    explosion: Ref,
    /// The components to move, by name. Exactly these move, not what is mated to them.
    components: Vec<String>,
    /// Which way: three numbers (a vector in the assembly's coordinates, any length but not
    /// zero), a world axis (`x`, `-x`, `y`, `-y`, `z`, `-z`), `local:<component>:<axis>`
    /// (an axis of that component's own frame, such as `local:Bolt:1:-z`) or `auto`
    /// (away from the grounded components). `auto` when left out.
    direction: Option<Value>,
    /// How far, in millimetres; not negative.
    distance: f64,
    /// Draw a line from where the step starts to where it takes the component. False when left out.
    #[serde(default)]
    trail: bool,
    /// Turn while moving, e.g. {"axis": [0,0,1], "about_point": [x,y,z], "degrees": 720} for a
    /// screw coming out. `about_point` is the component's centre when left out.
    rotation: Option<Value>,
    /// Where it plays: steps play in increasing `order`. After the last step when left out.
    order: Option<f64>,
}

fn add_step(session: &mut Session, i: AddStepInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let asm = load(session, &doc)?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let direction = match &i.direction {
        Some(v) => direction_of(v)?,
        None => Direction::Auto,
    };
    let rotation = match &i.rotation {
        Some(Value::Null) | None => None,
        Some(v) => Some(spin_of(v)?),
    };
    if let Some(o) = i.order
        && !o.is_finite()
    {
        return Err(invalid("`order` must be a number."));
    }
    let e = &mut ex.list[at];
    let step = Step {
        id: e.new_step_id(),
        components: i.components,
        direction,
        distance: i.distance,
        order: i.order.unwrap_or_else(|| e.next_order()),
        trail: i.trail,
        rotation,
        extra: Default::default(),
    };
    checked(&asm, &step)?;
    let id = step.id;
    e.steps.push(step);
    let out = explosion_json(e);
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "step": id, "explosion": out}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateStepInput {
    doc: Option<String>,
    explosion: Ref,
    /// The step's id (from explode.list).
    step: i64,
    components: Option<Vec<String>>,
    /// As for explode.add_step.
    direction: Option<Value>,
    distance: Option<f64>,
    trail: Option<bool>,
    /// As for explode.add_step; replaces the step's rotation.
    rotation: Option<Value>,
    /// Take the step's rotation away.
    #[serde(default)]
    clear_rotation: bool,
    order: Option<f64>,
}

fn update_step(session: &mut Session, i: UpdateStepInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let asm = load(session, &doc)?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let k = find_step(&ex.list[at], i.step)?;
    let mut step = ex.list[at].steps[k].clone();
    if let Some(c) = i.components {
        step.components = c;
    }
    if let Some(v) = &i.direction {
        step.direction = direction_of(v)?;
    }
    if let Some(d) = i.distance {
        step.distance = d;
    }
    if let Some(t) = i.trail {
        step.trail = t;
    }
    if i.clear_rotation {
        step.rotation = None;
    }
    if let Some(v) = &i.rotation {
        step.rotation = if v.is_null() { None } else { Some(spin_of(v)?) };
    }
    if let Some(o) = i.order {
        if !o.is_finite() {
            return Err(invalid("`order` must be a number."));
        }
        step.order = o;
    }
    checked(&asm, &step)?;
    ex.list[at].steps[k] = step;
    let out = explosion_json(&ex.list[at]);
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "step": i.step, "explosion": out}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StepRef {
    doc: Option<String>,
    explosion: Ref,
    /// The step's id (from explode.list).
    step: i64,
}

fn remove_step(session: &mut Session, i: StepRef) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let k = find_step(&ex.list[at], i.step)?;
    ex.list[at].steps.remove(k);
    let out = explosion_json(&ex.list[at]);
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "removed_step": i.step, "explosion": out}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReorderInput {
    doc: Option<String>,
    explosion: Ref,
    /// The step's id (from explode.list).
    step: i64,
    /// Where it plays from now on, counting from 1 (1 is first).
    position: usize,
}

fn reorder_step(session: &mut Session, i: ReorderInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let e = &mut ex.list[at];
    find_step(e, i.step)?;
    let n = e.steps.len();
    if i.position < 1 || i.position > n {
        return Err(invalid(format!(
            "`position` must be between 1 and {n} (got {}).",
            i.position
        )));
    }
    let mut ids: Vec<i64> = e.sorted().iter().map(|s| s.id).collect();
    ids.retain(|id| *id != i.step);
    ids.insert(i.position - 1, i.step);
    for s in &mut e.steps {
        s.order = (ids.iter().position(|id| *id == s.id).unwrap_or(0) + 1) as f64;
    }
    let out = explosion_json(e);
    store(session, &doc, &ex)?;
    Ok(Output::new(json!({"doc": doc, "explosion": out})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ViewRef {
    doc: Option<String>,
    explosion: Ref,
}

fn remove_view(session: &mut Session, i: ViewRef) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let gone = ex.list.remove(at);
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "removed": gone.name, "id": gone.id}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameInput {
    doc: Option<String>,
    explosion: Ref,
    name: String,
}

fn rename_view(session: &mut Session, i: RenameInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    named_unique(&ex, &i.name, Some(at))?;
    ex.list[at].name = i.name.clone();
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "explosion": ex.list[at].id, "name": i.name}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AutoInput {
    doc: Option<String>,
    explosion: Ref,
    /// The gap between neighbours in millimetres: the component nearest the centre moves this
    /// far, the next twice as far, and so on. Half the assembly's largest side when left out.
    distance: Option<f64>,
    /// `radial` (along the vector from the centre to the component) or `axis` (along the
    /// nearest world axis). `radial` when left out.
    mode: Option<String>,
    /// Draw trails. False when left out.
    #[serde(default)]
    trail: bool,
}

fn auto(session: &mut Session, i: AutoInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let mode = match i.mode.as_deref().unwrap_or("radial") {
        "radial" => AutoMode::Radial,
        "axis" => AutoMode::Axis,
        other => {
            return Err(invalid(format!(
                "`mode` must be `radial` or `axis` (got `{other}`)."
            )));
        }
    };
    if let Some(d) = i.distance
        && (!d.is_finite() || d < 0.0)
    {
        return Err(invalid(format!(
            "`distance` must be a number that is not negative (got {d})."
        )));
    }
    let (_, b) = built(session, Some(&doc))?;
    let centres = b.centres();
    let distance = i
        .distance
        .unwrap_or_else(|| (b.largest_side() * 0.5).max(10.0));
    let mut steps = auto_steps(b.solved(), &centres, distance, mode, i.trail);
    if steps.is_empty() {
        return Err(CommandError::new(
            "nothing_to_explode",
            "There is no component to move: every component is grounded or suppressed.",
        )
        .with_hint("Place a free component, or un-ground one with assembly.ground."));
    }
    let e = &mut ex.list[at];
    e.steps.clear();
    for s in &mut steps {
        s.id = e.new_step_id();
    }
    e.steps = steps;
    let out = explosion_json(e);
    store(session, &doc, &ex)?;
    Ok(Output::new(
        json!({"doc": doc, "distance": distance, "explosion": out}),
    ))
}

// ------------------------------------------------------------------ reading

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
}

fn list(session: &mut Session, i: ListInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let ex = explosions(session, &doc)?;
    let views: Vec<Value> = ex.list.iter().map(explosion_json).collect();
    Ok(Output::new(json!({"doc": doc, "explosions": views})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PositionsInput {
    doc: Option<String>,
    explosion: Ref,
    /// How far through the view, from 0 (assembled) to 1 (fully exploded). 1 when left out.
    t: Option<f64>,
}

fn matrix_of(p: &Placement) -> Value {
    let r = rotation_matrix(p.rotation);
    json!([
        [r[0][0], r[0][1], r[0][2], p.position[0]],
        [r[1][0], r[1][1], r[1][2], p.position[1]],
        [r[2][0], r[2][1], r[2][2], p.position[2]],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

fn positions(session: &mut Session, i: PositionsInput) -> CommandResult {
    let t = i.t.unwrap_or(1.0);
    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
        return Err(invalid(format!(
            "`t` must be between 0 and 1 (got {t}); 0 is assembled and 1 is fully exploded."
        )));
    }
    let doc = assembly_id(session, i.doc.as_deref())?;
    let ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let (_, b) = built(session, Some(&doc))?;
    let centres = b.centres();
    let asm = b.solved();
    let e = &ex.list[at];
    let pb = play(asm, e, t, &centres);
    let components: Vec<Value> = pb
        .poses
        .iter()
        .zip(&asm.occurrences)
        .map(|((name, p), o)| {
            let mut v = json!({
                "name": name, "id": o.id, "visible": o.visible, "suppressed": o.suppressed,
                "position": p.position, "rotation": placement_json(p)["rotation"],
                "matrix": matrix_of(p), "assembled": placement_json(&o.placement),
                "moved": p.position != o.placement.position || p.rotation != o.placement.rotation,
            });
            if let Some(c) = centres.get(name) {
                v["centre"] = json!(c);
            }
            v
        })
        .collect();
    let trails: Vec<Value> = pb
        .trails
        .iter()
        .map(|tr| {
            json!({"component": tr.component, "step": tr.step, "start": tr.start,
                   "end": tr.end, "full_end": tr.full_end})
        })
        .collect();
    let steps: Vec<Value> = pb
        .steps
        .iter()
        .map(|s| {
            let step = e.steps.iter().find(|x| x.id == s.id);
            json!({"id": s.id, "order": s.order, "index": s.index, "progress": s.progress,
                   "active": s.progress > 0.0 && s.progress < 1.0,
                   "components": step.map(|x| x.components.clone()).unwrap_or_default()})
        })
        .collect();
    let mut out = Output::new(json!({
        "doc": doc, "explosion": e.id, "name": e.name, "t": t,
        "components": components, "trails": trails, "steps": steps,
    }));
    for w in pb.warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "explode.new", CommandKind::Write,
        "Make an empty exploded view (presentation) in the assembly. An assembly can have several. Add steps with explode.add_step or let explode.auto make them.",
        new_view);
    r.add(MODULE, "explode.add_step", CommandKind::Write,
        "Add a step to an exploded view: move the listed components along a direction (a vector, a world axis, a component's own axis, or auto) by a distance, optionally drawing a trail and spinning them (unscrewing). Steps play in order; the assembled state is not changed.",
        add_step);
    r.add(
        MODULE,
        "explode.update_step",
        CommandKind::Write,
        "Change a step: its components, direction, distance, trail, rotation or order.",
        update_step,
    );
    r.add(
        MODULE,
        "explode.remove_step",
        CommandKind::Write,
        "Take a step out of an exploded view.",
        remove_step,
    );
    r.add(
        MODULE,
        "explode.reorder_step",
        CommandKind::Write,
        "Move a step to a place in the playing order (1 is first).",
        reorder_step,
    );
    r.add(
        MODULE,
        "explode.remove",
        CommandKind::Write,
        "Delete an exploded view and its steps.",
        remove_view,
    );
    r.mark_destructive("explode.remove");
    r.add(
        MODULE,
        "explode.rename",
        CommandKind::Write,
        "Rename an exploded view.",
        rename_view,
    );
    r.add(MODULE, "explode.auto", CommandKind::Write,
        "Fill an exploded view with one step per free component, pushing each away from the centre of the grounded components (radially, or along the nearest world axis), nearest first, each further than the one before so parts do not collide. Replaces the view's steps.",
        auto);
    r.add(
        MODULE,
        "explode.list",
        CommandKind::Read,
        "List the exploded views of an assembly with their steps in playing order.",
        list,
    );
    r.add(MODULE, "explode.positions", CommandKind::Read,
        "Where every component stands in an exploded view at a parameter t from 0 (assembled) to 1 (fully exploded): a transform each (position, rotation and a 4 x 4 row-major matrix), the trail lines, and how far each step has got. Steps play one after another, so sweeping t animates it. The assembly itself is not changed.",
        positions);
}

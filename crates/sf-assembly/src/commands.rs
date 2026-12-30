//! The assembly's commands: make one, place parts in it, hold them to each other with
//! constraints, look at what came out. Like the part's commands they work on the JSON the
//! document keeps, and a command that changes the assembly rebuilds it and writes the new
//! placements back, so the file always says where things are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};
use sf_part::commands::{
    EdgeFilter, Expr, FaceFilter, PartShape, Pick, RenderInput, render_placed_in, resolve_edges,
    resolve_faces,
};

use crate::bom::rows_for;
use crate::frames::{compatible, describe, frame_from_shape, kind_label};
use crate::library::{Library, read_document, scope_of};
use crate::model::{Assembly, Attachment, ComponentRef, Constraint, Occurrence};
use crate::placement::{Placement, V3};
use crate::rebuild::{Rebuild, density_of, mass_g, placed_occurrence, rebuild};

const MODULE: &str = "assembly";

// ------------------------------------------------------------------ state

#[derive(Default)]
pub(crate) struct AssemblyCache {
    pub(crate) library: Library,
    /// The sculpt skins of the parts placed, and of the components.
    skins: crate::skins::SkinCache,
    done: HashMap<String, (u64, Rc<Built>)>,
    /// What is drawn of components at a level of detail other than in full.
    lod: crate::reps::LodCache,
    /// The simplified bodies kept for whole assemblies, by their text.
    wholes: HashMap<u64, Shape>,
}

/// The colour each part says it has, by its file and variant.
type FileColours = HashMap<(PathBuf, Option<String>), Option<[u8; 3]>>;

/// An assembly rebuilt: what the rebuild solved the placements to, and what it found.
pub(crate) struct Built {
    /// The files it was built from and the time stamps they had: when one has changed on
    /// disk, this answer is out of date though the document is not.
    files: Vec<(PathBuf, std::time::SystemTime)>,
    pub(crate) assembly: Assembly,
    pub(crate) rebuild: Rebuild,
    pub(crate) base: PathBuf,
    pub(crate) density: f64,
    /// The colour each placed part's file says it has, read once while this answer holds (the
    /// file is among `files`; reading it again parsed the whole part, sculpts and all, for every
    /// scene).
    /// A variant has its own material, and so its own colour.
    colours: std::cell::RefCell<FileColours>,
}

pub(crate) fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

pub(crate) fn assembly_id(session: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = session.entry(doc)?;
    if entry.doc.kind != DocKind::Assembly {
        return Err(CommandError::new(
            "not_an_assembly",
            format!("`{id}` is a {}, not an assembly.", entry.doc.kind.as_str()),
        )
        .with_hint("This command works on assembly documents; make one with assembly.new."));
    }
    Ok(id.to_owned())
}

/// The folder a component's relative path is relative to: where the assembly is saved,
/// else the project folder.
pub(crate) fn base_dir(session: &Session, doc: &str) -> Result<PathBuf, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    Ok(entry
        .path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| session.project_dir.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default()))
}

/// The assembly's parameters as numbers.
pub(crate) fn session_scope(
    session: &Session,
    doc: &str,
) -> Result<HashMap<String, f64>, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    Ok(scope_of(&entry.doc.model))
}

pub(crate) fn load(session: &Session, doc: &str) -> Result<Assembly, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    Ok(Assembly::from_model(&entry.doc.model))
}

pub(crate) fn store(session: &mut Session, doc: &str, asm: &Assembly) -> Result<(), CommandError> {
    asm.write_into(&mut session.document_mut(Some(doc))?.model);
    Ok(())
}

/// Rebuild the assembly as it stands, on a copy: the answer is what a rebuild makes of it.
fn compute(session: &mut Session, doc: &str) -> Result<Built, CommandError> {
    let asm = load(session, doc)?;
    compute_asm(session, doc, asm)
}

/// Rebuild an assembly that is not (yet) what the document holds: a copy being tried out.
/// The document is not touched.
pub(crate) fn compute_asm(
    session: &mut Session,
    doc: &str,
    mut asm: Assembly,
) -> Result<Built, CommandError> {
    sf_kernel::init();
    let base = base_dir(session, doc)?;
    let (scope, density) = {
        let (_, entry) = session.entry(Some(doc))?;
        (scope_of(&entry.doc.model), density_of(&entry.doc.model))
    };
    let mut library = std::mem::take(&mut session.ext::<AssemblyCache>().library);
    library.take_seen();
    let built = rebuild(&mut asm, &scope, &base, &mut library, 0);
    let files = library.take_seen();
    session.ext::<AssemblyCache>().library = library;
    Ok(Built {
        files,
        assembly: asm,
        rebuild: built,
        base,
        density,
        colours: Default::default(),
    })
}

/// The rebuild of an assembly, done once for each state it has been in.
pub(crate) fn built(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Rc<Built>), CommandError> {
    let id = assembly_id(session, doc)?;
    let generation = session.entry(Some(&id))?.1.generation;
    if let Some((g, b)) = session.ext::<AssemblyCache>().done.get(&id)
        && *g == generation
        && b.files.iter().all(|(path, stamp)| {
            std::fs::metadata(path)
                .and_then(|m| m.modified())
                .is_ok_and(|now| now == *stamp)
        })
    {
        return Ok((id, Rc::clone(b)));
    }
    let b = Rc::new(compute(session, &id)?);
    session
        .ext::<AssemblyCache>()
        .done
        .insert(id.clone(), (generation, Rc::clone(&b)));
    Ok((id, b))
}

impl Built {
    /// The assembly as solved.
    pub(crate) fn solved(&self) -> &Assembly {
        &self.assembly
    }

    /// The largest side of the whole assembled shape's box, 0 when there is none.
    pub(crate) fn largest_side(&self) -> f64 {
        self.rebuild
            .shape
            .as_ref()
            .and_then(|s| s.bounding_box().ok().flatten())
            .map_or(0.0, |bb| {
                (0..3).map(|k| bb.max[k] - bb.min[k]).fold(0.0, f64::max)
            })
    }

    /// The centre of each visible component's assembled box, by name (components with no
    /// body are left out).
    pub(crate) fn centres(&self) -> HashMap<String, V3> {
        let mut out = HashMap::new();
        for o in &self.assembly.occurrences {
            if let Some(s) = self.rebuild.state(o.id)
                && let Some(shape) = &s.shape
                && let Ok(moved) = placed_occurrence(shape, o)
                && let Ok(Some(bb)) = moved.bounding_box()
            {
                out.insert(
                    o.name.clone(),
                    [0, 1, 2].map(|i| (bb.min[i] + bb.max[i]) * 0.5),
                );
            }
        }
        out
    }
}

/// After a change: rebuild, and write the placements and what was found again back into
/// the document, so what it keeps is where things are.
pub(crate) fn settle(session: &mut Session, doc: &str) -> Result<Built, CommandError> {
    let b = compute(session, doc)?;
    store(session, doc, &b.assembly)?;
    Ok(b)
}

// ------------------------------------------------------------------ what is said

fn turn_of(rotation: V3) -> Value {
    let theta = rotation.iter().map(|c| c * c).sum::<f64>().sqrt();
    let axis = if theta < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        rotation.map(|c| c / theta)
    };
    json!({"axis": axis, "angle_deg": theta.to_degrees()})
}

pub(crate) fn placement_json(p: &Placement) -> Value {
    json!({"position": p.position, "rotation": turn_of(p.rotation)})
}

fn report_json(b: &Built) -> Value {
    let r = &b.rebuild.report;
    let mut v = json!({"ok": r.ok, "message": r.message(), "solver": r.solver, "dof": r.dof,
           "placed": r.placed, "missing": r.missing, "errors": r.errors});
    if !r.stale.is_empty() {
        // only when there is something to say, so a clean report reads as it always did
        v["stale"] = json!(r.stale);
    }
    v
}

fn occurrences_json(b: &Built) -> Vec<Value> {
    b.assembly
        .occurrences
        .iter()
        .map(|o| {
            let state = b.rebuild.state(o.id);
            let mut v = json!({
                "id": o.id, "name": o.name, "file": o.reference.path, "grounded": o.grounded,
                "suppressed": o.suppressed, "visible": o.visible, "placement": placement_json(&o.placement),
            });
            if o.mirrored() || o.reflect() != [false; 3] {
                v["reflect"] = json!(o.reflect());
                v["mirrored"] = json!(o.mirrored());
            }
            if let Some(p) = b.assembly.patterns.iter().find(|p| p.copies.contains(&o.id)) {
                v["pattern"] = json!(p.name);
            }
            if let Some(g) = &o.grounded_placement {
                v["grounded_at"] = placement_json(g);
            }
            if crate::drive_commands::in_contact_set(o) {
                v["contact_set"] = json!(true);
            }
            if let Some(variant) = crate::variants::variant_of(o) {
                v["variant"] = json!(variant);
            }
            if let Some(s) = state
                && !s.notes.is_empty()
            {
                v["variant_notes"] = json!(s.notes);
            }
            if crate::adaptive::adaptive(o) {
                v["adaptive"] = o.extra["adaptive"].clone();
            }
            if let Some(c) = o.extra.get("colour") {
                v["colour"] = c.clone();
            }
            // what a constraint can hold by name (`datum`), besides the origin all have
            if let Some(w) = state.and_then(|s| s.work.as_ref())
                && !w.is_empty()
            {
                v["work_geometry"] = w.to_json();
            }
            if let Some(s) = state {
                if !s.error.is_empty() {
                    v["error"] = json!(s.error);
                }
                if let Some(shape) = &s.shape
                    && let Ok(moved) = placed_occurrence(shape, o)
                    && let Ok(Some(bb)) = moved.bounding_box()
                {
                    v["bbox"] = json!({"min": bb.min, "max": bb.max});
                }
            }
            v
        })
        .collect()
}

fn constraint_json(b: &Built, c: &Constraint) -> Value {
    let side = |a: &Attachment| {
        let name = if crate::datum::on_assembly(a) {
            crate::datum::ASSEMBLY_NAME.to_owned()
        } else {
            b.assembly
                .occurrence(a.occurrence)
                .map_or_else(|| "?".to_owned(), |o| o.name.clone())
        };
        json!({"occurrence": a.occurrence, "name": name, "piece": a.kind,
               "frame": a.frame.label})
    };
    let mut v = json!({
        "id": c.id, "name": c.name, "kind": c.kind, "a": side(&c.a), "b": side(&c.b),
        "offset": c.offset, "flip": c.flip, "suppressed": c.suppressed,
        "does": describe(&c.kind, Some(&c.a.frame), Some(&c.b.frame)),
    });
    if let Some(e) = b.rebuild.constraint_errors.get(&c.id) {
        v["error"] = json!(e);
    }
    crate::kinds_cmd::more_json(c, &mut v);
    v["picks"] = picks_json(b, c);
    v
}

/// A constraint's pieces as `assembly.set_constraint` (and `assembly.constrain`) take them: the
/// component by name and the face or edge by its number on the part, so a window that changes the
/// constraint starts from what it holds now.
fn picks_json(b: &Built, c: &Constraint) -> Value {
    let pick = |a: &Attachment| -> Value {
        if let Some(datum) = crate::datum::name_of(a) {
            let who = if crate::datum::on_assembly(a) {
                json!(crate::datum::ASSEMBLY)
            } else {
                b.assembly
                    .occurrence(a.occurrence)
                    .map_or(Value::Null, |o| json!(o.name))
            };
            return json!({"occurrence": who, "datum": datum});
        }
        let Some(name) = b.assembly.occurrence(a.occurrence).map(|o| o.name.clone()) else {
            return Value::Null;
        };
        let Some(r) = &a.reference else {
            return Value::Null;
        };
        let piece = if a.kind == "edge" { "edge" } else { "face" };
        json!({"occurrence": name, piece: {"index": r.index}})
    };
    let mut v = json!({"a": pick(&c.a), "b": pick(&c.b), "offset": c.offset, "flip": c.flip});
    if let Some(m) = c.extra.get("mid") {
        v["mid"] = pick(&Attachment::from_json(m));
    }
    for (key, out) in [("min", "least"), ("max", "most")] {
        if let Some(x) = c.extra.get(key) {
            v[out] = x.clone();
        }
    }
    v
}

/// What a command that changed the assembly says: the report, where things are now, and
/// what is wrong with the constraints.
pub(crate) fn effect(b: &Built, extra: Value) -> Output {
    let mut out = extra;
    out["report"] = report_json(b);
    out["occurrences"] = Value::Array(occurrences_json(b));
    let bad: Vec<Value> = b
        .assembly
        .constraints
        .iter()
        .filter(|c| b.rebuild.constraint_errors.contains_key(&c.id))
        .map(|c| constraint_json(b, c))
        .collect();
    if !bad.is_empty() {
        out["constraint_problems"] = Value::Array(bad);
    }
    let mut o = Output::new(out);
    if !b.rebuild.report.ok {
        o = o.with_warning(format!(
            "The assembly has a problem: {}",
            b.rebuild.report.message()
        ));
    }
    for (id, e) in &b.rebuild.constraint_errors {
        let name = b
            .assembly
            .constraint(*id)
            .map_or_else(String::new, |c| c.name.clone());
        o = o.with_warning(format!("{name}: {e}"));
    }
    o
}

// ------------------------------------------------------------------ naming things

/// An occurrence or a constraint, by its id (a number) or its name.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Ref {
    Id(i64),
    Name(String),
}

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ref::Id(i) => write!(f, "{i}"),
            Ref::Name(n) => f.write_str(n),
        }
    }
}

pub(crate) fn find_occurrence(asm: &Assembly, which: &Ref) -> Result<usize, CommandError> {
    let found = asm.occurrences.iter().position(|o| match which {
        Ref::Id(i) => o.id == *i,
        Ref::Name(n) => &o.name == n,
    });
    found.ok_or_else(|| {
        let names: Vec<String> = asm
            .occurrences
            .iter()
            .map(|o| format!("{} ({})", o.id, o.name))
            .collect();
        CommandError::new(
            "unknown_occurrence",
            format!("There is no component `{which}`."),
        )
        .with_hint(format!("The components are: {}.", names.join(", ")))
    })
}

pub(crate) fn find_constraint(asm: &Assembly, which: &Ref) -> Result<usize, CommandError> {
    let found = asm.constraints.iter().position(|c| match which {
        Ref::Id(i) => c.id == *i,
        Ref::Name(n) => &c.name == n,
    });
    found.ok_or_else(|| {
        let names: Vec<String> = asm
            .constraints
            .iter()
            .map(|c| format!("{} ({})", c.id, c.name))
            .collect();
        CommandError::new(
            "unknown_constraint",
            format!("There is no constraint `{which}`."),
        )
        .with_hint(format!("The constraints are: {}.", names.join(", ")))
    })
}

/// A copy made by a pattern is placed by the pattern: what would move or hold it by hand is
/// refused, with the way to get what was meant.
pub(crate) fn refuse_copy(asm: &Assembly, id: i64, what: &str) -> Result<(), CommandError> {
    let Some(p) = asm.patterns.iter().find(|p| p.copies.contains(&id)) else {
        return Ok(());
    };
    let name = asm.occurrence(id).map_or("?", |o| o.name.as_str());
    let source = asm.occurrence(p.source).map_or("?", |o| o.name.as_str());
    Err(CommandError::new(
        "pattern_copy",
        format!(
            "`{name}` is a copy made by the pattern `{}` and cannot {what}.",
            p.name
        ),
    )
    .with_hint(format!(
        "Change its source `{source}`, or the pattern with assembly.update_pattern; assembly.remove_pattern gives the copies up."
    )))
}

/// An axis and an angle: a turn about an axis through the component's own origin.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// The direction of the axis, in the assembly's coordinates. It need not be a unit vector.
    pub axis: [f64; 3],
    /// How far to turn, in degrees, counter-clockwise looking against the axis.
    pub angle_deg: f64,
}

impl Turn {
    pub(crate) fn vector(&self) -> Result<V3, CommandError> {
        let n = self.axis.iter().map(|c| c * c).sum::<f64>().sqrt();
        if !n.is_finite() || n < 1e-12 || !self.angle_deg.is_finite() {
            return Err(invalid(
                "A turn needs an axis that is not zero, and an angle.",
            ));
        }
        let angle = self.angle_deg.to_radians();
        Ok(self.axis.map(|c| c / n * angle))
    }
}

pub(crate) fn finite3(what: &str, v: [f64; 3]) -> Result<(), CommandError> {
    if v.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(invalid(format!("{what} must be three numbers.")))
    }
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {}

fn new_assembly(s: &mut Session, _: NewInput) -> CommandResult {
    let mut doc = Document::new(DocKind::Assembly);
    doc.model.insert("parameters".into(), json!([]));
    doc.model.insert("material".into(), json!("Generic"));
    doc.model.insert("density".into(), json!(1.0));
    Assembly::new().write_into(&mut doc.model);
    let id = s.add_document(doc, None);
    Ok(Output::new(json!({"doc": id, "kind": "assembly"})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlaceInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// The part (or assembly) to place: a file, relative to the project folder or absolute.
    path: String,
    /// The component's name. The file's name, numbered (`Bolt:1`, `Bolt:2`), when left out.
    name: Option<String>,
    /// Where to put its origin, in millimetres. The origin when left out.
    position: Option<[f64; 3]>,
    /// Turn it about its own origin.
    rotate: Option<Turn>,
    /// Hold it where it is. The first component placed is grounded, the others free, when left out.
    grounded: Option<bool>,
}

fn place(session: &mut Session, i: PlaceInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let target = session.resolve_path(&i.path, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give a part or assembly file, relative to the project folder or absolute."));
    }
    let kind = read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?
        .kind;
    if !matches!(kind, DocKind::Part | DocKind::Assembly) {
        return Err(CommandError::new(
            "not_placeable",
            format!(
                "{} is a {}, which has no body to place.",
                target.display(),
                kind.as_str()
            ),
        )
        .with_hint("Only parts and assemblies can be placed in an assembly."));
    }
    if let Some(p) = i.position {
        finite3("`position`", p)?;
    }
    let mut asm = load(session, &doc)?;
    let base = base_dir(session, &doc)?;
    let stem = target
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let file = target
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let name = match &i.name {
        Some(n) if asm.occurrences.iter().any(|o| &o.name == n) => {
            return Err(CommandError::new(
                "name_taken",
                format!("A component is already called `{n}`."),
            ));
        }
        Some(n) => n.clone(),
        None => asm.unique_name(&stem),
    };
    let rotation = match &i.rotate {
        Some(t) => t.vector()?,
        None => [0.0; 3],
    };
    let id = asm.new_id();
    let o = Occurrence {
        id,
        reference: ComponentRef {
            path: sf_io::paths::relative_path(&target, &base),
            name: file,
            label: stem,
            ..ComponentRef::default()
        },
        name: name.clone(),
        placement: Placement::new(i.position.unwrap_or([0.0; 3]), rotation),
        grounded_placement: None,
        grounded: i.grounded.unwrap_or(asm.occurrences.is_empty()),
        suppressed: false,
        visible: true,
        extra: Default::default(),
    };
    let mut o = o;
    if o.grounded {
        o.grounded_placement = Some(o.placement.clone());
    }
    let others = !asm.occurrences.is_empty();
    asm.occurrences.push(o);
    store(session, &doc, &asm)?;
    let mut b = settle(session, &doc)?;
    // no position given: the new component goes beside the others, not on top of them
    if i.position.is_none() && others {
        let parts = placed_parts(&b);
        let box_of = |s: &Shape| s.bounding_box().ok().flatten();
        let mine = parts.iter().find(|p| p.0 == id).and_then(|p| box_of(&p.2));
        let right_edge = parts
            .iter()
            .filter(|p| p.0 != id)
            .filter_map(|p| box_of(&p.2))
            .map(|bb| bb.max[0])
            .fold(f64::NEG_INFINITY, f64::max);
        if let Some(mine) = mine
            && right_edge.is_finite()
        {
            let dx = right_edge + free_gap(mine.max[0] - mine.min[0]) - mine.min[0];
            let mut asm = load(session, &doc)?;
            if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
                o.placement.position[0] += dx;
                if o.grounded {
                    o.grounded_placement = Some(o.placement.clone());
                }
            }
            store(session, &doc, &asm)?;
            b = settle(session, &doc)?;
        }
    }
    Ok(effect(&b, json!({"occurrence": id, "name": name})))
}

/// The space left between a component placed without a position and the ones already there:
/// a tenth of its width, at least 10 mm.
pub(crate) fn free_gap(width: f64) -> f64 {
    (width * 0.1).max(10.0)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveInput {
    doc: Option<String>,
    /// The component, by id or name.
    occurrence: Ref,
}

fn remove(session: &mut Session, i: RemoveInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    refuse_copy(&asm, asm.occurrences[at].id, "be removed on its own")?;
    // a source takes its pattern and the copies with it
    let source_of: Vec<i64> = asm
        .patterns
        .iter()
        .filter(|p| p.source == asm.occurrences[at].id)
        .flat_map(|p| p.copies.clone())
        .collect();
    asm.patterns.retain(|p| p.source != asm.occurrences[at].id);
    let gone = asm.occurrences.remove(at);
    asm.occurrences.retain(|o| !source_of.contains(&o.id));
    // and every constraint that mentioned it
    let before = asm.constraints.len();
    asm.constraints
        .retain(|c| !c.uses(gone.id) && !source_of.iter().any(|id| c.uses(*id)));
    let lost = before - asm.constraints.len();
    // a joint that lost a component goes with it, constraints and all
    let lost_joints: Vec<i64> = asm
        .joints
        .iter()
        .filter(|j| j.a == gone.id || j.b == gone.id)
        .flat_map(|j| j.constraints.clone())
        .collect();
    asm.constraints.retain(|c| !lost_joints.contains(&c.id));
    asm.joints.retain(|j| j.a != gone.id && j.b != gone.id);
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"removed": gone.name, "constraints_removed": lost}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GroundInput {
    doc: Option<String>,
    occurrence: Ref,
    /// True to hold it where it is, false to let the constraints move it.
    #[serde(default = "yes")]
    grounded: bool,
}

fn yes() -> bool {
    true
}

fn ground(session: &mut Session, i: GroundInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    refuse_copy(&asm, asm.occurrences[at].id, "be grounded")?;
    let o = &mut asm.occurrences[at];
    // grounding records where it was, the first time, so there is somewhere to return to
    if i.grounded && !o.grounded && o.grounded_placement.is_none() {
        o.grounded_placement = Some(o.placement.clone());
    } else if !i.grounded && o.grounded && o.grounded_placement.is_none() {
        o.grounded_placement = Some(Placement::default());
    }
    o.grounded = i.grounded;
    let name = o.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"occurrence": name, "grounded": i.grounded}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OccurrenceInput {
    doc: Option<String>,
    occurrence: Ref,
    /// A new name.
    name: Option<String>,
    /// True to leave it out of the assembly (and out of what holds the others), false to put it back.
    suppressed: Option<bool>,
    /// Whether it is drawn and counts in the whole shape.
    visible: Option<bool>,
}

fn set_occurrence(session: &mut Session, i: OccurrenceInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    if let Some(n) = &i.name {
        if n.trim().is_empty() {
            return Err(invalid("`name` must not be empty."));
        }
        if asm
            .occurrences
            .iter()
            .enumerate()
            .any(|(k, o)| k != at && &o.name == n)
        {
            return Err(CommandError::new(
                "name_taken",
                format!("Another component is already called `{n}`."),
            ));
        }
        asm.occurrences[at].name = n.clone();
    }
    if let Some(s) = i.suppressed {
        asm.occurrences[at].suppressed = s;
    }
    if let Some(v) = i.visible {
        asm.occurrences[at].visible = v;
    }
    let name = asm.occurrences[at].name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"occurrence": name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveInput {
    doc: Option<String>,
    occurrence: Ref,
    /// Where its origin goes, in millimetres. Left as it is when left out.
    position: Option<[f64; 3]>,
    /// How it is turned, about its own origin: this turn from its drawn orientation. Left as it
    /// is when left out.
    rotate: Option<Turn>,
}

fn move_occurrence(session: &mut Session, i: MoveInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    if i.position.is_none() && i.rotate.is_none() {
        return Err(invalid("Give `position`, `rotate`, or both."));
    }
    refuse_copy(&asm, asm.occurrences[at].id, "be moved")?;
    let o = &mut asm.occurrences[at];
    if let Some(p) = i.position {
        finite3("`position`", p)?;
        o.placement.position = p;
    }
    if let Some(t) = &i.rotate {
        o.placement.rotation = t.vector()?;
    }
    // a grounded component is held where it was put last
    if o.grounded {
        o.grounded_placement = Some(o.placement.clone());
    }
    let name = o.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let note = if asm.occurrences[at].grounded {
        "grounded"
    } else {
        "a free component is moved back by its constraints"
    };
    Ok(effect(&b, json!({"occurrence": name, "note": note})))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// Faces turned towards each other, axes made collinear; `offset` is the distance between faces.
    Mate,
    /// Faces turned the same way and lying in one plane (`offset` apart).
    Flush,
    /// A fixed angle between two faces or axes; `offset` is the angle in degrees.
    Angle,
    /// A round face touching a flat or round one; `offset` is the clearance, `flip` puts it inside.
    Tangent,
    /// Axes collinear and the two circles a set distance apart (`offset`). Pick two circular edges
    /// (under a screw's head, at the mouth of a hole): the way round is read from the material, so
    /// that the head lies on the face with the shank in the hole; `flip` turns it over.
    Insert,
    /// Two directions (face normals, axes) parallel; an axis and a face: the axis runs along the face.
    Parallel,
    /// Two directions square to each other; an axis and a face: the axis stands square to the face.
    Perpendicular,
    /// A distance between two pieces (faces parallel, axes parallel, points, or mixed): `offset`,
    /// or anywhere between `least` and `most` when either is given; `flip` measures it the other way.
    Distance,
    /// The two pieces mirror images of each other in the flat face `mid` of a third component.
    Symmetric,
    /// A motion constraint between two axes: the second turns `offset` (the ratio) times as far as
    /// the first, the same way (`flip` for the other way), counted from where they stand now.
    Gear,
    /// A motion constraint: turning the axis of the first slides the second along its straight
    /// edge by `offset` millimetres per turn (`flip` for the other way), from where they stand now.
    Rack,
    /// A point of the second (a vertex, a circle's centre, an axis) held on an edge of the first
    /// (`a` must be an edge: a line, an arc or any curve), at `offset` along it: 0 its start, 1 its
    /// end. Drive the offset from 0 to 1 with assembly.drive to carry it along.
    Path,
    /// A planar cam: `a` is the cam's profile (an edge in a plane square to the axis it turns
    /// about), `b` the follower (a roller's centre circle, a tip or an axis); the follower is held
    /// `offset` (the roller's radius, 0 for a knife edge) from the profile in the cam's plane.
    Cam,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Mate => "mate",
            Kind::Flush => "flush",
            Kind::Angle => "angle",
            Kind::Tangent => "tangent",
            Kind::Insert => "insert",
            Kind::Parallel => "parallel",
            Kind::Perpendicular => "perpendicular",
            Kind::Distance => "distance",
            Kind::Symmetric => "symmetric",
            Kind::Gear => "gear",
            Kind::Rack => "rack",
            Kind::Path => "path",
            Kind::Cam => "cam",
        }
    }
}

pub(crate) type PickFace = Pick<FaceFilter>;
pub(crate) type PickEdge = Pick<EdgeFilter>;

/// One side of a constraint: a face or an edge of a component, picked the way model.pick
/// picks, on that component's own model; or a plane, axis or point of the component or of the
/// assembly, by name (`datum`).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Side {
    /// The component, by id or name. 0, or left out, with `datum`: the assembly itself.
    #[serde(default = "the_assembly")]
    pub(crate) occurrence: Ref,
    /// A face of it: by number (`{"index": 3}`), by a point near it (`{"near": [x, y, z]}`, in
    /// the part's own coordinates) or by a description (`{"where": {...}}`, as in model.faces).
    pub(crate) face: Option<Pick<FaceFilter>>,
    /// Or an edge of it, picked the same way.
    pub(crate) edge: Option<Pick<EdgeFilter>>,
    /// Or what is not on its body: an origin plane (`XY`, `XZ`, `YZ`), an origin axis (`X`, `Y`,
    /// `Z`), its `origin` point, or a work plane, work axis or work point of the part by its name
    /// (listed as `work_geometry` in assembly.info; a coordinate system `C` gives the planes
    /// `C XY`, `C XZ`, `C YZ`, the axes `C X`, `C Y`, `C Z` and the point `C origin`). The assembly
    /// itself has the origin ones.
    #[serde(default)]
    pub(crate) datum: Option<String>,
}

fn the_assembly() -> Ref {
    Ref::Id(crate::datum::ASSEMBLY)
}

fn one(found: Vec<usize>, what: &str) -> Result<usize, CommandError> {
    match found.as_slice() {
        [only] => Ok(*only),
        many => Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} {what}s; one is needed.",
                many.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from the part's model.faces.")),
    }
}

/// What a constraint attaches to on one component: its frame, and how to find it again.
pub(crate) fn attach(asm: &Assembly, b: &Built, side: &Side) -> Result<Attachment, CommandError> {
    if let Some(name) = &side.datum {
        if side.face.is_some() || side.edge.is_some() {
            return Err(invalid(
                "Each side needs exactly one of `face`, `edge` and `datum`.",
            ));
        }
        let o = if side.occurrence == the_assembly() {
            None
        } else {
            Some(&asm.occurrences[find_occurrence(asm, &side.occurrence)?])
        };
        return crate::datum::attach(asm, b, o, name);
    }
    if side.occurrence == the_assembly() {
        return Err(invalid(
            "The assembly has no faces of its own: give `datum` (XY, XZ, YZ, X, Y, Z or origin), or name a component.",
        ));
    }
    let at = find_occurrence(asm, &side.occurrence)?;
    let o = &asm.occurrences[at];
    refuse_copy(asm, o.id, "be held by a constraint")?;
    let Some(shape) = b.rebuild.state(o.id).and_then(|s| s.shape.clone()) else {
        return Err(CommandError::new(
            "no_body",
            format!(
                "`{}` has no body: {}",
                o.name,
                b.rebuild.state(o.id).map_or("", |s| s.error.as_str())
            ),
        ));
    };
    let (kind, sub, index) = match (&side.face, &side.edge) {
        (Some(pick), None) => {
            let part = PartShape::from_shape(shape.clone())?;
            let n = one(resolve_faces(&part, std::slice::from_ref(pick))?, "face")?;
            ("face", part.face_pool[n].clone(), n)
        }
        (None, Some(pick)) => {
            let part = PartShape::from_shape(shape.clone())?;
            let n = one(resolve_edges(&part, std::slice::from_ref(pick))?, "edge")?;
            ("edge", part.edge_pool[n].clone(), n)
        }
        _ => {
            return Err(invalid(
                "Each side needs exactly one of `face`, `edge` and `datum`.",
            ));
        }
    };
    let Some(frame) = frame_from_shape(&sub) else {
        return Err(CommandError::new(
            "no_frame",
            "That piece cannot be held to anything: only flat, cylindrical and conical faces, and straight and circular edges can.",
        )
        .with_hint("Pick a flat face (type `plane`), a round one, or a line or circle edge; see model.faces and model.edges."));
    };
    let reference = ShapeRef::capture(
        &sub,
        if kind == "edge" {
            RefKind::Edge
        } else {
            RefKind::Face
        },
        index,
        None,
    )
    .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
    Ok(Attachment {
        occurrence: o.id,
        kind: kind.to_owned(),
        reference: Some(reference),
        frame,
        extra: Default::default(),
    })
}

/// The edge a path or a cam follows: any edge of a component, held as a curve.
pub(crate) fn attach_curve(
    asm: &Assembly,
    b: &Built,
    side: &Side,
) -> Result<Attachment, CommandError> {
    let at = find_occurrence(asm, &side.occurrence)?;
    let o = &asm.occurrences[at];
    refuse_copy(asm, o.id, "be held by a constraint")?;
    let Some(pick) = &side.edge else {
        return Err(invalid(
            "A path or a cam follows an edge: give `edge` for the first side (a line, an arc, a circle or any curve).",
        ));
    };
    if side.face.is_some() {
        return Err(invalid(
            "Give `edge` only for the first side of a path or a cam.",
        ));
    }
    let Some(shape) = b.rebuild.state(o.id).and_then(|s| s.shape.clone()) else {
        return Err(CommandError::new(
            "no_body",
            format!("`{}` has no body.", o.name),
        ));
    };
    let part = PartShape::from_shape(shape)?;
    let n = one(resolve_edges(&part, std::slice::from_ref(pick))?, "edge")?;
    let sub = part.edge_pool[n].clone();
    let frame = crate::path_cam::curve_frame(&sub).ok_or_else(|| {
        CommandError::new(
            "no_frame",
            "That edge cannot be followed: it has no length.",
        )
    })?;
    let reference = ShapeRef::capture(&sub, RefKind::Edge, n, None)
        .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
    Ok(Attachment {
        occurrence: o.id,
        kind: "edge".to_owned(),
        reference: Some(reference),
        frame,
        extra: Default::default(),
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConstrainInput {
    doc: Option<String>,
    kind: Kind,
    /// What the first component holds on to. This one stays where it is (when it is grounded).
    a: Side,
    /// What the second holds on to: this is the one that moves.
    b: Side,
    /// A distance in millimetres, or an angle in degrees for `angle`; a number or an expression.
    #[serde(default = "zero")]
    offset: Expr,
    /// The other of the two ways the constraint can be satisfied (see `kind`).
    #[serde(default)]
    flip: bool,
    /// A name. `Mate:1`, `Flush:2` … when left out.
    name: Option<String>,
    /// Symmetric only: the flat face of a (third) component the two pieces are mirrored in.
    mid: Option<Side>,
    /// Distance only: the least distance allowed (mm). With `most`, a range instead of `offset`.
    least: Option<f64>,
    /// Distance only: the most distance allowed (mm).
    most: Option<f64>,
}

fn zero() -> Expr {
    Expr::of("0")
}

/// Whether two sides are one and the same piece of one component.
fn itself(a: &Attachment, b: &Attachment) -> bool {
    a.occurrence == b.occurrence
        && a.reference == b.reference
        && crate::datum::name_of(a) == crate::datum::name_of(b)
}

fn constrain(session: &mut Session, i: ConstrainInput) -> CommandResult {
    let (doc, now) = built(session, i.doc.as_deref())?;
    let mut asm = now.assembly.clone();
    let a = if crate::path_cam::follows(i.kind.as_str()) {
        attach_curve(&asm, &now, &i.a)?
    } else {
        attach(&asm, &now, &i.a)?
    };
    let b = attach(&asm, &now, &i.b)?;
    if itself(&a, &b) {
        return Err(invalid("A piece cannot be held to itself."));
    }
    if a.occurrence == b.occurrence && crate::datum::on_assembly(&a) {
        return Err(invalid(
            "Both sides are the assembly itself: one of them must be a component.",
        ));
    }
    let kind = i.kind.as_str();
    if !compatible(Some(&a.frame), Some(&b.frame), kind) {
        return Err(CommandError::new(
            "cannot_pair",
            describe(kind, Some(&a.frame), Some(&b.frame)),
        )
        .with_hint("Another kind may do: mate and flush take most pairs, insert two axes, tangent a round piece against a flat or round one."));
    }
    let id = asm.new_id();
    let same = asm.constraints.iter().filter(|c| c.kind == kind).count() + 1;
    let name = i
        .name
        .clone()
        .unwrap_or_else(|| format!("{}:{same}", kind_label(kind)));
    if asm.constraints.iter().any(|c| c.name == name) {
        return Err(CommandError::new(
            "name_taken",
            format!("A constraint is already called `{name}`."),
        ));
    }
    let does = describe(kind, Some(&a.frame), Some(&b.frame));
    let mut c = Constraint {
        id,
        kind: kind.to_owned(),
        name: name.clone(),
        a,
        b,
        offset: i.offset.0.clone(),
        flip: i.flip,
        suppressed: false,
        extra: Default::default(),
    };
    crate::kinds_cmd::complete(
        &asm,
        &now,
        &mut c,
        i.mid.as_ref(),
        i.least,
        i.most,
        &session_scope(session, &doc)?,
    )?;
    let decided = crate::seat::decide(&now, &mut c);
    asm.constraints.push(c);
    store(session, &doc, &asm)?;
    let after = settle(session, &doc)?;
    let out = effect(
        &after,
        json!({"constraint": id, "name": name, "does": does}),
    );
    Ok(if decided {
        out
    } else {
        out.with_warning(crate::seat::UNDECIDED)
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetConstraintInput {
    doc: Option<String>,
    /// The constraint, by id or name.
    constraint: Ref,
    kind: Option<Kind>,
    offset: Option<Expr>,
    flip: Option<bool>,
    /// True to leave it out, false to put it back.
    suppressed: Option<bool>,
    name: Option<String>,
    /// A piece picked again for the first side (it stays), as `assembly.constrain` takes it.
    a: Option<Side>,
    /// A piece picked again for the second side (it moves).
    b: Option<Side>,
    /// Symmetric only: the flat face to mirror in, picked again.
    mid: Option<Side>,
    /// Distance only: the least distance allowed (mm); `null` to take the limit away.
    #[serde(default, deserialize_with = "some_or_null")]
    least: Option<Option<f64>>,
    /// Distance only: the most distance allowed (mm); `null` to take the limit away.
    #[serde(default, deserialize_with = "some_or_null")]
    most: Option<Option<f64>>,
}

/// A field that may be left out (`None`), given as `null` (`Some(None)`) or given a value.
fn some_or_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
    Ok(Some(Option::<f64>::deserialize(d)?))
}

/// The pieces of a constraint picked again (`assembly.set_constraint` with `a`, `b` or `mid`):
/// each found on the component as it stands, the pair checked as `assembly.constrain` checks it.
fn repick(
    session: &mut Session,
    doc: &str,
    asm: &mut Assembly,
    at: usize,
    i: &SetConstraintInput,
) -> Result<(), CommandError> {
    if i.a.is_none() && i.b.is_none() && i.mid.is_none() {
        return Ok(());
    }
    let (_, now) = built(session, Some(doc))?;
    let kind = i.kind.as_ref().map_or_else(
        || asm.constraints[at].kind.clone(),
        |k| k.as_str().to_owned(),
    );
    let a = match &i.a {
        Some(side) if crate::path_cam::follows(&kind) => attach_curve(asm, &now, side)?,
        Some(side) => attach(asm, &now, side)?,
        None => asm.constraints[at].a.clone(),
    };
    let b = match &i.b {
        Some(side) => attach(asm, &now, side)?,
        None => asm.constraints[at].b.clone(),
    };
    if itself(&a, &b) {
        return Err(invalid("A piece cannot be held to itself."));
    }
    if a.occurrence == b.occurrence && crate::datum::on_assembly(&a) {
        return Err(invalid(
            "Both sides are the assembly itself: one of them must be a component.",
        ));
    }
    if !compatible(Some(&a.frame), Some(&b.frame), &kind) {
        return Err(CommandError::new(
            "cannot_pair",
            describe(&kind, Some(&a.frame), Some(&b.frame)),
        )
        .with_hint("Pick another piece, or change the kind of the constraint."));
    }
    if let Some(side) = &i.mid {
        if kind != crate::kinds_more::SYMMETRIC {
            return Err(invalid("`mid` is for symmetric constraints only."));
        }
        let m = attach(asm, &now, side)?;
        if m.frame.kind != crate::model::PLANE {
            return Err(CommandError::new(
                "cannot_pair",
                format!(
                    "Symmetric needs a flat face to mirror in; that is a {}.",
                    m.frame.label
                ),
            ));
        }
        asm.constraints[at].extra.insert("mid".into(), m.to_json());
    }
    let c = &mut asm.constraints[at];
    c.a = a;
    c.b = b;
    // what was found inside a flexible copy is found again for the new piece
    c.a.extra.remove("inner");
    c.b.extra.remove("inner");
    Ok(())
}

/// The limits of a distance constraint set or taken away.
fn limits(c: &mut Constraint, i: &SetConstraintInput) -> Result<(), CommandError> {
    if i.least.is_none() && i.most.is_none() {
        return Ok(());
    }
    if c.kind != crate::kinds_more::DISTANCE {
        return Err(invalid(
            "`least` and `most` are for distance constraints only.",
        ));
    }
    for (key, v) in [("min", i.least), ("max", i.most)] {
        match v {
            Some(Some(x)) if !x.is_finite() => {
                return Err(invalid("`least` and `most` must be numbers."));
            }
            Some(Some(x)) => {
                c.extra.insert(key.into(), json!(x));
            }
            Some(None) => {
                c.extra.remove(key);
            }
            None => {}
        }
    }
    if let (Some(lo), Some(hi)) = (
        c.extra.get("min").and_then(Value::as_f64),
        c.extra.get("max").and_then(Value::as_f64),
    ) && lo > hi
    {
        return Err(invalid(format!(
            "The least distance ({lo}) is more than the most ({hi})."
        )));
    }
    Ok(())
}

fn set_constraint(session: &mut Session, i: SetConstraintInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_constraint(&asm, &i.constraint)?;
    repick(session, &doc, &mut asm, at, &i)?;
    if let Some(k) = &i.kind {
        let c = &asm.constraints[at];
        if !compatible(Some(&c.a.frame), Some(&c.b.frame), k.as_str()) {
            return Err(CommandError::new(
                "cannot_pair",
                describe(k.as_str(), Some(&c.a.frame), Some(&c.b.frame)),
            ));
        }
    }
    if let Some(n) = &i.name
        && asm
            .constraints
            .iter()
            .enumerate()
            .any(|(k, c)| k != at && &c.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("Another constraint is already called `{n}`."),
        ));
    }
    let was_motion = crate::kinds_more::is_motion(&asm.constraints[at].kind);
    // an insert is turned by the material when it becomes one, and again when one decided so
    // before is given another piece; one from before this was done keeps the way it had
    let was_insert = asm.constraints[at].kind == crate::model::INSERT;
    let had_seats = asm.constraints[at].extra.contains_key(crate::seat::KEY);
    let c = &mut asm.constraints[at];
    if let Some(k) = &i.kind {
        c.kind = k.as_str().to_owned();
    }
    limits(c, &i)?;
    if crate::kinds_more::is_motion(&c.kind) && (!was_motion || !c.extra.contains_key("motion")) {
        // a constraint turned into a motion one starts counting from where things stand now
        let (_, now) = built(session, Some(&doc))?;
        crate::kinds_cmd::prime_on(&now, c)?;
    }
    let mut decided = true;
    let is_insert = c.kind == crate::model::INSERT;
    if is_insert != was_insert || (had_seats && (i.a.is_some() || i.b.is_some())) {
        let (_, now) = built(session, Some(&doc))?;
        decided = crate::seat::decide(&now, c);
    }
    if let Some(o) = &i.offset {
        c.offset = o.0.clone();
    }
    if let Some(f) = i.flip {
        c.flip = f;
    }
    if let Some(s) = i.suppressed {
        c.suppressed = s;
    }
    if let Some(n) = &i.name {
        c.name = n.clone();
    }
    let name = c.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let out = effect(&b, json!({"constraint": name}));
    Ok(if decided {
        out
    } else {
        out.with_warning(crate::seat::UNDECIDED)
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveConstraintInput {
    doc: Option<String>,
    constraint: Ref,
}

fn remove_constraint(session: &mut Session, i: RemoveConstraintInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_constraint(&asm, &i.constraint)?;
    let gone = asm.constraints.remove(at);
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"removed": gone.name})))
}

// ------------------------------------------------------------------ looking

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn info(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let constraints: Vec<Value> = b
        .assembly
        .constraints
        .iter()
        .map(|c| constraint_json(&b, c))
        .collect();
    let mut out = Output::new(json!({
        "doc": doc, "report": report_json(&b), "occurrences": occurrences_json(&b),
        "constraints": constraints, "folder": b.base.display().to_string(),
        "patterns": crate::pattern_commands::patterns_json(&b.assembly),
        "joints": crate::joint_commands::joints_brief(&b.assembly),
    }));
    {
        let model = &session.entry(Some(&doc))?.1.doc.model;
        let l = crate::reps::listing(model, &b.assembly);
        out.value["representations"] = json!({"active": l["active"]});
    }
    // the bolted connections, when there are any, with whether each still fits its hole
    if let Some(l) = crate::bolted::brief(session, &doc, &b) {
        for c in l.iter().filter(|c| c["state"] != "ok") {
            out = out.with_warning(format!(
                "{}: {} Put it right with assembly.bolt_update.",
                c["name"].as_str().unwrap_or(""),
                c["says"].as_str().unwrap_or("")
            ));
        }
        out.value["bolted"] = Value::Array(l);
    }
    if !b.rebuild.report.ok {
        out = out.with_warning(format!(
            "The assembly has a problem: {}",
            b.rebuild.report.message()
        ));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BomInput {
    doc: Option<String>,
    /// Open sub-assemblies and count the parts inside them, instead of the sub-assembly as one line.
    #[serde(default)]
    recurse: bool,
    /// The list level by level instead (`structured_rows`): item numbers 1, 1.1, 1.1.1, the level
    /// and the quantity in each parent, sub-assemblies followed by their own rows.
    #[serde(default)]
    structured: bool,
}

fn bom(session: &mut Session, i: BomInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let library = &mut session.ext::<AssemblyCache>().library;
    let rows: Vec<Value> = rows_for(&b.assembly, &b.base, i.recurse)
        .iter()
        .map(|r| {
            let mut v = r.to_json();
            // the part's own material name and the mass of one of it, from its mass properties
            let model = (!r.path.is_empty())
                .then(|| {
                    crate::variants::read_variant(Path::new(&r.path), r.variant.as_deref()).ok()
                })
                .flatten()
                .map(|d| d.model);
            if r.material.is_empty()
                && let Some(m) = model
                    .as_ref()
                    .and_then(|m| m.get("material"))
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
            {
                v["material"] = json!(m);
            }
            // the part's own properties (key, value), for the parts list
            if let Some(props) = model
                .as_ref()
                .and_then(|m| m.get("properties"))
                .filter(|p| p.as_object().is_some_and(|o| !o.is_empty()))
            {
                v["properties"] = props.clone();
            }
            // (with `recurse` the numbers are those of components inside the sub-assemblies, which
            // the open assembly has no bodies for: they are built from their files)
            let body = r
                .occurrences
                .first()
                .filter(|_| !i.recurse)
                .and_then(|id| b.rebuild.state(*id))
                .and_then(|st| st.shape.as_ref());
            let grams = if r.path.is_empty() {
                body.and_then(|s| Some(mass_g(s.properties().ok()?.volume, b.density)))
            } else if body.is_some() || i.recurse {
                crate::mass::file_mass(
                    library,
                    Path::new(&r.path),
                    r.variant.as_deref(),
                    body,
                    usize::from(i.recurse),
                )
            } else {
                None
            };
            if let Some(g) = grams {
                v["mass_g"] = json!(g);
                if r.mass.is_empty() {
                    v["mass"] = json!(format!("{g:.1}"));
                }
            }
            v
        })
        .collect();
    let mut out = json!({"doc": doc, "rows": rows, "recurse": i.recurse});
    if i.structured {
        out["structured_rows"] = json!(crate::subasm::structured_rows(&b.assembly, &b.base));
    }
    Ok(Output::new(out))
}

fn measure(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let Some(shape) = &b.rebuild.shape else {
        return Err(CommandError::new(
            "nothing_to_measure",
            "There is nothing visible to measure.",
        )
        .with_hint("Place a component first, and make sure it is not suppressed or hidden."));
    };
    let p = shape
        .properties()
        .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
    let model = &session.entry(Some(&doc))?.1.doc.model;
    let whole = crate::mass::own_density(model);
    let bare = crate::massprops::unmaterialed_warning(&b.assembly, model, &b.base);
    let library = &mut session.ext::<AssemblyCache>().library;
    let mut parts = Vec::new();
    // the whole, from what is drawn: grams, and grams times the centre of each
    let (mut total, mut moment) = (0.0, [0.0; 3]);
    let mut unknown = Vec::new();
    for o in &b.assembly.occurrences {
        let Some(s) = b.rebuild.state(o.id).and_then(|s| s.shape.as_ref()) else {
            continue;
        };
        let Ok(own) = s.properties() else { continue };
        let grams = match whole {
            Some(d) => mass_g(own.volume, d),
            None => {
                crate::mass::component_mass(library, o, &b.base, Some(s), 0).unwrap_or_else(|| {
                    unknown.push(o.name.clone());
                    mass_g(own.volume, b.density)
                })
            }
        };
        parts.push(json!({"occurrence": o.name, "volume": own.volume, "mass_g": grams}));
        if o.visible {
            // part by part: the centre of a sub-assembly of two materials is not that of its
            // volume
            let weighed = whole
                .is_none()
                .then(|| crate::massprops::component_leaves(library, o, &b.base, Some(s), 0))
                .flatten()
                .and_then(|l| crate::massprops::leaves_props(&l).ok())
                .filter(|p| p.mass > 0.0)
                .map(|p| p.centre);
            let at =
                weighed.or_else(|| Some(placed_occurrence(s, o).ok()?.properties().ok()?.centre));
            if let Some(at) = at {
                total += grams;
                for (m, c) in moment.iter_mut().zip(at) {
                    *m += grams * c;
                }
            }
        }
    }
    let centre = if total > 0.0 {
        moment.map(|m| m / total)
    } else {
        p.centre
    };
    let density = if p.volume > 0.0 {
        total / p.volume * 1000.0
    } else {
        b.density
    };
    let failed: Vec<&str> = b
        .assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed)
        .filter(|o| b.rebuild.state(o.id).is_some_and(|s| !s.error.is_empty()))
        .map(|o| o.name.as_str())
        .collect();
    let mut out = Output::new(json!({
        "doc": doc, "volume": p.volume, "area": p.area, "centre_of_mass": centre,
        "mass_g": total, "density_g_cm3": density,
        "bbox": p.bbox.map(|bb| json!({"min": bb.min, "max": bb.max})),
        "solids": p.solids, "parts": parts,
    }));
    if let Some(w) = bare {
        out = out.with_warning(w);
    }
    if !failed.is_empty() {
        out = out.with_warning(format!(
            "Not counted, as they could not be built: {}.",
            failed.join(", ")
        ));
    }
    for n in unknown {
        out = out.with_warning(format!(
            "The material of `{n}` could not be read, so it is weighed as {} g/cm3.",
            b.density
        ));
    }
    Ok(out)
}

/// The shapes of every component that is in the assembly and drawn, where they sit.
pub(crate) fn placed_parts(b: &Built) -> Vec<(i64, String, Shape)> {
    b.assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
        .filter_map(|o| {
            let s = b.rebuild.state(o.id)?.shape.as_ref()?;
            Some((o.id, o.name.clone(), placed_occurrence(s, o).ok()?))
        })
        .collect()
}

/// The mass in grams of one of a part the bill of materials counts: from the rebuilt body of a
/// component the open assembly places, else from the part file's own body, built as its variant.
pub(crate) fn part_mass<'a>(
    session: &'a mut Session,
    b: &'a Built,
) -> impl FnMut(&Path, Option<&str>, &[i64], &serde_json::Map<String, Value>) -> Option<f64> + 'a {
    move |path, variant, ids, model| {
        let own = ids
            .first()
            .and_then(|id| b.rebuild.state(*id))
            .and_then(|st| st.shape.clone());
        let shape = match own {
            Some(s) => Some(s),
            None => session
                .ext::<AssemblyCache>()
                .library
                .shape_posed(path, 1, &serde_json::Map::new(), variant)
                .ok()
                .flatten(),
        };
        let volume = shape?.properties().ok()?.volume;
        Some(mass_g(volume, density_of(model)))
    }
}

/// Every drawn component as a name and a shape standing where the assembly puts it: what a
/// viewport is fed from.
pub fn placed_bodies(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<(String, Shape)>, CommandError> {
    let (id, b) = built(session, doc)?;
    let (levels, limit, whole) = {
        let model = &session.entry(Some(&id))?.1.doc.model;
        let (l, h) = crate::reps::levels(model);
        let model = model.clone();
        let whole = crate::simplify::whole_of(&model, &mut session.ext::<AssemblyCache>().wholes);
        (l, h, whole)
    };
    // a simplified model of the whole assembly is drawn instead of its components
    if let Some(w) = whole {
        return Ok(vec![(crate::simplify::LOD_NAME.to_owned(), w)]);
    }
    if levels.is_empty() {
        return Ok(placed_parts(&b)
            .into_iter()
            .map(|(_, n, s)| (n, s))
            .collect());
    }
    let mut out = Vec::new();
    for o in b
        .assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        let Some(own) = b.rebuild.state(o.id).and_then(|s| s.shape.clone()) else {
            continue;
        };
        let level = levels.get(&o.id).map_or("Full", String::as_str);
        let path = crate::rebuild::component_path(o, &b.base);
        let drawn = session.ext::<AssemblyCache>().lod.shape_at(
            path.map(|p| (p, crate::variants::variant_of(o))),
            &own,
            level,
            limit,
        );
        if let Ok(s) = placed_occurrence(&drawn, o) {
            out.push((o.name.clone(), s));
        }
    }
    Ok(out)
}

/// The colour a design view gives each drawn component it colours, by name.
pub fn view_colours(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<(String, [u8; 3])>, CommandError> {
    let (_, b) = built(session, doc)?;
    Ok(b.assembly
        .occurrences
        .iter()
        .filter_map(|o| {
            let c = o.extra.get("colour")?.as_str()?;
            Some((o.name.clone(), sf_core::materials::colour_of("Generic", c)?))
        })
        .collect())
}

/// What is drawn for each drawn component whose part has sculpts: its skins, placed (and
/// mirrored, with the triangles still facing outwards), and the bodies no skin covers. Kept
/// until the part file or the placement changes, so a camera move evaluates nothing.
pub fn skin_displays(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<Rc<crate::skins::ComponentDisplay>>, CommandError> {
    let (id, b) = built(session, doc)?;
    let mut out = Vec::new();
    for o in b
        .assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        if b.rebuild
            .state(o.id)
            .and_then(|s| s.shape.as_ref())
            .is_none()
        {
            continue;
        }
        let Some(path) = crate::rebuild::component_path(o, &b.base) else {
            continue;
        };
        if let Some(d) = session
            .ext::<AssemblyCache>()
            .skins
            .component(&id, o, &path)
        {
            out.push(d);
        }
    }
    Ok(out)
}

/// How often the skin caches answered and how often they worked (for tests and diagnostics).
pub fn skin_stats(session: &mut Session) -> crate::skins::SkinStats {
    session.ext::<AssemblyCache>().skins.stats
}

/// The skins to trace, in the form the realistic pictures take them.
pub fn placed_skin_meshes(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<sf_part::commands::render_real::ComponentSkins>, CommandError> {
    use sf_kernel::mesh::FaceMesh;
    Ok(skin_displays(session, doc)?
        .iter()
        .map(|d| sf_part::commands::render_real::ComponentSkins {
            component: d.name.clone(),
            meshes: d
                .skins
                .iter()
                .map(|s| FaceMesh {
                    deflection: 0.0,
                    positions: s.mesh.positions.clone(),
                    normals: s.mesh.normals.clone(),
                    indices: s.mesh.indices.clone(),
                })
                .collect(),
            rest: d.rest.clone(),
        })
        .collect())
}

/// The sculpts of a part that is open in the session, as meshes to trace.
pub fn open_part_skin_meshes(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<sf_part::commands::render_real::PartSkinMesh>, CommandError> {
    crate::skins::session_part_meshes(session, doc)
}

/// The colour each drawn component's part says it is drawn in (its `appearance`, else the colour
/// of its material), by the names `placed_bodies` gives; `None` for a part that says nothing.
pub fn placed_colours(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<sf_part::commands::render_real::ComponentColours, CommandError> {
    let (_, b) = built(session, doc)?;
    let mut by_file = b.colours.borrow_mut();
    let mut out = Vec::new();
    for (id, name, _) in placed_parts(&b) {
        // a design view's colour first
        let shown = b
            .assembly
            .occurrence(id)
            .and_then(|o| o.extra.get("colour"))
            .and_then(Value::as_str)
            .and_then(|c| sf_core::materials::colour_of("Generic", c));
        if shown.is_some() {
            out.push((name, shown));
            continue;
        }
        let colour = b
            .assembly
            .occurrences
            .iter()
            .find(|o| o.id == id)
            .and_then(|o| {
                let path = crate::rebuild::component_path(o, &b.base)?;
                Some((path, crate::variants::variant_of(o)))
            })
            .and_then(|(path, variant)| {
                by_file
                    .entry((path.clone(), variant.clone()))
                    .or_insert_with(|| {
                        let doc = crate::variants::read_variant(&path, variant.as_deref()).ok()?;
                        // a file that names no material or appearance (a sub-assembly, say) has
                        // no key for it at all, and indexing the map for it would panic
                        // the session's thread
                        let text = |k: &str| {
                            doc.model
                                .get(k)
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned()
                        };
                        sf_core::materials::colour_of(&text("material"), &text("appearance"))
                    })
                    .to_owned()
            });
        out.push((name, colour));
    }
    Ok(out)
}

fn render(session: &mut Session, mut i: RenderInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    // the cut the assembly keeps, when none is asked for
    if i.section.is_none() {
        i.section = crate::visibility::saved_section(session, &doc);
    }
    let parts = placed_parts(&b);
    if parts.is_empty() {
        return Err(CommandError::new(
            "nothing_to_draw",
            "There is nothing to draw: no component is placed, visible and built.",
        )
        .with_hint("Place a component with assembly.place."));
    }
    let named: Vec<(String, Shape)> = parts.into_iter().map(|(_, n, s)| (n, s)).collect();
    let (mut json, _) = render_placed_in(session, &named, &i)?;
    json["components_drawn"] = json["bodies_drawn"].take();
    Ok(Output::new(json))
}

pub fn register(r: &mut CommandRegistry) {
    crate::explode_commands::register(r);
    crate::presentation::register(r);
    sf_part::commands::render_real::set_assembly_bodies(placed_bodies);
    sf_part::commands::render_real::set_assembly_colours(placed_colours);
    sf_part::commands::render_real::set_assembly_skins(placed_skin_meshes);
    sf_part::commands::render_real::set_part_skins(open_part_skin_meshes);
    crate::skin_export::register(r);
    crate::cad_export::register(r);
    r.add(MODULE, "assembly.new", CommandKind::Session,
        "Create an empty assembly and make it the active document. Place parts in it with assembly.place and hold them to each other with assembly.constrain.",
        new_assembly);
    r.add(MODULE, "assembly.place", CommandKind::Write,
        "Place a part (or another assembly) from a file in the assembly. The first component placed is grounded (held where it is); the others are free, so constraints can move them. Nothing is copied: the assembly refers to the file, and changing the part changes every assembly that places it. Returns where everything is.",
        place);
    r.add(
        MODULE,
        "assembly.remove",
        CommandKind::Write,
        "Take a component out of the assembly, and every constraint that mentioned it.",
        remove,
    );
    r.mark_destructive("assembly.remove");
    r.add(
        MODULE,
        "assembly.ground",
        CommandKind::Write,
        "Hold a component where it is (grounded), or let the constraints move it again.",
        ground,
    );
    r.add(MODULE, "assembly.set_component", CommandKind::Write,
        "Rename a component, suppress it (leave it out entirely) or hide it (leave it out of pictures and the whole shape).",
        set_occurrence);
    r.add(MODULE, "assembly.move", CommandKind::Write,
        "Put a component's origin somewhere and turn it about that origin. A grounded component stays there; a free one starts there and is moved back by its constraints.",
        move_occurrence);
    r.add(MODULE, "assembly.constrain", CommandKind::Write,
        "Hold a piece of one component to a piece of another: mate (faces towards each other / axes collinear), flush (faces the same way, in one plane), angle, tangent (a round face touching another) or insert (a bolt in a hole: pick the circle under the head and the circle at the mouth of the hole, and the head lands on the face with the shank in the hole); also parallel, perpendicular, distance (with `least`/`most` for a range), symmetric (about the flat face `mid` of a third component), and the motion constraints gear (`offset` is the ratio) and rack (`offset` is mm per turn). Each side is a face or an edge picked the way model.pick picks, on that component's own part, or a `datum`: an origin plane (XY, XZ, YZ), axis (X, Y, Z) or the `origin` point of the component, a work plane, axis or point of its part by name, or (with `occurrence` left out) an origin plane, axis or point of the assembly itself. The second component moves to satisfy it (the first, if grounded, stays). The answer says whether it could be satisfied and where everything is now.",
        constrain);
    r.add(
        MODULE,
        "assembly.set_constraint",
        CommandKind::Write,
        "Change a constraint: its kind, offset, flip, name, the pieces it holds (`a`, `b`, `mid`, picked as assembly.constrain picks them), a distance's `least`/`most`, or suppress it (`suppressed`: left out of the solve, kept in the list, put back with false). Its id and name stay, so undo, drive and representations still find it.",
        set_constraint,
    );
    r.add(
        MODULE,
        "assembly.remove_constraint",
        CommandKind::Write,
        "Take a constraint away.",
        remove_constraint,
    );
    r.mark_destructive("assembly.remove_constraint");
    r.add(MODULE, "assembly.info", CommandKind::Read,
        "Rebuild the assembly and report: every component (file, grounded, suppressed, hidden, where it is, its box, its error), every constraint (what it holds, what it does, whether it can be satisfied) and whether the whole built.",
        info);
    r.add(MODULE, "assembly.bom", CommandKind::Read,
        "The parts list (bill of materials): one row per file with how many times it is placed, its part number, description and material.",
        bom);
    r.add(MODULE, "assembly.measure", CommandKind::Read,
        "Measure the assembled shape: volume, surface area, centre of mass, box and mass in grams, and the volume and mass of each component. Each part is weighed by its own material (that of the variant it is placed as), unless the assembly has been given a density of its own. Sculpts do not count: a component's mass is that of its solid, not of its sculpt skin.",
        measure);
    crate::interference::register(r);
    crate::pattern_commands::register(r);
    crate::joint_commands::register(r);
    crate::drive_commands::register(r);
    crate::conflicts::register(r);
    crate::subasm::register(r);
    crate::adaptive::register(r);
    crate::bom_table::register(r);
    crate::visibility::register(r);
    crate::variants::register(r);
    crate::asm_family::register(r);
    crate::owncatalog::register(r);
    crate::standard::register(r);
    crate::bolted::register(r);
    crate::reps::register(r);
    crate::simplify::register(r);
    crate::massprops::register(r);
    // what the person picked in the view, measured (`measure.entities`)
    crate::measure::register(r);
    r.add(MODULE, "assembly.render", CommandKind::Read,
        "Draw the assembly as a picture, each component in its own colour, from a standard view or an angle (see view.render, whose options this takes; `bodies` picks components by name; numbers on faces are for parts).",
        render);
}

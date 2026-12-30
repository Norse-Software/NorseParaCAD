//! The CAM sheet's commands: make one, put parts from files on it, lay them out, say how
//! each is cut, look at the toolpath and send it to DXF. Like the assembly's commands they
//! work on the JSON the document keeps; a command that changes the sheet rebuilds it and
//! writes back what the rebuild found, so the file always says where things are.
//!
//! Also here: `dxf.export_face` and `dxf.export_sketch`, which put a flat face of a part
//! or a sketch on file for a machine.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_assembly::{Library, read_document, scope_of};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_part::commands::{
    Expr, FaceFilter, FeatureRef, PartShape, Pick, RenderInput, feature_type, features, find,
    render_placed_in, resolve_faces,
};
use sf_sketch::Sketch;

use crate::export_document;
use crate::model::{Cam, PlacedPart};
use crate::rebuild::{Rebuild, auto_arrange, move_part, rebuild, set_cut_face};
use crate::sheet::{Loop, place};
use crate::toolpath::{INSIDE, OUTSIDE};

const MODULE: &str = "cam";

// ------------------------------------------------------------------ state

#[derive(Default)]
struct CamCache {
    library: Library,
    done: HashMap<String, (u64, Rc<Built>)>,
}

/// A sheet rebuilt: what the rebuild found, and the files it was built from.
struct Built {
    files: Vec<(PathBuf, std::time::SystemTime)>,
    cam: Cam,
    rebuild: Rebuild,
    base: PathBuf,
    scope: HashMap<String, f64>,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn cam_id(session: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = session.entry(doc)?;
    if entry.doc.kind != DocKind::Cam {
        return Err(CommandError::new(
            "not_a_cam_sheet",
            format!("`{id}` is a {}, not a CAM sheet.", entry.doc.kind.as_str()),
        )
        .with_hint("This command works on CAM sheets; make one with cam.new."));
    }
    Ok(id.to_owned())
}

/// The folder a part's relative path is relative to: where the sheet is saved, else the
/// project folder.
fn base_dir(session: &Session, doc: &str) -> Result<PathBuf, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    Ok(entry
        .path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| session.project_dir.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default()))
}

fn load(session: &Session, doc: &str) -> Result<Cam, CommandError> {
    Ok(Cam::from_model(&session.entry(Some(doc))?.1.doc.model))
}

fn store(session: &mut Session, doc: &str, cam: &Cam) -> Result<(), CommandError> {
    cam.write_into(&mut session.document_mut(Some(doc))?.model);
    Ok(())
}

/// Rebuild the sheet as it stands, on a copy.
fn compute(session: &mut Session, doc: &str) -> Result<Built, CommandError> {
    sf_kernel::init();
    let base = base_dir(session, doc)?;
    let (mut cam, scope) = {
        let (_, entry) = session.entry(Some(doc))?;
        (
            Cam::from_model(&entry.doc.model),
            scope_of(&entry.doc.model),
        )
    };
    let mut library = std::mem::take(&mut session.ext::<CamCache>().library);
    library.take_seen();
    let rebuilt = rebuild(&mut cam, &scope, &base, &mut library);
    let files = library.take_seen();
    session.ext::<CamCache>().library = library;
    Ok(Built {
        files,
        cam,
        rebuild: rebuilt,
        base,
        scope,
    })
}

/// The rebuild of a sheet, done once for each state it has been in (and each state its part
/// files have been in).
fn built(session: &mut Session, doc: Option<&str>) -> Result<(String, Rc<Built>), CommandError> {
    let id = cam_id(session, doc)?;
    let generation = session.entry(Some(&id))?.1.generation;
    if let Some((g, b)) = session.ext::<CamCache>().done.get(&id)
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
        .ext::<CamCache>()
        .done
        .insert(id.clone(), (generation, Rc::clone(&b)));
    Ok((id, b))
}

/// After a change: rebuild, and write back what was found again.
fn settle(session: &mut Session, doc: &str) -> Result<Built, CommandError> {
    let b = compute(session, doc)?;
    store(session, doc, &b.cam)?;
    Ok(b)
}

// ------------------------------------------------------------------ what is said

fn report_json(b: &Built) -> Value {
    let r = &b.rebuild.report;
    json!({"ok": r.ok, "message": r.message(), "placed": r.placed, "missing": r.missing,
           "errors": r.errors, "warnings": r.warnings})
}

fn loop_json(p: &PlacedPart, l: &Loop) -> Value {
    json!({"key": l.key, "label": l.label(), "outer": l.outer, "area": l.area, "width": l.width,
           "side": p.side_for(&l.key, l.default_side())})
}

fn parts_json(b: &Built) -> Vec<Value> {
    b.cam
        .parts
        .iter()
        .map(|p| {
            let state = b.rebuild.state(p.id);
            let mut v = json!({
                "id": p.id, "name": p.name, "file": p.reference.path, "position": p.position,
                "rotation": p.rotation, "mirror": p.mirror, "by_hand": p.manual,
                "laid_out": p.laid_out, "suppressed": p.suppressed,
            });
            if let Some(s) = state {
                if !s.error.is_empty() {
                    v["error"] = json!(s.error);
                }
                if let Some(pr) = &s.profile {
                    v["size"] =
                        json!({"width": pr.width, "height": pr.height, "thickness": pr.thickness});
                    v["loops"] = Value::Array(pr.loops.iter().map(|l| loop_json(p, l)).collect());
                }
                let mut cut = json!({"thickness": p.cut_face.thickness, "flip": p.cut_face.flip,
                                     "picked_by_hand": p.cut_face.manual});
                if !s.cut_warning.is_empty() {
                    cut["warning"] = json!(s.cut_warning);
                }
                if !s.cut_error.is_empty() {
                    cut["error"] = json!(s.cut_error);
                }
                v["cut_face"] = cut;
            }
            v
        })
        .collect()
}

fn passes_json(b: &Built) -> Vec<Value> {
    b.rebuild
        .report
        .toolpath
        .passes
        .iter()
        .map(|c| {
            json!({"order": c.order, "part": c.part_name, "part_id": c.part_id, "loop": c.key,
                   "label": c.label, "side": c.side, "outer": c.outer, "ok": c.ok(),
                   "summary": c.summary()})
        })
        .collect()
}

fn used_percent(b: &Built) -> f64 {
    let stock = b.cam.stock(&b.scope);
    let area = stock.width * stock.height;
    if area <= 0.0 {
        return 0.0;
    }
    let used: f64 = b
        .cam
        .parts
        .iter()
        .filter(|p| !p.suppressed)
        .filter_map(|p| {
            b.rebuild
                .state(p.id)?
                .profile
                .as_ref()?
                .outer()
                .map(|l| l.area)
        })
        .sum();
    100.0 * used / area
}

fn sheet_json(b: &Built) -> Value {
    let (s, t) = (b.cam.stock(&b.scope), b.cam.tool(&b.scope));
    json!({"sheet": {"width": s.width, "height": s.height, "thickness": s.thickness, "margin": s.margin},
           "tool": {"diameter": t.diameter, "name": t.name, "plunge": t.plunge,
                    "lead_length": b.cam.leads(&b.scope)}})
}

/// What a command that changed the sheet says: the report, where things are now, the cuts.
fn effect(b: &Built, extra: Value) -> Output {
    let mut out = extra;
    out["report"] = report_json(b);
    out["parts"] = Value::Array(parts_json(b));
    out["cuts"] = Value::Array(passes_json(b));
    let r = &b.rebuild.report;
    let mut o = Output::new(out);
    if !r.ok {
        o = o.with_warning(format!("The sheet has a problem: {}", r.message()));
    }
    for w in &r.warnings {
        o = o.with_warning(w.clone());
    }
    o
}

// ------------------------------------------------------------------ naming things

/// A part on the sheet, by its id (a number) or its name.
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

fn find_part(cam: &Cam, which: &Ref) -> Result<usize, CommandError> {
    cam.parts
        .iter()
        .position(|p| match which {
            Ref::Id(i) => p.id == *i,
            Ref::Name(n) => &p.name == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = cam
                .parts
                .iter()
                .map(|p| format!("{} ({})", p.id, p.name))
                .collect();
            CommandError::new(
                "unknown_part",
                format!("There is no part `{which}` on the sheet."),
            )
            .with_hint(format!("The parts are: {}.", names.join(", ")))
        })
}

fn finite2(what: &str, v: [f64; 2]) -> Result<(), CommandError> {
    if v.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(invalid(format!("{what} must be two numbers.")))
    }
}

/// An expression that works out, over the document's parameters, to a number that passes `ok`.
fn checked(
    what: &str,
    e: &Expr,
    scope: &HashMap<String, f64>,
    ok: impl Fn(f64) -> bool,
    needs: &str,
) -> Result<String, CommandError> {
    match sf_core::expr::evaluate(&e.0, scope) {
        Ok(v) if v.is_finite() && ok(v) => Ok(e.0.clone()),
        Ok(v) => Err(invalid(format!("{what} {needs}; `{}` is {v}.", e.0))),
        Err(err) => Err(invalid(format!("{what}: {}", err.0))),
    }
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {}

fn new_sheet(s: &mut Session, _: NewInput) -> CommandResult {
    let mut doc = Document::new(DocKind::Cam);
    doc.model.insert("parameters".into(), json!([]));
    Cam::new().write_into(&mut doc.model);
    let id = s.add_document(doc, None);
    Ok(Output::new(json!({"doc": id, "kind": "cam"})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SheetInput {
    /// The CAM sheet's document id. The active document when left out.
    doc: Option<String>,
    /// Width of the stock in millimetres, or an expression over the sheet's parameters.
    width: Option<Expr>,
    /// Height (length) of the stock.
    height: Option<Expr>,
    /// Thickness of the stock. Parts are checked against it.
    thickness: Option<Expr>,
    /// The clamp margin round the edge, where nothing may be cut.
    margin: Option<Expr>,
}

fn set_sheet(session: &mut Session, i: SheetInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let scope = scope_of(&session.entry(Some(&doc))?.1.doc.model);
    let mut cam = load(session, &doc)?;
    let pos = |v: f64| v > 0.0;
    if let Some(e) = &i.width {
        cam.sheet_width = checked("The width", e, &scope, pos, "must be more than zero")?;
    }
    if let Some(e) = &i.height {
        cam.sheet_height = checked("The height", e, &scope, pos, "must be more than zero")?;
    }
    if let Some(e) = &i.thickness {
        cam.sheet_thickness = checked("The thickness", e, &scope, pos, "must be more than zero")?;
    }
    if let Some(e) = &i.margin {
        cam.margin = checked("The margin", e, &scope, |v| v >= 0.0, "cannot be negative")?;
    }
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, sheet_json(&b)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ToolInput {
    doc: Option<String>,
    /// The cutter's diameter in millimetres (or an expression). The path is offset by its radius.
    diameter: Option<Expr>,
    /// A name for the tool, for a person.
    name: Option<String>,
    /// Whether the tool can plunge into the material (as an end mill can) or has to start at an edge.
    plunge: Option<bool>,
    /// The length of the straight run in and out of each cut, in millimetres. 0 for none.
    lead_length: Option<Expr>,
}

fn set_tool(session: &mut Session, i: ToolInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let scope = scope_of(&session.entry(Some(&doc))?.1.doc.model);
    let mut cam = load(session, &doc)?;
    if let Some(e) = &i.diameter {
        cam.tool_diameter = checked(
            "The diameter",
            e,
            &scope,
            |v| v > 0.0,
            "must be more than zero",
        )?;
    }
    if let Some(e) = &i.lead_length {
        cam.lead_length = checked(
            "The lead length",
            e,
            &scope,
            |v| v >= 0.0,
            "cannot be negative",
        )?;
    }
    if let Some(n) = i.name {
        cam.tool_name = n;
    }
    if let Some(p) = i.plunge {
        cam.tool_plunge = p;
    }
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, sheet_json(&b)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddInput {
    doc: Option<String>,
    /// The part to cut: a part file, relative to the project folder or absolute. It must have a flat face.
    path: String,
    /// The part's name on the sheet. The file's name, numbered (`Base:1`, `Base:2`), when left out.
    name: Option<String>,
    /// Where to put it, in millimetres. Found by the layout, on the first free spot, when left out.
    position: Option<[f64; 2]>,
    /// Turn it, in degrees counter-clockwise.
    rotation: Option<f64>,
    /// Turn it over (left and right swap).
    mirror: Option<bool>,
}

fn add_part(session: &mut Session, i: AddInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let target = session.resolve_path(&i.path, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give a part file, relative to the project folder or absolute."));
    }
    let kind = read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?
        .kind;
    if kind != DocKind::Part {
        return Err(CommandError::new(
            "not_cuttable",
            format!(
                "{} is a {}, which has no body to cut.",
                target.display(),
                kind.as_str()
            ),
        )
        .with_hint("Only parts can be put on a CAM sheet."));
    }
    if let Some(p) = i.position {
        finite2("`position`", p)?;
    }
    if i.rotation.is_some_and(|r| !r.is_finite()) {
        return Err(invalid("`rotation` must be a number."));
    }
    let mut cam = load(session, &doc)?;
    let base = base_dir(session, &doc)?;
    let stem = target
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let file = target
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let name = match &i.name {
        Some(n) if cam.parts.iter().any(|p| &p.name == n) => {
            return Err(CommandError::new(
                "name_taken",
                format!("A part is already called `{n}`."),
            ));
        }
        Some(n) => n.clone(),
        None => cam.unique_name(&stem),
    };
    let id = cam.new_id();
    let mut part = PlacedPart::from_json(&json!({}));
    part.id = id;
    part.name = name.clone();
    part.reference.path = sf_io::paths::relative_path(&target, &base);
    part.reference.name = file;
    part.reference.label = stem;
    part.position = i.position.unwrap_or([0.0, 0.0]);
    part.laid_out = i.position.is_some();
    part.rotation = i.rotation.unwrap_or(0.0).rem_euclid(360.0);
    part.mirror = i.mirror.unwrap_or(false);
    part.manual = i.position.is_some();
    cam.parts.push(part);
    store(session, &doc, &cam)?;
    let mut b = settle(session, &doc)?;
    if i.position.is_none() {
        arrange_into(session, &doc, &b, true)?;
        b = settle(session, &doc)?;
    }
    Ok(effect(&b, json!({"part": id, "name": name})))
}

/// Lay out the sheet from what a rebuild found, and store it.
fn arrange_into(
    session: &mut Session,
    doc: &str,
    b: &Built,
    only_new: bool,
) -> Result<usize, CommandError> {
    let mut cam = b.cam.clone();
    let profiles: HashMap<i64, _> = b
        .rebuild
        .parts
        .iter()
        .filter_map(|s| s.profile.clone().map(|p| (s.id, p)))
        .collect();
    let n = auto_arrange(&mut cam, &profiles, &b.scope, only_new);
    store(session, doc, &cam)?;
    Ok(n)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PartInput {
    doc: Option<String>,
    /// The part, by id or name.
    part: Ref,
}

fn remove_part(session: &mut Session, i: PartInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let mut cam = load(session, &doc)?;
    let at = find_part(&cam, &i.part)?;
    let gone = cam.parts.remove(at);
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"removed": gone.name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveInput {
    doc: Option<String>,
    /// The part, by id or name.
    part: Ref,
    /// Where its origin goes on the sheet, in millimetres.
    position: Option<[f64; 2]>,
    /// Its turn, in degrees counter-clockwise (kept within one turn).
    rotation: Option<f64>,
    mirror: Option<bool>,
}

fn move_it(session: &mut Session, i: MoveInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let mut cam = load(session, &doc)?;
    let at = find_part(&cam, &i.part)?;
    if i.position.is_none() && i.rotation.is_none() && i.mirror.is_none() {
        return Err(invalid("Give `position`, `rotation` or `mirror`."));
    }
    if let Some(p) = i.position {
        finite2("`position`", p)?;
    }
    if i.rotation.is_some_and(|r| !r.is_finite()) {
        return Err(invalid("`rotation` must be a number."));
    }
    let id = cam.parts[at].id;
    move_part(&mut cam, id, i.position, i.rotation, i.mirror);
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"part": id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ArrangeInput {
    doc: Option<String>,
    /// Only put parts that have not been given a spot; leave the rest where they are. Lay out everything, as if by hand-free, when false or left out.
    #[serde(default)]
    only_new: bool,
}

fn arrange(session: &mut Session, i: ArrangeInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let first = compute(session, &doc)?;
    let n = arrange_into(session, &doc, &first, i.only_new)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"arranged": n})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetPartInput {
    doc: Option<String>,
    /// The part, by id or name.
    part: Ref,
    /// A new name.
    name: Option<String>,
    /// Leave the part out of the layout and the toolpath.
    suppressed: Option<bool>,
    /// Cut the other face: the sheet lies on the face opposite the remembered one.
    flip: Option<bool>,
}

fn set_part(session: &mut Session, i: SetPartInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let mut cam = load(session, &doc)?;
    let at = find_part(&cam, &i.part)?;
    if let Some(n) = &i.name {
        if n.trim().is_empty() {
            return Err(invalid("A name cannot be empty."));
        }
        if cam
            .parts
            .iter()
            .enumerate()
            .any(|(k, p)| k != at && &p.name == n)
        {
            return Err(CommandError::new(
                "name_taken",
                format!("A part is already called `{n}`."),
            ));
        }
        cam.parts[at].name = n.clone();
    }
    if let Some(s) = i.suppressed {
        cam.parts[at].suppressed = s;
    }
    if let Some(f) = i.flip {
        cam.parts[at].cut_face.flip = f;
    }
    let id = cam.parts[at].id;
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"part": id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CutFaceInput {
    doc: Option<String>,
    /// The part, by id or name.
    part: Ref,
    /// The flat face that lies on the sheet, picked on the part itself as model.pick picks:
    /// `{"index": n}`, `{"near": [x, y, z]}` or `{"where": {…}}`, in the part's own coordinates.
    face: Pick<FaceFilter>,
}

fn pick_cut_face(session: &mut Session, i: CutFaceInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let first = compute(session, &doc)?;
    let mut cam = first.cam.clone();
    let at = find_part(&cam, &i.part)?;
    let id = cam.parts[at].id;
    let Some(body) = first.rebuild.state(id).and_then(|s| s.shape.clone()) else {
        return Err(CommandError::new(
            "no_body",
            format!(
                "`{}` has no body: {}",
                cam.parts[at].name,
                first.rebuild.state(id).map_or("", |s| s.error.as_str())
            ),
        ));
    };
    let part = PartShape::from_shape(body.clone())?;
    let picked = resolve_faces(&part, std::slice::from_ref(&i.face))?;
    let [n] = picked[..] else {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} faces; one is needed.",
                picked.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.faces on the part."));
    };
    if !set_cut_face(&mut cam, id, &body, &part.face_pool[n]) {
        return Err(CommandError::new(
            "not_flat",
            "That face is not flat, so a sheet cannot lie on it.",
        )
        .with_hint("Pick a face of type `plane`; see model.faces."));
    }
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"part": id, "face": n})))
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Side {
    /// The tool runs on the inside of the line: the cut comes out the size of the loop minus the tool.
    Inside,
    /// The tool runs on the outside of the line.
    Outside,
    /// What the loop would be cut as without being told: the outline outside, holes inside.
    Default,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SideInput {
    doc: Option<String>,
    /// The part, by id or name.
    part: Ref,
    /// The loop, by its key (`outer`, `hole@x,y`; see cam.info).
    r#loop: String,
    side: Side,
}

fn set_side(session: &mut Session, i: SideInput) -> CommandResult {
    let doc = cam_id(session, i.doc.as_deref())?;
    let first = compute(session, &doc)?;
    let mut cam = first.cam.clone();
    let at = find_part(&cam, &i.part)?;
    let id = cam.parts[at].id;
    if let Some(pr) = first.rebuild.state(id).and_then(|s| s.profile.as_ref())
        && !pr.loops.iter().any(|l| l.key == i.r#loop)
    {
        let keys: Vec<&str> = pr.loops.iter().map(|l| l.key.as_str()).collect();
        return Err(CommandError::new(
            "unknown_loop",
            format!("`{}` has no loop `{}`.", cam.parts[at].name, i.r#loop),
        )
        .with_hint(format!("Its loops are: {}.", keys.join(", "))));
    }
    match i.side {
        Side::Inside => cam.parts[at].set_side(&i.r#loop, INSIDE),
        Side::Outside => cam.parts[at].set_side(&i.r#loop, OUTSIDE),
        Side::Default => cam.parts[at].sides.retain(|(k, _)| k != &i.r#loop),
    }
    store(session, &doc, &cam)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"part": id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn info(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let mut out = sheet_json(&b);
    out["doc"] = json!(doc);
    out["folder"] = json!(b.base.display().to_string());
    out["used_percent"] = json!(used_percent(&b));
    Ok(effect(&b, out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    doc: Option<String>,
    /// Where to write the DXF, inside the project folder. `.dxf` is added if missing.
    path: String,
    /// Write the cuts that worked even though some could not be made. Without it a sheet with a
    /// failed cut is refused: the file would look like a part that was never freed from the stock.
    #[serde(default)]
    force: bool,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

fn dxf_target(session: &Session, path: &str, overwrite: bool) -> Result<PathBuf, CommandError> {
    let mut p = session.resolve_path(path, true)?;
    if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("dxf")) {
        let mut s = p.into_os_string();
        s.push(".dxf");
        p = s.into();
    }
    if p.exists() && !overwrite {
        return Err(
            CommandError::new("file_exists", format!("{} already exists.", p.display()))
                .with_hint("Choose another name, or set overwrite: true."),
        );
    }
    Ok(p)
}

fn written(document: &sf_dxf::DxfDocument, target: &Path) -> Result<Value, CommandError> {
    document.save(target).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    Ok(
        json!({"path": target.display().to_string(), "entities": document.len(),
              "layers": document.layers()}),
    )
}

fn export_dxf(session: &mut Session, i: ExportInput) -> CommandResult {
    let target = dxf_target(session, &i.path, i.overwrite)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let toolpath = &b.rebuild.report.toolpath;
    let document = export_document(toolpath, i.force).map_err(|m| {
        if toolpath.errors.is_empty() {
            CommandError::new("nothing_to_cut", m)
                .with_hint("Put a part on the sheet with cam.add_part and check cam.info.")
        } else {
            CommandError::new("incomplete_nest", m).with_hint(
                "See cam.info for what failed, or set force: true to write the cuts that worked.",
            )
        }
    })?;
    let mut out = written(&document, &target)?;
    out["doc"] = json!(doc);
    out["cuts"] = json!(toolpath.cuts().len());
    let mut o = Output::new(out);
    if i.force && !toolpath.errors.is_empty() {
        o = o.with_warning(format!(
            "{} cut(s) could not be made and are not in the file.",
            toolpath.errors.len()
        ));
    }
    Ok(o)
}

// ------------------------------------------------------------------ G-code

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SheetCodeInput {
    doc: Option<String>,
    /// generic (RS-274), grbl, mach3, linuxcnc or marlin. Default generic.
    dialect: Option<String>,
    /// mm (G21) or inch (G20). Default mm.
    units: Option<String>,
    /// N10, N20 ... in front of every line.
    line_numbers: Option<bool>,
    /// Comments with the cuts and the tool (default true).
    comments: Option<bool>,
    /// Arcs as G2/G3 (default); false writes them as short lines.
    arcs: Option<bool>,
    /// aluminium, steel, plastic or wood (default): picks the speed and feeds.
    material: Option<String>,
    /// The cutter's flutes (default 2).
    flutes: Option<u32>,
    /// Most cut in one level, mm (0, the default: through in one).
    stepdown: Option<f64>,
    /// How far below the sheet each cut goes, mm (default 0.2).
    breakthrough: Option<f64>,
    /// The height above the sheet the tool crosses at, mm (default 5).
    clearance: Option<f64>,
    /// Spindle speed, feed and plunging feed by hand (rev/min, mm/min).
    rpm: Option<f64>,
    feed: Option<f64>,
    plunge_feed: Option<f64>,
    /// The angle a tool that cannot plunge goes down at along the cut, degrees (default 3).
    entry_angle: Option<f64>,
    /// Holding tabs on each outline (0, the default, none): the parts stay in the sheet.
    tabs: Option<u32>,
    /// A tab's length along the outline, mm (default 6).
    tab_width: Option<f64>,
    /// How much of the sheet's thickness a tab keeps, measured up from the bottom, mm (default 1).
    tab_height: Option<f64>,
    /// cam.sheet_export_gcode: the file, inside the project folder (.nc is added when it has no
    /// extension).
    path: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

/// The sheet's program as G-code text, and what was worked out.
fn sheet_code(session: &mut Session, i: &SheetCodeInput) -> Result<(String, Value), CommandError> {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let toolpath = &b.rebuild.report.toolpath;
    if !toolpath.errors.is_empty() {
        let shown: Vec<&str> = toolpath.errors.iter().take(6).map(String::as_str).collect();
        return Err(CommandError::new(
            "incomplete_nest",
            format!(
                "{} cut(s) could not be generated, so no program is written:\n\n  {}",
                toolpath.errors.len(),
                shown.join("\n  ")
            ),
        )
        .with_hint("See cam.info for what failed."));
    }
    let tool = b.cam.tool(&b.scope);
    let sheet = b.cam.stock(&b.scope);
    let mut cut = crate::sheetcode::SheetCut::default();
    if let Some(m) = &i.material {
        let m = m.to_lowercase();
        if !["aluminium", "steel", "plastic", "wood"].contains(&m.as_str()) {
            return Err(invalid(format!(
                "`{m}` is not a material: use aluminium, steel, plastic or wood."
            )));
        }
        cut.material = m;
    }
    macro_rules! set {
        ($($f:ident),*) => { $( if let Some(v) = i.$f { cut.$f = v; } )* };
    }
    set!(
        flutes,
        stepdown,
        breakthrough,
        clearance,
        entry_angle,
        tab_width,
        tab_height
    );
    if let Some(n) = i.tabs {
        cut.tabs = n;
    }
    cut.rpm = i.rpm;
    cut.feed = i.feed;
    cut.plunge_feed = i.plunge_feed;
    let (blocks, mut facts) = crate::sheetcode::program(toolpath, &tool, &sheet, &cut)
        .map_err(|m| CommandError::new("cannot_cut", m))?;
    let mut settings = crate::mill::model::PostSettings::default();
    if let Some(d) = &i.dialect {
        let d = d.to_lowercase();
        if !crate::mill::post::DIALECTS.contains(&d.as_str()) {
            return Err(invalid(format!(
                "`{d}` is not a dialect: use generic, grbl, mach3, linuxcnc or marlin."
            )));
        }
        settings.dialect = d;
    }
    if let Some(u) = &i.units {
        if u != "mm" && u != "inch" {
            return Err(invalid(format!("`{u}` is not a unit: use mm or inch.")));
        }
        settings.units = u.clone();
    }
    if let Some(x) = i.line_numbers {
        settings.line_numbers = x;
    }
    if let Some(x) = i.comments {
        settings.comments = x;
    }
    if let Some(x) = i.arcs {
        settings.arcs = x;
    }
    let header = crate::mill::post::Header {
        title: format!("Cutting sheet {doc}"),
        wcs: 54,
        clearance: cut.clearance,
        rapid: cut.rapid_rate,
        lines: crate::sheetcode::header_lines(&tool, &sheet, &cut, &facts),
    };
    let text = crate::mill::post::post(&blocks, &settings, &header).map_err(invalid)?;
    facts["doc"] = json!(doc);
    facts["dialect"] = json!(settings.dialect);
    facts["units"] = json!(settings.units);
    facts["lines"] = json!(text.lines().count());
    Ok((text, facts))
}

fn sheet_post(session: &mut Session, i: SheetCodeInput) -> CommandResult {
    let (text, mut facts) = sheet_code(session, &i)?;
    facts["text"] = json!(text);
    Ok(Output::new(facts))
}

fn sheet_export_gcode(session: &mut Session, i: SheetCodeInput) -> CommandResult {
    let path = i
        .path
        .clone()
        .ok_or_else(|| invalid("Give `path`: the file to write, inside the project folder."))?;
    let mut target = session.resolve_path(&path, true)?;
    if target.extension().is_none() {
        target.set_extension("nc");
    }
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let (text, mut facts) = sheet_code(session, &i)?;
    std::fs::write(&target, &text).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    facts["path"] = json!(target.display().to_string());
    Ok(Output::new(facts))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CamRenderInput {
    doc: Option<String>,
    /// Width in pixels, 1 to 2048. 900 when left out.
    width: Option<u32>,
    /// Height in pixels, 1 to 2048. 600 when left out.
    height: Option<u32>,
}

/// The stock and every part on it as solids, seen from above.
fn sheet_shapes(b: &Built) -> Vec<(String, Shape)> {
    let stock = b.cam.stock(&b.scope);
    let mut out = Vec::new();
    if let Ok(slab) = sf_kernel::box_shape(
        stock.width,
        stock.height,
        stock.thickness,
        [0.0, 0.0, -stock.thickness],
        false,
    ) {
        out.push(("Sheet".to_owned(), slab));
    }
    for p in b.cam.parts.iter().filter(|p| !p.suppressed) {
        let Some(profile) = b.rebuild.state(p.id).and_then(|s| s.profile.as_ref()) else {
            continue;
        };
        let moved = |l: &Loop| place(&l.wire, p.position, p.rotation, p.mirror).ok();
        let Some(outline) = profile.outer().and_then(moved) else {
            continue;
        };
        let holes: Vec<Shape> = profile.holes().into_iter().filter_map(moved).collect();
        let hole_refs: Vec<&Shape> = holes.iter().collect();
        let solid = sf_kernel::planar_face([0.0; 3], [0.0, 0.0, 1.0], &outline, &hole_refs)
            .and_then(|f| sf_kernel::extrude(&f, [0.0, 0.0, 1.0], profile.thickness.max(0.1)));
        if let Ok(s) = solid {
            out.push((p.name.clone(), s));
        }
    }
    out
}

fn render(session: &mut Session, i: CamRenderInput) -> CommandResult {
    let (_, b) = built(session, i.doc.as_deref())?;
    let shapes = sheet_shapes(&b);
    if shapes.len() < 2 {
        return Err(CommandError::new(
            "nothing_to_draw",
            "There is nothing to draw: no part on the sheet has been built.",
        )
        .with_hint("Put a part on the sheet with cam.add_part; cam.info says what is wrong with the ones that failed."));
    }
    let input: RenderInput = serde_json::from_value(json!({
        "view": "top", "width": i.width.unwrap_or(900), "height": i.height.unwrap_or(600),
        "axes": false, "edges": true,
    }))
    .map_err(|e| invalid(e.to_string()))?;
    let (mut json, _) = render_placed_in(session, &shapes, &input)?;
    json["parts_drawn"] = json["bodies_drawn"].take();
    Ok(Output::new(json))
}

// ------------------------------------------------------------------ dxf of a face or sketch

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FaceExportInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The flat face to write out, picked as model.pick picks.
    face: Pick<FaceFilter>,
    /// Where to write the DXF, inside the project folder. `.dxf` is added if missing.
    path: String,
    #[serde(default)]
    overwrite: bool,
}

fn export_face(session: &mut Session, i: FaceExportInput) -> CommandResult {
    let target = dxf_target(session, &i.path, i.overwrite)?;
    let (_, built) = sf_part::commands::rebuilt(session, i.doc.as_deref())?;
    let Some(shape) = built.shape() else {
        return Err(CommandError::new("no_body", "The part has no body."));
    };
    let part = PartShape::from_shape(shape)?;
    let picked = resolve_faces(&part, std::slice::from_ref(&i.face))?;
    let [n] = picked[..] else {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} faces; one is needed.",
                picked.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.faces."));
    };
    let document = sf_dxf::face_document(&part.face_pool[n])
        .map_err(|m| CommandError::new("not_exportable", m))?;
    let mut out = written(&document, &target)?;
    out["face"] = json!(n);
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SketchExportInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The sketch, by feature id or name.
    sketch: FeatureRef,
    /// Where to write the DXF, inside the project folder. `.dxf` is added if missing.
    path: String,
    #[serde(default)]
    overwrite: bool,
}

fn export_sketch(session: &mut Session, i: SketchExportInput) -> CommandResult {
    let target = dxf_target(session, &i.path, i.overwrite)?;
    let doc = sf_part::commands::part_id(session, i.doc.as_deref())?;
    let sketch = {
        let (_, entry) = session.entry(Some(&doc))?;
        let list = features(&entry.doc.model);
        let f = &list[find(list, &i.sketch)?];
        if feature_type(f) != "sketch" {
            return Err(CommandError::new(
                "not_a_sketch",
                format!("`{}` is not a sketch.", i.sketch),
            ));
        }
        Sketch::from_json(f.get("sketch").unwrap_or(&Value::Null))
            .map_err(|e| invalid(e.to_string()))?
    };
    let document =
        sf_dxf::sketch_document(&sketch).map_err(|m| CommandError::new("not_exportable", m))?;
    Ok(Output::new(written(&document, &target)?))
}

pub fn register(r: &mut CommandRegistry) {
    // cutting sheet stock on a machine is for industry; nothing here is removed, an edition hides it
    r.mark_module_tier(MODULE, sf_core::command::Tier::Industrial);
    r.add(MODULE, "cam.new", CommandKind::Session,
        "Create an empty CAM sheet (a sheet of stock to cut flat parts from, 1500 x 3000 x 3 mm, a 6 mm tool) and make it the active document. Put parts on it with cam.add_part.",
        new_sheet);
    r.add(MODULE, "cam.set_sheet", CommandKind::Write,
        "Set the stock: width, height, thickness and the clamp margin round the edge where nothing may be cut. Numbers or expressions over the sheet's parameters.",
        set_sheet);
    r.add(MODULE, "cam.set_tool", CommandKind::Write,
        "Set the cutter: diameter (the path is offset by its radius), a name, whether it can plunge, and the length of the straight run in and out of each cut.",
        set_tool);
    r.add(MODULE, "cam.add_part", CommandKind::Write,
        "Put a part from a file on the sheet. Nothing is copied: the sheet refers to the file, and changing the part changes the toolpath. The part is laid out on the first free spot unless `position` is given. The face of the part that lies on the sheet is found by looking for the largest flat face the thickness runs from; if that is wrong, say so with cam.set_cut_face. Returns where everything is and the cuts.",
        add_part);
    r.add(
        MODULE,
        "cam.remove_part",
        CommandKind::Write,
        "Take a part off the sheet.",
        remove_part,
    );
    r.mark_destructive("cam.remove_part");
    r.add(MODULE, "cam.move_part", CommandKind::Write,
        "Put a part somewhere on the sheet, turn it (degrees, counter-clockwise) or turn it over. A part moved by hand stays where it is when the rest is laid out again with `only_new`.",
        move_it);
    r.add(MODULE, "cam.arrange", CommandKind::Write,
        "Lay the parts out in rows with a gap of 1.5 tool diameters, inside the clamp margin. With `only_new` only the parts that have not been given a spot are placed; otherwise everything is, hand-placed parts included.",
        arrange);
    r.add(MODULE, "cam.set_part", CommandKind::Write,
        "Rename a part on the sheet, suppress it (leave it out of the layout and the toolpath) or flip which face lies on the sheet.",
        set_part);
    r.add(MODULE, "cam.set_cut_face", CommandKind::Write,
        "Say which flat face of a part lies on the sheet, by pointing at it on the part (`index`, `near` or `where`, as model.pick). Remembered by what it is like, so it is found again when the part changes.",
        pick_cut_face);
    r.add(MODULE, "cam.set_side", CommandKind::Write,
        "Say which side of a loop of a part the tool runs: `outside` (the cut is the loop plus the tool) or `inside` (the loop minus the tool), or `default` for the outline outside and holes inside. Loops are named by key in cam.info.",
        set_side);
    r.add(MODULE, "cam.info", CommandKind::Read,
        "Rebuild the sheet and report: the stock and tool, every part (file, place, turn, its flat size, its loops and the side each is cut, the cut face and anything wrong with it), every cut in the order it is made, how much of the stock is used, and whether the whole sheet is sound. Warnings include parts that overlap, hang over the edge or the clamp margin, and the wrong thickness.",
        info);
    r.add(MODULE, "cam.export_dxf", CommandKind::Session,
        "Write the toolpath as a DXF file inside the project folder: the centre line of the tool, in cutting order (holes before the outline), on layers CUT_INNER and CUT_OUTER. A sheet with a cut that could not be made is refused, because the file would look like a part never freed from the stock; `force` writes the rest.",
        export_dxf);
    r.mark_writes_files("cam.export_dxf");
    r.add(MODULE, "cam.sheet_post", CommandKind::Read,
        "Write the sheet's cuts as G-code text without saving it: the same cuts as the DXF (holes before the outline, the tool's radius taken off, the runs in and out), down through the sheet to `breakthrough` below it in levels of `stepdown`, climb milling (clockwise round an outline, anticlockwise round a hole), zero at the front left corner of the top of the sheet. A tool that cannot plunge goes down along the cut at `entry_angle`. Speed and feeds from the `material` (wood by default) or by hand. `dialect` generic, grbl, mach3, linuxcnc or marlin; `units` mm or inch. `tabs` (default 0) leaves that many holding tabs on each outline, `tab_width` mm long (default 6, along the outline) and `tab_height` mm thick from the bottom (default 1): the part stays in the sheet, to be cut free by hand; without tabs the parts come loose. A sheet with a cut that cannot be made is refused. Changes nothing. Example: {\"dialect\": \"grbl\", \"material\": \"plastic\", \"stepdown\": 2}.",
        sheet_post);
    r.add(MODULE, "cam.sheet_export_gcode", CommandKind::Session,
        "Write the sheet's cuts as a G-code file inside the project folder (`.nc` is added when the name has none), with the fields of cam.sheet_post. The file says it has not been tried on a machine. Example: {\"path\": \"sheet.nc\", \"dialect\": \"linuxcnc\"}.",
        sheet_export_gcode);
    r.mark_writes_files("cam.sheet_export_gcode");
    r.add(MODULE, "cam.render", CommandKind::Read,
        "Draw the sheet from above as a picture: the stock and every part on it. Look at it after laying out, to see that nothing is where it should not be.",
        render);
    r.add("dxf", "dxf.export_face", CommandKind::Session,
        "Write a flat face of a part as a DXF file inside the project folder, in true size with the face's own middle at 0,0. Lines, circles and arcs stay as such; other curves become fine polylines.",
        export_face);
    r.mark_writes_files("dxf.export_face");
    r.add("dxf", "dxf.export_sketch", CommandKind::Session,
        "Write a sketch of a part as a DXF file inside the project folder, as drawn. Construction geometry is left out.",
        export_sketch);
    crate::mill::commands::register(r);
    r.mark_writes_files("dxf.export_sketch");
}

// ------------------------------------------------------------------ what a window draws

/// A loop of a part where it lies on the sheet, as straight pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureLoop {
    pub outer: bool,
    pub points: Vec<[f64; 2]>,
}

/// A part on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PicturePart {
    pub id: i64,
    pub name: String,
    pub file: String,
    pub position: [f64; 2],
    pub rotation: f64,
    pub mirror: bool,
    pub suppressed: bool,
    pub error: Option<String>,
    pub loops: Vec<PictureLoop>,
}

/// One cut of the toolpath: the tool's centre line, edge after edge, in cutting order.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureCut {
    pub order: usize,
    pub part_id: i64,
    pub part: String,
    pub label: String,
    pub side: String,
    pub outer: bool,
    pub ok: bool,
    pub summary: String,
    pub lines: Vec<Vec<[f64; 2]>>,
}

/// A cutting sheet as a window shows it: the stock, the parts laid on it, the toolpath.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: f64,
    pub height: f64,
    pub thickness: f64,
    pub margin: f64,
    pub tool_diameter: f64,
    pub tool_name: String,
    pub lead_length: f64,
    pub used_percent: f64,
    pub ok: bool,
    pub message: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub parts: Vec<PicturePart>,
    pub cuts: Vec<PictureCut>,
}

fn flat(shape: &Shape) -> Vec<Vec<[f64; 2]>> {
    let deflection = sf_kernel::mesh::deflection(shape);
    sf_kernel::mesh::edge_lines(shape, deflection.min(0.1))
        .unwrap_or_default()
        .into_iter()
        .filter(|l| l.len() >= 2)
        .map(|l| l.into_iter().map(|p| [p[0], p[1]]).collect())
        .collect()
}

/// Join the edges of a closed wire into one run of points, in the order they were given.
fn joined(mut lines: Vec<Vec<[f64; 2]>>) -> Vec<[f64; 2]> {
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
    // the first edge faces the way the second one continues from it
    if let [a, b, ..] = lines.as_slice()
        && let (Some(a0), Some(a1), Some(b0), Some(b1)) = (
            a.first().copied(),
            a.last().copied(),
            b.first().copied(),
            b.last().copied(),
        )
    {
        let touches = |p: [f64; 2]| near(p, b0) || near(p, b1);
        if !touches(a1) && touches(a0) {
            lines[0].reverse();
        }
    }
    let mut out: Vec<[f64; 2]> = Vec::new();
    for mut l in lines {
        if let Some(last) = out.last().copied()
            && let (Some(first), Some(end)) = (l.first().copied(), l.last().copied())
            && !near(last, first)
            && near(last, end)
        {
            l.reverse();
        }
        if out
            .last()
            .is_some_and(|last| l.first().is_some_and(|f| near(*last, *f)))
        {
            l.remove(0);
        }
        out.extend(l);
    }
    out
}

/// The sheet in the way a window draws it.
pub fn picture(session: &mut Session, doc: &str) -> Result<Picture, CommandError> {
    let (_, b) = built(session, Some(doc))?;
    let (stock, tool) = (b.cam.stock(&b.scope), b.cam.tool(&b.scope));
    let r = &b.rebuild.report;
    let parts = b
        .cam
        .parts
        .iter()
        .map(|p| {
            let state = b.rebuild.state(p.id);
            let loops = state
                .and_then(|s| s.profile.as_ref())
                .map(|pr| {
                    pr.loops
                        .iter()
                        .filter_map(|l| {
                            let wire = place(&l.wire, p.position, p.rotation, p.mirror).ok()?;
                            Some(PictureLoop {
                                outer: l.outer,
                                // (the edges in the order they are walked, so the run is one piece)
                                points: joined(
                                    crate::toolpath::ordered_edges(&wire)
                                        .iter()
                                        .flat_map(flat)
                                        .collect(),
                                ),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            PicturePart {
                id: p.id,
                name: p.name.clone(),
                file: p.reference.path.clone(),
                position: p.position,
                rotation: p.rotation,
                mirror: p.mirror,
                suppressed: p.suppressed,
                error: state.map(|s| s.error.clone()).filter(|e| !e.is_empty()),
                loops,
            }
        })
        .collect();
    let cuts = r
        .toolpath
        .passes
        .iter()
        .map(|c| PictureCut {
            order: c.order,
            part_id: c.part_id,
            part: c.part_name.clone(),
            label: c.label.clone(),
            side: c.side.clone(),
            outer: c.outer,
            ok: c.ok(),
            summary: c.summary(),
            lines: c.edges().iter().map(|e| joined(flat(e))).collect(),
        })
        .collect();
    Ok(Picture {
        width: stock.width,
        height: stock.height,
        thickness: stock.thickness,
        margin: stock.margin,
        tool_diameter: tool.diameter,
        tool_name: tool.name.clone(),
        lead_length: b.cam.leads(&b.scope),
        used_percent: used_percent(&b),
        ok: r.ok,
        message: r.message(),
        errors: r.errors.clone(),
        warnings: r.warnings.clone(),
        parts,
        cuts,
    })
}

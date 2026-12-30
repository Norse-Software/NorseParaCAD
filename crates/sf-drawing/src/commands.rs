//! The drawing's commands: make one, put views of parts and assemblies on its sheets, write
//! dimensions, balloons, notes and parts lists on them, look at the sheet, and write it out as
//! PDF, SVG, DXF or a picture. Like the part's commands they work on the JSON the document keeps;
//! a command that changes the drawing generates the views that need it and writes the lines
//! they came to into the document, so a saved drawing opens and prints without its models.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine as _;
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_assembly::mass::{assembly_mass, own_density};
use sf_assembly::variants::variant_key;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

use crate::annotate::{BalloonTarget, nearest_corner, snap};
use crate::fields::Context;
use crate::follow::{self, Tier};
use crate::fx::VARIANT_KEY;
use crate::generate::{
    DrawingReport, Generator, MASS_NOTE, State, cache_of, model_properties, resolved_orientation,
    state_from_cache,
};
use crate::hlr::{camera, to_paper};
use crate::layout::three_view_layout;
use crate::model::{
    ALIGNED, ANGULAR, AUXILIARY, Annotation, BALLOON, BASE, CENTRE_MARK, DETAIL, DIAMETER, Drawing,
    FIRST_ANGLE, LANDSCAPE, LEADER, LINEAR, NOTE, ORDINATE, PORTRAIT, PROJECTED, PartsList, RADIUS,
    SECTION, Sheet, THIRD_ANGLE, View, WITH_HIDDEN,
};
use crate::paint::{PaintOptions, paint};
use crate::pins::{Lens, Want};
use crate::projection::{cache_from_json, cache_to_json};
use crate::scene::Scene;
use crate::{sheet_dxf, to_pdf, to_png, to_svg};

mod assysteps;
mod bendtable;
mod markup;
mod print;
mod richnote;
mod sectionparts;
mod standards;
mod symbols;
mod ties;
mod viewfx;
mod viewstyle;

const MODULE: &str = "drawing";
const CACHE: &str = "cache.json";
/// How far from a drawn corner a point may be and still be taken to mean it, in sheet millimetres.
const SNAP: f64 = 3.0;
/// The room left between views placed next to each other.
const GAP: f64 = 18.0;

// ------------------------------------------------------------------ state

#[derive(Default)]
struct DrawCache {
    generator: Generator,
    done: HashMap<String, (u64, Rc<Built>)>,
    /// The copies of open documents written for views: the generation each was written at.
    copies: HashMap<PathBuf, u64>,
}

/// A drawing generated: the drawing as it comes out (lines made, rows read, dimensions moved),
/// what each view looks like, and the files it was made from.
struct Built {
    files: Vec<(PathBuf, std::time::SystemTime)>,
    drawing: Drawing,
    state: State,
    report: DrawingReport,
    base: PathBuf,
    ctx: Context,
    /// What each sheet's first base view's model tells its title block.
    props: HashMap<i64, IndexMap<String, String>>,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn drawing_id(session: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = session.entry(doc)?;
    if entry.doc.kind != DocKind::Drawing {
        return Err(CommandError::new(
            "not_a_drawing",
            format!("`{id}` is a {}, not a drawing.", entry.doc.kind.as_str()),
        )
        .with_hint("This command works on drawings; make one with drawing.new."));
    }
    Ok(id.to_owned())
}

/// The folder the models' paths are relative to: where the drawing is saved, else the project folder.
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

/// Change the paths a drawing keeps *about* the models it shows (not the references that place the
/// views, which are relative already): the keys of `hashes`, the `component` of an annotation and
/// the `key` and `path` of a parts-list row. `f` gets each non-empty text.
fn map_model_paths(model: &mut serde_json::Map<String, Value>, f: &dyn Fn(&str) -> String) {
    let text = |v: &mut Value| {
        if let Some(t) = v.as_str().filter(|t| !t.is_empty()) {
            *v = Value::String(f(t));
        }
    };
    if let Some(Value::Object(h)) = model.get_mut("hashes") {
        let moved: serde_json::Map<String, Value> = std::mem::take(h)
            .into_iter()
            .map(|(k, v)| (f(&k), v))
            .collect();
        *h = moved;
    }
    let Some(Value::Array(sheets)) = model.get_mut("sheets") else {
        return;
    };
    for sheet in sheets {
        for a in sheet["annotations"].as_array_mut().into_iter().flatten() {
            if let Some(c) = a.get_mut("component") {
                text(c);
            }
        }
        for list in sheet["parts_lists"].as_array_mut().into_iter().flatten() {
            for row in list["rows"].as_array_mut().into_iter().flatten() {
                for field in ["key", "path"] {
                    if let Some(v) = row.get_mut(field) {
                        text(v);
                    }
                }
            }
        }
    }
}

/// The document's model with those paths made absolute again (in memory a drawing keeps the
/// absolute path of each model, as the old program did; the file keeps it from the drawing's
/// folder, see [`store`]).
fn model_in_memory(
    model: &serde_json::Map<String, Value>,
    base: &Path,
) -> serde_json::Map<String, Value> {
    let mut m = model.clone();
    map_model_paths(&mut m, &|t| {
        if Path::new(t).is_absolute() {
            t.to_owned()
        } else {
            sf_assembly::key_for(&base.join(t))
        }
    });
    m
}

fn load(session: &Session, doc: &str) -> Result<Drawing, CommandError> {
    let base = base_dir(session, doc)?;
    Ok(Drawing::from_model(&model_in_memory(
        &session.entry(Some(doc))?.1.doc.model,
        &base,
    )))
}

fn store(session: &mut Session, doc: &str, d: &Drawing) -> Result<(), CommandError> {
    // the paths about the models go into the file from the drawing's folder, never absolute (the
    // file is passed on, and an absolute path carries the maker's home folder and login name)
    let base = base_dir(session, doc)?;
    let model = &mut session.document_mut(Some(doc))?.model;
    d.write_into(model);
    map_model_paths(model, &|t| {
        if Path::new(t).is_absolute() {
            crate::generate::portable_key(Path::new(t), &base)
        } else {
            t.to_owned()
        }
    });
    Ok(())
}

/// Generate what needs it, on a copy of the document.
fn compute(session: &mut Session, doc: &str, force: bool) -> Result<Built, CommandError> {
    sf_kernel::init();
    let base = base_dir(session, doc)?;
    let (mut drawing, cache, file_name) = {
        let (_, entry) = session.entry(Some(doc))?;
        let d = Drawing::from_model(&model_in_memory(&entry.doc.model, &base));
        let cache = entry
            .doc
            .extra
            .get(CACHE)
            .map_or_else(Default::default, cache_from_json);
        let name = entry
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        (d, cache, name)
    };
    let mut state = state_from_cache(&drawing, &cache);
    refresh_open_copies(session, &drawing, &base);
    let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
    generator.library.take_seen();
    let report = generator.rebuild(&mut drawing, &mut state, &base, force);
    // what each sheet's title block asks of the model its first base view shows
    let mut props: HashMap<i64, IndexMap<String, String>> = HashMap::new();
    for sheet in &drawing.sheets {
        let Some(view) = sheet.base_view() else {
            continue;
        };
        if view.reference.path.is_empty() {
            continue;
        }
        let Some(path) = view.reference.resolve(&base).filter(|p| p.exists()) else {
            continue;
        };
        let variant = view.variant();
        let shape = generator
            .library
            .shape_posed(&path, 0, &serde_json::Map::new(), variant)
            .ok()
            .flatten();
        let mut document = sf_assembly::variants::read_variant(&path, variant).ok();
        // an assembly weighs what its parts weigh, each by its own material
        if let (Some(d), Some(p)) = (
            document
                .as_mut()
                .filter(|d| d.kind == DocKind::Assembly && own_density(&d.model).is_none()),
            shape.as_ref().and_then(|s| s.properties().ok()),
        ) && p.volume > 0.0
        {
            let grams = assembly_mass(
                &mut generator.library,
                &sf_assembly::Assembly::from_model(&d.model),
                path.parent().unwrap_or(Path::new("")),
                0,
            );
            let mut bare = std::collections::BTreeSet::new();
            sf_assembly::massprops::without_material(&path, variant, 0, &mut bare);
            match grams {
                Some(grams) if bare.is_empty() => d
                    .model
                    .insert("density".into(), json!(grams / p.volume * 1000.0)),
                Some(_) => d.model.insert(MASS_NOTE.into(), json!("no material")),
                None => d.model.insert(MASS_NOTE.into(), json!("unknown")),
            };
        }
        props.insert(
            sheet.id,
            model_properties(&path, shape.as_ref(), document.as_ref()),
        );
    }
    let files = generator.library.take_seen();
    session.ext::<DrawCache>().generator = generator;
    Ok(Built {
        files,
        drawing,
        state,
        report,
        base,
        ctx: Context::now(&file_name),
        props,
    })
}

/// The drawing generated once for each state it has been in (and each state its models have).
fn built(session: &mut Session, doc: Option<&str>) -> Result<(String, Rc<Built>), CommandError> {
    let id = drawing_id(session, doc)?;
    let generation = session.entry(Some(&id))?.1.generation;
    if let Some((g, b)) = session.ext::<DrawCache>().done.get(&id)
        && *g == generation
        && b.files.iter().all(|(path, stamp)| {
            std::fs::metadata(path)
                .and_then(|m| m.modified())
                .is_ok_and(|now| now == *stamp)
        })
    {
        return Ok((id, Rc::clone(b)));
    }
    let b = Rc::new(compute(session, &id, false)?);
    session
        .ext::<DrawCache>()
        .done
        .insert(id.clone(), (generation, Rc::clone(&b)));
    Ok((id, b))
}

/// After a change: generate what it needs and write the drawing and its lines into the document.
fn settle(session: &mut Session, doc: &str, force: bool) -> Result<Built, CommandError> {
    let b = compute(session, doc, force)?;
    store(session, doc, &b.drawing)?;
    session
        .document_mut(Some(doc))?
        .extra
        .insert(CACHE.to_owned(), cache_to_json(&cache_of(&b.state)));
    Ok(b)
}

// ------------------------------------------------------------------ what is said

fn props_json(p: &IndexMap<String, String>) -> Value {
    Value::Object(p.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

fn report_json(b: &Built) -> Value {
    let r = &b.report;
    json!({"ok": r.ok, "message": r.message(), "generated": r.generated, "cached": r.cached,
           "stale": r.stale, "missing": r.missing, "errors": r.errors, "warnings": r.warnings,
           "sick": follow::marked(&b.drawing), "not_tied": follow::untied(&b.drawing), "changed": r.changed})
}

fn view_json(b: &Built, d: &Drawing, sheet: &Sheet, v: &View) -> Value {
    let s = b.state.get(&v.id);
    let mut out = json!({
        "id": v.id, "kind": v.kind, "name": v.name, "label": v.label(), "parent": v.parent,
        "at": [v.x, v.y], "scale": d.view_scale(sheet, v), "display": d.view_display(sheet, v),
        "file": d.view_model(sheet, v).map(|m| m.reference.path.clone()),
    });
    if v.kind == BASE {
        out["orientation"] = json!(v.orientation);
        if let Some(variant) = v.variant() {
            out["variant"] = json!(variant);
        }
    }
    if v.kind == SECTION {
        out["cut"] = json!(v.cut);
        out["letter"] = json!(v.letter);
    }
    if v.kind == DETAIL {
        out["centre"] = json!(v.centre);
        out["radius"] = json!(v.radius);
        out["letter"] = json!(v.letter);
    }
    if let Some(tied) = follow::view_tied(v) {
        out["tied"] = json!(tied);
        out["sick"] = json!(follow::view_why(v).is_some());
        if let Some(why) = follow::view_why(v) {
            out["why"] = json!(why);
        }
    }
    if let Some(s) = s {
        if !s.error.is_empty() {
            out["error"] = json!(s.error);
        }
        if s.stale {
            out["stale"] = json!(true);
        }
        if let Some(p) = &s.projection {
            out["size"] = json!({"width": p.width(), "height": p.height()});
            out["lines"] = json!(p.lines.len());
            if !p.parts.is_empty() && matches!(v.kind.as_str(), SECTION | crate::model::BROKEN_OUT)
            {
                out["parts"] = sectionparts::parts_json(p);
            }
            if !p.warnings.is_empty() {
                out["warnings"] = json!(p.warnings);
            }
            // the thin lines of cosmetic threads, seen and hidden
            let (seen, hidden) = (
                p.of_kind(crate::threads::THREAD).len(),
                p.of_kind(crate::threads::THREAD_HIDDEN).len(),
            );
            if seen + hidden > 0 {
                out["thread_lines"] = json!({"seen": seen, "hidden": hidden});
            }
        }
    }
    out
}

fn note_json(d: &Drawing, sheet: &Sheet, n: &Annotation) -> Value {
    let scale = sheet.view(n.view).map_or(1.0, |v| d.view_scale(sheet, v));
    // a dimension across a break says how long the part is, not how long it is drawn
    let truth = sheet
        .view(n.view)
        .map_or_else(|| n.clone(), |v| crate::fx::with_true_length(v, n));
    let mut v = json!({"id": n.id, "kind": n.kind, "view": n.view, "points": n.points, "offset": n.offset,
                       "caption": truth.caption(scale), "anchored": n.anchored(),
                       "sick": n.sick || follow::note_why(n).is_some()});
    if n.kind == BALLOON {
        v["item"] = json!(d.balloon_number(sheet, n));
        v["component"] = json!(n.component);
    }
    if !n.axis.is_empty() {
        v["axis"] = json!(n.axis);
    }
    if let Some(t) = &n.tolerance {
        v["tolerance"] = t.to_json();
    }
    if !n.fit.is_empty() {
        v["fit"] = json!(n.fit);
    }
    if n.owner != 0 {
        v["table"] = json!(n.owner);
    }
    if n.kind == CENTRE_MARK {
        v["reach"] = json!(n.value);
    }
    if follow::follows(n) {
        v["tied"] = json!(follow::tied(n));
    }
    if let Some(why) = follow::note_why(n) {
        v["why"] = json!(why);
    }
    v
}

fn list_json(b: &Built, t: &PartsList) -> Value {
    let mut v = json!({"id": t.id, "at": [t.x, t.y], "corner": t.corner, "columns": t.columns, "recurse": t.recurse,
                       "rows": t.rows.iter().map(sf_assembly::Row::to_json).collect::<Vec<_>>()});
    if let Some(e) = b.state.lists.get(&t.id).filter(|e| !e.is_empty()) {
        v["error"] = json!(e);
    }
    v
}

fn sheet_json(b: &Built, sheet: &Sheet) -> Value {
    let d = &b.drawing;
    let (w, h) = sheet.extent();
    json!({"id": sheet.id, "name": sheet.name, "size": sheet.size, "orientation": sheet.orientation,
           "width": w, "height": h, "border": sheet.border, "title_block": sheet.title_block,
           "views": sheet.views.iter().map(|v| view_json(b, d, sheet, v)).collect::<Vec<_>>(),
           "annotations": sheet.annotations.iter().map(|n| note_json(d, sheet, n)).collect::<Vec<_>>(),
           "parts_lists": sheet.parts_lists.iter().map(|t| list_json(b, t)).collect::<Vec<_>>(),
           "tables": markup::tables_json(sheet)})
}

/// What a command that changed the drawing says: the report and where everything is.
fn effect(b: &Built, extra: Value) -> Output {
    let mut out = extra;
    out["report"] = report_json(b);
    out["sheets"] = Value::Array(b.drawing.sheets.iter().map(|s| sheet_json(b, s)).collect());
    let mut o = Output::new(out);
    if !b.report.ok {
        o = o.with_warning(format!("The drawing has a problem: {}", b.report.message()));
    }
    for w in &b.report.warnings {
        o = o.with_warning(format!("{w}."));
    }
    if let Some(m) = follow::marked_words(&follow::marked(&b.drawing)) {
        o = o.with_warning(format!(
            "{m}. They are drawn in the warning colour, and `report.sick` says why each is marked. Tie one to the model again with drawing.tie_annotation, or remove it and make it anew."
        ));
    }
    for c in &b.report.changed {
        o = o.with_warning(format!("{c}."));
    }
    for s in &b.report.stale {
        o = o.with_warning(format!(
            "{s} is out of date: its model has changed. Use drawing.update to redraw it."
        ));
    }
    o
}

// ------------------------------------------------------------------ naming things

/// A sheet, view, annotation or list, by its id (a number) or its name.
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

fn sheet_index(d: &Drawing, which: Option<&Ref>) -> Result<usize, CommandError> {
    let found = match which {
        None => d
            .sheets
            .iter()
            .position(|s| s.id == d.active_sheet)
            .or(if d.sheets.is_empty() { None } else { Some(0) }),
        Some(Ref::Id(i)) => d.sheets.iter().position(|s| s.id == *i),
        Some(Ref::Name(n)) => d.sheets.iter().position(|s| &s.name == n),
    };
    found.ok_or_else(|| {
        let names: Vec<String> = d
            .sheets
            .iter()
            .map(|s| format!("{} ({})", s.id, s.name))
            .collect();
        CommandError::new(
            "unknown_sheet",
            format!(
                "There is no sheet `{}`.",
                which.map_or(String::new(), ToString::to_string)
            ),
        )
        .with_hint(format!("The sheets are: {}.", names.join(", ")))
    })
}

fn view_index(sheet: &Sheet, which: &Ref) -> Result<usize, CommandError> {
    sheet
        .views
        .iter()
        .position(|v| match which {
            Ref::Id(i) => v.id == *i,
            Ref::Name(n) => &v.name == n || &v.label() == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = sheet
                .views
                .iter()
                .map(|v| format!("{} ({})", v.id, v.label()))
                .collect();
            CommandError::new(
                "unknown_view",
                format!("There is no view `{which}` on {}.", sheet.name),
            )
            .with_hint(format!("The views are: {}.", names.join(", ")))
        })
}

fn finite2(what: &str, v: [f64; 2]) -> Result<(), CommandError> {
    if v.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(invalid(format!("{what} must be two numbers.")))
    }
}

// ------------------------------------------------------------------ the document

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {
    /// The drawing's title, for the title block.
    title: Option<String>,
    /// The standard: `ISO` (first-angle projection) or `ANSI` (third angle). `ISO` when left out.
    standard: Option<String>,
    /// The first sheet's size: A0 to A4, Letter, Legal, Tabloid, ANSI C, D, E. `A3` when left out.
    size: Option<String>,
    /// `landscape` (the default) or `portrait`.
    orientation: Option<String>,
}

fn size_known(size: &str) -> bool {
    crate::layout::SHEET_SIZES
        .iter()
        .any(|(n, _, _)| *n == size)
        || size == "Custom"
}

fn check_size(size: &str) -> Result<(), CommandError> {
    if size_known(size) {
        return Ok(());
    }
    let names: Vec<&str> = crate::layout::SHEET_ORDER.to_vec();
    Err(invalid(format!("There is no sheet size `{size}`."))
        .with_hint(format!("The sizes are: {}.", names.join(", "))))
}

fn check_orientation(o: &str) -> Result<(), CommandError> {
    if o == LANDSCAPE || o == PORTRAIT {
        Ok(())
    } else {
        Err(invalid("The orientation is `landscape` or `portrait`."))
    }
}

fn new_drawing(s: &mut Session, i: NewInput) -> CommandResult {
    let standard = i.standard.unwrap_or_else(|| "ISO".into());
    if !crate::standards::is_standard(&standard) {
        return Err(invalid(
            "The standard is `ISO` or `DIN` (first angle) or `ANSI` (third angle).",
        ));
    }
    let size = i.size.unwrap_or_else(|| "A3".into());
    check_size(&size)?;
    let orientation = i.orientation.unwrap_or_else(|| LANDSCAPE.into());
    check_orientation(&orientation)?;
    let mut doc = Document::new(DocKind::Drawing);
    doc.model.insert("format_version".into(), json!(1));
    doc.model.insert("parameters".into(), json!([]));
    doc.model.insert("rules".into(), json!([]));
    doc.model.insert("material".into(), json!("Generic"));
    let mut d = Drawing::new();
    d.standard = standard;
    d.properties
        .insert("Title".into(), i.title.unwrap_or_default());
    d.add_sheet(&size, &orientation, "");
    d.write_into(&mut doc.model);
    doc.extra
        .insert(CACHE.to_owned(), cache_to_json(&Default::default()));
    let id = s.add_document(doc, None);
    Ok(Output::new(
        json!({"doc": id, "kind": "drawing", "angle": d.angle()}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PropertiesInput {
    /// The drawing's id. The active document when left out.
    doc: Option<String>,
    title: Option<String>,
    author: Option<String>,
    company: Option<String>,
    revision: Option<String>,
    /// The date in the title block. Today's when left out (the default).
    date: Option<String>,
    /// `ISO` (first angle) or `ANSI` (third angle): where a projected view goes.
    standard: Option<String>,
}

fn set_properties(session: &mut Session, i: PropertiesInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    for (k, v) in [
        ("Title", i.title),
        ("Author", i.author),
        ("Company", i.company),
        ("Revision", i.revision),
        ("Date", i.date),
    ] {
        if let Some(v) = v {
            d.properties.insert(k.to_owned(), v);
            // (a field of a sheet typed under the same name would still win over it)
            for sheet in &mut d.sheets {
                sheet.field_values.shift_remove(&format!("Drawing.{k}"));
            }
        }
    }
    if let Some(s) = i.standard {
        if !crate::standards::is_standard(&s) {
            return Err(invalid(
                "The standard is `ISO` or `DIN` (first angle) or `ANSI` (third angle).",
            ));
        }
        d.standard = s;
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"properties": props_json(&b.drawing.properties)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SheetInput {
    doc: Option<String>,
    /// The sheet, by id or name. The active one when left out (and for `add_sheet`, the new one).
    sheet: Option<Ref>,
    name: Option<String>,
    /// A0 to A4, Letter, Legal, Tabloid, ANSI C, D, E.
    size: Option<String>,
    /// `landscape` or `portrait`.
    orientation: Option<String>,
    /// The frame's name (`Standard`), or "" for none.
    border: Option<String>,
    /// The title block's name (`Standard`), or "" for none.
    title_block: Option<String>,
}

fn add_sheet(session: &mut Session, i: SheetInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let size = i.size.unwrap_or_else(|| "A3".into());
    check_size(&size)?;
    let orientation = i.orientation.unwrap_or_else(|| LANDSCAPE.into());
    check_orientation(&orientation)?;
    if let Some(n) = &i.name
        && d.sheets.iter().any(|s| &s.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A sheet is already called `{n}`."),
        ));
    }
    let id = d.add_sheet(&size, &orientation, i.name.as_deref().unwrap_or(""));
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"sheet": id})))
}

fn set_sheet(session: &mut Session, i: SheetInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    if let Some(s) = &i.size {
        check_size(s)?;
    }
    if let Some(o) = &i.orientation {
        check_orientation(o)?;
    }
    if let Some(n) = &i.name
        && d.sheets
            .iter()
            .enumerate()
            .any(|(k, s)| k != at && &s.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A sheet is already called `{n}`."),
        ));
    }
    for (what, v, has) in [
        (
            "border",
            &i.border,
            d.borders.keys().cloned().collect::<Vec<_>>(),
        ),
        (
            "title block",
            &i.title_block,
            d.title_blocks.keys().cloned().collect::<Vec<_>>(),
        ),
    ] {
        if let Some(v) = v
            && !v.is_empty()
            && !has.contains(v)
        {
            return Err(invalid(format!("There is no {what} `{v}`."))
                .with_hint(format!("It has: {}.", has.join(", "))));
        }
    }
    let sheet = &mut d.sheets[at];
    if let Some(n) = i.name {
        sheet.name = n;
    }
    if let Some(s) = i.size {
        if let Some((_, w, h)) = crate::layout::SHEET_SIZES.iter().find(|(n, _, _)| *n == s) {
            sheet.custom = vec![*w, *h];
        }
        sheet.size = s;
    }
    if let Some(o) = i.orientation {
        sheet.orientation = o;
    }
    if let Some(b) = i.border {
        sheet.border = b;
    }
    if let Some(t) = i.title_block {
        sheet.title_block = t;
    }
    let id = sheet.id;
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"sheet": id})))
}

fn remove_sheet(session: &mut Session, i: SheetInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    if d.sheets.len() <= 1 {
        return Err(
            CommandError::new("last_sheet", "A drawing keeps at least one sheet.")
                .with_hint("Add another with drawing.add_sheet first."),
        );
    }
    let gone = d.sheets.remove(at);
    if d.active_sheet == gone.id {
        d.active_sheet = d.sheets[0].id;
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"removed": gone.name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The title block field to answer: a prompted field's name, or any property key such as `Model.Material`. The drawing's own words (`Drawing.Title`, `Drawing.Author`, `Drawing.Company`, `Drawing.Revision`, `Drawing.Date`) are the drawing's properties, the same ones `drawing.set_properties` writes and the window's title block panel shows.
    name: String,
    /// What it should say. Empty takes the answer back.
    value: String,
}

/// The title block words that are properties of the drawing (`Drawing.Title` ...).
const DRAWING_WORDS: [&str; 5] = ["Title", "Author", "Company", "Revision", "Date"];

fn set_field(session: &mut Session, i: FieldInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    if let Some(key) = i.name.strip_prefix("Drawing.")
        && DRAWING_WORDS.contains(&key)
    {
        // The drawing's own words (title, author, company, revision, date) have one place: the
        // drawing's properties, which the title block and the window's panel both read. Written
        // as a field of the sheet they showed in the block but not in the panel.
        let value = if i.value.is_empty() {
            Drawing::new()
                .properties
                .get(key)
                .cloned()
                .unwrap_or_default()
        } else {
            i.value
        };
        d.properties.insert(key.to_owned(), value);
        for sheet in &mut d.sheets {
            sheet.field_values.shift_remove(&i.name);
        }
    } else if i.value.is_empty() {
        d.sheets[at].field_values.shift_remove(&i.name);
    } else {
        d.sheets[at].field_values.insert(i.name.clone(), i.value);
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"sheet": b.drawing.sheets[at].id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RestFieldInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// Where the label goes in the title block, in millimetres from the block's bottom left corner. `[62, 31.5]` when left out (the value follows 24 mm to the right).
    at: Option<[f64; 2]>,
    /// The label in front of the value. `OTHER SURFACES` when left out.
    label: Option<String>,
    /// True takes the two fields out of the title block again.
    remove: Option<bool>,
}

/// The names of the two fields that show the rest roughness in a title block.
const REST_LABEL: &str = "rest_label";
const REST_VALUE: &str = "rest_roughness";

fn link_rest_roughness(session: &mut Session, i: RestFieldInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let block_name = d.sheets[at].title_block.clone();
    let Some(block) = d.title_blocks.get_mut(&block_name) else {
        return Err(invalid(format!(
            "The sheet has no title block (`{block_name}`): give it one with drawing.set_sheet."
        )));
    };
    let linked = block
        .fields
        .iter()
        .any(|f| f.kind == crate::model::PROPERTY && f.text == crate::REST_ROUGHNESS);
    let mut warning = None;
    if i.remove == Some(true) {
        block
            .fields
            .retain(|f| f.name != REST_LABEL && f.name != REST_VALUE);
    } else if !linked {
        let [x, y] = i.at.unwrap_or([62.0, 31.5]);
        let label = i.label.unwrap_or_else(|| "OTHER SURFACES".into());
        let label = label.trim();
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.0
            || y < 0.0
            || x > block.width
            || y > block.height
        {
            return Err(invalid(format!(
                "The label must lie inside the title block ({} x {} mm); `at` was [{x}, {y}].",
                block.width, block.height
            )));
        }
        let h = 2.5;
        block.fields.push(crate::model::TextField::new(
            REST_LABEL,
            crate::model::STATIC,
            label,
            x,
            y,
            h,
            false,
        ));
        block.fields.push(crate::model::TextField::new(
            REST_VALUE,
            crate::model::PROPERTY,
            crate::REST_ROUGHNESS,
            x + crate::text_width(label, h, false) + 2.0,
            y,
            3.5,
            true,
        ));
    }
    if i.remove != Some(true)
        && crate::symbols::rest_roughness(&d.sheets[at].annotations).is_empty()
    {
        warning = Some(
            "The sheet has no \"all other surfaces\" roughness symbol with a value yet: add one with drawing.add_surface_texture and `others`, and the title block shows its Ra.",
        );
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    let mut out = json!({"sheet": b.drawing.sheets[at].id, "linked": i.remove != Some(true),
        "already": linked && i.remove != Some(true),
        "value": crate::symbols::rest_roughness(&b.drawing.sheets[at].annotations)});
    if let Some(w) = warning {
        out["warning"] = json!(w);
    }
    Ok(effect(&b, out))
}

// ------------------------------------------------------------------ views

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// A model seen from a direction (give `file`).
    Base,
    /// A view turned a quarter from its parent, put on the side given (give `parent`).
    Projected,
    /// The model cut open on a line drawn across the parent.
    Section,
    /// A circle of the parent, enlarged.
    Detail,
    /// Square onto a face whose edge is at an angle on the parent.
    Auxiliary,
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Side {
    Right,
    Left,
    Above,
    Below,
    /// Up and to the right: the isometric.
    Diagonal,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ViewInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    kind: Kind,
    /// Which variant of the file's family table a base view shows. As the file has it when left out.
    variant: Option<String>,
    /// The part or assembly a base view shows: a file, relative to the project folder or absolute; or `open:<id>` (`open:<id>|<name>` to name it) for an open document that has no file yet (a copy of it is drawn, and follows its changes).
    file: Option<String>,
    /// The view this one comes from (a projected, section, detail or auxiliary view), by id or name.
    parent: Option<Ref>,
    /// A base view's direction: `front`, `back`, `left`, `right`, `top`, `bottom`, `iso`. `front` when left out.
    orientation: Option<String>,
    /// Or an own direction to look along, and which way is up on the paper.
    direction: Option<[f64; 3]>,
    up: Option<[f64; 3]>,
    /// Which side of its parent a projected view goes. `below` when left out.
    side: Option<Side>,
    /// Where the middle of the view goes on the sheet, in millimetres from its lower left corner. Found when left out.
    at: Option<[f64; 2]>,
    /// 1 is full size, 0.5 half. Its parent's when left out.
    scale: Option<f64>,
    /// `visible` (only what can be seen) or `hidden` (hidden lines dashed). Its parent's when left out.
    display: Option<String>,
    name: Option<String>,
    /// A section's cut line `[x1, y1, x2, y2]` in millimetres on the parent, from the parent's middle. Across its middle, left to right, when left out.
    cut: Option<[f64; 4]>,
    /// A detail's circle: its middle on the parent, in millimetres from the parent's middle, and its radius.
    centre: Option<[f64; 2]>,
    radius: Option<f64>,
    /// An auxiliary view's edge angle on the parent, in degrees.
    angle: Option<f64>,
    /// Fill the faces a section cut through. True when left out.
    hatch: Option<bool>,
    /// The fill: steel, aluminium, plastic, plywood, concrete, glass, solid, none. What the model is made of when left out.
    hatch_pattern: Option<String>,
}

fn file_ref(
    session: &Session,
    doc: &str,
    file: &str,
) -> Result<sf_assembly::ComponentRef, CommandError> {
    if let Some(rest) = file.strip_prefix("open:") {
        return open_ref(session, doc, rest);
    }
    let target = session.resolve_path(file, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give a part or assembly file, relative to the project folder or absolute."));
    }
    let kind = sf_assembly::read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?
        .kind;
    if !matches!(kind, DocKind::Part | DocKind::Assembly) {
        return Err(CommandError::new(
            "not_drawable",
            format!(
                "{} is a {}, which has no body to draw.",
                target.display(),
                kind.as_str()
            ),
        )
        .with_hint("Only parts and assemblies can be drawn."));
    }
    let base = base_dir(session, doc)?;
    let name = target
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let label = target
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(sf_assembly::ComponentRef {
        path: sf_io::paths::relative_path(&target, &base),
        name,
        label,
        ..sf_assembly::ComponentRef::default()
    })
}

/// Where the copies of open documents that have no file yet are kept, for the drawings that show
/// them. One folder for each document (its id), so that a copy keeps the name of its document.
fn open_models_folder() -> PathBuf {
    std::env::temp_dir().join(format!("norseparacad-open-models-{}", std::process::id()))
}

/// Write the copy of an open document that a drawing shows.
fn write_open_copy(session: &Session, id: &str, target: &Path) -> Result<(), CommandError> {
    let (_, entry) = session.entry(Some(id))?;
    let mut copy = entry.doc.clone();
    if copy.kind == DocKind::Assembly {
        // its parts are found from where it will be, as when it is saved elsewhere
        let from = session
            .project_dir
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let to = target.parent().map(Path::to_path_buf).unwrap_or_default();
        copy.references = sf_io::paths::rebase_assembly(&mut copy.model, &from, &to);
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| CommandError::new("file_error", format!("{}: {e}", dir.display())))?;
    }
    sf_io::sforge::write(target, &copy).map_err(|e| CommandError::new("file_error", e.to_string()))
}

/// A reference to an open document by its id (`open:<id>` or `open:<id>|<name>`): a copy of it is
/// written and drawn, so a part nobody has saved yet can have a drawing.
fn open_ref(
    session: &Session,
    doc: &str,
    spec: &str,
) -> Result<sf_assembly::ComponentRef, CommandError> {
    let (id, name) = spec.split_once('|').unwrap_or((spec, ""));
    let (_, entry) = session.entry(Some(id))?;
    if !matches!(entry.doc.kind, DocKind::Part | DocKind::Assembly) {
        return Err(CommandError::new(
            "not_drawable",
            format!(
                "`{id}` is a {}, which has no body to draw.",
                entry.doc.kind.as_str()
            ),
        )
        .with_hint("Only parts and assemblies can be drawn."));
    }
    let name = if name.trim().is_empty() {
        entry
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(|| id.to_owned(), |n| n.to_string_lossy().into_owned())
    } else {
        name.trim().trim_end_matches(".sforge").to_owned()
    };
    let name: String = name
        .chars()
        .map(|c| if "/\\:".contains(c) { '_' } else { c })
        .collect();
    let target = open_models_folder().join(id).join(format!("{name}.sforge"));
    write_open_copy(session, id, &target)?;
    let base = base_dir(session, doc)?;
    Ok(sf_assembly::ComponentRef {
        path: sf_io::paths::relative_path(&target, &base),
        name: format!("{name}.sforge"),
        label: name,
        ..sf_assembly::ComponentRef::default()
    })
}

/// Write the copies again of the open documents a drawing shows, for those that changed since the
/// copy was written, so the drawing follows them.
fn refresh_open_copies(session: &mut Session, drawing: &Drawing, base: &Path) {
    let folder = open_models_folder();
    let mut done = std::mem::take(&mut session.ext::<DrawCache>().copies);
    for sheet in &drawing.sheets {
        for view in &sheet.views {
            if view.reference.path.is_empty() {
                continue;
            }
            let Some(path) = view.reference.resolve(base) else {
                continue;
            };
            if !path.starts_with(&folder) {
                continue;
            }
            let Some(id) = path
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned())
            else {
                continue;
            };
            let Ok((_, entry)) = session.entry(Some(&id)) else {
                continue;
            };
            let generation = entry.generation;
            if done.get(&path) == Some(&generation) && path.exists() {
                continue;
            }
            if write_open_copy(session, &id, &path).is_ok() {
                done.insert(path, generation);
            }
        }
    }
    session.ext::<DrawCache>().copies = done;
}

/// A view's middle if it is not told: a base view in the middle of the frame, anything else
/// beside its parent.
fn frame_middle(d: &Drawing, sheet: &Sheet) -> (f64, f64) {
    let (w, h) = sheet.extent();
    let f = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |b| b.frame(w, h));
    ((f.0 + f.2) / 2.0, (f.1 + f.3) / 2.0)
}

/// Make a base view show a variant of its file (an empty name: the file as it is).
fn show_variant(
    session: &Session,
    doc: &str,
    v: &mut View,
    variant: Option<&str>,
) -> Result<(), CommandError> {
    let Some(name) = variant.map(str::trim) else {
        return Ok(());
    };
    if v.kind != BASE {
        return Err(invalid(
            "Only a base view has a `variant`: the views made from it show the same one.",
        ));
    }
    if name.is_empty() {
        v.extra.remove(VARIANT_KEY);
        return Ok(());
    }
    let path = v
        .reference
        .resolve(&base_dir(session, doc)?)
        .ok_or_else(|| invalid("The file cannot be found."))?;
    sf_assembly::variants::read_variant(&path, Some(name))
        .map_err(|e| CommandError::new("unknown_variant", e.0))?;
    v.extra.insert(VARIANT_KEY.into(), json!(name));
    Ok(())
}

fn add_view(session: &mut Session, i: ViewInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let (_, prior) = built(session, Some(&doc))?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    if i.variant.is_some() && i.kind != Kind::Base {
        return Err(invalid(
            "Only a base view has a `variant`: the views made from it show the same one.",
        ));
    }
    if let Some(p) = i.at {
        finite2("`at`", p)?;
    }
    if i.scale.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
        return Err(invalid("`scale` must be more than zero (1 is full size)."));
    }
    if let Some(dp) = &i.display
        && dp != "visible"
        && dp != "hidden"
    {
        return Err(invalid("`display` is `visible` or `hidden`."));
    }
    let kind = match i.kind {
        Kind::Base => BASE,
        Kind::Projected => PROJECTED,
        Kind::Section => SECTION,
        Kind::Detail => DETAIL,
        Kind::Auxiliary => AUXILIARY,
    };
    let mut v = View::new(kind);
    v.scale = i.scale.unwrap_or(0.0);
    v.display = i.display.unwrap_or_default();
    v.name = i.name.clone().unwrap_or_default();
    let sheet = &d.sheets[at];
    if let Some(n) = &i.name
        && sheet.views.iter().any(|x| &x.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A view is already called `{n}`."),
        ));
    }
    let parent = match (&i.parent, i.kind) {
        (_, Kind::Base) => {
            if i.parent.is_some() {
                return Err(invalid("A base view has no parent: give `file` instead."));
            }
            None
        }
        (None, _) => {
            return Err(invalid(format!(
                "A {kind} view comes from another view: give `parent`."
            ))
            .with_hint("List the views with drawing.info."));
        }
        (Some(p), _) => Some(sheet.views[view_index(sheet, p)?].clone()),
    };
    let parent_box = parent
        .as_ref()
        .and_then(|p| prior.state.get(&p.id))
        .and_then(|s| s.projection.as_ref())
        .map_or((-20.0, -20.0, 20.0, 20.0), |p| p.bounds);
    match i.kind {
        Kind::Base => {
            let Some(file) = &i.file else {
                return Err(invalid("A base view shows a model: give `file`."));
            };
            v.reference = file_ref(session, &doc, file)?;
            show_variant(session, &doc, &mut v, i.variant.as_deref())?;
            v.orientation = i.orientation.clone().unwrap_or_else(|| "front".into());
            if crate::hlr::orientation(&v.orientation).is_none() {
                let names: Vec<&str> = crate::hlr::ORIENTATIONS.iter().map(|o| o.0).collect();
                return Err(
                    invalid(format!("There is no direction `{}`.", v.orientation))
                        .with_hint(format!("The directions are: {}.", names.join(", "))),
                );
            }
            if let (Some(dir), Some(up)) = (i.direction, i.up) {
                v.direction = dir.to_vec();
                v.up = up.to_vec();
            } else if i.direction.is_some() || i.up.is_some() {
                return Err(invalid("An own direction needs both `direction` and `up`."));
            }
            let m = frame_middle(&d, sheet);
            (v.x, v.y) = i.at.map_or(m, |p| (p[0], p[1]));
        }
        Kind::Projected => {
            let p = parent.as_ref().expect("checked");
            let (dx, dy) = match i.side.unwrap_or(Side::Below) {
                Side::Right => (1.0, 0.0),
                Side::Left => (-1.0, 0.0),
                Side::Above => (0.0, 1.0),
                Side::Below => (0.0, -1.0),
                Side::Diagonal => (1.0, 1.0),
            };
            // a first place that says which way it was dragged; settled once it has a size
            (v.x, v.y) =
                i.at.map_or((p.x + dx * GAP, p.y + dy * GAP), |a| (a[0], a[1]));
            v.parent = p.id;
        }
        Kind::Section => {
            let p = parent.as_ref().expect("checked");
            v.parent = p.id;
            v.letter = d.next_letter();
            v.cut = i.cut.map_or_else(
                || vec![parent_box.0 - 4.0, 0.0, parent_box.2 + 4.0, 0.0],
                |c| c.to_vec(),
            );
            v.hatch = i.hatch.unwrap_or(true);
            v.hatch_pattern = i.hatch_pattern.clone().unwrap_or_default();
            sectionparts::start(&d, sheet, p, &mut v, &base_dir(session, &doc)?);
            (v.x, v.y) =
                i.at.map_or((p.x, p.y - (parent_box.3 - parent_box.1) - 30.0), |a| {
                    (a[0], a[1])
                });
        }
        Kind::Detail => {
            let p = parent.as_ref().expect("checked");
            v.parent = p.id;
            v.letter = d.next_letter();
            let radius = i.radius.unwrap_or_else(|| {
                6.0_f64.max((parent_box.2 - parent_box.0).min(parent_box.3 - parent_box.1) * 0.22)
            });
            if radius <= 0.0 {
                return Err(invalid("`radius` must be more than zero."));
            }
            v.radius = radius;
            v.centre = i.centre.map_or_else(
                || busiest_spot(&prior, parent.as_ref().map(|p| p.id), parent_box, radius),
                |c| c.to_vec(),
            );
            if i.scale.is_none() {
                v.scale = d.view_scale(sheet, p) * 2.0;
            }
            (v.x, v.y) = i.at.map_or(
                (
                    p.x + (parent_box.2 - parent_box.0) / 2.0 + radius * 2.0 + 30.0,
                    p.y,
                ),
                |a| (a[0], a[1]),
            );
        }
        Kind::Auxiliary => {
            let p = parent.as_ref().expect("checked");
            v.parent = p.id;
            // (the edge angle is kept in the radius, as the file has always done)
            v.radius = i.angle.ok_or_else(|| {
                invalid(
                    "An auxiliary view needs `angle`, the edge's angle on the parent in degrees.",
                )
            })?;
            (v.x, v.y) = i.at.map_or(
                (p.x + (parent_box.2 - parent_box.0) + GAP * 2.0, p.y),
                |a| (a[0], a[1]),
            );
        }
    }
    v.id = d.new_id();
    if v.name.is_empty() {
        v.name = unique_view_name(&d.sheets[at], kind);
    }
    if matches!(i.kind, Kind::Section | Kind::Detail) {
        tie_view(session, &prior, &mut d, at, &mut v);
    }
    let (id, auto_place) = (v.id, i.at.is_none() && i.kind == Kind::Projected);
    let scale_free = i.scale.is_none();
    let find_room =
        i.at.is_none() && matches!(i.kind, Kind::Section | Kind::Detail | Kind::Auxiliary);
    d.sheets[at].views.push(v);
    let side = i.side.unwrap_or(Side::Below);
    store(session, &doc, &d)?;
    let mut b = settle(session, &doc, false)?;
    if auto_place {
        // now that it has a size, put it beside its parent with a gap
        let (sid, parent_id) = (
            b.drawing.sheets[at].id,
            b.drawing.sheets[at].view(id).map_or(0, |x| x.parent),
        );
        let size = |vid: i64| {
            b.state
                .get(&vid)
                .and_then(|s| s.projection.as_ref())
                .map(|p| (p.width(), p.height()))
        };
        if let (Some((cw, ch)), Some((pw, ph))) = (size(id), size(parent_id)) {
            let p = b.drawing.sheets[at]
                .view(parent_id)
                .map(|p| (p.x, p.y))
                .unwrap_or((0.0, 0.0));
            let (x, y) = match side {
                Side::Right => (p.0 + pw / 2.0 + cw / 2.0 + GAP, p.1),
                Side::Left => (p.0 - pw / 2.0 - cw / 2.0 - GAP, p.1),
                Side::Above => (p.0, p.1 + ph / 2.0 + ch / 2.0 + GAP),
                Side::Below => (p.0, p.1 - ph / 2.0 - ch / 2.0 - GAP),
                Side::Diagonal => (
                    p.0 + pw / 2.0 + cw / 2.0 + GAP,
                    p.1 + ph / 2.0 + ch / 2.0 + GAP,
                ),
            };
            let mut d2 = b.drawing.clone();
            if let Some(v) = d2.sheets[at].views.iter_mut().find(|v| v.id == id) {
                (v.x, v.y) = (x, y);
            }
            let _ = sid;
            store(session, &doc, &d2)?;
            b = settle(session, &doc, false)?;
        }
    }
    if auto_place && !view_is_clear(&b, at, id) {
        // the side it was asked for is taken (the title block, the frame, another view): the free
        // place nearest that side; if the sheet has none, the view gets smaller until it fits,
        // as a base view with no scale does
        let wanted = b.drawing.sheets[at].view(id).map(|v| (v.x, v.y));
        let mut spot = free_spot(&b, at, id, wanted);
        let mut tries = 0;
        while spot.is_none() && tries < 12 && scale_free {
            tries += 1;
            let mut d2 = b.drawing.clone();
            let sheet = &d2.sheets[at];
            let Some(v) = sheet.view(id) else { break };
            let now = d2.view_scale(sheet, v);
            if let Some(v) = d2.sheets[at].views.iter_mut().find(|v| v.id == id) {
                v.scale = now * 0.8;
            }
            store(session, &doc, &d2)?;
            forget_lines(session, &doc, &[id])?;
            b = settle(session, &doc, false)?;
            spot = free_spot(&b, at, id, wanted);
        }
        if let Some((x, y)) = spot {
            let mut d2 = b.drawing.clone();
            if let Some(v) = d2.sheets[at].views.iter_mut().find(|v| v.id == id) {
                (v.x, v.y) = (x, y);
            }
            store(session, &doc, &d2)?;
            b = settle(session, &doc, false)?;
        }
    }
    if find_room {
        // a place on the sheet no other view is in, as near its parent as there is room; if the
        // sheet has none at this scale, the view gets smaller until it fits (as a projected view
        // does), unless a scale was asked for. A section, a detail or an auxiliary view is never
        // left at its first guess, which can be beyond the edge of the paper. A detail (twice its
        // parent's scale when nobody said) gets no smaller than its parent: below that it would
        // show less than the parent itself, and it is kept inside the frame instead.
        let mut spot = free_spot(&b, at, id, None);
        let mut tries = 0;
        let floor = (i.kind == Kind::Detail)
            .then(|| {
                let sheet = &b.drawing.sheets[at];
                let parent = sheet.view(id).and_then(|v| sheet.view(v.parent))?;
                Some(b.drawing.view_scale(sheet, parent))
            })
            .flatten()
            .unwrap_or(0.0);
        while spot.is_none() && tries < 12 && scale_free {
            tries += 1;
            let mut d2 = b.drawing.clone();
            let sheet = &d2.sheets[at];
            let Some(v) = sheet.view(id) else { break };
            let now = d2.view_scale(sheet, v);
            if now <= floor + 1e-9 {
                break;
            }
            if let Some(v) = d2.sheets[at].views.iter_mut().find(|v| v.id == id) {
                v.scale = (now * 0.8).max(floor);
            }
            store(session, &doc, &d2)?;
            forget_lines(session, &doc, &[id])?;
            b = settle(session, &doc, false)?;
            spot = free_spot(&b, at, id, None);
        }
        if spot.is_none()
            && let Some((cw, ch)) = view_size(&b, id)
            && let Some(me) = b.drawing.sheets[at].view(id)
        {
            // no free place at all: at least keep it on the paper, inside the frame
            let frame = obstacles(&b, at, Some(id), None, false).0;
            let x = me.x.clamp(
                frame.0 + cw / 2.0,
                (frame.2 - cw / 2.0).max(frame.0 + cw / 2.0),
            );
            let y = me.y.clamp(
                frame.1 + ch / 2.0,
                (frame.3 - ch / 2.0).max(frame.1 + ch / 2.0),
            );
            spot = Some((x, y));
        }
        if let Some((x, y)) = spot {
            let mut d2 = b.drawing.clone();
            if let Some(v) = d2.sheets[at].views.iter_mut().find(|v| v.id == id) {
                (v.x, v.y) = (x, y);
            }
            store(session, &doc, &d2)?;
            b = settle(session, &doc, false)?;
        }
    }
    Ok(effect(&b, json!({"view": id})))
}

/// Tie the cut line of a section or the circle of a detail to what it goes through or round on its
/// parent, so that it goes with the model.
fn tie_view(session: &mut Session, prior: &Built, d: &mut Drawing, at: usize, v: &mut View) {
    let tier = prior.drawing.sheet(d.sheets[at].id).and_then(|s| {
        let parent = s.view(v.parent)?;
        tier_of(session, prior, s, parent)
    });
    let Some(t) = tier else {
        follow::accept_view(v);
        return;
    };
    let tied = if v.kind == SECTION {
        follow::tie_cut(v, &t.marks, &t.lens)
    } else {
        t.marks
            .shape()
            .is_some_and(|s| follow::tie_circle(v, &t.marks, s, &t.lens, false))
    };
    if tied {
        follow::remember(d, t.origin, &t.marks);
    }
}

/// Where a detail circle of the radius is best put when nobody said: the middle or a corner of
/// the parent, whichever has most of the drawn lines inside it.
fn busiest_spot(
    prior: &Built,
    parent: Option<i64>,
    b: (f64, f64, f64, f64),
    radius: f64,
) -> Vec<f64> {
    let middle = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
    let (ix, iy) = (radius.min((b.2 - b.0) / 2.0), radius.min((b.3 - b.1) / 2.0));
    let candidates = [
        middle,
        (b.0 + ix, b.1 + iy),
        (b.2 - ix, b.1 + iy),
        (b.0 + ix, b.3 - iy),
        (b.2 - ix, b.3 - iy),
    ];
    let lines = parent
        .and_then(|p| prior.state.get(&p))
        .and_then(|s| s.projection.as_ref())
        .map(|p| &p.lines);
    let count = |c: (f64, f64)| {
        lines.map_or(0, |ls| {
            ls.iter()
                .flat_map(|l| l.points.iter())
                .filter(|p| (p.0 - c.0).hypot(p.1 - c.1) <= radius)
                .count()
        })
    };
    let best = candidates
        .iter()
        .copied()
        .max_by_key(|c| count(*c))
        .unwrap_or(middle);
    vec![best.0, best.1]
}

/// Forget the lines of some views, so that they are drawn again (their scale changed).
fn forget_lines(session: &mut Session, doc: &str, ids: &[i64]) -> Result<(), CommandError> {
    let mut cache = session
        .entry(Some(doc))?
        .1
        .doc
        .extra
        .get(CACHE)
        .map_or_else(Default::default, cache_from_json);
    for i in ids {
        cache.shift_remove(i);
    }
    session
        .document_mut(Some(doc))?
        .extra
        .insert(CACHE.to_owned(), cache_to_json(&cache));
    Ok(())
}

/// (left, bottom, right, top) on the sheet, in millimetres.
type Rect = (f64, f64, f64, f64);

/// The frame of a sheet and the boxes a new view or table must keep clear of (left, bottom,
/// right, top): the other views (with room for their labels), the title block, the parts lists
/// and the tables. `skip_view` and `skip_list` leave one view or parts list out (the one being
/// placed).
fn obstacles(
    b: &Built,
    sheet_at: usize,
    skip_view: Option<i64>,
    skip_list: Option<i64>,
    tight_title: bool,
) -> (Rect, Vec<Rect>) {
    let sheet = &b.drawing.sheets[sheet_at];
    let (w, h) = sheet.extent();
    let frame = b
        .drawing
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |f| f.frame(w, h));
    let mut taken: Vec<(f64, f64, f64, f64)> = Vec::new();
    for v in sheet.views.iter().filter(|v| Some(v.id) != skip_view) {
        if let Some((vw, vh)) = view_size(b, v.id) {
            taken.push((
                v.x - vw / 2.0 - 6.0,
                v.y - vh / 2.0 - 14.0,
                v.x + vw / 2.0 + 6.0,
                v.y + vh / 2.0 + 6.0,
            ));
        }
    }
    if let Some(t) = b.drawing.title_blocks.get(&sheet.title_block) {
        // (a table is put right above the title block, with only its own gap between them)
        let m = if tight_title { 0.0 } else { 6.0 };
        taken.push((
            frame.2 - t.width - m,
            frame.1,
            frame.2,
            frame.1 + t.height + m,
        ));
    }
    for t in sheet.parts_lists.iter().filter(|t| Some(t.id) != skip_list) {
        let (x0, y0, x1, y1) = t.bounds();
        taken.push((x0 - 4.0, y0 - 4.0, x1 + 4.0, y1 + 4.0));
    }
    for t in &sheet.tables {
        let (x0, y0, x1, y1) = t.bounds();
        taken.push((x0 - 4.0, y0 - 4.0, x1 + 4.0, y1 + 4.0));
    }
    (frame, taken)
}

fn view_size(b: &Built, vid: i64) -> Option<(f64, f64)> {
    b.state
        .get(&vid)
        .and_then(|s| s.projection.as_ref())
        .map(|p| (p.width(), p.height()))
}

fn boxes_clear(r: (f64, f64, f64, f64), taken: &[(f64, f64, f64, f64)]) -> bool {
    taken
        .iter()
        .all(|t| r.2 <= t.0 || r.0 >= t.2 || r.3 <= t.1 || r.1 >= t.3)
}

/// The box a view of this size takes at a middle point: its label below and a margin around.
fn view_box(x: f64, y: f64, cw: f64, ch: f64) -> (f64, f64, f64, f64) {
    (
        x - cw / 2.0,
        y - ch / 2.0 - 14.0,
        x + cw / 2.0,
        y + ch / 2.0 + 6.0,
    )
}

/// Whether a view stands where it is inside the frame and clear of everything else.
fn view_is_clear(b: &Built, sheet_at: usize, id: i64) -> bool {
    let Some((cw, ch)) = view_size(b, id) else {
        return true;
    };
    let Some(me) = b.drawing.sheets[sheet_at].view(id) else {
        return true;
    };
    let (frame, mut taken) = obstacles(b, sheet_at, Some(id), None, false);
    // (the gap beside its parent is the standard one: the parent's own box is not held against it)
    if let Some((pw, ph)) = view_size(b, me.parent)
        && let Some(p) = b.drawing.sheets[sheet_at].view(me.parent)
    {
        let pb = (
            p.x - pw / 2.0,
            p.y - ph / 2.0,
            p.x + pw / 2.0,
            p.y + ph / 2.0,
        );
        taken.retain(|t| {
            *t != (
                p.x - pw / 2.0 - 6.0,
                p.y - ph / 2.0 - 14.0,
                p.x + pw / 2.0 + 6.0,
                p.y + ph / 2.0 + 6.0,
            )
        });
        taken.push(pb);
    }
    let r = view_box(me.x, me.y, cw, ch);
    r.0 >= frame.0 && r.1 >= frame.1 && r.2 <= frame.2 && r.3 <= frame.3 && boxes_clear(r, &taken)
}

/// Where a view of the size it came out at fits on the sheet without touching another view
/// (with room for its label), the title block or the frame: the free place nearest `wanted`
/// (its parent when not told).
fn free_spot(
    b: &Built,
    sheet_at: usize,
    id: i64,
    wanted: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    let sheet = &b.drawing.sheets[sheet_at];
    let (cw, ch) = view_size(b, id)?;
    let me = sheet.view(id)?;
    let wanted = wanted
        .or_else(|| sheet.view(me.parent).map(|p| (p.x, p.y)))
        .unwrap_or((me.x, me.y));
    let (frame, taken) = obstacles(b, sheet_at, Some(id), None, false);
    let mut best: Option<(f64, (f64, f64))> = None;
    let mut y = frame.1 + ch / 2.0 + 14.0;
    while y + ch / 2.0 + 6.0 <= frame.3 {
        let mut x = frame.0 + cw / 2.0 + 6.0;
        while x + cw / 2.0 + 6.0 <= frame.2 {
            if boxes_clear(view_box(x, y, cw, ch), &taken) {
                let dist = (x - wanted.0).hypot(y - wanted.1);
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, (x, y)));
                }
            }
            x += 5.0;
        }
        y += 5.0;
    }
    best.map(|(_, p)| p)
}

fn unique_view_name(sheet: &Sheet, kind: &str) -> String {
    let stem = match kind {
        SECTION => "Section",
        DETAIL => "Detail",
        AUXILIARY => "Auxiliary",
        _ => "View",
    };
    let mut i = 1;
    while sheet.views.iter().any(|v| v.name == format!("{stem}{i}")) {
        i += 1;
    }
    format!("{stem}{i}")
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StandardInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The part or assembly to draw: a file, or `open:<id>` for a document that is open and has no file yet (a copy of it is drawn, and follows its changes).
    file: String,
    /// What the main view looks at: `top` (the default: the plan, with the front below it and the end beside it), or another direction if the part is laid so that suits it better.
    orientation: Option<String>,
}

/// The classic arrangement: the plan view with the top, the side and an isometric, at the
/// scale that fits, with room left for the title block.
fn add_standard_views(session: &mut Session, i: StandardInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let reference = file_ref(session, &doc, &i.file)?;
    let base_folder = base_dir(session, &doc)?;
    let path = reference
        .resolve(&base_folder)
        .ok_or_else(|| invalid("The file cannot be found."))?;
    sf_kernel::init();
    let mut library = std::mem::take(&mut session.ext::<DrawCache>().generator.library);
    let shape = library.shape(&path, 0).ok().flatten();
    session.ext::<DrawCache>().generator.library = library;
    let span =
        shape
            .and_then(|s| s.bounding_box().ok().flatten())
            .map_or((100.0, 100.0, 100.0), |b| {
                (
                    b.max[0] - b.min[0],
                    b.max[1] - b.min[1],
                    b.max[2] - b.min[2],
                )
            });
    let sheet = &d.sheets[at];
    let (w, h) = sheet.extent();
    let frame = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w, h), |b| b.frame(w, h));
    let reserve = d
        .title_blocks
        .get(&sheet.title_block)
        .map_or((0.0, 0.0), |t| (t.width, t.height));
    let plan = three_view_layout(frame, span, reserve, crate::layout::VIEW_GAP);

    let mut base = View::new(BASE);
    base.reference = reference;
    base.orientation = i.orientation.unwrap_or_else(|| "top".into());
    if crate::hlr::orientation(&base.orientation).is_none() {
        return Err(invalid(format!(
            "There is no direction `{}`.",
            base.orientation
        )));
    }
    base.scale = plan.scale;
    (base.x, base.y) = plan.base;
    base.display = WITH_HIDDEN.to_owned();
    base.id = d.new_id();
    base.name = unique_view_name(&d.sheets[at], BASE);
    let base_id = base.id;
    d.sheets[at].views.push(base);
    let mut ids = vec![base_id];
    for (pos, display, scale) in [
        (plan.below, "", 0.0),
        (plan.side, "", 0.0),
        (plan.iso, "visible", plan.iso_scale),
    ] {
        let mut v = View::new(PROJECTED);
        v.parent = base_id;
        (v.x, v.y) = pos;
        v.display = display.to_owned();
        v.scale = scale;
        v.id = d.new_id();
        v.name = unique_view_name(&d.sheets[at], PROJECTED);
        ids.push(v.id);
        d.sheets[at].views.push(v);
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"views": ids, "scale": plan.scale})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditViewInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view, by id or name.
    view: Ref,
    name: Option<String>,
    /// Where the middle of the view goes on the sheet, in millimetres.
    at: Option<[f64; 2]>,
    scale: Option<f64>,
    /// `visible` or `hidden`.
    display: Option<String>,
    label_visible: Option<bool>,
    scale_visible: Option<bool>,
    orientation: Option<String>,
    cut: Option<[f64; 4]>,
    centre: Option<[f64; 2]>,
    radius: Option<f64>,
    hatch: Option<bool>,
    hatch_pattern: Option<String>,
    /// Which variant of its file's family table a base view shows; empty text for the file as it is.
    variant: Option<String>,
}

fn set_view(session: &mut Session, i: EditViewInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    if let Some(p) = i.at {
        finite2("`at`", p)?;
    }
    if i.scale.is_some_and(|s| !(s.is_finite() && s >= 0.0)) {
        return Err(invalid(
            "`scale` cannot be negative (0 takes its parent's).",
        ));
    }
    if let Some(dp) = &i.display
        && !["visible", "hidden", ""].contains(&dp.as_str())
    {
        return Err(invalid("`display` is `visible` or `hidden`."));
    }
    if let Some(o) = &i.orientation
        && crate::hlr::orientation(o).is_none()
    {
        return Err(invalid(format!("There is no direction `{o}`.")));
    }
    if let Some(n) = &i.name
        && d.sheets[at]
            .views
            .iter()
            .enumerate()
            .any(|(k, x)| k != vi && &x.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A view is already called `{n}`."),
        ));
    }
    // what changes the lines (everything but where it stands and how it is labelled) redraws it
    let redraw = i.scale.is_some()
        || i.display.is_some()
        || i.orientation.is_some()
        || i.cut.is_some()
        || i.centre.is_some()
        || i.radius.is_some()
        || i.hatch.is_some()
        || i.hatch_pattern.is_some()
        || i.variant.is_some();
    let id = d.sheets[at].views[vi].id;
    let scales: Vec<(i64, f64)> = {
        let s = &d.sheets[at];
        s.views.iter().map(|v| (v.id, d.view_scale(s, v))).collect()
    };
    let moves_line = i.cut.is_some() || i.centre.is_some() || i.radius.is_some();
    let turned = i.orientation.is_some() || i.variant.is_some();
    // (the parent as it is drawn, for what a new cut line or circle is tied to)
    let prior = if moves_line {
        Some(built(session, Some(&doc))?.1)
    } else {
        None
    };
    let v = &mut d.sheets[at].views[vi];
    show_variant(session, &doc, v, i.variant.as_deref())?;
    if let Some(n) = i.name {
        v.name = n;
    }
    if let Some(p) = i.at {
        (v.x, v.y) = (p[0], p[1]);
    }
    if let Some(s) = i.scale {
        v.scale = s;
    }
    if let Some(dp) = i.display {
        v.display = dp;
    }
    if let Some(x) = i.label_visible {
        v.label_visible = x;
    }
    if let Some(x) = i.scale_visible {
        v.scale_visible = x;
    }
    if let Some(o) = i.orientation {
        v.orientation = o;
        v.direction.clear();
        v.up.clear();
    }
    if let Some(c) = i.cut {
        v.cut = c.to_vec();
    }
    if let Some(c) = i.centre {
        v.centre = c.to_vec();
    }
    if let Some(r) = i.radius {
        v.radius = r;
    }
    if let Some(h) = i.hatch {
        v.hatch = h;
    }
    if let Some(p) = i.hatch_pattern {
        v.hatch_pattern = p;
    }
    if let Some(prior) = &prior
        && matches!(d.sheets[at].views[vi].kind.as_str(), SECTION | DETAIL)
    {
        let mut v = d.sheets[at].views[vi].clone();
        tie_view(session, prior, &mut d, at, &mut v);
        d.sheets[at].views[vi] = v;
    }
    // what is written on a view is in its own millimetres: at another scale it is somewhere else
    for (view, was) in scales {
        let s = &d.sheets[at];
        let now = s.view(view).map_or(was, |v| d.view_scale(s, v));
        if was > 0.0 && now > 0.0 && (now / was - 1.0).abs() > 1e-12 {
            follow::rescale(&mut d.sheets[at], view, now / was);
        }
    }
    // its children come from it
    let mut stale_ids = vec![id];
    if redraw {
        let mut queue = vec![id];
        while let Some(x) = queue.pop() {
            for c in d.sheets[at].children_of(x) {
                stale_ids.push(c.id);
                queue.push(c.id);
            }
        }
    }
    if turned {
        follow::doubt(&mut d.sheets[at], &stale_ids);
    }
    store(session, &doc, &d)?;
    // forget the lines of what changed so they are drawn again (a moved projected view may also look another way)
    let moved_projection = i.at.is_some() && d.sheets[at].views[vi].kind == PROJECTED;
    if redraw || moved_projection {
        let ids: Vec<i64> = if moved_projection {
            vec![id]
        } else {
            stale_ids
        };
        let mut cache = session
            .entry(Some(&doc))?
            .1
            .doc
            .extra
            .get(CACHE)
            .map_or_else(Default::default, cache_from_json);
        for i in ids {
            cache.shift_remove(&i);
        }
        session
            .document_mut(Some(&doc))?
            .extra
            .insert(CACHE.to_owned(), cache_to_json(&cache));
    }
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"view": id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveViewInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// Also take away the views made from it. True when left out.
    #[serde(default = "yes")]
    children: bool,
}

fn yes() -> bool {
    true
}

fn remove_view(session: &mut Session, i: RemoveViewInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    let id = d.sheets[at].views[vi].id;
    let mut gone = Vec::new();
    let mut queue = vec![id];
    while let Some(x) = queue.pop() {
        gone.push(x);
        if i.children {
            queue.extend(d.sheets[at].children_of(x).iter().map(|c| c.id));
        }
    }
    let sheet = &mut d.sheets[at];
    sheet.views.retain(|v| !gone.contains(&v.id));
    sheet.annotations.retain(|a| !gone.contains(&a.view));
    for v in &mut sheet.views {
        if gone.contains(&v.parent) {
            v.parent = 0;
        }
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"removed": gone})))
}

// ------------------------------------------------------------------ annotations

/// Where on a view a dimension is pinned.
#[derive(Deserialize, JsonSchema, Clone)]
#[serde(deny_unknown_fields)]
struct PointSpec {
    /// A point of the model, `[x, y, z]`, which lands on the view where it lands; if a corner of the model is there, the dimension is fixed to the corner and follows the part when it changes.
    model: Option<[f64; 3]>,
    /// Or a point on the view in millimetres from its middle (`[u, v]`, at the view's scale).
    at: Option<[f64; 2]>,
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum DimKind {
    /// Along the axis the two points are further apart on.
    Linear,
    /// Straight from one point to the other.
    Aligned,
    /// Three points: one arm, the corner, the other arm.
    Angular,
    /// The centre and a point on the rim.
    Radius,
    /// The centre and a point on the rim: shows twice the distance.
    Diameter,
    /// From a datum point to another, along the axis they are further apart on.
    Ordinate,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DimensionInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view the dimension is on, by id or name.
    view: Ref,
    kind: DimKind,
    /// Two points (three for an angle).
    points: Vec<PointSpec>,
    /// Where the text and line sit away from the points, `[along, across]` in millimetres. `[0, 8]` when left out.
    offset: Option<[f64; 2]>,
    /// Say this instead of the measured value.
    text: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    /// A tolerance after the value: `{kind: symmetric, plus: 0.1}` reads `25 ±0.1`, `{kind: deviation, plus: 0.2, minus: 0.1}` reads `25` with `+0.2` over `-0.1`, `{kind: limits, plus: 0.2, minus: 0.1}` reads `25.2` over `24.9`.
    tolerance: Option<markup::ToleranceInput>,
    /// A fit written after the value, such as `H7`.
    fit: Option<String>,
    /// How near a corner of the model a point must be to be fixed to it, in millimetres. 3 when left out.
    reach: Option<f64>,
}

/// Where a view looks, the middle its lines were taken off by, and its scale.
type Frame = (
    crate::hlr::Camera,
    (f64, f64),
    f64,
    crate::hlr::V3,
    crate::hlr::V3,
);

/// The model of a view as something to tie notes to; nothing when the view shows its model as it
/// was (the model has changed since), or when the drawing has not seen the change yet.
fn tier_of(session: &mut Session, b: &Built, sheet: &Sheet, view: &View) -> Option<Tier> {
    if b.state.get(&view.id).is_none_or(|s| s.stale) {
        return None;
    }
    let lens = Lens::of(&b.drawing, sheet, view, &b.state)?;
    let origin = b.drawing.view_model(sheet, view)?.id;
    let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
    let marks = generator
        .model_of(&b.drawing, sheet, view, &b.base)
        .and_then(|s| generator.marks_of(&s));
    session.ext::<DrawCache>().generator = generator;
    marks
        .filter(|m| follow::up_to_date(&b.drawing, origin, m))
        .map(|marks| Tier {
            marks,
            lens,
            origin,
        })
}

fn view_frame(b: &Built, sheet: &Sheet, v: &View) -> Result<Frame, CommandError> {
    let Some(p) = b.state.get(&v.id).and_then(|s| s.projection.as_ref()) else {
        return Err(CommandError::new(
            "view_not_drawn",
            format!("{} has not been drawn.", v.label()),
        )
        .with_hint("See drawing.info for why; a view needs its model."));
    };
    let (dir, up) = resolved_orientation(&b.drawing, sheet, v);
    // (a detail shows its parent's paper: its own lines were centred on the circle)
    let centre = Lens::of(&b.drawing, sheet, v, &b.state).map_or(p.centre, |l| l.middle());
    Ok((
        camera(dir, up),
        centre,
        b.drawing.view_scale(sheet, v),
        dir,
        up,
    ))
}

/// A circle found for a radius or diameter: its middle, its radius and the unit direction from
/// the middle towards the second click.
type RoundClicked = ((f64, f64), f64, (f64, f64));

/// The circle a radius or diameter dimension means, from the two places it was clicked: the
/// one whose rim the second click is on (or whose middle it is at), within `reach`, else the one
/// the first click is on. Gives its middle, its radius and the unit direction from the middle
/// towards the second click (along the x axis when that is the middle itself). Only places given
/// on the view (`at`) are read; a point given as `model` is a corner, which is not on a circle.
fn round_between(
    projection: &crate::projection::Projection,
    view: &View,
    points: &[PointSpec],
    reach: f64,
) -> Option<RoundClicked> {
    let place = |p: &PointSpec| match (p.model, p.at) {
        (None, Some(a)) => Some(crate::fx::unbroken(view, (a[0], a[1]))),
        _ => None,
    };
    let (first, second) = (place(points.first()?)?, place(points.get(1)?)?);
    let rounds = crate::circles::rounds_of(projection);
    let found = crate::circles::pick_round(&rounds, second, reach)
        .or_else(|| crate::circles::pick_round(&rounds, first, reach))?;
    let (dx, dy) = (second.0 - found.centre.0, second.1 - found.centre.1);
    let length = dx.hypot(dy);
    let towards = if length < 1e-9 {
        (1.0, 0.0)
    } else {
        (dx / length, dy / length)
    };
    Some((found.centre, found.radius, towards))
}

fn add_dimension(session: &mut Session, i: DimensionInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let (_, prior) = built(session, Some(&doc))?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    let (kind, need) = match i.kind {
        DimKind::Linear => (LINEAR, 2),
        DimKind::Aligned => (ALIGNED, 2),
        DimKind::Angular => (ANGULAR, 3),
        DimKind::Radius => (RADIUS, 2),
        DimKind::Diameter => (DIAMETER, 2),
        DimKind::Ordinate => (ORDINATE, 2),
    };
    if i.points.len() != need {
        return Err(invalid(format!(
            "A {kind} dimension takes {need} points; {} were given.",
            i.points.len()
        )));
    }
    let sheet =
        &prior.drawing.sheets[sheet_index(&prior.drawing, Some(&Ref::Id(d.sheets[at].id)))?];
    let view = sheet
        .view(d.sheets[at].views[vi].id)
        .ok_or_else(|| invalid("The view is not there."))?;
    let (frame, centre, scale, dir, up) = view_frame(&prior, sheet, view)?;
    let shape = {
        let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
        let s = generator.model_of(&prior.drawing, sheet, view, &prior.base);
        session.ext::<DrawCache>().generator = generator;
        s
    };
    let reach = i.reach.unwrap_or(SNAP);
    let (mut points, mut anchors) = (Vec::new(), Vec::new());
    // a radius or a diameter measures the circle the clicks mean, not the distance between them
    let round = if matches!(kind, RADIUS | DIAMETER) {
        prior
            .state
            .get(&view.id)
            .and_then(|s| s.projection.as_ref())
            .and_then(|p| round_between(p, view, &i.points, reach))
    } else {
        None
    };
    let tier = tier_of(session, &prior, sheet, view);
    // the circle itself, when it is an edge of the model: the dimension is then held by that
    let mut ring = round.and_then(|(c, radius, _)| {
        let c = crate::fx::broken(view, c);
        tier.as_ref()?.ring(c, Want::Exactly(radius))
    });
    let mut exact = None;
    if round.is_none()
        && matches!(kind, RADIUS | DIAMETER)
        && let [Some(c), Some(q)] = [0, 1].map(|k| {
            let (x, y) = to_paper(i.points[k].model?, &frame, centre);
            Some((x * scale, y * scale))
        })
    {
        // two places of the model that are the middle of a circle and a point on it
        ring = tier.as_ref().and_then(|t| {
            t.ring(
                crate::fx::broken(view, c),
                Want::Exactly((q.0 - c.0).hypot(q.1 - c.1)),
            )
        });
        exact = ring.as_ref().map(|_| [c, q]);
    }
    for (n, p) in i.points.iter().enumerate() {
        let paper = match (p.model, p.at) {
            (Some(m), None) => {
                let (x, y) = to_paper(m, &frame, centre);
                (x * scale, y * scale)
            }
            // (a point on a broken view is found on the view as it would be without the break)
            (None, Some(a)) => crate::fx::unbroken(view, (a[0], a[1])),
            _ => return Err(invalid("Each point is either `model` or `at`.")),
        };
        if let Some((c, radius, towards)) = round {
            // the middle of the circle, and the rim in the direction of the second click
            let at = if n == 0 {
                c
            } else {
                (c.0 + radius * towards.0, c.1 + radius * towards.1)
            };
            let q = crate::fx::broken(view, at);
            points.push(vec![q.0, q.1]);
            anchors.push(if n == 0 { ring.clone() } else { None });
            continue;
        }
        if let Some(e) = exact {
            let q = crate::fx::broken(view, e[n]);
            points.push(vec![q.0, q.1]);
            anchors.push(if n == 0 { ring.clone() } else { None });
            continue;
        }
        match &shape {
            Some(s) => {
                let (q, r) = snap(s, dir, up, paper, centre, scale, reach);
                let q = crate::fx::broken(view, (q[0], q[1]));
                let mut put = (vec![q.0, q.1], r);
                if !matches!(kind, RADIUS | DIAMETER)
                    && let Some(t) = &tier
                {
                    let asked = crate::fx::broken(view, paper);
                    put = markup::nearer_middle(t, asked, put, reach);
                }
                points.push(put.0);
                anchors.push(put.1);
            }
            None => {
                let q = crate::fx::broken(view, paper);
                points.push(vec![q.0, q.1]);
                anchors.push(None);
            }
        }
    }
    let mut n = Annotation::new(kind);
    n.id = d.new_id();
    n.view = view.id;
    n.points = points;
    n.anchors = anchors;
    if let Some(o) = i.offset {
        n.offset = o.to_vec();
    }
    n.text = i.text.unwrap_or_default();
    n.prefix = i.prefix.unwrap_or_default();
    n.suffix = i.suffix.unwrap_or_default();
    markup::apply_tolerance(&mut n, i.tolerance.as_ref(), i.fit.as_deref(), scale)?;
    let on_edge = |r: &sf_naming::ShapeRef| r.kind == sf_naming::RefKind::Edge;
    if let Some(t) = &tier
        && n.anchors.iter().flatten().any(on_edge)
    {
        follow::remember(&mut d, t.origin, &t.marks);
    }
    let id = n.id;
    d.sheets[at].annotations.push(n);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    let sheet = &b.drawing.sheets[at];
    let note = sheet
        .annotations
        .iter()
        .find(|a| a.id == id)
        .map(|a| note_json(&b.drawing, sheet, a))
        .unwrap_or(Value::Null);
    Ok(effect(&b, json!({"annotation": id, "dimension": note})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BalloonInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view of the assembly the balloon is on.
    view: Ref,
    /// The component the balloon points at: its file, as in the parts list (a path, or just the file name). One placed as a variant has the variant after a `#`: `plate.sforge#drilled`.
    component: String,
    /// Where the bubble sits, in millimetres from the view's middle. Up and to the right of the component when left out.
    at: Option<[f64; 2]>,
    /// Say this instead of the item number from the parts list.
    text: Option<String>,
    /// `round` (the default), `hex` or `square`.
    shape: Option<String>,
}

fn add_balloon(session: &mut Session, i: BalloonInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let (_, prior) = built(session, Some(&doc))?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    let shape = match i.shape.as_deref() {
        None | Some("round") => "",
        Some("hex") => "hex",
        Some("square") => "square",
        Some(_) => return Err(invalid("The shape is `round`, `hex` or `square`.")),
    };
    let sheet = prior
        .drawing
        .sheet(d.sheets[at].id)
        .ok_or_else(|| invalid("The sheet is not there."))?;
    let view = sheet
        .view(d.sheets[at].views[vi].id)
        .ok_or_else(|| invalid("The view is not there."))?;
    let targets: Vec<BalloonTarget> = {
        let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
        let t = generator.balloon_targets(&prior.drawing, sheet, view, &prior.state, &prior.base);
        session.ext::<DrawCache>().generator = generator;
        t
    };
    if targets.is_empty() {
        return Err(CommandError::new(
            "no_components",
            "This view does not show an assembly with components to point at.",
        )
        .with_hint("Balloons go on a view of an assembly; see drawing.info."));
    }
    // a component as a person names it: the file's name, and the variant after a `#`
    let called = |t: &BalloonTarget| {
        let file = Path::new(&t.path)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        variant_key(&file, t.variant.as_deref())
    };
    let whole = |t: &BalloonTarget| variant_key(&t.path, t.variant.as_deref());
    let wanted = Path::new(&i.component)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase());
    let target = targets
        .iter()
        .find(|t| whole(t) == i.component || t.component() == i.component)
        .or_else(|| {
            targets.iter().find(|t| {
                let name = called(t).to_lowercase();
                Some(&name) == wanted.as_ref() || name == i.component.to_lowercase()
            })
        })
        .ok_or_else(|| {
            let names: Vec<String> = targets.iter().map(called).collect();
            CommandError::new(
                "unknown_component",
                format!("The view shows no component `{}`.", i.component),
            )
            .with_hint(format!("It shows: {}.", names.join(", ")))
        })?;
    if let Some(a) = i.at {
        finite2("`at`", a)?;
    }
    let seat =
        i.at.map_or((target.middle.0 + 25.0, target.middle.1 + 25.0), |a| {
            (a[0], a[1])
        });
    let tip = nearest_corner(target, seat);
    let mut n = Annotation::new(BALLOON);
    n.id = d.new_id();
    n.view = view.id;
    n.points = vec![vec![tip.0, tip.1]];
    n.offset = vec![seat.0 - tip.0, seat.1 - tip.1];
    n.component = target.component();
    n.text = i.text.unwrap_or_default();
    n.shape = shape.to_owned();
    let id = n.id;
    d.sheets[at].annotations.push(n);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    let sheet = &b.drawing.sheets[at];
    let note = sheet
        .annotations
        .iter()
        .find(|a| a.id == id)
        .map(|a| note_json(&b.drawing, sheet, a))
        .unwrap_or(Value::Null);
    Ok(effect(&b, json!({"annotation": id, "balloon": note})))
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum NoteKind {
    /// Text at a point.
    Note,
    /// Text on an arrow pointing at a point.
    Leader,
    /// A cross at the middle of a hole or a round part.
    CentreMark,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    kind: NoteKind,
    /// Where it is, in millimetres from the view's middle. A leader's arrow tip.
    at: [f64; 2],
    /// A note's or leader's words.
    text: Option<String>,
    /// Where the text sits away from the point, `[along, across]`. `[0, 8]` when left out.
    offset: Option<[f64; 2]>,
    /// A centre mark's reach, in millimetres. 6 when left out.
    size: Option<f64>,
}

fn add_note(session: &mut Session, i: NoteInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    finite2("`at`", i.at)?;
    let kind = match i.kind {
        NoteKind::Note => NOTE,
        NoteKind::Leader => LEADER,
        NoteKind::CentreMark => CENTRE_MARK,
    };
    if i.kind != NoteKind::CentreMark && i.text.as_deref().unwrap_or("").is_empty() {
        return Err(invalid("A note or a leader needs `text`."));
    }
    let mut n = Annotation::new(kind);
    n.id = d.new_id();
    n.view = d.sheets[at].views[vi].id;
    n.points = vec![i.at.to_vec()];
    n.text = i.text.unwrap_or_default();
    if let Some(o) = i.offset {
        n.offset = o.to_vec();
    }
    if let Some(s) = i.size {
        n.value = s;
    }
    if i.kind == NoteKind::CentreMark {
        // a cross at the middle of a circle belongs to it
        let (_, prior) = built(session, Some(&doc))?;
        let tier = prior
            .drawing
            .sheet(d.sheets[at].id)
            .and_then(|s| tier_of(session, &prior, s, s.view(n.view)?));
        if let Some(t) = &tier
            && let Some(r) = t.ring((i.at[0], i.at[1]), Want::Any)
        {
            n.anchors = vec![Some(r)];
            follow::remember(&mut d, t.origin, &t.marks);
        }
    }
    let id = n.id;
    d.sheets[at].annotations.push(n);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"annotation": id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditNoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The dimension, balloon, note or table, by id.
    annotation: i64,
    offset: Option<[f64; 2]>,
    text: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    /// A dimension's tolerance (see drawing.add_dimension); `{kind: none}` takes it off.
    tolerance: Option<markup::ToleranceInput>,
    /// A dimension's fit (`H7`); an empty text takes it off.
    fit: Option<String>,
    /// A table: where it is placed, in millimetres on the sheet (`at`) and by which corner.
    at: Option<[f64; 2]>,
    corner: Option<String>,
    /// A table's title row, its column headings, its rows (lists of cells) and its column widths.
    title: Option<String>,
    columns: Option<Vec<String>>,
    rows: Option<Vec<Vec<Value>>>,
    widths: Option<Vec<f64>>,
}

fn set_annotation(session: &mut Session, i: EditNoteInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    if let Some(t) = d.sheets[at]
        .tables
        .iter_mut()
        .find(|t| t.id == i.annotation)
    {
        markup::edit_table(
            t,
            &markup::TableEdit {
                at: i.at,
                corner: i.corner.as_deref(),
                title: i.title.as_deref(),
                columns: i.columns.as_deref(),
                rows: i.rows.as_deref(),
                widths: i.widths.as_deref(),
            },
        )?;
        store(session, &doc, &d)?;
        let b = settle(session, &doc, false)?;
        return Ok(effect(&b, json!({"annotation": i.annotation})));
    }
    let sheet_scales: Vec<(i64, f64)> =
        d.sheets[at].views.iter().map(|v| (v.id, v.scale)).collect();
    let Some(n) = d.sheets[at]
        .annotations
        .iter_mut()
        .find(|a| a.id == i.annotation)
    else {
        return Err(CommandError::new(
            "unknown_annotation",
            format!("There is no annotation {} on the sheet.", i.annotation),
        )
        .with_hint("List them with drawing.info."));
    };
    if let Some(o) = i.offset {
        n.offset = o.to_vec();
    }
    if let Some(t) = i.text {
        // (taking typed words off a hole or chamfer note brings back the ones made from the model)
        n.text = match follow::auto_text(n) {
            Some(own) if t.is_empty() => own.to_owned(),
            _ => t,
        };
    }
    if let Some(p) = i.prefix {
        n.prefix = p;
    }
    if let Some(s) = i.suffix {
        n.suffix = s;
    }
    let view_scale = sheet_scales
        .iter()
        .find(|(v, _)| *v == n.view)
        .map_or(1.0, |(_, s)| *s);
    markup::apply_tolerance(n, i.tolerance.as_ref(), i.fit.as_deref(), view_scale)?;
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"annotation": i.annotation})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveNoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// A dimension, balloon, note, centre mark, parts list or table, by id.
    id: i64,
}

fn remove_annotation(session: &mut Session, i: RemoveNoteInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let sheet = &mut d.sheets[at];
    let (before_a, before_l, before_t) = (
        sheet.annotations.len(),
        sheet.parts_lists.len(),
        sheet.tables.len(),
    );
    sheet.annotations.retain(|a| a.id != i.id);
    sheet.parts_lists.retain(|t| t.id != i.id);
    sheet.tables.retain(|t| t.id != i.id);
    if sheet.tables.len() != before_t {
        // a hole table's tags in the view go with it
        sheet.annotations.retain(|a| a.owner != i.id);
    }
    if sheet.annotations.len() == before_a
        && sheet.parts_lists.len() == before_l
        && sheet.tables.len() == before_t
    {
        return Err(CommandError::new(
            "unknown_annotation",
            format!("There is nothing numbered {} on the sheet.", i.id),
        )
        .with_hint("List them with drawing.info."));
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"removed": i.id})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view of the assembly (or part) to list. The sheet's first base view when left out.
    view: Option<Ref>,
    /// Where the table's corner goes on the sheet, in millimetres. Just above the title block's top right corner when left out.
    at: Option<[f64; 2]>,
    /// Which corner of the table that is: `bottom-right` (the default), `bottom-left`, `top-right`, `top-left`.
    corner: Option<String>,
    /// The columns: item, qty, part_number, description, material, mass. All but mass when left out.
    columns: Option<Vec<String>>,
    /// Open sub-assemblies and count the parts inside them.
    #[serde(default)]
    recurse: bool,
    /// A heading row. True when left out.
    heading: Option<bool>,
}

/// Where a parts list grows from at a corner of the frame (the bottom right is above the title
/// block).
fn corner_place(corner: &str, frame: (f64, f64, f64, f64), block_h: f64) -> [f64; 2] {
    match corner {
        "bottom-left" => [frame.0, frame.1],
        "top-right" => [frame.2, frame.3],
        "top-left" => [frame.0, frame.3],
        _ => [frame.2, frame.1 + block_h + 4.0],
    }
}

fn add_parts_list(session: &mut Session, i: ListInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let view = match &i.view {
        Some(v) => d.sheets[at].views[view_index(&d.sheets[at], v)?].id,
        None => d.sheets[at].base_view().map_or(0, |v| v.id),
    };
    if view == 0 {
        return Err(invalid(
            "A parts list lists what a view shows: put a view on the sheet first.",
        ));
    }
    let corner_said = i.corner.is_some();
    let corner = i.corner.unwrap_or_else(|| "bottom-right".into());
    if !["bottom-right", "bottom-left", "top-right", "top-left"].contains(&corner.as_str()) {
        return Err(invalid(
            "The corner is `bottom-right`, `bottom-left`, `top-right` or `top-left`.",
        ));
    }
    if let Some(cols) = &i.columns {
        let known = [
            "item",
            "qty",
            "part_number",
            "description",
            "material",
            "mass",
        ];
        if let Some(bad) = cols.iter().find(|c| !known.contains(&c.as_str())) {
            return Err(invalid(format!("There is no column `{bad}`."))
                .with_hint(format!("The columns are: {}.", known.join(", "))));
        }
        if cols.is_empty() {
            return Err(invalid("A parts list needs at least one column."));
        }
    }
    let sheet = &d.sheets[at];
    let (w, h) = sheet.extent();
    let frame = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |b| b.frame(w, h));
    let block_h = d
        .title_blocks
        .get(&sheet.title_block)
        .map_or(0.0, |t| t.height);
    let place =
        i.at.unwrap_or_else(|| corner_place(&corner, frame, block_h));
    finite2("`at`", place)?;
    let free_corner = i.at.is_none() && !corner_said;
    let mut t = PartsList::new();
    t.id = d.new_id();
    t.view = view;
    (t.x, t.y) = (place[0], place[1]);
    t.corner = corner;
    if let Some(c) = i.columns {
        t.columns = c;
    }
    t.recurse = i.recurse;
    t.heading = i.heading.unwrap_or(true);
    let id = t.id;
    d.sheets[at].parts_lists.push(t);
    store(session, &doc, &d)?;
    let mut b = settle(session, &doc, false)?;
    if free_corner {
        // the corner nobody said: the first of the four where the table (now it has its rows)
        // is clear of the views, the title block and the other tables
        let (frame, taken) = obstacles(&b, at, None, Some(id), true);
        let block_h = b
            .drawing
            .title_blocks
            .get(&b.drawing.sheets[at].title_block)
            .map_or(0.0, |t| t.height);
        let list = b.drawing.sheets[at].parts_lists.iter().find(|t| t.id == id);
        if let Some(list) = list.cloned() {
            let mut moved = None;
            for c in ["bottom-right", "bottom-left", "top-right", "top-left"] {
                let mut t = list.clone();
                t.corner = c.into();
                (t.x, t.y) = {
                    let p = corner_place(c, frame, block_h);
                    (p[0], p[1])
                };
                let r = t.bounds();
                if boxes_clear(r, &taken) {
                    moved = Some(t);
                    break;
                }
            }
            if let Some(t) = moved
                && (t.corner != list.corner)
            {
                let mut d2 = b.drawing.clone();
                if let Some(l) = d2.sheets[at].parts_lists.iter_mut().find(|l| l.id == id) {
                    l.corner = t.corner.clone();
                    (l.x, l.y) = (t.x, t.y);
                }
                store(session, &doc, &d2)?;
                b = settle(session, &doc, false)?;
            }
        }
    }
    Ok(effect(&b, json!({"parts_list": id})))
}

// ------------------------------------------------------------------ looking, writing out

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn info(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let d = &b.drawing;
    let mut out = json!({
        "doc": doc, "standard": d.standard, "angle": d.angle(), "properties": props_json(&d.properties),
        "models": d.components().iter().map(|r| r.path.clone()).collect::<Vec<_>>(),
        "folder": b.base.display().to_string(),
    });
    out["active_sheet"] = json!(d.active_sheet);
    Ok(effect(&b, out))
}

/// The scene of a sheet.
fn scene_of(b: &Built, sheet: &Sheet, selection: Vec<i64>) -> Scene {
    let model = b.props.get(&sheet.id).cloned().unwrap_or_default();
    paint(
        &b.drawing,
        sheet,
        &b.state,
        &b.ctx,
        &model,
        &PaintOptions {
            with_paper: false,
            selection,
            on_screen: false,
        },
    )
}

/// The active sheet of a drawing as things to draw, for a window: what a picture of it would be
/// made of (no paper under it), with the sheets, views and notes as `drawing.info` lists them.
/// `marks` says where each symbol of the active sheet is drawn (`id`, `kind`, `bounds`, `offset`,
/// `at`, `free`, `fixed`, as [`crate::scene::Mark`]).
pub fn active_sheet(session: &mut Session, doc: &str) -> Result<(Scene, Value), CommandError> {
    let (_, b) = built(session, Some(doc))?;
    let sheet = pick_sheet(&b, None)?;
    let model = b.props.get(&sheet.id).cloned().unwrap_or_default();
    let (scene, marks) = crate::paint::paint_marked(
        &b.drawing,
        sheet,
        &b.state,
        &b.ctx,
        &model,
        &PaintOptions {
            with_paper: false,
            selection: vec![],
            on_screen: false,
        },
    );
    let marks: Vec<Value> = marks
        .iter()
        .map(|m| {
            json!({"id": m.id, "kind": m.kind, "bounds": m.bounds, "offset": m.offset,
                   "at": m.at, "free": m.free, "fixed": m.fixed})
        })
        .collect();
    let info = json!({
        "standard": b.drawing.standard, "properties": props_json(&b.drawing.properties),
        "active_sheet": b.drawing.active_sheet, "report": report_json(&b),
        "sheets": b.drawing.sheets.iter().map(|s| sheet_json(&b, s)).collect::<Vec<_>>(),
        "marks": marks,
    });
    Ok((scene, info))
}

fn pick_sheet<'a>(b: &'a Built, which: Option<&Ref>) -> Result<&'a Sheet, CommandError> {
    let at = sheet_index(&b.drawing, which)?;
    Ok(&b.drawing.sheets[at])
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderInput {
    doc: Option<String>,
    /// The sheet, by id or name. The active one when left out.
    sheet: Option<Ref>,
    /// The picture's width in pixels, 100 to 4000. 1400 when left out.
    width: Option<u32>,
}

fn render(session: &mut Session, i: RenderInput) -> CommandResult {
    let (_, b) = built(session, i.doc.as_deref())?;
    let sheet = pick_sheet(&b, i.sheet.as_ref())?;
    let width = i.width.unwrap_or(1400);
    if !(100..=4000).contains(&width) {
        return Err(invalid("`width` is 100 to 4000 pixels."));
    }
    let scene = scene_of(&b, sheet, vec![]);
    let dpi = f64::from(width) * 25.4 / scene.width;
    let png = to_png(&scene, dpi).map_err(|e| CommandError::new("render_failed", e))?;
    let (w, h) = (
        (scene.width * dpi / 25.4) as u32,
        (scene.height * dpi / 25.4) as u32,
    );
    Ok(Output::new(json!({
        "image": {"mime": "image/png", "width": w, "height": h,
                  "data_base64": base64::engine::general_purpose::STANDARD.encode(&png)},
        "sheet": sheet.name, "views": sheet.views.len(), "annotations": sheet.annotations.len(),
        "report": report_json(&b),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    doc: Option<String>,
    /// The sheet, by id or name. The active one when left out (`pdf` writes every sheet when left out).
    sheet: Option<Ref>,
    /// Where to write it, inside the project folder. The extension is added if missing.
    path: String,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
    /// For a picture: dots to the inch, 25 to 1200. 150 when left out.
    dpi: Option<f64>,
    /// For a picture: the width in pixels, 100 to 10000, instead of `dpi` (the height follows
    /// the sheet). The resolution is written into the file.
    width: Option<u32>,
    /// For DXF: the version. Only `r12` (the default) is written.
    version: Option<String>,
}

fn target(
    session: &Session,
    path: &str,
    ext: &str,
    overwrite: bool,
) -> Result<PathBuf, CommandError> {
    let mut p = session.resolve_path(path, true)?;
    if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case(ext)) {
        let mut s = p.into_os_string();
        s.push(format!(".{ext}"));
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

fn write(path: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    let what = path.extension().map_or_else(
        || "export".to_owned(),
        |e| e.to_string_lossy().to_uppercase(),
    );
    sf_io::exportfmt::write_export(&what, path, bytes)
}

fn warnings(mut o: Output, b: &Built) -> Output {
    if b.drawing.sheets.iter().all(|s| s.views.is_empty()) {
        o = o.with_warning(
            "The drawing has no views yet: the file holds only the frame and the title block. Add views with drawing.add_view or drawing.add_standard_views.",
        );
    }
    for s in &b.report.stale {
        o = o.with_warning(format!("{s} is out of date: its model has changed. The file shows the old lines; use drawing.update first."));
    }
    for e in &b.report.errors {
        o = o.with_warning(e.clone());
    }
    if let Some(m) = follow::marked_words(&follow::marked(&b.drawing)) {
        o = o.with_warning(format!(
            "{m}. The file shows them as they stood, which may be wrong: see `report.sick` of drawing.info."
        ));
    }
    o
}

fn export_pdf(session: &mut Session, i: ExportInput) -> CommandResult {
    let path = target(session, &i.path, "pdf", i.overwrite)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let sheets: Vec<&Sheet> = match &i.sheet {
        Some(s) => vec![pick_sheet(&b, Some(s))?],
        None => b.drawing.sheets.iter().collect(),
    };
    let scenes: Vec<Scene> = sheets.iter().map(|s| scene_of(&b, s, vec![])).collect();
    let title = match b.drawing.properties.get("Title").filter(|t| !t.is_empty()) {
        Some(t) => t.clone(),
        None => b.ctx.title(),
    };
    let bytes = to_pdf(&scenes, &title);
    write(&path, &bytes)?;
    Ok(warnings(
        Output::new(
            json!({"doc": doc, "path": path.display().to_string(), "pages": scenes.len(), "bytes": bytes.len()}),
        ),
        &b,
    ))
}

fn export_svg(session: &mut Session, i: ExportInput) -> CommandResult {
    let path = target(session, &i.path, "svg", i.overwrite)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let sheet = pick_sheet(&b, i.sheet.as_ref())?;
    let text = to_svg(&scene_of(&b, sheet, vec![]), &sheet.name);
    write(&path, text.as_bytes())?;
    Ok(warnings(
        Output::new(json!({"doc": doc, "path": path.display().to_string(), "sheet": sheet.name})),
        &b,
    ))
}

fn export_png(session: &mut Session, i: ExportInput) -> CommandResult {
    let path = target(session, &i.path, "png", i.overwrite)?;
    if i.width.is_some() && i.dpi.is_some() {
        return Err(invalid("Give `width` or `dpi`, not both.")
            .with_hint("`width` is the picture's width in pixels; `dpi` is dots to the inch."));
    }
    if let Some(w) = i.width
        && !(100..=10_000).contains(&w)
    {
        return Err(invalid(format!(
            "`width` {w} is outside 100 to 10000 pixels."
        )));
    }
    if let Some(d) = i.dpi
        && !(25.0..=1200.0).contains(&d)
    {
        return Err(invalid(format!("`dpi` {d} is outside 25 to 1200.")));
    }
    sf_io::exportfmt::check_destination("PNG", &path)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let sheet = pick_sheet(&b, i.sheet.as_ref())?;
    let scene = scene_of(&b, sheet, vec![]);
    // a width in pixels fixes the resolution: the sheet is `scene.width` millimetres wide
    let dpi = match i.width {
        Some(w) => (f64::from(w) + 1e-3) * 25.4 / scene.width,
        None => i.dpi.unwrap_or(150.0),
    };
    let png = to_png(&scene, dpi).map_err(|e| {
        CommandError::new("render_failed", format!("Could not draw the picture: {e}"))
            .with_hint("Try a smaller `width` or a lower `dpi`.")
    })?;
    let shown_dpi = match i.width {
        Some(w) => f64::from(w) * 25.4 / scene.width,
        None => dpi,
    };
    let png = sf_io::exportfmt::png_with_dpi(&png, shown_dpi);
    write(&path, &png)?;
    let pixels = (
        (scene.width * dpi / 25.4) as u32,
        (scene.height * dpi / 25.4) as u32,
    );
    Ok(warnings(
        Output::new(
            json!({"doc": doc, "path": path.display().to_string(), "sheet": sheet.name,
                   "dpi": shown_dpi, "width": pixels.0, "height": pixels.1}),
        ),
        &b,
    ))
}

fn export_dxf(session: &mut Session, i: ExportInput) -> CommandResult {
    let path = target(session, &i.path, "dxf", i.overwrite)?;
    if let Some(v) = i.version.as_deref()
        && !["r12", "ac1009"].contains(&v.trim().to_lowercase().as_str())
    {
        return Err(invalid(format!("DXF version `{v}` is not written.")).with_hint(
            "Only r12 (AC1009) is written: every program that reads DXF opens it. Leave `version` out.",
        ));
    }
    sf_io::exportfmt::check_destination("DXF", &path)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let sheet = pick_sheet(&b, i.sheet.as_ref())?;
    let model = b.props.get(&sheet.id).cloned().unwrap_or_default();
    let document = sheet_dxf(&b.drawing, sheet, &b.state, &b.ctx, &model);
    document
        .save(&path)
        .map_err(|e| sf_io::exportfmt::write_failure("DXF", &path, &e))?;
    Ok(warnings(
        Output::new(
            json!({"doc": doc, "path": path.display().to_string(), "sheet": sheet.name,
                           "entities": document.len(), "layers": document.layers()}),
        ),
        &b,
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateInput {
    doc: Option<String>,
    /// Draw every view again, not only those whose model has changed. False when left out.
    #[serde(default)]
    all: bool,
}

fn update(session: &mut Session, i: UpdateInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    // a view whose model has changed is drawn again; with `all`, every view is
    let b = {
        let b0 = compute(session, &doc, false)?;
        // (this is also when the notes of an older drawing are tied to what they stand on)
        session.ext::<DrawCache>().generator.adopt = true;
        let done = settle(session, &doc, i.all || !b0.report.stale.is_empty());
        session.ext::<DrawCache>().generator.adopt = false;
        done?
    };
    Ok(effect(&b, json!({"redrawn": b.report.generated})))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.new", CommandKind::Session,
        "Create a drawing (one sheet, a frame and a title block) and make it the active document. Put views of parts and assemblies on it with drawing.add_view or drawing.add_standard_views.",
        new_drawing);
    r.add(MODULE, "drawing.set_properties", CommandKind::Write,
        "Set what the title block says about the drawing: title, author, company, revision, date; and the standard (ISO is first-angle projection, ANSI third-angle).",
        set_properties);
    r.add(
        MODULE,
        "drawing.add_sheet",
        CommandKind::Write,
        "Add a sheet of a standard size.",
        add_sheet,
    );
    r.add(
        MODULE,
        "drawing.set_sheet",
        CommandKind::Write,
        "Change a sheet: its name, size, orientation, frame or title block.",
        set_sheet,
    );
    r.add(
        MODULE,
        "drawing.remove_sheet",
        CommandKind::Write,
        "Take a sheet away, with everything on it. A drawing keeps at least one.",
        remove_sheet,
    );
    r.mark_destructive("drawing.remove_sheet");
    r.add(MODULE, "drawing.set_field", CommandKind::Write,
        "Answer a title block field of a sheet: a prompted field by name, or any property such as Model.Material. An empty value takes the answer back.",
        set_field);
    r.add(MODULE, "drawing.link_rest_roughness", CommandKind::Write,
        "Show the roughness of the sheet's \"all other surfaces\" symbol in the title block: adds a label and a field with the property Drawing.RestRoughness to the sheet's title block, which reads the Ra of that symbol each time the sheet is drawn, so changing the symbol changes the title block. Does nothing twice. `remove: true` takes the fields out again. Example: {\"sheet\": 1}",
        link_rest_roughness);
    r.add(MODULE, "drawing.add_view", CommandKind::Write,
        "Put a view on a sheet. A `base` view shows a part or assembly file (or one `variant` of it) from a direction (front, back, left, right, top, bottom, iso, or an own direction). The others come from a `parent` view: `projected` (turned a quarter, on the `side` given), `section` (the model cut open on a line across the parent, with the cut faces hatched), `detail` (a circle of the parent, enlarged) and `auxiliary` (square onto an edge at an angle). Lines are drawn at once and kept in the drawing; the answer says what came of it.",
        add_view);
    r.add(MODULE, "drawing.add_standard_views", CommandKind::Write,
        "Put the classic arrangement on a sheet: the plan (top) view of a part or assembly with the front under it, the end beside it and an isometric, at the largest standard scale that fits, leaving room for the title block.",
        add_standard_views);
    r.add(MODULE, "drawing.set_view", CommandKind::Write,
        "Change a view: move it, name it, rescale it, show or hide hidden lines, turn it, move a section's cut line or a detail's circle, change the hatching, or show another `variant` of the file in a base view. What it changes in the lines is drawn again, and so are the views made from it. A cut line through the middle of holes, and a detail's circle, are tied to what they are drawn on and follow it at drawing.update.",
        set_view);
    r.add(MODULE, "drawing.remove_view", CommandKind::Write,
        "Take a view off the sheet, with the views made from it (unless `children` is false) and everything written on it.",
        remove_view);
    r.mark_destructive("drawing.remove_view");
    r.add(MODULE, "drawing.add_dimension", CommandKind::Write,
        "Dimension a view: linear (along the axis two points are further apart on), aligned, angular (three points), radius, diameter or ordinate. Give each point as a point of the model (`model`: [x, y, z]) or a place on the view (`at`); one at a corner of the model or at the middle of a hole is fixed to it, and a radius or diameter to its circle, so the dimension follows the part when it changes and is marked sick if that is gone. The answer gives the value it reads.",
        add_dimension);
    r.add(MODULE, "drawing.add_balloon", CommandKind::Write,
        "Put a balloon on a view of an assembly, pointing at one of its components (a file, as in the parts list). It shows the item number the sheet's parts list gives that component, and follows the list when it is renumbered.",
        add_balloon);
    r.add(MODULE, "drawing.add_note", CommandKind::Write,
        "Write a note, a leader (text on an arrow) or a centre mark on a view, at a place given from the view's middle.",
        add_note);
    r.add(MODULE, "drawing.set_annotation", CommandKind::Write,
        "Change a dimension, balloon, note or table: where its text sits, what it says instead of the measured value, a prefix or suffix, a dimension's tolerance (symmetric, limits or deviation) and fit; a table's place, title, columns, rows and widths.",
        set_annotation);
    r.add(
        MODULE,
        "drawing.remove_annotation",
        CommandKind::Write,
        "Take a dimension, balloon, note, centre mark, parts list or table off the sheet, by its id (a hole table's tags go with it).",
        remove_annotation,
    );
    r.mark_destructive("drawing.remove_annotation");
    r.add(MODULE, "drawing.add_parts_list", CommandKind::Write,
        "Put a parts list on a sheet: a table of what the assembly (or part) of a view is made of, one row a file with how many times it is placed, its part number, description and material. It is read from the models each time the drawing is drawn.",
        add_parts_list);
    assysteps::register(r);
    bendtable::register(r);
    markup::register(r);
    richnote::register(r);
    sectionparts::register(r);
    print::register(r);
    standards::register(r);
    symbols::register(r);
    ties::register(r);
    viewfx::register(r);
    viewstyle::register(r);
    r.add(MODULE, "drawing.update", CommandKind::Write,
        "Draw again the views whose model has changed since they were drawn (they are marked out of date until then), or every view with `all`. What is written on them goes with the model: dimensions, centre marks and lines, hole and chamfer notes, a section's cut line, a detail's circle and the hole table take their new places, sizes and words; words that were typed are kept. What can no longer be found on the model is listed in `report.sick` with why, and drawn in the warning colour; `report.not_tied` counts what is tied to nothing, and is marked when the model changes.",
        update);
    r.add(MODULE, "drawing.info", CommandKind::Read,
        "Report the drawing: its sheets, every view (what it shows, where, at what scale, how big it came out, why it could not be drawn, whether its model has changed), every dimension and note (what it reads, whether it is `tied` to the model, or `sick` and `why`), balloons, parts lists with their rows, and whether the whole drawing is sound.",
        info);
    r.add(MODULE, "drawing.render", CommandKind::Read,
        "Draw a sheet as a picture to look at: the frame, title block, views with hatching, dimensions, balloons and parts lists.",
        render);
    r.add(MODULE, "drawing.export_pdf", CommandKind::Session,
        "Write the drawing as a PDF inside the project folder, one page a sheet (or one sheet), vector, at true size.", export_pdf);
    r.mark_writes_files("drawing.export_pdf");
    r.add(
        MODULE,
        "drawing.export_svg",
        CommandKind::Session,
        "Write one sheet as SVG inside the project folder, vector, at true size.",
        export_svg,
    );
    r.mark_writes_files("drawing.export_svg");
    r.add(MODULE, "drawing.export_png", CommandKind::Session,
        "Write one sheet as a picture (PNG) inside the project folder at a resolution in dots to the inch.", export_png);
    r.mark_writes_files("drawing.export_png");
    r.add(MODULE, "drawing.export_dxf", CommandKind::Session,
        "Write one sheet as DXF inside the project folder: the lines of the views on layers by kind, the hatching as lines, the frame, title block and text. Pen weights and paper do not survive a DXF.",
        export_dxf);
    r.mark_writes_files("drawing.export_dxf");
}

#[allow(dead_code)]
const _ANGLES: (&str, &str) = (FIRST_ANGLE, THIRD_ANGLE);

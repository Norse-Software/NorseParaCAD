//! Sheet metal: define the sheet, put a base plate and flanges on a part, read the flat pattern
//! and write it as a DXF for cutting. The model and the maths are in `sf-sheet`; the features
//! that build the solid are in `features/sheetmetal.rs`.
//!
//! Edges: a flange on the base names its edge by number (`{"index": n}`: the edge from corner
//! `n` to corner `n + 1` of the base outline) or by a point near it (`{"near": [x, y, z]}`: the
//! nearest base edge, by x and y). The base's own polygon is used and not the edges of the
//! solid, because the bends turn the solid's edges into surfaces; the polygon does not change
//! when flanges are added, so the number stays right. A flange on another flange names it
//! with `parent` and sits on its free end.

use std::collections::HashMap;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::params::ParameterTable;
use sf_core::session::Session;
use sf_sheet::Tree;
use sf_sheet::rules::Style;

use super::fields::FeatureFields;
use super::state::{
    build_report, feature_id, feature_name, feature_type, features, features_mut, find, next_id,
    part_id, rebuilt, rebuilt_first, unique_name,
};
use super::types::{Expr, FeatureRef};
use crate::Rebuilt;
use crate::features::sheet_flat::{FlatNote, FlatSheet, is_sheet_kind};
use crate::features::sheetmetal as work;

const MODULE: &str = "sheetmetal";

// ------------------------------------------------------------------ fields

/// The fields of the base plate as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BaseFields {
    /// The outline: a sketch of straight lines forming one closed loop, in a plane parallel to XY
    /// (the plate's underside is on the sketch plane).
    #[serde(default)]
    pub sketch_id: Option<i64>,
    /// Or the outline as corners `[x, y]` in the XY plane, in either direction round. Edge `n`
    /// runs from corner `n` to corner `n + 1`.
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
    /// The height of the plate's underside when the outline is given as `points` (0 when left out).
    #[serde(default)]
    pub z: Option<f64>,
    /// Sheet thickness (taken from `sheetmetal.define`, which keeps it up to date).
    #[serde(default)]
    pub thickness: Option<Expr>,
    /// Default inner bend radius.
    #[serde(default)]
    pub radius: Option<Expr>,
    /// K-factor, 0 to 0.5.
    #[serde(default)]
    pub k_factor: Option<Expr>,
    /// The material, as a name.
    #[serde(default)]
    pub material: Option<String>,
    /// The bend deduction table of the sheet (see `sheetmetal.deduction_set`, which keeps it).
    #[serde(default)]
    pub deductions: Option<Vec<DeductionRow>>,
}

/// One row of the bend deduction table.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeductionRow {
    /// The material the row is for; blank for every material.
    #[serde(default)]
    pub material: Option<String>,
    /// The sheet thickness in mm.
    pub thickness: f64,
    /// The inner bend radius in mm.
    pub radius: f64,
    /// The bend angle in degrees, above 0 and below 180.
    pub angle: f64,
    /// The bend deduction in mm: 2 (r + t) tan(angle / 2) minus the bend allowance.
    pub deduction: f64,
}

impl FeatureFields for BaseFields {
    const TYPE: &'static str = "sheet_base";
    const NAME: &'static str = "Sheet Base";
}

/// Where a flange on the base sits: an edge by number or by a point near it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeInput {
    /// The edge from base corner `index` to corner `index + 1`, counting from 0.
    pub index: Option<usize>,
    /// Or a point near the edge, `[x, y, z]` (only x and y are used): the nearest edge is taken.
    pub near: Option<[f64; 3]>,
}

/// The fields of a flange as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlangeFields {
    /// The flange it sits on (by feature id): at its free end. Left out for a flange on the base.
    #[serde(default)]
    pub parent: Option<i64>,
    /// The base edge, for a flange on the base: `{"index": n}` or `{"near": [x, y, z]}`.
    #[serde(default)]
    pub edge: Option<EdgeInput>,
    /// Where along the edge the flange starts, measured from the edge's start corner. 0 when left
    /// out. For a flange on a flange the start side is the one the parent started on.
    #[serde(default)]
    pub offset: Option<Expr>,
    /// How wide the flange is along the edge; the rest of the edge when left out.
    #[serde(default)]
    pub width: Option<Expr>,
    /// The straight leg after the bend, from where the bend ends to the free edge.
    #[serde(default)]
    pub length: Option<Expr>,
    /// The bend angle in degrees, above 0 and at most 180 (90 when left out).
    #[serde(default)]
    pub angle: Option<Expr>,
    /// The inner radius of the bend; the sheet's when left out.
    #[serde(default)]
    pub radius: Option<Expr>,
    /// `up` (towards the base's top face, the default) or `down`.
    #[serde(default)]
    pub direction: Option<String>,
    /// Bend relief at the ends of the bend where the plate goes on beside the flange: `none` (the
    /// default), `rectangular` or `round`.
    #[serde(default)]
    pub relief: Option<String>,
    /// The width of the relief along the edge; the sheet's thickness when left out.
    #[serde(default)]
    pub relief_width: Option<Expr>,
    /// The depth of the relief into the plate; the sheet's thickness when left out.
    #[serde(default)]
    pub relief_depth: Option<Expr>,
}

impl FeatureFields for FlangeFields {
    const TYPE: &'static str = "sheet_flange";
    const NAME: &'static str = "Flange";
}

/// The fields of a hem as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HemFields {
    /// The base edge: `{"index": n}` or `{"near": [x, y, z]}`.
    #[serde(default)]
    pub edge: Option<EdgeInput>,
    /// `closed` (the return leg lies against the sheet, the default) or `open`.
    #[serde(default)]
    pub kind: Option<String>,
    /// The return leg after the bend.
    #[serde(default)]
    pub length: Option<Expr>,
    /// For an open hem: the angle between the return leg and the sheet, in degrees.
    #[serde(default)]
    pub gap_angle: Option<Expr>,
    /// The inner radius of the bend; 0 for a closed hem and the sheet's for an open one when left out.
    #[serde(default)]
    pub radius: Option<Expr>,
    /// `up` (towards the base's top face, the default) or `down`.
    #[serde(default)]
    pub direction: Option<String>,
    /// Where along the edge the hem starts.
    #[serde(default)]
    pub offset: Option<Expr>,
    /// How wide the hem is along the edge; the rest of the edge when left out.
    #[serde(default)]
    pub width: Option<Expr>,
}

impl FeatureFields for HemFields {
    const TYPE: &'static str = "sheet_hem";
    const NAME: &'static str = "Hem";
}

/// The fields of a bend about a line as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BendFields {
    /// A sketch whose first line is the bend line (in a plane parallel to XY).
    #[serde(default)]
    pub sketch_id: Option<i64>,
    /// Or the bend line as two points `[[x, y], [x, y]]`.
    #[serde(default)]
    pub line: Option<Vec<[f64; 2]>>,
    /// The bend angle in degrees, above 0 and at most 180 (90 when left out).
    #[serde(default)]
    pub angle: Option<Expr>,
    /// The inner radius of the bend; the sheet's when left out.
    #[serde(default)]
    pub radius: Option<Expr>,
    /// `up` (towards the base's top face, the default) or `down`.
    #[serde(default)]
    pub direction: Option<String>,
    /// Fold the far side of the plate instead of the near one.
    #[serde(default)]
    pub other_side: Option<bool>,
}

impl FeatureFields for BendFields {
    const TYPE: &'static str = "sheet_bend";
    const NAME: &'static str = "Bend";
}

/// The fields of a contour flange as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourFields {
    /// The base edge: `{"index": n}` or `{"near": [x, y, z]}`.
    #[serde(default)]
    pub edge: Option<EdgeInput>,
    /// The profile as a sketch of straight lines forming one open chain, in a plane square to the edge.
    #[serde(default)]
    pub sketch_id: Option<i64>,
    /// Or the profile as points `[v, w]` (v out from the edge, w up), the first at the edge.
    #[serde(default)]
    pub profile: Option<Vec<[f64; 2]>>,
    /// Where along the edge the flange starts.
    #[serde(default)]
    pub offset: Option<Expr>,
    /// How wide it is along the edge; the rest of the edge when left out.
    #[serde(default)]
    pub width: Option<Expr>,
    /// The inner radius of every bend; the sheet's when left out.
    #[serde(default)]
    pub radius: Option<Expr>,
    /// Bend relief at the first bend: `none`, `rectangular` or `round`.
    #[serde(default)]
    pub relief: Option<String>,
    #[serde(default)]
    pub relief_width: Option<Expr>,
    #[serde(default)]
    pub relief_depth: Option<Expr>,
}

impl FeatureFields for ContourFields {
    const TYPE: &'static str = "sheet_contour";
    const NAME: &'static str = "Contour Flange";
}

/// The fields of a corner as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CornerFields {
    /// The first flange, by feature id.
    #[serde(default)]
    pub flange1: Option<i64>,
    /// The second flange, by feature id.
    #[serde(default)]
    pub flange2: Option<i64>,
    /// `closed` (the flanges meet) or `open` (a seam of `gap`).
    #[serde(default)]
    pub kind: Option<String>,
    /// The width of the seam of an open corner, in mm.
    #[serde(default)]
    pub gap: Option<Expr>,
    /// The relief cut at the corner point: `none` (the default), `square` or `round`.
    #[serde(default)]
    pub relief: Option<String>,
    /// The size of the corner relief in mm (the thickness when left out).
    #[serde(default)]
    pub relief_size: Option<Expr>,
}

impl FeatureFields for CornerFields {
    const TYPE: &'static str = "sheet_corner";
    const NAME: &'static str = "Corner";
}

/// The fields of a cut-out as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutoutFields {
    /// The flange (by feature id) whose flat blank the rectangle is measured in.
    #[serde(default)]
    pub flange: Option<i64>,
    /// Along the flange from its start side.
    #[serde(default)]
    pub s_start: Option<Expr>,
    /// The size along the flange.
    #[serde(default)]
    pub width: Option<Expr>,
    /// Across the flat blank from the bend's start line; negative goes into the plate.
    #[serde(default)]
    pub y_start: Option<Expr>,
    /// The size across the flat blank.
    #[serde(default)]
    pub length: Option<Expr>,
}

impl FeatureFields for CutoutFields {
    const TYPE: &'static str = "sheet_cutout";
    const NAME: &'static str = "Cut-out";
}

/// The fields of a stamped form as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormFields {
    /// `dimple`, `bead` or `louvre`.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub x: Option<Expr>,
    #[serde(default)]
    pub y: Option<Expr>,
    #[serde(default)]
    pub rotation: Option<Expr>,
    #[serde(default)]
    pub size: Option<Expr>,
    #[serde(default)]
    pub length: Option<Expr>,
    #[serde(default)]
    pub height: Option<Expr>,
    #[serde(default)]
    pub angle: Option<Expr>,
}

impl FeatureFields for FormFields {
    const TYPE: &'static str = "sheet_form";
    const NAME: &'static str = "Form";
}

// ------------------------------------------------------------------ helpers

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new("invalid_sheet_metal", message.into()).with_hint(
        "Sheet metal needs: thickness above 0, radius 0 or more, K-factor 0 to 0.5, bend angle above 0 up to 180, a flange that fits its edge and whose blank does not run into the rest.",
    )
}

/// The scope of a part's parameters and an evaluator over it.
fn scope_of(model: &Map<String, Value>) -> HashMap<String, f64> {
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut table = ParameterTable::from_json(list);
    table.evaluate_all();
    table.scope()
}

fn evaluator(scope: &HashMap<String, f64>) -> impl Fn(&str, &str) -> Result<f64, String> + '_ {
    move |text, what| {
        sf_core::expr::evaluate_lists(text, scope).map_err(|e| format!("{what}: {}", e.0))
    }
}

/// The sheet-metal tree of the part as it stands, or why it cannot be had.
fn tree_now(session: &mut Session, doc: Option<&str>) -> Result<(String, Tree), CommandError> {
    let (id, tree, _) = tree_built(session, doc)?;
    Ok((id, tree))
}

/// How many features of a part are built: up to where it is rolled back to.
fn built_count(model: &Map<String, Value>) -> usize {
    let all = features(model).len();
    model
        .get("rollback")
        .and_then(Value::as_i64)
        .map_or(all, |n| usize::try_from(n).unwrap_or(0).min(all))
}

/// The same, with the rebuild it was read from.
fn tree_built(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Tree, Rc<Rebuilt>), CommandError> {
    let (id, built) = rebuilt(session, doc)?;
    let (_, entry) = session.entry(Some(&id))?;
    let scope = scope_of(&entry.doc.model);
    let list = features(&entry.doc.model);
    let upto = built_count(&entry.doc.model);
    let tree = work::tree_of(list, upto, &built.sketches, &evaluator(&scope))
        .map_err(invalid)?
        .ok_or_else(|| {
            CommandError::new("no_sheet_metal", "The part has no sheet-metal base.").with_hint(
                "Define the sheet with sheetmetal.define, then add a base with feature.add_sheet_base.",
            )
        })?;
    Ok((id, tree, built))
}

/// The flat pattern of the part as it stands: the sheet-metal features' own, with the holes and
/// notches ordinary features made in it, and notes on what could not be laid flat.
fn flat_now(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Tree, FlatSheet), CommandError> {
    let (id, tree, built) = tree_built(session, doc)?;
    let mut flat = built.sheet_log.flat_pattern(&tree).map_err(invalid)?;
    // a feature that does not build has done nothing to the folded part
    let (_, entry) = session.entry(Some(&id))?;
    let list = features(&entry.doc.model);
    for (fid, why) in built.errors.iter().filter(|(fid, _)| *fid >= 0) {
        let Some(f) = list.iter().find(|f| feature_id(f) == *fid) else {
            continue;
        };
        let kind = feature_type(f);
        if matches!(
            kind,
            "sketch" | "space_sketch" | "workplane" | "work_axis" | "work_point" | "ucs"
        ) {
            continue;
        }
        let name = feature_name(f).to_owned();
        let what = if is_sheet_kind(kind) {
            "the flat pattern has it and the folded part does not"
        } else {
            "it is not in the flat pattern"
        };
        flat.notes.push(FlatNote {
            feature: *fid,
            text: format!("{name} does not build, so {what}: {why}"),
            name,
            kind: "check",
        });
    }
    Ok((id, tree, flat))
}

/// An answer with the notes of a flat pattern as its warnings.
fn with_notes(mut out: Output, flat: &FlatSheet) -> Output {
    for n in &flat.notes {
        out = out.with_warning(n.text.clone());
    }
    out
}

fn notes_json(flat: &FlatSheet) -> Value {
    flat.notes
        .iter()
        .map(|n| json!({"feature": n.feature, "name": n.name, "kind": n.kind, "text": n.text}))
        .collect()
}

fn text_of(e: &Expr) -> Value {
    json!(e.0)
}

fn pairs(list: &[[f64; 2]]) -> Value {
    json!(list)
}

// ------------------------------------------------------------------ define

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DefineInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// Sheet thickness in mm, above 0. A number or an expression over the part's parameters.
    thickness: Expr,
    /// Default inner bend radius in mm, 0 or more. The thickness when left out.
    radius: Option<Expr>,
    /// K-factor, 0 to 0.5: where the neutral line lies in the thickness, counted from the inner
    /// surface. 0.4 when left out.
    k_factor: Option<Expr>,
    /// The material, as a name (`steel`, `aluminium` ...). Only noted.
    material: Option<String>,
}

fn define(session: &mut Session, i: DefineInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let material = i.material.clone().unwrap_or_default();
    // no radius given: the thickness, or the smallest radius the material's style allows
    let radius = match i.radius.clone() {
        Some(r) => r,
        None => default_radius(session, &doc, &i.thickness, &material)?,
    };
    let k = i.k_factor.clone().unwrap_or_else(|| Expr::of("0.4"));
    // check the numbers against the parameters of the part
    let def = {
        let (_, entry) = session.entry(Some(&doc))?;
        let scope = scope_of(&entry.doc.model);
        let eval = evaluator(&scope);
        let def = sf_sheet::SheetDef {
            thickness: eval(&i.thickness.0, "thickness").map_err(invalid)?,
            radius: eval(&radius.0, "radius").map_err(invalid)?,
            k_factor: eval(&k.0, "K-factor").map_err(invalid)?,
            material: material.clone(),
        };
        def.validate().map_err(|e| invalid(e.0))?;
        def
    };
    let model = &mut session.document_mut(Some(&doc))?.model;
    model.insert(
        "sheetmetal".into(),
        json!({
            "thickness": i.thickness.0, "radius": radius.0, "k_factor": k.0, "material": material,
        }),
    );
    // the base plate carries the sheet: it follows
    let mut updated = Vec::new();
    for f in features_mut(model).iter_mut() {
        if feature_type(f) != "sheet_base" {
            continue;
        }
        if let Some(o) = f.as_object_mut() {
            o.insert("thickness".into(), text_of(&i.thickness));
            o.insert("radius".into(), text_of(&radius));
            o.insert("k_factor".into(), text_of(&k));
            o.insert("material".into(), json!(material));
            updated.push(feature_id(f));
        }
    }
    let mut out = json!({
        "doc": doc,
        "thickness": def.thickness, "radius": def.radius, "k_factor": def.k_factor,
        "material": def.material, "updated_features": updated,
    });
    let mut warnings = Vec::new();
    if let Some(&first) = updated.first() {
        let (report, error, _) = build_report(session, &doc, first)?;
        out["built"] = report["built"].clone();
        out["bodies"] = report["bodies"].clone();
        if let Some(e) = error {
            warnings.push(format!("The part does not build with this sheet: {e}"));
        }
    }
    let mut o = Output::new(out);
    for w in warnings {
        o = o.with_warning(w);
    }
    Ok(o)
}

// ------------------------------------------------------------------ adding

/// Add a feature after checking that the sheet-metal tree stays sound with it in place.
pub(super) fn add_checked(
    session: &mut Session,
    doc: &str,
    name: Option<String>,
    index: Option<usize>,
    base_name: &str,
    kind: &str,
    mut fields: Map<String, Value>,
) -> CommandResult {
    let count = features(&session.document_mut(Some(doc))?.model).len();
    let index = index.unwrap_or(count);
    if index > count {
        return Err(CommandError::new(
            "invalid_input",
            format!("index {index} is past the end: the part has {count} features."),
        )
        .with_hint("Use an index from 0 to the number of features, or leave it out."));
    }
    let before = rebuilt_first(session, Some(doc), index)?;
    let model = &mut session.document_mut(Some(doc))?.model;
    let given = name.unwrap_or_else(|| base_name.to_owned());
    let name = unique_name(features(model), &given);
    let id = next_id(model);

    let mut feature = Map::new();
    feature.insert("id".into(), json!(id));
    feature.insert("name".into(), json!(name));
    feature.insert("type".into(), json!(kind));
    feature.insert("suppressed".into(), json!(false));
    feature.append(&mut fields);
    let feature = Value::Object(feature);

    // would the tree hold with it? (only the features up to it are looked at)
    {
        let (_, entry) = session.entry(Some(doc))?;
        let scope = scope_of(&entry.doc.model);
        let mut list: Vec<Value> = features(&entry.doc.model).to_vec();
        list.insert(index, feature.clone());
        work::tree_of(&list, index + 1, &before.sketches, &evaluator(&scope)).map_err(invalid)?;
    }
    features_mut(&mut session.document_mut(Some(doc))?.model).insert(index, feature);

    let (mut report, error, notes) = build_report(session, doc, id)?;
    report["feature"] = json!(id);
    report["name"] = json!(name);
    report["type"] = json!(kind);
    report["index"] = json!(index);
    let mut out = Output::new(report);
    if let Some(e) = error {
        out = out.with_warning(format!("The feature was added but does not build: {e}"));
    }
    for note in notes {
        out = out.with_warning(note);
    }
    Ok(out)
}

/// The style of a material in a part: the row of the rules table with the part's own changes
/// (`sheetmetal.style_set`) on top. `None` for a material the table does not know.
fn style_in(model: &Map<String, Value>, name: &str) -> Option<Style> {
    let row = sf_sheet::rules::material(name)?;
    let mut style = Style::of(row);
    if let Some(o) = model
        .get("sheet_styles")
        .and_then(|v| v.get(row.name))
        .and_then(Value::as_object)
    {
        for (k, v) in o {
            match (k.as_str(), v) {
                ("min_radius", v) => style.min_radius = v.as_f64().unwrap_or(style.min_radius),
                ("k_small", v) => style.k_small = v.as_f64().unwrap_or(style.k_small),
                ("k_middle", v) => style.k_middle = v.as_f64().unwrap_or(style.k_middle),
                ("k_large", v) => style.k_large = v.as_f64().unwrap_or(style.k_large),
                ("relief", Value::String(w)) => style.relief = w.clone(),
                ("relief_width", v) => {
                    style.relief_width = v.as_f64().unwrap_or(style.relief_width);
                }
                ("relief_depth", v) => {
                    style.relief_depth = v.as_f64().unwrap_or(style.relief_depth);
                }
                _ => {}
            }
        }
    }
    Some(style)
}

/// The inner bend radius a sheet gets when none is given, as an expression: the thickness, or
/// the smallest radius of the material's style (in thicknesses) when that is larger.
fn default_radius(
    session: &mut Session,
    doc: &str,
    thickness: &Expr,
    material: &str,
) -> Result<Expr, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    let Some(style) = style_in(&entry.doc.model, material) else {
        return Ok(thickness.clone());
    };
    if style.min_radius <= 1.0 + 1e-12 {
        Ok(thickness.clone())
    } else {
        Ok(Expr::of(&format!(
            "({}) * {}",
            thickness.0, style.min_radius
        )))
    }
}

/// The K-factor the style of a material gives for a thickness and a radius. `None` without a
/// material (the default of `sheetmetal.define` then applies).
fn rule_k_factor(
    session: &mut Session,
    doc: &str,
    thickness: &Expr,
    radius: Option<&Expr>,
    material: Option<&str>,
) -> Result<Option<Expr>, CommandError> {
    let Some(name) = material.filter(|m| !m.trim().is_empty()) else {
        return Ok(None);
    };
    if sf_sheet::rules::material(name).is_none() {
        return Err(CommandError::new(
            "unknown_material",
            format!(
                "The sheet rules table has no material `{name}`. It has: {}.",
                sf_sheet::rules::material_names()
            ),
        )
        .with_hint("Give the K-factor yourself, or use one of those materials."));
    }
    let (_, entry) = session.entry(Some(doc))?;
    let Some(style) = style_in(&entry.doc.model, name) else {
        return Ok(None);
    };
    let scope = scope_of(&entry.doc.model);
    let eval = evaluator(&scope);
    let t = eval(&thickness.0, "thickness").map_err(invalid)?;
    let r = match radius {
        Some(r) => eval(&r.0, "radius").map_err(invalid)?,
        None => style.default_radius(t),
    };
    Ok(Some(Expr::of(&style.k_factor(r, t).to_string())))
}

/// The sheet of the part and its style: (thickness, radius, style), when the sheet has a
/// material the table knows.
fn sheet_style(
    session: &mut Session,
    doc: &str,
) -> Result<Option<(f64, f64, Style)>, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    let model = &entry.doc.model;
    let Some(def) = model.get("sheetmetal").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(style) = style_in(
        model,
        def.get("material").and_then(Value::as_str).unwrap_or(""),
    ) else {
        return Ok(None);
    };
    let scope = scope_of(model);
    let eval = evaluator(&scope);
    let get = |k: &str| {
        def.get(k)
            .map(|v| match v {
                Value::String(t) => t.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default()
    };
    let t = eval(&get("thickness"), "thickness").map_err(invalid)?;
    let r = eval(&get("radius"), "radius").map_err(invalid)?;
    Ok(Some((t, r, style)))
}

/// `relief: "style"` becomes the relief of the material's style, written out in mm so that the
/// feature keeps its own numbers. Sizes given by the caller win.
fn style_relief(
    session: &mut Session,
    doc: &str,
    relief: &mut Option<String>,
    width: &mut Option<Expr>,
    depth: &mut Option<Expr>,
) -> Result<(), CommandError> {
    if relief
        .as_deref()
        .is_none_or(|r| !r.trim().eq_ignore_ascii_case("style"))
    {
        return Ok(());
    }
    let Some((t, _, style)) = sheet_style(session, doc)? else {
        return Err(CommandError::new(
            "no_style",
            "The relief `style` needs a sheet whose material is in the rules table.",
        )
        .with_hint(format!(
            "Define the sheet with one of: {}.",
            sf_sheet::rules::material_names()
        )));
    };
    let (kind, w, d) = style.relief_for(t);
    *relief = Some(kind.to_owned());
    width.get_or_insert_with(|| Expr::of(&w.to_string()));
    depth.get_or_insert_with(|| Expr::of(&d.to_string()));
    Ok(())
}

/// A warning when a bend radius is below what the material's style allows.
fn radius_warning(
    session: &mut Session,
    doc: &str,
    radius: Option<&Expr>,
) -> Result<Option<String>, CommandError> {
    let Some((t, sheet_r, style)) = sheet_style(session, doc)? else {
        return Ok(None);
    };
    let r = match radius {
        Some(r) => {
            let (_, entry) = session.entry(Some(doc))?;
            let scope = scope_of(&entry.doc.model);
            evaluator(&scope)(&r.0, "radius").map_err(invalid)?
        }
        None => sheet_r,
    };
    let least = style.min_radius * t;
    Ok((r < least - 1e-9).then(|| {
        format!(
            "The bend radius {r} mm is below the smallest the style of {} allows ({least} mm = {} x the thickness): the sheet may crack. Change the style with sheetmetal.style_set if your press brake allows it.",
            style.material, style.min_radius
        )
    }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddBaseInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Sheet Base` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The outline as a sketch of straight lines forming one closed loop, in a plane parallel to
    /// XY: the plate's underside is on that plane. Give this or `points`.
    sketch_id: Option<i64>,
    /// The outline as corners `[x, y]` on the XY plane, in either direction round (at least 3,
    /// no crossing edges). Edge `n` runs from corner `n` to corner `n + 1`. Give this or
    /// `sketch_id`.
    points: Option<Vec<[f64; 2]>>,
    /// With `points`: the height of the plate's underside (0 when left out).
    z: Option<f64>,
    /// Define the sheet at the same time: the thickness in mm (a number or an expression over the
    /// part's parameters). Left out: the sheet defined with `sheetmetal.define` is used.
    thickness: Option<Expr>,
    /// With `thickness`: the inner bend radius. The thickness when left out.
    radius: Option<Expr>,
    /// With `thickness`: the K-factor, 0 to 0.5. Left out: taken from the sheet rules table for
    /// the material and the radius (0.4 without a material).
    k_factor: Option<Expr>,
    /// With `thickness`: the material (`steel`, `stainless`, `aluminium`, `copper`, `brass`
    /// are in the rules table).
    material: Option<String>,
}

fn add_base(session: &mut Session, i: AddBaseInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if i.sketch_id.is_some() == i.points.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "Give the outline of the base as either `sketch_id` or `points`, not both and not neither.",
        ));
    }
    let model = &session.document_mut(Some(&doc))?.model;
    if features(model)
        .iter()
        .any(|f| feature_type(f) == "sheet_base")
    {
        return Err(invalid("The part already has a sheet-metal base."));
    }
    // a thickness here defines the sheet too, with a K-factor from the rules table when none is given
    if let Some(thickness) = i.thickness.clone() {
        let k_factor = match i.k_factor.clone() {
            Some(k) => Some(k),
            None => rule_k_factor(
                session,
                &doc,
                &thickness,
                i.radius.as_ref(),
                i.material.as_deref(),
            )?,
        };
        define(
            session,
            DefineInput {
                doc: Some(doc.clone()),
                thickness,
                radius: i.radius.clone(),
                k_factor,
                material: i.material.clone(),
            },
        )?;
    } else if i.radius.is_some() || i.k_factor.is_some() || i.material.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "A radius, K-factor or material here needs the thickness too: give `thickness`, or define the sheet with sheetmetal.define.",
        ));
    }
    let model = &session.document_mut(Some(&doc))?.model;
    let def = model.get("sheetmetal").cloned().ok_or_else(|| {
        CommandError::new("no_sheet_defined", "The sheet is not defined yet.")
            .with_hint("Call sheetmetal.define with the thickness first.")
    })?;
    let mut fields = Map::new();
    if let Some(s) = i.sketch_id {
        fields.insert("sketch_id".into(), json!(s));
    }
    if let Some(p) = &i.points {
        fields.insert("points".into(), pairs(p));
        if let Some(z) = i.z {
            fields.insert("z".into(), json!(z));
        }
    }
    for k in ["thickness", "radius", "k_factor", "material"] {
        fields.insert(k.into(), def.get(k).cloned().unwrap_or(Value::Null));
    }
    add_checked(
        session,
        &doc,
        i.name,
        i.index,
        BaseFields::NAME,
        BaseFields::TYPE,
        fields,
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddFlangeInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Flange` when left out.
    name: Option<String>,
    /// Where in the feature list to put it (after what it sits on). At the end when left out.
    index: Option<usize>,
    /// The base edge for a flange on the base: `{"index": n}` (the edge from base corner n to
    /// corner n + 1) or `{"near": [x, y, z]}` (the nearest edge, by x and y).
    edge: Option<EdgeInput>,
    /// The flange it sits on, by id or name: the new flange is on its free end and `edge` is left
    /// out. Left out for a flange on the base.
    parent: Option<FeatureRef>,
    /// The straight leg after the bend, in mm, above 0. Measured along the leg from where the
    /// bend ends to the free edge, so an L bracket's leg stands `thickness + radius + length`
    /// above the underside of the base.
    length: Expr,
    /// The bend angle in degrees, above 0 and at most 180. 90 when left out.
    angle: Option<Expr>,
    /// The inner radius of the bend. The sheet's when left out.
    radius: Option<Expr>,
    /// The width along the edge. The rest of the edge (after `offset`) when left out.
    width: Option<Expr>,
    /// The distance along the edge, from its start corner, to where the flange starts. 0 when
    /// left out.
    offset: Option<Expr>,
    /// `up` (towards the base's top face) or `down`. `up` when left out.
    direction: Option<String>,
    /// Bend relief: `none` (the default), `rectangular`, `round` or `style` (the relief of the
    /// sheet material's style, see sheetmetal.style_list). At each end of the bend where
    /// the plate goes on beside the flange (the flange does not reach the corner) a notch
    /// `relief_width` along the edge and `relief_depth` into the plate is cut out of the plate,
    /// so it does not tear there. A round relief is a slot with a half-round bottom (its depth
    /// at least half its width). Only for a flange on the base. The notches are cut out of the
    /// solid and out of the flat pattern.
    relief: Option<String>,
    /// The width of the relief along the edge, in mm. The sheet's thickness when left out.
    relief_width: Option<Expr>,
    /// The depth of the relief into the plate, in mm. The sheet's thickness when left out.
    relief_depth: Option<Expr>,
}

fn add_flange(session: &mut Session, mut i: AddFlangeInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    style_relief(
        session,
        &doc,
        &mut i.relief,
        &mut i.relief_width,
        &mut i.relief_depth,
    )?;
    let warning = radius_warning(session, &doc, i.radius.as_ref())?;
    let mut fields = Map::new();
    if let Some(p) = &i.parent {
        let model = &session.document_mut(Some(&doc))?.model;
        let list = features(model);
        let at = find(list, p)?;
        if !matches!(feature_type(&list[at]), "sheet_flange" | "sheet_bend") {
            return Err(invalid(format!(
                "`{p}` is not a flange or a bend: a flange can sit on another flange or on a bend only."
            )));
        }
        fields.insert("parent".into(), json!(feature_id(&list[at])));
    }
    if let Some(e) = &i.edge {
        let edge = match (e.index, e.near) {
            (Some(n), None) => json!({"index": n}),
            (None, Some(p)) => json!({"near": p}),
            _ => {
                return Err(CommandError::new(
                    "invalid_input",
                    "The edge is {\"index\": n} or {\"near\": [x, y, z]}, one of the two.",
                ));
            }
        };
        fields.insert("edge".into(), edge);
    }
    fields.insert("length".into(), text_of(&i.length));
    fields.insert(
        "angle".into(),
        text_of(&i.angle.clone().unwrap_or_else(|| Expr::of("90"))),
    );
    for (key, value) in [
        ("radius", &i.radius),
        ("width", &i.width),
        ("offset", &i.offset),
    ] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    fields.insert(
        "direction".into(),
        json!(i.direction.clone().unwrap_or_else(|| "up".to_owned())),
    );
    if let Some(r) = &i.relief {
        fields.insert("relief".into(), json!(r));
    }
    for (key, value) in [
        ("relief_width", &i.relief_width),
        ("relief_depth", &i.relief_depth),
    ] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    let out = add_checked(
        session,
        &doc,
        i.name,
        i.index,
        FlangeFields::NAME,
        FlangeFields::TYPE,
        fields,
    )?;
    Ok(match warning {
        Some(w) => out.with_warning(w),
        None => out,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddHemInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Hem` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The base edge to fold back: `{"index": n}` or `{"near": [x, y, z]}`.
    edge: EdgeInput,
    /// The return leg after the bend, in mm, above 0.
    length: Expr,
    /// `closed` (a bend of 180 degrees: the return leg lies against the sheet) or `open` (a bend of
    /// 180 degrees less `gap_angle`). `closed` when left out.
    kind: Option<String>,
    /// For an open hem: the angle in degrees, above 0 and below 180, between the return leg and
    /// the sheet. Must be left out (or 0) for a closed hem.
    gap_angle: Option<Expr>,
    /// The inner radius of the bend. Left out: 0 for a closed hem (the leg lies on the sheet) and
    /// the sheet's radius for an open one.
    radius: Option<Expr>,
    /// The width along the edge. The rest of the edge (after `offset`) when left out.
    width: Option<Expr>,
    /// The distance along the edge, from its start corner, to where the hem starts. 0 when left out.
    offset: Option<Expr>,
    /// `up` (towards the base's top face) or `down`. `up` when left out.
    direction: Option<String>,
}

fn add_hem(session: &mut Session, i: AddHemInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let mut fields = Map::new();
    let edge = match (i.edge.index, i.edge.near) {
        (Some(n), None) => json!({"index": n}),
        (None, Some(p)) => json!({"near": p}),
        _ => {
            return Err(CommandError::new(
                "invalid_input",
                "The edge is {\"index\": n} or {\"near\": [x, y, z]}, one of the two.",
            ));
        }
    };
    fields.insert("edge".into(), edge);
    fields.insert("length".into(), text_of(&i.length));
    fields.insert(
        "kind".into(),
        json!(i.kind.clone().unwrap_or_else(|| "closed".to_owned())),
    );
    for (key, value) in [
        ("gap_angle", &i.gap_angle),
        ("radius", &i.radius),
        ("width", &i.width),
        ("offset", &i.offset),
    ] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    fields.insert(
        "direction".into(),
        json!(i.direction.clone().unwrap_or_else(|| "up".to_owned())),
    );
    add_checked(
        session,
        &doc,
        i.name,
        i.index,
        HemFields::NAME,
        HemFields::TYPE,
        fields,
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddBendInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Bend` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// A sketch whose first line is the bend line. Give this or `line`.
    sketch_id: Option<i64>,
    /// The bend line as two points `[[x, y], [x, y]]`. Give this or `sketch_id`.
    line: Option<Vec<[f64; 2]>>,
    /// The bend angle in degrees, above 0 and at most 180. 90 when left out.
    angle: Option<Expr>,
    /// The inner radius of the bend. The sheet's when left out.
    radius: Option<Expr>,
    /// `up` (towards the base's top face) or `down`. `up` when left out.
    direction: Option<String>,
    /// Fold the far side of the plate instead of the near one.
    other_side: Option<bool>,
}

fn add_bend(session: &mut Session, i: AddBendInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if i.sketch_id.is_some() == i.line.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "Give the bend line as either `sketch_id` or `line`, not both and not neither.",
        ));
    }
    let mut fields = Map::new();
    if let Some(s) = i.sketch_id {
        fields.insert("sketch_id".into(), json!(s));
    }
    if let Some(l) = &i.line {
        if l.len() != 2 {
            return Err(CommandError::new(
                "invalid_input",
                "The bend line is two points: [[x, y], [x, y]].",
            ));
        }
        fields.insert("line".into(), pairs(l));
    }
    fields.insert(
        "angle".into(),
        text_of(&i.angle.clone().unwrap_or_else(|| Expr::of("90"))),
    );
    if let Some(r) = &i.radius {
        fields.insert("radius".into(), text_of(r));
    }
    fields.insert(
        "direction".into(),
        json!(i.direction.clone().unwrap_or_else(|| "up".to_owned())),
    );
    fields.insert("other_side".into(), json!(i.other_side.unwrap_or(false)));
    let warning = radius_warning(session, &doc, i.radius.as_ref())?;
    let out = add_checked(
        session,
        &doc,
        i.name,
        i.index,
        BendFields::NAME,
        BendFields::TYPE,
        fields,
    )?;
    Ok(match warning {
        Some(w) => out.with_warning(w),
        None => out,
    })
}

// ------------------------------------------------------------------ contour, corner, cut-out, form

fn edge_json(e: &EdgeInput) -> Result<Value, CommandError> {
    match (e.index, e.near) {
        (Some(n), None) => Ok(json!({"index": n})),
        (None, Some(p)) => Ok(json!({"near": p})),
        _ => Err(CommandError::new(
            "invalid_input",
            "The edge is {\"index\": n} or {\"near\": [x, y, z]}, one of the two.",
        )),
    }
}

/// The feature id of a flange named by id or name; it must be a flange (or a contour flange's first).
fn flange_id(session: &mut Session, doc: &str, r: &FeatureRef) -> Result<i64, CommandError> {
    let model = &session.document_mut(Some(doc))?.model;
    let list = features(model);
    let at = find(list, r)?;
    if !matches!(
        feature_type(&list[at]),
        "sheet_flange" | "sheet_contour" | "sheet_hem"
    ) {
        return Err(invalid(format!(
            "`{r}` is not a flange: this needs a flange, hem or contour flange feature."
        )));
    }
    Ok(feature_id(&list[at]))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddContourInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Contour Flange` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The base edge the profile is swept along: `{"index": n}` or `{"near": [x, y, z]}`.
    edge: EdgeInput,
    /// The profile as a sketch of straight lines forming one open chain in a plane square to the
    /// edge; the end nearest the edge must lie on it. Give this or `profile`.
    sketch_id: Option<i64>,
    /// Or the profile as points `[[v, w], ...]`: `v` out from the edge along the sheet, `w` up
    /// from the top face, the first point at `[0, 0]`. Each segment is a straight leg (its length
    /// is the leg after the bend, as for a flange) and each vertex a bend of the angle the
    /// profile turns there; a left turn is up, a right turn down. Give this or `sketch_id`.
    profile: Option<Vec<[f64; 2]>>,
    /// Where along the edge it starts. 0 when left out.
    offset: Option<Expr>,
    /// How wide along the edge; the rest of the edge when left out.
    width: Option<Expr>,
    /// The inner radius of every bend; the sheet's when left out.
    radius: Option<Expr>,
    /// Bend relief at the first bend: `none` (default), `rectangular`, `round` or `style`.
    relief: Option<String>,
    relief_width: Option<Expr>,
    relief_depth: Option<Expr>,
}

fn add_contour(session: &mut Session, mut i: AddContourInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if i.sketch_id.is_some() == i.profile.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "Give the profile as either `sketch_id` or `profile`, not both and not neither.",
        ));
    }
    style_relief(
        session,
        &doc,
        &mut i.relief,
        &mut i.relief_width,
        &mut i.relief_depth,
    )?;
    let warning = radius_warning(session, &doc, i.radius.as_ref())?;
    let mut fields = Map::new();
    fields.insert("edge".into(), edge_json(&i.edge)?);
    if let Some(sk) = i.sketch_id {
        fields.insert("sketch_id".into(), json!(sk));
    }
    if let Some(p) = &i.profile {
        fields.insert("profile".into(), pairs(p));
    }
    for (key, value) in [
        ("offset", &i.offset),
        ("width", &i.width),
        ("radius", &i.radius),
        ("relief_width", &i.relief_width),
        ("relief_depth", &i.relief_depth),
    ] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    if let Some(r) = &i.relief {
        fields.insert("relief".into(), json!(r));
    }
    let out = add_checked(
        session,
        &doc,
        i.name,
        i.index,
        ContourFields::NAME,
        ContourFields::TYPE,
        fields,
    )?;
    Ok(match warning {
        Some(w) => out.with_warning(w),
        None => out,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCornerInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Corner` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The first flange, by id or name.
    flange1: FeatureRef,
    /// The second flange, on the neighbouring edge, by id or name.
    flange2: FeatureRef,
    /// `closed` (the flanges meet, no gap; the default), `open` (each flange is cut back by
    /// half the gap, so a seam of `gap` is left between them) or `overlap` (the leg of `flange1`
    /// runs on past the corner by the other's radius plus the thickness and covers the end of
    /// `flange2`, whose leg reaches to `gap` from it; both flanges bent 90 degrees).
    kind: Option<String>,
    /// The seam of an open corner in mm, above 0. Must be left out (or 0) for a closed corner.
    /// For an overlapping corner the clearance between the two legs (0 or more, 0 when left out).
    gap: Option<Expr>,
    /// A relief cut at the corner point so the sheet does not tear where the two bends meet:
    /// `none` (the default), `square` (a square of `relief_size` on each side of the corner point:
    /// out of the plate and `relief_size` across each flange's flat blank) or `round` (the same,
    /// but the part in the plate is a quarter circle of radius `relief_size`).
    relief: Option<String>,
    /// The size of the corner relief in mm, above half the seam and below each flange's flat
    /// blank length. The sheet thickness when left out.
    relief_size: Option<Expr>,
}

fn add_corner(session: &mut Session, i: AddCornerInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let (a, b) = (
        flange_id(session, &doc, &i.flange1)?,
        flange_id(session, &doc, &i.flange2)?,
    );
    let mut fields = Map::new();
    fields.insert("flange1".into(), json!(a));
    fields.insert("flange2".into(), json!(b));
    fields.insert(
        "kind".into(),
        json!(i.kind.clone().unwrap_or_else(|| "closed".to_owned())),
    );
    if let Some(g) = &i.gap {
        fields.insert("gap".into(), text_of(g));
    }
    if let Some(r) = &i.relief {
        fields.insert("relief".into(), json!(r));
    }
    if let Some(s) = &i.relief_size {
        fields.insert("relief_size".into(), text_of(s));
    }
    add_checked(
        session,
        &doc,
        i.name,
        i.index,
        CornerFields::NAME,
        CornerFields::TYPE,
        fields,
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCutoutInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Cut-out` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The flange (id or name) whose flat blank the rectangle is measured in.
    flange: FeatureRef,
    /// Where it starts along the flange, from the flange's start side, in mm. 0 when left out.
    s_start: Option<Expr>,
    /// Its size along the flange, in mm.
    width: Expr,
    /// Where it starts across the flat blank, measured from the start line of the bend: 0 is
    /// where the bend zone begins, a negative number reaches into the plate beside the bend, and
    /// the bend zone (its allowance long) and the leg follow. 0 when left out.
    y_start: Option<Expr>,
    /// Its size across the flat blank in mm. A cut-out that covers the bend zone is a slot across
    /// the fold.
    length: Expr,
}

fn add_cutout(session: &mut Session, i: AddCutoutInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let flange = flange_id(session, &doc, &i.flange)?;
    let mut fields = Map::new();
    fields.insert("flange".into(), json!(flange));
    fields.insert("width".into(), text_of(&i.width));
    fields.insert("length".into(), text_of(&i.length));
    for (key, value) in [("s_start", &i.s_start), ("y_start", &i.y_start)] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    add_checked(
        session,
        &doc,
        i.name,
        i.index,
        CutoutFields::NAME,
        CutoutFields::TYPE,
        fields,
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddFormInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Form` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// The tool: `dimple`, `bead` or `louvre` (see sheetmetal.form_library).
    kind: String,
    /// Where it stands on the plate, in the base's coordinates: the centre of a dimple or bead,
    /// the middle of a louvre's hinge.
    x: Expr,
    y: Expr,
    /// Turns the form about its place, in degrees from the +x direction. 0 when left out.
    rotation: Option<Expr>,
    /// A dimple's diameter at the foot, a bead's width at the foot, or a louvre's width along the hinge.
    size: Expr,
    /// A bead's length or a louvre's tab length. Not used for a dimple.
    length: Option<Expr>,
    /// How far a dimple or bead rises above the top face. Not used for a louvre.
    height: Option<Expr>,
    /// A louvre's bend angle in degrees, above 0 and at most 90. 30 when left out.
    angle: Option<Expr>,
}

fn add_form(session: &mut Session, i: AddFormInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if sf_sheet::FormKind::parse(&i.kind).is_none() {
        return Err(CommandError::new(
            "invalid_input",
            format!("The form `{}` is not in the library.", i.kind),
        )
        .with_hint("The library has: dimple, bead, louvre (see sheetmetal.form_library)."));
    }
    let mut fields = Map::new();
    fields.insert("kind".into(), json!(i.kind.trim().to_ascii_lowercase()));
    fields.insert("x".into(), text_of(&i.x));
    fields.insert("y".into(), text_of(&i.y));
    fields.insert("size".into(), text_of(&i.size));
    for (key, value) in [
        ("rotation", &i.rotation),
        ("length", &i.length),
        ("height", &i.height),
        ("angle", &i.angle),
    ] {
        if let Some(v) = value {
            fields.insert(key.into(), text_of(v));
        }
    }
    add_checked(
        session,
        &doc,
        i.name,
        i.index,
        FormFields::NAME,
        FormFields::TYPE,
        fields,
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoInput {}

fn form_library(_: &mut Session, _: NoInput) -> CommandResult {
    Ok(Output::new(json!({"forms": [
        {
            "kind": "dimple",
            "fields": ["x", "y", "size", "height", "rotation"],
            "shape": "A round bump with walls at 45 degrees, pressed into the underside the same: size is the diameter at the foot, height the rise above the top face (size must be above 2 x height). The volume of the part does not change; the flat pattern gets two circle marks (foot and top).",
        },
        {
            "kind": "bead",
            "fields": ["x", "y", "size", "length", "height", "rotation"],
            "shape": "A raised ridge with walls at 45 degrees and flat ends: size is the width at the foot (above 2 x height), length its length along the rotation, height its rise. The volume does not change; the flat pattern gets a rectangle mark.",
        },
        {
            "kind": "louvre",
            "fields": ["x", "y", "size", "length", "angle", "rotation"],
            "shape": "A tab of size (along the hinge) x length cut out of the plate on three sides and bent up by angle degrees about the fourth, at the underside; (x, y) is the middle of the hinge and the tab runs 90 degrees from the rotation. The flat pattern gets the cut sides and a bend mark on the hinge.",
        },
    ]})))
}

// ------------------------------------------------------------------ styles

fn style_json(model: &Map<String, Value>, name: &str) -> Option<Value> {
    let style = style_in(model, name)?;
    let factory = Style::of(sf_sheet::rules::material(name)?);
    Some(json!({
        "material": style.material, "density": style.density,
        "min_radius": style.min_radius,
        "k_small": style.k_small, "k_middle": style.k_middle, "k_large": style.k_large,
        "relief": style.relief, "relief_width": style.relief_width, "relief_depth": style.relief_depth,
        "changed": style != factory,
        "default": style.material == sf_sheet::rules::DEFAULT_MATERIAL,
    }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StyleListInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn style_list(session: &mut Session, i: StyleListInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let (_, entry) = session.entry(Some(&doc))?;
    let model = &entry.doc.model;
    let styles: Vec<Value> = sf_sheet::rules::MATERIALS
        .iter()
        .filter_map(|m| style_json(model, m.name))
        .collect();
    Ok(Output::new(json!({
        "doc": doc,
        "default_material": sf_sheet::rules::DEFAULT_MATERIAL,
        "styles": styles,
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StyleSetInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The material whose style is changed: steel, stainless, aluminium, copper or brass.
    material: String,
    /// The smallest inner bend radius, as a multiple of the thickness (0 or more).
    min_radius: Option<f64>,
    /// The K-factor for a radius below the thickness (0 to 0.5).
    k_small: Option<f64>,
    /// The K-factor for a radius from the thickness up to three times it (0 to 0.5).
    k_middle: Option<f64>,
    /// The K-factor for a radius of three thicknesses or more (0 to 0.5).
    k_large: Option<f64>,
    /// The relief `style` gives a new flange: `rectangular` or `round`.
    relief: Option<String>,
    /// The width of that relief, as a multiple of the thickness (above 0).
    relief_width: Option<f64>,
    /// The depth of that relief, as a multiple of the thickness (above 0).
    relief_depth: Option<f64>,
    /// Put the factory style of the material back (the other fields are then not allowed).
    #[serde(default)]
    reset: bool,
}

fn style_set(session: &mut Session, i: StyleSetInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let Some(row) = sf_sheet::rules::material(&i.material) else {
        return Err(CommandError::new(
            "unknown_material",
            format!(
                "The sheet rules table has no material `{}`. It has: {}.",
                i.material,
                sf_sheet::rules::material_names()
            ),
        ));
    };
    let given = i.min_radius.is_some()
        || i.k_small.is_some()
        || i.k_middle.is_some()
        || i.k_large.is_some()
        || i.relief.is_some()
        || i.relief_width.is_some()
        || i.relief_depth.is_some();
    if i.reset && given {
        return Err(CommandError::new(
            "invalid_input",
            "`reset` puts the factory style back: do not give numbers with it.",
        ));
    }
    if !i.reset && !given {
        return Err(CommandError::new(
            "invalid_input",
            "Give at least one number to change, or `reset: true`.",
        ));
    }
    let current = {
        let (_, entry) = session.entry(Some(&doc))?;
        style_in(&entry.doc.model, row.name)
    }
    .unwrap_or_else(|| Style::of(row));
    let mut next = current;
    if i.reset {
        next = Style::of(row);
    } else {
        next.min_radius = i.min_radius.unwrap_or(next.min_radius);
        next.k_small = i.k_small.unwrap_or(next.k_small);
        next.k_middle = i.k_middle.unwrap_or(next.k_middle);
        next.k_large = i.k_large.unwrap_or(next.k_large);
        if let Some(r) = &i.relief {
            next.relief = r.trim().to_ascii_lowercase();
        }
        next.relief_width = i.relief_width.unwrap_or(next.relief_width);
        next.relief_depth = i.relief_depth.unwrap_or(next.relief_depth);
        next.validate().map_err(|e| {
            CommandError::new("invalid_style", format!("The style of {}: {e}.", row.name))
        })?;
    }
    let model = &mut session.document_mut(Some(&doc))?.model;
    let mut all = model
        .get("sheet_styles")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if next == Style::of(row) {
        all.remove(row.name);
    } else {
        all.insert(
            row.name.to_owned(),
            json!({
                "min_radius": next.min_radius,
                "k_small": next.k_small, "k_middle": next.k_middle, "k_large": next.k_large,
                "relief": next.relief,
                "relief_width": next.relief_width, "relief_depth": next.relief_depth,
            }),
        );
    }
    if all.is_empty() {
        model.remove("sheet_styles");
    } else {
        model.insert("sheet_styles".into(), Value::Object(all));
    }
    let (_, entry) = session.entry(Some(&doc))?;
    let out = style_json(&entry.doc.model, row.name).unwrap_or(Value::Null);
    Ok(Output::new(json!({"doc": doc, "style": out})))
}

// ------------------------------------------------------------------ convert a solid

// in `sheetmetal/convert.rs`
mod convert;

// ------------------------------------------------------------------ flat pattern

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn point(p: [f64; 2]) -> Value {
    json!([p[0], p[1]])
}

fn pattern_json(doc: &str, tree: &Tree, sheet: &FlatSheet) -> Value {
    let flat = &sheet.pattern;
    let bends: Vec<Value> = flat
        .bends
        .iter()
        .map(|b| {
            json!({
                "bend": b.bend, "flange": b.flange, "from": point(b.from), "to": point(b.to),
                "angle": b.angle, "direction": b.direction.name(), "radius": b.radius,
                "allowance": b.allowance, "length": b.length,
                "rule": if tree.deduction_for(b.angle, b.radius).is_some() { "deduction" } else { "k_factor" },
            })
        })
        .collect();
    let table: Vec<Value> = flat
        .bends
        .iter()
        .map(|b| {
            json!({
                "bend": b.bend, "angle": b.angle, "radius": b.radius,
                "direction": b.direction.name(), "allowance": b.allowance, "length": b.length,
                "rule": if tree.deduction_for(b.angle, b.radius).is_some() { "deduction" } else { "k_factor" },
            })
        })
        .collect();
    let outline: Vec<Value> = flat.outline.iter().copied().map(point).collect();
    let mut outlines = vec![json!(outline)];
    outlines.extend(
        sheet
            .others
            .iter()
            .map(|o| o.iter().copied().map(point).collect::<Value>()),
    );
    let mut holes: Vec<Value> = flat
        .holes
        .iter()
        .map(|h| {
            json!({
                "cutout": h.id, "flange": h.flange,
                "polygon": h.polygon.iter().copied().map(point).collect::<Vec<_>>(),
                "area": h.area,
            })
        })
        .collect();
    holes.extend(sheet.holes.iter().map(|h| {
        let mut v = json!({
            "cutout": h.feature, "feature": h.feature, "name": h.name, "flange": h.flange,
            "polygon": h.polygon.iter().copied().map(point).collect::<Vec<_>>(),
            "area": h.area,
        });
        if let Some((c, r)) = h.circle {
            v["circle"] = json!({"centre": point(c), "diameter": 2.0 * r});
        }
        v
    }));
    json!({
        "doc": doc,
        "sheet": {
            "thickness": tree.def.thickness, "radius": tree.def.radius,
            "k_factor": tree.def.k_factor, "material": tree.def.material,
            "density": sf_sheet::rules::material(&tree.def.material).map(|m| m.density),
        },
        "z": tree.base.z0,
        "outline": outline,
        "outlines": outlines,
        "bend_lines": bends,
        "bend_table": table,
        "bend_count": flat.bends.len(),
        "blank": {
            "width": flat.width(), "height": flat.height(),
            "min": point(flat.min), "max": point(flat.max),
        },
        "relief_cutouts": flat.cutouts.iter().map(|c| c.iter().copied().map(point).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "holes": holes,
        "notes": notes_json(sheet),
        "form_marks": flat.marks.iter().map(|(id, kind, marks)| json!({
            "form": id, "kind": kind.name(),
            "marks": marks.iter().map(|m| json!({
                "role": m.role, "closed": m.closed,
                "points": m.points.iter().copied().map(point).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "area": flat.area,
        "weight": sf_sheet::rules::material(&tree.def.material)
            .map(|m| flat.area * tree.def.thickness * 1e-9 * m.density),
    })
}

fn flat_pattern(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, tree, flat) = flat_now(session, i.doc.as_deref())?;
    let answer = pattern_json(&doc, &tree, &flat);
    Ok(with_notes(Output::new(answer), &flat))
}

// ------------------------------------------------------------------ dxf

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// Where to write the DXF, inside the project folder. `.dxf` is added if missing.
    path: String,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

fn export_dxf(session: &mut Session, i: ExportInput) -> CommandResult {
    let mut target = session.resolve_path(&i.path, true)?;
    if target
        .extension()
        .is_none_or(|e| !e.eq_ignore_ascii_case("dxf"))
    {
        let mut s = target.into_os_string();
        s.push(".dxf");
        target = s.into();
    }
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let (doc, _, sheet) = flat_now(session, i.doc.as_deref())?;
    let flat = &sheet.pattern;
    let mut dxf = sf_dxf::DxfDocument::new();
    for outline in std::iter::once(&flat.outline).chain(&sheet.others) {
        dxf.polyline(outline, true, "CUT");
    }
    // the relief notches are part of the outline, which goes round them
    for b in &flat.bends {
        dxf.line(b.from, b.to, "BEND");
    }
    // cut-outs are holes: closed polylines on the cutting layer
    for h in &flat.holes {
        dxf.polyline(&h.polygon, true, "CUT");
    }
    // the holes ordinary features made: a round one is a true circle
    for h in &sheet.holes {
        match h.circle {
            Some((centre, radius)) => dxf.circle(centre, radius, "CUT"),
            None => dxf.polyline(&h.polygon, true, "CUT"),
        }
    }
    // the marks of the stamped forms are not cut
    for (_, _, marks) in &flat.marks {
        for m in marks {
            if m.role == "bend" {
                if let [a, b] = m.points.as_slice() {
                    dxf.line(*a, *b, "BEND");
                }
            } else {
                dxf.polyline(&m.points, m.closed, "FORM");
            }
        }
    }
    dxf.save(&target).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    let answer = json!({
        "doc": doc,
        "path": target.display().to_string(),
        "entities": dxf.len(),
        "layers": dxf.layers(),
        "bends": flat.bends.len(),
        "holes": flat.holes.len() + sheet.holes.len(),
        "blank": {"width": flat.width(), "height": flat.height()},
        "area": flat.area,
        "notes": notes_json(&sheet),
    });
    Ok(with_notes(Output::new(answer), &sheet))
}

// ------------------------------------------------------------------ bend deduction table

fn deduction_rows(model: &Map<String, Value>) -> Vec<Value> {
    features(model)
        .iter()
        .find(|f| feature_type(f) == "sheet_base")
        .and_then(|f| f.get("deductions"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn same_row(a: &Value, material: &str, thickness: f64, radius: f64, angle: f64) -> bool {
    let n = |k: &str| a.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    a.get("material")
        .and_then(Value::as_str)
        .unwrap_or("")
        .eq_ignore_ascii_case(material)
        && (n("thickness") - thickness).abs() < 1e-6
        && (n("radius") - radius).abs() < 1e-6
        && (n("angle") - angle).abs() < 1e-6
}

/// Write the rows on every base of the part, build again, and say what the sheet makes of them.
fn store_deductions(session: &mut Session, doc: &str, rows: Vec<Value>) -> CommandResult {
    let model = &mut session.document_mut(Some(doc))?.model;
    let mut bases = Vec::new();
    for f in features_mut(model).iter_mut() {
        if feature_type(f) != "sheet_base" {
            continue;
        }
        if let Some(o) = f.as_object_mut() {
            if rows.is_empty() {
                o.remove("deductions");
            } else {
                o.insert("deductions".into(), Value::Array(rows.clone()));
            }
            bases.push(feature_id(f));
        }
    }
    let Some(&first) = bases.first() else {
        return Err(
            CommandError::new("no_sheet_metal", "The part has no sheet-metal base.").with_hint(
                "Define the sheet with sheetmetal.define, then add a base with feature.add_sheet_base.",
            ),
        );
    };
    let (report, error, _) = build_report(session, doc, first)?;
    let mut out = deduction_report(session, doc, &rows)?;
    out["built"] = report["built"].clone();
    let mut o = Output::new(out);
    if let Some(e) = error {
        o = o.with_warning(format!("The part does not build with this table: {e}"));
    }
    Ok(o)
}

fn deduction_report(
    session: &mut Session,
    doc: &str,
    rows: &[Value],
) -> Result<Value, CommandError> {
    let sheet = tree_now(session, Some(doc)).ok().map(|(_, t)| t);
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let n = |k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let row = sf_sheet::BendDeduction {
                thickness: n("thickness"),
                radius: n("radius"),
                angle: n("angle"),
                deduction: n("deduction"),
            };
            let material = r.get("material").and_then(Value::as_str).unwrap_or("");
            let applies = sheet.as_ref().is_some_and(|t| {
                (material.is_empty() || material.eq_ignore_ascii_case(&t.def.material))
                    && (row.thickness - t.def.thickness).abs() < 1e-6
            });
            json!({
                "material": material, "thickness": row.thickness, "radius": row.radius,
                "angle": row.angle, "deduction": row.deduction,
                "allowance": row.allowance(), "setback_sum": row.setback_sum(),
                "applies": applies,
            })
        })
        .collect();
    Ok(json!({"doc": doc, "rows": list, "count": list.len()}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeductionSetInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The material the row is for (blank: the sheet's material).
    material: Option<String>,
    /// The sheet thickness in mm (the sheet's when left out).
    thickness: Option<f64>,
    /// The inner bend radius in mm (the sheet's when left out).
    radius: Option<f64>,
    /// The bend angle in degrees, above 0 and below 180.
    angle: f64,
    /// The bend deduction in mm, as the press brake's table gives it. Give this or `allowance`.
    deduction: Option<f64>,
    /// Or the bend allowance in mm (the flat length of the bend); the deduction is worked out.
    allowance: Option<f64>,
}

fn deduction_set(session: &mut Session, i: DeductionSetInput) -> CommandResult {
    let (doc, tree) = tree_now(session, i.doc.as_deref())?;
    let thickness = i.thickness.unwrap_or(tree.def.thickness);
    let radius = i.radius.unwrap_or(tree.def.radius);
    let material = i
        .material
        .clone()
        .unwrap_or_else(|| tree.def.material.clone())
        .trim()
        .to_ascii_lowercase();
    let mut row = sf_sheet::BendDeduction {
        thickness,
        radius,
        angle: i.angle,
        deduction: 0.0,
    };
    row.deduction = match (i.deduction, i.allowance) {
        (Some(d), None) => d,
        (None, Some(a)) => {
            if !a.is_finite() {
                return Err(invalid("the allowance must be a number"));
            }
            row.setback_sum() - a
        }
        _ => {
            return Err(invalid(
                "give either `deduction` or `allowance` (the other is worked out)",
            ));
        }
    };
    row.validate().map_err(|e| invalid(e.0))?;
    let mut rows = deduction_rows(&session.entry(Some(&doc))?.1.doc.model);
    rows.retain(|r| !same_row(r, &material, thickness, radius, i.angle));
    rows.push(json!({
        "material": material, "thickness": thickness, "radius": radius,
        "angle": i.angle, "deduction": row.deduction,
    }));
    store_deductions(session, &doc, rows)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeductionRemoveInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// Take away every row.
    #[serde(default)]
    all: bool,
    /// The material of the row (blank: the sheet's material).
    material: Option<String>,
    /// The thickness of the row (the sheet's when left out).
    thickness: Option<f64>,
    /// The inner radius of the row (the sheet's when left out).
    radius: Option<f64>,
    /// The angle of the row.
    angle: Option<f64>,
}

fn deduction_remove(session: &mut Session, i: DeductionRemoveInput) -> CommandResult {
    let (doc, tree) = tree_now(session, i.doc.as_deref())?;
    let mut rows = deduction_rows(&session.entry(Some(&doc))?.1.doc.model);
    if i.all {
        rows.clear();
    } else {
        let Some(angle) = i.angle else {
            return Err(invalid("give the `angle` of the row, or `all: true`"));
        };
        let material = i
            .material
            .clone()
            .unwrap_or_else(|| tree.def.material.clone())
            .trim()
            .to_ascii_lowercase();
        let (t, r) = (
            i.thickness.unwrap_or(tree.def.thickness),
            i.radius.unwrap_or(tree.def.radius),
        );
        let before = rows.len();
        rows.retain(|x| !same_row(x, &material, t, r, angle));
        if rows.len() == before {
            return Err(CommandError::new(
                "no_such_row",
                "The table has no row for that material, thickness, radius and angle.",
            )
            .with_hint("sheetmetal.deduction_list shows the rows."));
        }
    }
    store_deductions(session, &doc, rows)
}

fn deduction_list(session: &mut Session, i: StyleListInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let rows = deduction_rows(&session.entry(Some(&doc))?.1.doc.model);
    Ok(Output::new(deduction_report(session, &doc, &rows)?))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "sheetmetal.define",
        CommandKind::Write,
        "Define the sheet of a sheet-metal part: thickness, default inner bend radius (the thickness when left out), K-factor 0 to 0.5 (0.4 when left out) and the material. It is kept in the part (`sheetmetal` in the model) and followed by the base plate, so changing the thickness rebuilds the whole part. Then add a base with feature.add_sheet_base and flanges with feature.add_flange.",
        define,
    );
    r.add(
        MODULE,
        "feature.add_sheet_base",
        CommandKind::Write,
        "Add the base plate of a sheet-metal part: a closed outline of straight lines (a sketch, or `points` in the XY plane) made into a plate of the defined thickness. The plate stands on the sketch plane (z = 0 for points) and its top face is the one at z = thickness. A part has one base; flanges are added on its edges.",
        add_base,
    );
    r.add(
        MODULE,
        "feature.add_flange",
        CommandKind::Write,
        "Add a flange to a sheet-metal part: a bend of `angle` degrees (up towards the top face, or down) and a straight leg of `length`, along a straight edge of the base (`edge`: {\"index\": n} or {\"near\": [x, y, z]}) or on the free end of another flange (`parent`). `offset` and `width` cover only part of the edge. The flat blank of the flange is the bend allowance angle * (radius + K * thickness) plus the leg. `relief` (none, rectangular or round, with `relief_width` and `relief_depth`, both the thickness when left out) cuts a notch out of the plate at each end of the bend where the plate goes on beside the flange, in the solid and in the flat pattern. Refused when a number is out of range, the edge is not found, the flange is wider than its edge, its blank would run into the rest of the blank, or a relief does not fit. Hems are made with feature.add_hem.",
        add_flange,
    );
    r.add(
        MODULE,
        "feature.add_hem",
        CommandKind::Write,
        "Add a hem to a sheet-metal part: the edge of the plate (`edge`: {\"index\": n} or {\"near\": [x, y, z]}) folded back on itself. `kind` `closed` is a bend of 180 degrees (the return leg of `length` lies against the sheet; the radius is 0 unless given); `open` is a bend of 180 degrees less `gap_angle`, so the return leg stands off the sheet by that angle (the radius is the sheet's unless given). It is built as a flange, and the flat pattern gets the return leg plus the bend allowance (180 - gap) degrees * (radius + K * thickness).",
        add_hem,
    );
    r.add(
        MODULE,
        "feature.add_bend",
        CommandKind::Write,
        "Fold a sheet-metal plate about a line: the strip between the line (`line`, or the first line of `sketch_id`) and the plate edge parallel to it is bent by `angle` degrees up or down. The bend zone is centred on the line, so the flat pattern keeps its length. The line must be parallel to an edge of the plate and inside it, with the sides of the plate square to it; `other_side` folds the far strip instead of the near one. Add the bend before flanges on the same edge or beside it.",
        add_bend,
    );
    r.add(
        MODULE,
        "sheetmetal.flat_pattern",
        CommandKind::Read,
        "The flat pattern of a sheet-metal part, in the base's coordinates seen from the top face: the outline as a closed polygon (`outline`, also `outlines`), the bend lines (`bend_lines`: from, to, angle, direction up or down, radius, allowance; each in the middle of its bend zone), the blank size and area, and the bend table (`bend_table`). `holes` are the cut-outs and also the ordinary holes and cuts (feature.add_hole, a cut by extrude, patterns and mirrors of them) that go square through the plate or a leg: each with its `polygon` and `area`, a round one with its `circle` (centre, diameter); one that reaches the edge is a notch in the outline. What cannot be laid flat (a cut across a bend, a slanted hole, a pocket, added material) is left out and named in `notes` and in the warnings: read them before cutting. The area is the sum of the base and the blanks of the flanges (leg plus bend allowance) less the holes; the folded solid's volume differs from area * thickness by the K-factor model: it is equal only for K = 0.5.",
        flat_pattern,
    );
    r.add(
        MODULE,
        "sheetmetal.export_dxf",
        CommandKind::Session,
        "Write the flat pattern of a sheet-metal part as a DXF: the outline as one closed polyline on layer CUT and each bend line on layer BEND. Holes are on CUT too, round ordinary holes as true circles. An ordinary cut that cannot be laid flat is not in the file: `notes` and the warnings name it. The path is inside the project folder.",
        export_dxf,
    );
    r.add(
        MODULE,
        "feature.add_contour_flange",
        CommandKind::Write,
        "Add a contour flange to a sheet-metal part: an open profile (a sketch of straight lines in a plane square to the edge, or `profile` points [v, w]) swept along a base edge (`edge`, with `offset` and `width`). Each segment is a straight leg and each vertex a bend, so it unfolds to the sum of the legs plus the bend allowance angle * (radius + K * thickness) of every bend. A left turn bends up, a right turn down. `relief` (none, rectangular, round or style) cuts the first bend's relief as for a flange. Refused when the profile does not start at the edge, runs along the sheet, or its blank would run into the rest. Example: {\"edge\": {\"index\": 0}, \"profile\": [[0, 0], [0, 20], [10, 20]], \"offset\": 10, \"width\": 60}",
        add_contour,
    );
    r.add(
        MODULE,
        "feature.add_corner",
        CommandKind::Write,
        "Join two flanges on neighbouring edges of a right-angled corner of the base: `closed` (they meet; checks that both reach the corner) or `open` (each flange is cut back by half the gap, so a seam of `gap` mm is left, in the solid and in the flat blank) or `overlap` (flange1's leg gets a tab of r2 + t past the corner, flush with the outer face of flange2, and flange2's leg a tab of r1 - gap towards it, so the legs close the corner with `gap` between them; a square hole of the bends stays below; both flanges bent 90 degrees; no corner relief). Both flanges must be bent at most 90 degrees in the same direction and have no flange on them. Example: {\"flange1\": 3, \"flange2\": 4, \"kind\": \"open\", \"gap\": 2}",
        add_corner,
    );
    r.add(
        MODULE,
        "feature.add_sheet_cutout",
        CommandKind::Write,
        "Cut a rectangular hole through a flange, its bend and the plate beside it. The rectangle is given in the flange's flat pattern: `s_start` and `width` along the flange, `y_start` and `length` across from the bend's start line (negative reaches into the plate; the bend zone and then the leg follow). Folded, the cut follows the bend (the bend zone is mapped by angle). Its area is taken from the flat blank and it is a hole in the DXF. Refused when it sticks out of the blank or meets another cut-out. Example: {\"flange\": 3, \"s_start\": 20, \"width\": 10, \"y_start\": -5, \"length\": 17}",
        add_cutout,
    );
    r.add(
        MODULE,
        "feature.add_sheet_form",
        CommandKind::Write,
        "Stamp a form from the library (dimple, bead or louvre; see sheetmetal.form_library) on the plate at (x, y). Dimples and beads rise `height` above the top face and are pressed into the underside the same, so the volume does not change; a louvre is a tab bent up. The flat pattern shows the form as marks (layer FORM in the DXF). Refused when it does not lie wholly on the plate or meets a flange, relief or another form. Example: {\"kind\": \"dimple\", \"x\": 50, \"y\": 25, \"size\": 14, \"height\": 3}",
        add_form,
    );
    r.add(
        MODULE,
        "sheetmetal.form_library",
        CommandKind::Read,
        "List the stamped forms feature.add_sheet_form can make, with the fields each uses and its fixed shape. Example: {}",
        form_library,
    );
    r.add(
        MODULE,
        "sheetmetal.style_list",
        CommandKind::Read,
        "The sheet style of every material in the rules table as this part has it: smallest bend radius (in thicknesses), the K-factor for small, middle and large radii, the relief a new flange gets with `relief: style`, and which are changed from the factory numbers. Steel is the default material. Example: {}",
        style_list,
    );
    r.add(
        MODULE,
        "sheetmetal.style_set",
        CommandKind::Write,
        "Change the style of one material for this part (min_radius, k_small, k_middle, k_large, relief, relief_width, relief_depth), or put the factory style back with `reset`. New sheets and features take the numbers from the style: the default radius, the K-factor, the relief of `relief: style`, and a warning when a bend radius is below the smallest. Example: {\"material\": \"steel\", \"relief\": \"rectangular\", \"relief_width\": 2, \"relief_depth\": 3}",
        style_set,
    );
    r.add(
        MODULE,
        "sheetmetal.deduction_list",
        CommandKind::Read,
        "The bend deduction table of the sheet: for each row the material, thickness, inner radius, angle, deduction, the bend allowance it gives (2 (r + t) tan(angle / 2) minus the deduction) and whether it applies to this sheet. A bend with a row gets its flat length from the row, a bend without one from the K-factor. Example: {}",
        deduction_list,
    );
    r.add(
        MODULE,
        "sheetmetal.deduction_set",
        CommandKind::Write,
        "Add or replace a row of the bend deduction table (material, thickness and radius default to the sheet's): give the angle and either the press brake's `deduction` or the `allowance`. Bends of that angle and radius in a sheet of that thickness and material then use it in the flat pattern, the DXF and the bend table. Example: {\"angle\": 90, \"deduction\": 3.2}",
        deduction_set,
    );
    r.add(
        MODULE,
        "sheetmetal.deduction_remove",
        CommandKind::Write,
        "Take a row out of the bend deduction table (angle, and material, thickness, radius as in sheetmetal.deduction_set), or every row with `all: true`. The bends go back to the K-factor. Example: {\"angle\": 90}",
        deduction_remove,
    );
    r.add(
        MODULE,
        "feature.convert_to_sheet_metal",
        CommandKind::Write,
        "Convert the solid of a part into sheet metal; the solid-making features are suppressed and everything is undone in one step. A plain box (cuboid along x, y, z) or a prism standing on XY with a convex outline of straight sides becomes a tray of the same outer size: a base (the floor, inset by radius + thickness on every side) and a flange (wall) on every side, the open face `top` or `bottom`, with open corners of `corner_gap` at the right-angled corners if given. A bent profile, a prism along x or y whose section is a strip of one thickness folded at sharp corners (L, U, Z, hat), becomes a base (its longest flat wall) and flanges on either side, each further wall a flange on the one before; the flat faces stay where they were and the sharp corners get the inner radius. The thickness of a profile is read from it when not given. Curved faces (tubes, cylinders with a flange), holes and other shapes are refused with the reason. Example: {\"thickness\": 2, \"radius\": 2, \"material\": \"steel\", \"open_face\": \"top\", \"corner_gap\": 0}",
        convert::convert,
    );
    r.mark_writes_files("sheetmetal.export_dxf");
}

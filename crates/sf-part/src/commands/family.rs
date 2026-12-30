//! Part families (F13.7): a table of named variants of one part, the way a common parametric CAD
//! keeps sizes of one design ("configurations"). The rows are the variants. The columns are some of
//! the part's parameters (each cell a number or an expression), some of its features (each cell
//! on or off) and, when the variants are made of different things, the material. Activating a
//! variant writes its cells into the part and the part rebuilds; an assembly can place the same
//! file as different variants (it builds a copy of the part with that row's values, see
//! `sf-assembly`).
//!
//! The table lives in the part file under `family`: `{"columns": [...], "rows": [{"name": ...,
//! "values": {...}}], "active": name}`, so it is saved, undone and opened with the part.
//!
//! # Features and material in the file
//!
//! A feature's column is called `feature:<id>` (its cells `on` and `off`), the material's
//! `part:material` (its cells the name; the row keeps the density in g/cm3 beside its values, so
//! a material of one person's library weighs the same for another). A table with only parameters
//! is written as it always was. A program from before this (up to December 2026) reads such a
//! column as a parameter, does not find it in the part and refuses to activate or place the
//! variant, saying so: it never builds the wrong variant without a word.
//!
//! Features are pointed at by id, so a new name changes nothing. A row must say something for
//! every column: otherwise a variant would depend on which one was active before it.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::params::{ParameterTable, py_str};
use sf_core::session::Session;

use super::state::{
    bodies_summary, depends_on, feature_id, feature_name, feature_type, features, features_mut,
    find, rebuilt_now,
};
use super::types::{Expr, FeatureRef};

const MODULE: &str = "part";
/// The key of the table in the part's model.
pub const FAMILY: &str = "family";
/// What the column of a feature is called in the file, before its id.
const FEATURE_COLUMN: &str = "feature:";
/// What the column of the material is called in the file.
const MATERIAL_COLUMN: &str = "part:material";

/// One variant: its name and a cell (an expression) per column.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Variant {
    pub name: String,
    pub values: Vec<(String, String)>,
    /// Which features are on, by id (`None`: the file does not say).
    pub features: Vec<(i64, Option<bool>)>,
    /// The material and its density in g/cm3, when the table has a material column.
    pub material: Option<(String, f64)>,
}

/// A feature the variants turn on and off. The name is what it was called when the table was
/// made: only for saying which one is meant when it is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureColumn {
    pub id: i64,
    pub name: String,
}

/// The table of a part family.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Family {
    /// The parameters the variants differ in.
    pub columns: Vec<String>,
    /// The features they turn on and off.
    pub features: Vec<FeatureColumn>,
    /// Whether every variant has its own material.
    pub material: bool,
    pub rows: Vec<Variant>,
    pub active: Option<String>,
}

impl Family {
    /// The table as the part keeps it; `None` when it has none.
    pub fn of(model: &Map<String, Value>) -> Option<Family> {
        let f = model.get(FAMILY)?.as_object()?;
        let mut columns: Vec<String> = Vec::new();
        let mut on_off: Vec<FeatureColumn> = Vec::new();
        let mut material = false;
        for c in f
            .get("columns")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
        {
            if c == MATERIAL_COLUMN {
                material = true;
            } else if let Some(id) = c
                .strip_prefix(FEATURE_COLUMN)
                .and_then(|t| t.parse::<i64>().ok())
            {
                let name = f
                    .get("feature_names")
                    .and_then(|n| n.get(id.to_string()))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                on_off.push(FeatureColumn {
                    id,
                    name: name.to_owned(),
                });
            } else {
                columns.push(c.to_owned());
            }
        }
        let rows = f
            .get("rows")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .map(|r| Variant {
                        name: r["name"].as_str().unwrap_or("").to_owned(),
                        values: columns
                            .iter()
                            .map(|c| {
                                (
                                    c.clone(),
                                    r["values"].get(c).map_or_else(String::new, py_str),
                                )
                            })
                            .collect(),
                        features: on_off
                            .iter()
                            .map(|c| {
                                let cell = &r["values"][format!("{FEATURE_COLUMN}{}", c.id)];
                                let on = match cell.as_str() {
                                    Some("on") => Some(true),
                                    Some("off") => Some(false),
                                    _ => None,
                                };
                                (c.id, on)
                            })
                            .collect(),
                        material: r["values"][MATERIAL_COLUMN]
                            .as_str()
                            .filter(|_| material)
                            .and_then(|m| Some((m.to_owned(), r["density"].as_f64()?))),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Family {
            columns,
            features: on_off,
            material,
            rows,
            active: f.get("active").and_then(Value::as_str).map(str::to_owned),
        })
    }

    /// As the part file keeps it (see the top of this file).
    pub fn to_json(&self) -> Value {
        let mut columns = self.columns.clone();
        columns.extend(
            self.features
                .iter()
                .map(|c| format!("{FEATURE_COLUMN}{}", c.id)),
        );
        if self.material {
            columns.push(MATERIAL_COLUMN.to_owned());
        }
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|r| {
                let mut values: Map<String, Value> = r
                    .values
                    .iter()
                    .map(|(k, v)| (k.clone(), json!(v)))
                    .collect();
                for (id, on) in &r.features {
                    if let Some(on) = on {
                        values.insert(
                            format!("{FEATURE_COLUMN}{id}"),
                            json!(if *on { "on" } else { "off" }),
                        );
                    }
                }
                let mut row = json!({"name": r.name});
                if let Some((m, d)) = &r.material {
                    values.insert(MATERIAL_COLUMN.into(), json!(m));
                    row["density"] = json!(d);
                }
                row["values"] = Value::Object(values);
                row
            })
            .collect();
        let mut out = json!({"columns": columns, "rows": rows, "active": self.active});
        if !self.features.is_empty() {
            out["feature_names"] = self
                .features
                .iter()
                .map(|c| (c.id.to_string(), json!(c.name)))
                .collect::<Map<_, _>>()
                .into();
        }
        out
    }

    /// As `part.family_set` takes it: the features by id, and in each row whether they are on.
    fn shown(&self) -> Value {
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|r| {
                let mut row = json!({
                    "name": r.name,
                    "values": r.values.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>(),
                });
                if !r.features.is_empty() {
                    row["features"] = r
                        .features
                        .iter()
                        .map(|(id, on)| (id.to_string(), json!(on)))
                        .collect::<Map<_, _>>()
                        .into();
                }
                if let Some((m, d)) = &r.material {
                    row["material"] = json!(m);
                    row["density"] = json!(d);
                }
                row
            })
            .collect();
        json!({
            "columns": self.columns,
            "features": self.features.iter().map(|c| c.id).collect::<Vec<_>>(),
            "material": self.material,
            "rows": rows,
            "active": self.active,
        })
    }

    pub fn row(&self, name: &str) -> Option<&Variant> {
        self.rows.iter().find(|r| r.name == name)
    }

    /// What the variants differ in besides their sizes, in words (`None` when it is only sizes).
    pub fn more_than_sizes(&self) -> Option<&'static str> {
        match (self.features.is_empty(), self.material) {
            (true, false) => None,
            (false, false) => Some("features"),
            (true, true) => Some("material"),
            (false, true) => Some("features and material"),
        }
    }
}

fn suppressed(f: &Value) -> bool {
    f.get("suppressed").and_then(Value::as_bool) == Some(true)
}

/// Every feature that is on and is built on one that is off, said in words.
fn built_on_nothing(model: &Map<String, Value>) -> Vec<String> {
    let list = features(model);
    let mut out = Vec::new();
    for f in list.iter().filter(|f| !suppressed(f)) {
        for id in depends_on(f) {
            if let Some(under) = list.iter().find(|u| feature_id(u) == id && suppressed(u)) {
                out.push(format!(
                    "`{}` is on, but it is built on `{}`, which is off",
                    feature_name(f),
                    feature_name(under)
                ));
            }
        }
    }
    out
}

/// Write a variant's cells into a part's model (the model of a copy, for an assembly placing
/// that variant; or the part itself): its parameters, which features are on, its material. The
/// table's `active` is set to it. A cell that cannot be followed is an error and nothing is
/// changed. What came out but needs a look is returned in words: a feature that is on and built
/// on one that is off, and a deleted feature the variant has off anyway.
pub fn apply_variant(model: &mut Map<String, Value>, variant: &str) -> Result<Vec<String>, String> {
    let mut family = Family::of(model).ok_or("the part has no family table")?;
    let row = family.row(variant).cloned().ok_or_else(|| {
        let names: Vec<&str> = family.rows.iter().map(|r| r.name.as_str()).collect();
        format!(
            "the part has no variant `{variant}` (its variants are: {})",
            names.join(", ")
        )
    })?;
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut t = ParameterTable::from_json(&list);
    for (column, cell) in &row.values {
        if !t.contains(column) {
            return Err(format!(
                "the parameter `{column}` of the table is not in the part"
            ));
        }
        t.set_expression(column, cell)
            .map_err(|e| format!("`{column}` = `{cell}`: {}", e.0))?;
    }
    let mut notes = Vec::new();
    let mut switches: Vec<(usize, bool)> = Vec::new();
    for (column, (id, on)) in family.features.iter().zip(&row.features) {
        let Some(on) = on else {
            return Err(format!(
                "the table does not say whether `{}` (feature {id}) is on in `{variant}`",
                column.name
            ));
        };
        match features(model).iter().position(|f| feature_id(f) == *id) {
            Some(at) => switches.push((at, *on)),
            None if *on => {
                return Err(format!(
                    "`{variant}` has the feature `{}` (id {id}) on, and it is not in the part any more: take its column out of the table",
                    column.name
                ));
            }
            None => notes.push(format!(
                "the feature `{}` (id {id}) of the table is not in the part any more; `{variant}` has it off, so nothing is missing",
                column.name
            )),
        }
    }
    if family.material && row.material.is_none() {
        return Err(format!("the table has no material for `{variant}`"));
    }

    model.insert("parameters".into(), Value::Array(t.to_json()));
    if !switches.is_empty() {
        let list = features_mut(model);
        for (at, on) in switches {
            if let Some(f) = list[at].as_object_mut() {
                f.insert("suppressed".into(), json!(!on));
            }
        }
        notes.extend(built_on_nothing(model));
    }
    if let Some((name, density)) = &row.material {
        model.insert("material".into(), json!(name));
        model.insert("density".into(), json!(density));
    }
    family.active = Some(variant.to_owned());
    model.insert(FAMILY.into(), family.to_json());
    Ok(notes)
}

/// The variants of a part's model, by name (empty when it has no table).
pub fn variant_names(model: &Map<String, Value>) -> Vec<String> {
    Family::of(model).map_or_else(Vec::new, |f| f.rows.into_iter().map(|r| r.name).collect())
}

// ------------------------------------------------------------------ commands

fn part_doc(s: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = s.entry(doc)?;
    if entry.doc.kind != DocKind::Part {
        return Err(CommandError::new(
            "not_a_part",
            format!(
                "`{id}` is a {}: a family table belongs to a part.",
                entry.doc.kind.as_str()
            ),
        ));
    }
    Ok(id.to_owned())
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RowInput {
    /// The variant's name (`small`, `M8x20` ...).
    name: String,
    /// A number or an expression for each of `columns`, by parameter name.
    #[serde(default)]
    values: std::collections::BTreeMap<String, Expr>,
    /// For each of the table's `features`, by id or name: true when this variant has it, false
    /// when it is turned off (suppressed).
    #[serde(default)]
    features: std::collections::BTreeMap<String, bool>,
    /// What this variant is made of: a name from `material.list`, or any name with a `density`.
    /// Every row has one, or none has.
    material: Option<String>,
    /// Grams per cubic centimetre. A material in the library has its own, used when this is left out.
    density: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The parameters the variants differ in: the columns, in order.
    #[serde(default)]
    columns: Vec<String>,
    /// The features the variants turn on and off, by id or name. Kept by id, so a feature can be
    /// given another name afterwards.
    #[serde(default)]
    features: Vec<FeatureRef>,
    /// The variants: the rows, each with a value for every column. An empty list takes the table away.
    rows: Vec<RowInput>,
    /// Make this variant the active one at once (its values go into the part).
    activate: Option<String>,
}

fn listing(s: &Session, doc: &str) -> Result<Value, CommandError> {
    let (_, e) = s.entry(Some(doc))?;
    let model = &e.doc.model;
    let t = e.doc.parameters();
    let family = Family::of(model);
    let part_features = features(model);
    let density = model.get("density").and_then(Value::as_f64);
    // whether the part still says what the active row says
    let matches = family.as_ref().and_then(|f| {
        let row = f.row(f.active.as_deref()?)?;
        let sizes = row.values.iter().all(|(k, v)| {
            t.get(k).is_some_and(|p| {
                p.expression.trim() == v.trim()
                    || v.trim()
                        .parse::<f64>()
                        .is_ok_and(|x| (x - p.value).abs() < 1e-9)
            })
        });
        let switches = row.features.iter().all(|(id, on)| {
            match part_features.iter().find(|f| feature_id(f) == *id) {
                Some(f) => *on == Some(!suppressed(f)),
                None => *on == Some(false),
            }
        });
        let material = row.material.as_ref().is_none_or(|(m, d)| {
            model.get("material").and_then(Value::as_str) == Some(m)
                && density.is_some_and(|x| (x - d).abs() < 1e-12)
        });
        Some(sizes && switches && material)
    });
    // what is wrong with each variant, found on a copy of what the variants write to
    let slim: Map<String, Value> = [FAMILY, "parameters", "features"]
        .iter()
        .filter_map(|k| Some(((*k).to_owned(), model.get(*k)?.clone())))
        .collect();
    let problems: Vec<Value> = family
        .iter()
        .flat_map(|f| &f.rows)
        .flat_map(|r| {
            let said = match apply_variant(&mut slim.clone(), &r.name) {
                Ok(notes) => notes,
                Err(e) => vec![e],
            };
            said.into_iter()
                .map(|m| json!({"variant": r.name, "message": m}))
        })
        .collect();
    let feature = |f: &Value| {
        json!({"id": feature_id(f), "name": feature_name(f), "type": feature_type(f),
               "on": !suppressed(f)})
    };
    let columns: Vec<Value> = family
        .iter()
        .flat_map(|f| &f.features)
        .map(|c| {
            match part_features.iter().find(|f| feature_id(f) == c.id) {
                Some(f) => json!({"id": c.id, "name": feature_name(f), "type": feature_type(f), "deleted": false}),
                None => json!({"id": c.id, "name": c.name, "deleted": true}),
            }
        })
        .collect();
    Ok(json!({
        "doc": doc,
        "family": family.as_ref().map(Family::shown),
        "feature_columns": columns,
        "variants": family.as_ref().map_or_else(Vec::new, |f| f.rows.iter().map(|r| r.name.clone()).collect()),
        "active": family.as_ref().and_then(|f| f.active.clone()),
        "active_matches": matches,
        "problems": problems,
        "parameters": t.iter().map(|p| json!({"name": p.name, "expression": p.expression, "value": p.value})).collect::<Vec<_>>(),
        "part_features": part_features.iter().map(feature).collect::<Vec<_>>(),
        "part_material": {"material": model.get("material"), "density": density},
    }))
}

/// The listing after a change, what the part builds to now, and a warning for each problem of
/// the active variant.
fn after(s: &mut Session, doc: &str) -> CommandResult {
    let r = rebuilt_now(s, doc)?;
    super::state::settle_refs(s, doc, &r)?;
    let mut v = listing(s, doc)?;
    v["bodies"] = json!(bodies_summary(&r));
    v["errors"] = json!(
        r.errors
            .iter()
            .map(|(i, m)| json!({"feature": i, "message": m}))
            .collect::<Vec<_>>()
    );
    let mut said: Vec<String> = v["problems"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            format!(
                "Variant `{}`: {}.",
                p["variant"].as_str().unwrap_or(""),
                p["message"].as_str().unwrap_or("")
            )
        })
        .collect();
    if let Some(a) = v["active"].as_str() {
        said.extend(r.errors.iter().map(|(_, m)| {
            format!("Variant `{a}` is active, and something in it did not build: {m}")
        }));
    }
    let mut out = Output::new(v);
    for w in said {
        out = out.with_warning(w);
    }
    Ok(out)
}

/// The material of a row with its density, as `part.set_material` would take them.
fn material_cell(r: &RowInput) -> Result<Option<(String, f64)>, CommandError> {
    let row = r.name.trim();
    let Some(m) = r
        .material
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    else {
        return match r.density {
            Some(_) => Err(invalid(format!(
                "The variant `{row}` has a density and no material: name the material."
            ))),
            None => Ok(None),
        };
    };
    let density = r
        .density
        .or_else(|| super::materials::density_of(m))
        .ok_or_else(|| {
            CommandError::new(
                "unknown_material",
                format!("`{row}`: `{m}` is not in the material library, and no density was given."),
            )
            .with_hint("Choose one from material.list, or give a density in g/cm3.")
        })?;
    if !density.is_finite() || density < 0.0 {
        return Err(invalid(format!(
            "`{row}`: the density must be a number of 0 or more."
        )));
    }
    Ok(Some((m.to_owned(), density)))
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    let doc = part_doc(s, i.doc.as_deref())?;
    let t = s.entry(Some(&doc))?.1.doc.parameters();
    if i.rows.is_empty() {
        s.document_mut(Some(&doc))?.model.remove(FAMILY);
        return after(s, &doc);
    }
    let with_material = i.rows.iter().any(|r| r.material.is_some());
    if i.columns.is_empty() && i.features.is_empty() && !with_material {
        return Err(invalid(
            "A family table needs at least one column (a parameter), a feature to turn on and off, or a material.",
        ));
    }
    for (k, c) in i.columns.iter().enumerate() {
        if !t.contains(c) {
            return Err(CommandError::new(
                "unknown_parameter",
                format!("The part has no parameter `{c}` for a column."),
            )
            .with_hint(format!("Its parameters are: {}.", t.names().join(", "))));
        }
        if i.columns[..k].contains(c) {
            return Err(invalid(format!("The column `{c}` is there twice.")));
        }
    }
    let mut on_off: Vec<FeatureColumn> = Vec::new();
    {
        let list = features(&s.entry(Some(&doc))?.1.doc.model);
        for r in &i.features {
            let f = &list[find(list, r)?];
            let id = feature_id(f);
            if on_off.iter().any(|c| c.id == id) {
                return Err(invalid(format!("The feature `{r}` is there twice.")));
            }
            on_off.push(FeatureColumn {
                id,
                name: feature_name(f).to_owned(),
            });
        }
    }
    let mut rows = Vec::new();
    for (k, r) in i.rows.iter().enumerate() {
        let name = r.name.trim();
        if name.is_empty() {
            return Err(invalid(format!("Row {} has no name.", k + 1)));
        }
        if i.rows[..k].iter().any(|o| o.name.trim() == name) {
            return Err(invalid(format!("Two variants are called `{name}`.")));
        }
        let mut values = Vec::new();
        for c in &i.columns {
            let Some(cell) = r.values.get(c) else {
                return Err(invalid(format!(
                    "The variant `{name}` has no value for `{c}`."
                )));
            };
            let cell = cell.0.trim().to_owned();
            // the cell must make sense with the part's other parameters
            let mut trial = t.clone();
            trial
                .set_expression(c, &cell)
                .map_err(|e| invalid(format!("`{name}`, `{c}` = `{cell}`: {}", e.0)))?;
            if let Some(p) = trial.get(c)
                && !p.error.is_empty()
            {
                return Err(invalid(format!("`{name}`, `{c}` = `{cell}`: {}", p.error)));
            }
            values.push((c.clone(), cell));
        }
        if let Some(extra) = r.values.keys().find(|k| !i.columns.contains(k)) {
            return Err(invalid(format!(
                "The variant `{name}` has a value for `{extra}`, which is not a column."
            )));
        }
        let is = |key: &str, c: &FeatureColumn| key == c.name || key == c.id.to_string();
        let mut switches = Vec::new();
        for c in &on_off {
            let mut said = r.features.iter().filter(|(k, _)| is(k, c));
            let Some((_, on)) = said.next() else {
                return Err(invalid(format!(
                    "The variant `{name}` does not say whether `{}` is on.",
                    c.name
                )));
            };
            if said.next().is_some() {
                return Err(invalid(format!(
                    "The variant `{name}` names `{}` twice, by id and by name.",
                    c.name
                )));
            }
            switches.push((c.id, Some(*on)));
        }
        if let Some(extra) = r.features.keys().find(|k| !on_off.iter().any(|c| is(k, c))) {
            return Err(invalid(format!(
                "The variant `{name}` turns `{extra}` on or off, which is not among the table's `features`."
            )));
        }
        let material = material_cell(r)?;
        if with_material && material.is_none() {
            return Err(invalid(format!(
                "The variant `{name}` has no material, and others have: give every variant one, or none."
            )));
        }
        rows.push(Variant {
            name: name.to_owned(),
            values,
            features: switches,
            material,
        });
    }
    let old_active = Family::of(&s.entry(Some(&doc))?.1.doc.model).and_then(|f| f.active);
    let family = Family {
        columns: i.columns.clone(),
        features: on_off,
        material: with_material,
        active: old_active.filter(|a| rows.iter().any(|r| &r.name == a)),
        rows,
    };
    if let Some(a) = &i.activate
        && family.row(a).is_none()
    {
        return Err(invalid(format!(
            "There is no variant `{a}` to activate in the table."
        )));
    }
    let model = &mut s.document_mut(Some(&doc))?.model;
    model.insert(FAMILY.into(), family.to_json());
    if let Some(a) = i.activate.as_ref().or(family.active.as_ref()) {
        apply_variant(model, a).map_err(invalid)?;
    }
    after(s, &doc)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ActivateInput {
    doc: Option<String>,
    /// The variant, by name.
    variant: String,
}

fn activate(s: &mut Session, i: ActivateInput) -> CommandResult {
    let doc = part_doc(s, i.doc.as_deref())?;
    let model = &s.entry(Some(&doc))?.1.doc.model;
    let Some(family) = Family::of(model) else {
        return Err(
            CommandError::new("no_family", "This part has no family table.").with_hint(
                "Make one with part.family_set: columns are parameters, rows are variants.",
            ),
        );
    };
    let code = if family.row(&i.variant).is_none() {
        "unknown_variant"
    } else {
        "variant_not_possible"
    };
    let model = &mut s.document_mut(Some(&doc))?.model;
    apply_variant(model, &i.variant).map_err(|e| CommandError::new(code, e))?;
    after(s, &doc)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
}

fn list(s: &mut Session, i: ListInput) -> CommandResult {
    let doc = part_doc(s, i.doc.as_deref())?;
    Ok(Output::new(listing(s, &doc)?))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "part.family_set", CommandKind::Write,
        "Set the part's family table (configurations): `rows` are the named variants, `columns` the parameters they differ in (a number or an expression in every row), `features` the features they turn on and off (true or false in every row), and each row may have a `material`. Kept in the part file. `activate` makes one variant active at once (it is written into the part, which rebuilds); an empty `rows` takes the table away. `problems` in the answer says which variants cannot be built as they stand: a deleted feature, or one built on a feature that is off. Example: {\"columns\": [\"w\"], \"features\": [\"Hole1\"], \"rows\": [{\"name\": \"plain\", \"values\": {\"w\": 10}, \"features\": {\"Hole1\": false}, \"material\": \"Steel, Mild\"}, {\"name\": \"drilled\", \"values\": {\"w\": 40}, \"features\": {\"Hole1\": true}, \"material\": \"Aluminium 6061\"}], \"activate\": \"drilled\"}",
        set);
    r.add(MODULE, "part.family_activate", CommandKind::Write,
        "Make a variant of the part's family table the active one: its values are written into the parameters, its features are turned on or off, its material is set, and the part rebuilds. Warnings say what in it did not build. Example: {\"variant\": \"wide\"}",
        activate);
    r.add(MODULE, "part.family_list", CommandKind::Read,
        "The part's family table as part.family_set takes it: columns, features (by id), rows (variants with their values, features and material), the active variant and whether the part still matches it; `problems` of each variant; and every parameter and feature of the part (for new columns). Example: {}",
        list);
}

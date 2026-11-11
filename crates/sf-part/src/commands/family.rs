//! Part families (F13.7): a table of named variants of one part, the way a common parametric CAD
//! keeps sizes of one design ("configurations"). The rows are the variants, the columns some of
//! the part's parameters, each cell a number or an expression. Activating a variant writes its
//! cells into the parameters and the part rebuilds; an assembly can place the same file as
//! different variants (it builds a copy of the part with that row's values, see `sf-assembly`).
//!
//! The table lives in the part file under `family`: `{"columns": [...], "rows": [{"name": ...,
//! "values": {...}}], "active": name}`, so it is saved, undone and opened with the part.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::params::{ParameterTable, py_str};
use sf_core::session::Session;

use super::state::{bodies_summary, rebuilt_now};
use super::types::Expr;

const MODULE: &str = "part";
/// The key of the table in the part's model.
pub const FAMILY: &str = "family";

/// One variant: its name and a cell (an expression) per column.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub name: String,
    pub values: Vec<(String, String)>,
}

/// The table of a part family.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Family {
    pub columns: Vec<String>,
    pub rows: Vec<Variant>,
    pub active: Option<String>,
}

impl Family {
    /// The table as the part keeps it; `None` when it has none.
    pub fn of(model: &Map<String, Value>) -> Option<Family> {
        let f = model.get(FAMILY)?.as_object()?;
        let columns: Vec<String> = f
            .get("columns")?
            .as_array()?
            .iter()
            .filter_map(|c| c.as_str().map(str::to_owned))
            .collect();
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
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Family {
            columns,
            rows,
            active: f.get("active").and_then(Value::as_str).map(str::to_owned),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "columns": self.columns,
            "rows": self.rows.iter().map(|r| json!({
                "name": r.name,
                "values": r.values.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>(),
            })).collect::<Vec<_>>(),
            "active": self.active,
        })
    }

    pub fn row(&self, name: &str) -> Option<&Variant> {
        self.rows.iter().find(|r| r.name == name)
    }
}

/// Write a variant's cells into the parameters of a part's model (the model of a copy, for an
/// assembly placing that variant; or the part itself). The table's `active` is set to it.
pub fn apply_variant(model: &mut Map<String, Value>, variant: &str) -> Result<(), String> {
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
    model.insert("parameters".into(), Value::Array(t.to_json()));
    family.active = Some(variant.to_owned());
    model.insert(FAMILY.into(), family.to_json());
    Ok(())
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
    /// A number or an expression for each column, by parameter name.
    values: std::collections::BTreeMap<String, Expr>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The parameters the variants differ in: the columns, in order.
    columns: Vec<String>,
    /// The variants: the rows, each with a value for every column. An empty list takes the table away.
    rows: Vec<RowInput>,
    /// Make this variant the active one at once (its values go into the parameters).
    activate: Option<String>,
}

fn listing(s: &Session, doc: &str) -> Result<Value, CommandError> {
    let (_, e) = s.entry(Some(doc))?;
    let t = e.doc.parameters();
    let family = Family::of(&e.doc.model);
    // whether the parameters still say what the active row says
    let matches = family.as_ref().and_then(|f| {
        let row = f.row(f.active.as_deref()?)?;
        Some(row.values.iter().all(|(k, v)| {
            t.get(k).is_some_and(|p| {
                p.expression.trim() == v.trim()
                    || v.trim()
                        .parse::<f64>()
                        .is_ok_and(|x| (x - p.value).abs() < 1e-9)
            })
        }))
    });
    Ok(json!({
        "doc": doc,
        "family": family.as_ref().map(Family::to_json),
        "variants": family.as_ref().map_or_else(Vec::new, |f| f.rows.iter().map(|r| r.name.clone()).collect()),
        "active": family.as_ref().and_then(|f| f.active.clone()),
        "active_matches": matches,
        "parameters": t.iter().map(|p| json!({"name": p.name, "expression": p.expression, "value": p.value})).collect::<Vec<_>>(),
    }))
}

fn after(s: &mut Session, doc: &str) -> Result<Value, CommandError> {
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
    Ok(v)
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    let doc = part_doc(s, i.doc.as_deref())?;
    let t = s.entry(Some(&doc))?.1.doc.parameters();
    if i.rows.is_empty() {
        s.document_mut(Some(&doc))?.model.remove(FAMILY);
        return Ok(Output::new(after(s, &doc)?));
    }
    if i.columns.is_empty() {
        return Err(invalid(
            "A family table needs at least one column (a parameter).",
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
        rows.push(Variant {
            name: name.to_owned(),
            values,
        });
    }
    let old_active = Family::of(&s.entry(Some(&doc))?.1.doc.model).and_then(|f| f.active);
    let family = Family {
        columns: i.columns.clone(),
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
    Ok(Output::new(after(s, &doc)?))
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
    let model = &mut s.document_mut(Some(&doc))?.model;
    if Family::of(model).is_none() {
        return Err(
            CommandError::new("no_family", "This part has no family table.").with_hint(
                "Make one with part.family_set: columns are parameters, rows are variants.",
            ),
        );
    }
    apply_variant(model, &i.variant).map_err(|e| CommandError::new("unknown_variant", e))?;
    Ok(Output::new(after(s, &doc)?))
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
        "Set the part's family table (configurations): `columns` are parameters of the part, `rows` the named variants with a number or an expression for every column. The table is kept in the part file. `activate` makes one variant active at once (its values go into the parameters and the part rebuilds); an empty `rows` takes the table away. Example: {\"columns\": [\"w\", \"d\"], \"rows\": [{\"name\": \"small\", \"values\": {\"w\": 10, \"d\": 5}}, {\"name\": \"wide\", \"values\": {\"w\": 40, \"d\": 5}}], \"activate\": \"wide\"}",
        set);
    r.add(MODULE, "part.family_activate", CommandKind::Write,
        "Make a variant of the part's family table the active one: its values are written into the parameters and the part rebuilds. Example: {\"variant\": \"wide\"}",
        activate);
    r.add(MODULE, "part.family_list", CommandKind::Read,
        "The part's family table: columns, rows (variants with their values), the active variant and whether the parameters still match it, and every parameter (for new columns). Example: {}",
        list);
}

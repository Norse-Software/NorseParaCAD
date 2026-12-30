//! Variants of an assembly: a table of named variants that each leave some components out, as a
//! part's family table (`sf_part::commands::family`) turns features off. One assembly file is then
//! the plain machine and the one with the guard on. Activating a variant suppresses and puts back
//! components; an assembly that places this one can place each copy as another variant
//! (`assembly.set_variant`).
//!
//! The table lives in the assembly's file under `family`: `{"components": [ids],
//! "component_names": {id: name}, "rows": [{"name": ..., "on": {id: bool}}], "active": name}`.
//! Components are pointed at by id, so a new name changes nothing. A program from before this
//! keeps the table without reading it, opens the assembly as the active variant left it, and
//! refuses to place a copy as a variant ("only a part has variants").

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{Ref, assembly_id, effect, find_occurrence, invalid, load, settle};
use crate::model::Assembly;

const MODULE: &str = "assembly";
/// The key of the table in the assembly's model.
const FAMILY: &str = "family";

#[derive(Debug, Clone, PartialEq, Default)]
struct Row {
    name: String,
    /// Whether each of the table's components is in this variant (`None`: the file does not say).
    on: Vec<Option<bool>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Table {
    /// The components the variants leave out or have, with the name each had when the table was
    /// made (for saying which one is meant when it is gone).
    components: Vec<(i64, String)>,
    rows: Vec<Row>,
    active: Option<String>,
}

impl Table {
    fn of(model: &Map<String, Value>) -> Option<Table> {
        let f = model.get(FAMILY)?.as_object()?;
        let components: Vec<(i64, String)> = f
            .get("components")?
            .as_array()?
            .iter()
            .filter_map(Value::as_i64)
            .map(|id| {
                let name = f
                    .get("component_names")
                    .and_then(|n| n.get(id.to_string()))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                (id, name.to_owned())
            })
            .collect();
        let rows = f
            .get("rows")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|r| Row {
                name: r["name"].as_str().unwrap_or("").to_owned(),
                on: components
                    .iter()
                    .map(|(id, _)| r["on"][id.to_string()].as_bool())
                    .collect(),
            })
            .collect();
        Some(Table {
            components,
            rows,
            active: f.get("active").and_then(Value::as_str).map(str::to_owned),
        })
    }

    fn cells(&self, r: &Row) -> Map<String, Value> {
        self.components
            .iter()
            .zip(&r.on)
            .map(|((id, _), on)| (id.to_string(), json!(on)))
            .collect()
    }

    fn to_json(&self) -> Value {
        json!({
            "components": self.components.iter().map(|c| c.0).collect::<Vec<_>>(),
            "component_names": self
                .components
                .iter()
                .map(|(id, n)| (id.to_string(), json!(n)))
                .collect::<Map<_, _>>(),
            "rows": self.rows.iter().map(|r| json!({"name": r.name, "on": self.cells(r)})).collect::<Vec<_>>(),
            "active": self.active,
        })
    }

    /// As `assembly.family_set` takes it.
    fn shown(&self) -> Value {
        json!({
            "components": self.components.iter().map(|c| c.0).collect::<Vec<_>>(),
            "rows": self
                .rows
                .iter()
                .map(|r| json!({"name": r.name, "components": self.cells(r)}))
                .collect::<Vec<_>>(),
            "active": self.active,
        })
    }

    fn row(&self, name: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.name == name)
    }
}

/// The variants of an assembly's model, by name (empty when it has no table).
pub(crate) fn variant_names(model: &Map<String, Value>) -> Vec<String> {
    Table::of(model).map_or_else(Vec::new, |t| t.rows.into_iter().map(|r| r.name).collect())
}

/// Leave out and put back the components as a variant says, in an assembly's model. Nothing is
/// changed when it cannot be done. What needs a look is returned in words: a constraint or a
/// joint that loses a component, and a removed component the variant leaves out anyway.
pub(crate) fn apply_variant(
    model: &mut Map<String, Value>,
    variant: &str,
) -> Result<Vec<String>, String> {
    let mut table = Table::of(model).ok_or("the assembly has no family table")?;
    let row = table.row(variant).cloned().ok_or_else(|| {
        let names: Vec<&str> = table.rows.iter().map(|r| r.name.as_str()).collect();
        format!(
            "the assembly has no variant `{variant}` (its variants are: {})",
            names.join(", ")
        )
    })?;
    let mut asm = Assembly::from_model(model);
    let mut notes = Vec::new();
    for ((id, name), on) in table.components.iter().zip(&row.on) {
        let Some(on) = *on else {
            return Err(format!(
                "the table does not say whether `{name}` (component {id}) is in `{variant}`"
            ));
        };
        match asm.occurrences.iter_mut().find(|o| o.id == *id) {
            Some(o) => o.suppressed = !on,
            None if on => {
                return Err(format!(
                    "`{variant}` has the component `{name}` (id {id}), and it is not in the assembly any more: take its column out of the table"
                ));
            }
            None => notes.push(format!(
                "the component `{name}` (id {id}) of the table is not in the assembly any more; `{variant}` leaves it out, so nothing is missing"
            )),
        }
    }
    let gone = |id: i64| {
        asm.occurrence(id)
            .filter(|o| o.suppressed)
            .map(|o| o.name.clone())
    };
    for c in asm.constraints.iter().filter(|c| !c.suppressed) {
        if let Some(o) = gone(c.a.occurrence).or_else(|| gone(c.b.occurrence)) {
            notes.push(format!(
                "the constraint `{}` holds nothing, because `{o}` is left out",
                c.name
            ));
        }
    }
    asm.write_into(model);
    table.active = Some(variant.to_owned());
    model.insert(FAMILY.into(), table.to_json());
    Ok(notes)
}

// ------------------------------------------------------------------ commands

fn listing(s: &Session, doc: &str) -> Result<Value, CommandError> {
    let model = &s.entry(Some(doc))?.1.doc.model;
    let asm = Assembly::from_model(model);
    let table = Table::of(model);
    let matches = table.as_ref().and_then(|t| {
        let row = t.row(t.active.as_deref()?)?;
        Some(
            t.components
                .iter()
                .zip(&row.on)
                .all(|((id, _), on)| match asm.occurrence(*id) {
                    Some(o) => *on == Some(!o.suppressed),
                    None => *on == Some(false),
                }),
        )
    });
    let problems: Vec<Value> = table
        .iter()
        .flat_map(|t| &t.rows)
        .flat_map(|r| {
            let said = match apply_variant(&mut model.clone(), &r.name) {
                Ok(notes) => notes,
                Err(e) => vec![e],
            };
            said.into_iter()
                .map(|m| json!({"variant": r.name, "message": m}))
        })
        .collect();
    let columns: Vec<Value> = table
        .iter()
        .flat_map(|t| &t.components)
        .map(|(id, name)| match asm.occurrence(*id) {
            Some(o) => json!({"id": id, "name": o.name, "deleted": false}),
            None => json!({"id": id, "name": name, "deleted": true}),
        })
        .collect();
    Ok(json!({
        "doc": doc,
        "family": table.as_ref().map(Table::shown),
        "component_columns": columns,
        "variants": variant_names(model),
        "active": table.as_ref().and_then(|t| t.active.clone()),
        "active_matches": matches,
        "problems": problems,
        "assembly_components": asm.occurrences.iter()
            .map(|o| json!({"id": o.id, "name": o.name, "on": !o.suppressed}))
            .collect::<Vec<_>>(),
    }))
}

/// The assembly solved again after a change, with the table as it is now.
fn after(s: &mut Session, doc: &str) -> CommandResult {
    let b = settle(s, doc)?;
    Ok(effect(&b, listing(s, doc)?))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RowInput {
    /// The variant's name (`plain`, `with guard` ...).
    name: String,
    /// For each of the table's `components`, by id or name: true when this variant has it, false
    /// when it is left out (suppressed).
    components: BTreeMap<String, bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The components the variants differ in, by id or name. Kept by id, so a component can be
    /// given another name afterwards.
    #[serde(default)]
    components: Vec<Ref>,
    /// The variants: the rows, each saying for every one of `components` whether it is there. An
    /// empty list takes the table away.
    rows: Vec<RowInput>,
    /// Make this variant the active one at once.
    activate: Option<String>,
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    let doc = assembly_id(s, i.doc.as_deref())?;
    if i.rows.is_empty() {
        s.document_mut(Some(&doc))?.model.remove(FAMILY);
        return after(s, &doc);
    }
    if i.components.is_empty() {
        return Err(invalid(
            "A family table of an assembly needs at least one component to leave out.",
        ));
    }
    let asm = load(s, &doc)?;
    let mut components: Vec<(i64, String)> = Vec::new();
    for r in &i.components {
        let o = &asm.occurrences[find_occurrence(&asm, r)?];
        if components.iter().any(|c| c.0 == o.id) {
            return Err(invalid(format!("The component `{r}` is there twice.")));
        }
        components.push((o.id, o.name.clone()));
    }
    let is = |key: &str, c: &(i64, String)| key == c.1 || key == c.0.to_string();
    let mut rows: Vec<Row> = Vec::new();
    for (k, r) in i.rows.iter().enumerate() {
        let name = r.name.trim();
        if name.is_empty() {
            return Err(invalid(format!("Row {} has no name.", k + 1)));
        }
        if rows.iter().any(|o| o.name == name) {
            return Err(invalid(format!("Two variants are called `{name}`.")));
        }
        let mut on = Vec::new();
        for c in &components {
            let said: Vec<bool> = r
                .components
                .iter()
                .filter(|(key, _)| is(key, c))
                .map(|(_, v)| *v)
                .collect();
            match said[..] {
                [one] => on.push(Some(one)),
                [] => {
                    return Err(invalid(format!(
                        "The variant `{name}` does not say whether `{}` is in it.",
                        c.1
                    )));
                }
                _ => {
                    return Err(invalid(format!(
                        "The variant `{name}` names `{}` twice, by id and by name.",
                        c.1
                    )));
                }
            }
        }
        if let Some(extra) = r
            .components
            .keys()
            .find(|key| !components.iter().any(|c| is(key, c)))
        {
            return Err(invalid(format!(
                "The variant `{name}` speaks of `{extra}`, which is not among the table's `components`."
            )));
        }
        rows.push(Row {
            name: name.to_owned(),
            on,
        });
    }
    let model = &mut s.document_mut(Some(&doc))?.model;
    let table = Table {
        components,
        active: Table::of(model)
            .and_then(|t| t.active)
            .filter(|a| rows.iter().any(|r| &r.name == a)),
        rows,
    };
    if let Some(a) = &i.activate
        && table.row(a).is_none()
    {
        return Err(invalid(format!(
            "There is no variant `{a}` to activate in the table."
        )));
    }
    model.insert(FAMILY.into(), table.to_json());
    if let Some(a) = i.activate.as_ref().or(table.active.as_ref()) {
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
    let doc = assembly_id(s, i.doc.as_deref())?;
    let Some(table) = Table::of(&s.entry(Some(&doc))?.1.doc.model) else {
        return Err(
            CommandError::new("no_family", "This assembly has no family table.")
                .with_hint("Make one with assembly.family_set."),
        );
    };
    let code = if table.row(&i.variant).is_none() {
        "unknown_variant"
    } else {
        "variant_not_possible"
    };
    apply_variant(&mut s.document_mut(Some(&doc))?.model, &i.variant)
        .map_err(|e| CommandError::new(code, e))?;
    after(s, &doc)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
}

fn list(s: &mut Session, i: ListInput) -> CommandResult {
    let doc = assembly_id(s, i.doc.as_deref())?;
    Ok(Output::new(listing(s, &doc)?))
}

pub(crate) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.family_set", CommandKind::Write,
        "Set the assembly's family table: `rows` are the named variants, and each says for every one of `components` whether it is in that variant or left out (suppressed). Kept in the assembly's file. `activate` makes one active at once; an empty `rows` takes the table away. An assembly that places this one chooses a variant for each copy with assembly.set_variant. `problems` in the answer says what each variant leaves without a hold. Example: {\"components\": [\"guard:1\"], \"rows\": [{\"name\": \"open\", \"components\": {\"guard:1\": false}}, {\"name\": \"guarded\", \"components\": {\"guard:1\": true}}], \"activate\": \"open\"}",
        set);
    r.add(MODULE, "assembly.family_activate", CommandKind::Write,
        "Make a variant of the assembly's family table the active one: the components it leaves out are suppressed, the others are put back, and the assembly is solved again. Example: {\"variant\": \"guarded\"}",
        activate);
    r.add(MODULE, "assembly.family_list", CommandKind::Read,
        "The assembly's family table as assembly.family_set takes it: the components it turns on and off (by id), the rows, the active variant and whether the assembly still matches it, `problems` of each variant, and every component (for new columns). Example: {}",
        list);
}

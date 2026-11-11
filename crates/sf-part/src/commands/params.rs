//! The parameters: named values that feature fields can use in
//! expressions, so changing one changes every feature that reads it.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::params::ParameterTable;
use sf_core::session::Session;

use super::state::{bodies_summary, features, rebuilt_now};
use super::types::Expr;

const MODULE: &str = "part";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The parameter's name: letters, digits and underscores, not starting with a digit.
    name: String,
    /// A number or an expression over other parameters.
    expression: Expr,
    /// Unit shown with it, for example `mm` or `deg`. Kept as it is for an existing parameter when left out.
    unit: Option<String>,
    comment: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameInput {
    doc: Option<String>,
    name: String,
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveInput {
    doc: Option<String>,
    name: String,
    /// Remove it even though other parameters use it.
    #[serde(default)]
    force: bool,
}

/// The document a parameter command means: a part, or an assembly (whose constraints take
/// expressions over its parameters).
fn part_id(s: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = s.entry(doc)?;
    if !matches!(
        entry.doc.kind,
        DocKind::Part | DocKind::Assembly | DocKind::Cam
    ) {
        return Err(CommandError::new(
            "not_a_part",
            format!(
                "`{id}` is a {}, which has no parameters.",
                entry.doc.kind.as_str()
            ),
        )
        .with_hint("Parameters belong to parts, assemblies and CAM sheets."));
    }
    Ok(id.to_owned())
}

/// The parameters as they stand, with the linked ones read from their files again (the files
/// are not changed and neither is the document: `param.refresh_links` stores what was read).
fn table_of(s: &Session, doc: &str) -> Result<ParameterTable, CommandError> {
    let (_, entry) = s.entry(Some(doc))?;
    let mut t = entry.doc.parameters();
    let base = super::state::base_dir(s, entry);
    t.refresh_links(std::path::Path::new(&base));
    Ok(t)
}

/// The table as the document holds it: what a command that edits it starts from. The linked
/// parameters keep the values stored in the document, so a change to another parameter does not
/// quietly store what a file says today.
fn stored_table(s: &Session, doc: &str) -> Result<ParameterTable, CommandError> {
    Ok(s.entry(Some(doc))?.1.doc.parameters())
}

fn show(t: &ParameterTable) -> Value {
    Value::Array(
        t.iter()
            .map(|p| {
                let mut v = json!({"name": p.name, "expression": p.expression, "value": p.value,
                                   "unit": p.unit, "comment": p.comment});
                if let Some(values) = p.values() {
                    v["values"] = json!(values);
                    v["selected"] = json!(p.selected());
                }
                if let Some(l) = p.link() {
                    v["link"] = l.to_json();
                }
                if !p.error.is_empty() {
                    v["error"] = json!(p.error);
                }
                v
            })
            .collect(),
    )
}

fn err(e: sf_core::expr::ExprError) -> CommandError {
    CommandError::new("invalid_input", e.0)
}

/// What a change to a parameter did to the part.
fn effect(s: &mut Session, doc: &str, t: &ParameterTable) -> Result<Value, CommandError> {
    if matches!(
        s.entry(Some(doc))?.1.doc.kind,
        DocKind::Assembly | DocKind::Cam
    ) {
        // an assembly's constraints and a sheet's numbers read them on the next rebuild
        return Ok(json!({
            "parameters": show(t),
            "note": "The document follows on its next rebuild (assembly.info, cam.info).",
        }));
    }
    let r = rebuilt_now(s, doc)?;
    super::state::settle_refs(s, doc, &r)?;
    Ok(json!({
        "parameters": show(t),
        "bodies": bodies_summary(&r),
        "errors": r.errors.iter().map(|(i, m)| json!({"feature": i, "message": m})).collect::<Vec<_>>(),
        "log": r.log,
    }))
}

/// What the rebuild noted, as warnings: a reference that was not found with confidence.
fn noted(mut out: Output) -> Output {
    let notes: Vec<String> = out.value["log"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| l.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    for n in notes {
        out = out.with_warning(n);
    }
    out
}

/// A linked parameter is the file's: it is not changed here.
fn refuse_linked(t: &ParameterTable, name: &str, what: &str) -> Result<(), CommandError> {
    if let Some(l) = t.get(name).and_then(|p| p.link()) {
        return Err(CommandError::new(
            "linked_parameter",
            format!(
                "`{name}` is read from `{}` in {} and cannot be {what} here.",
                l.name, l.file
            ),
        )
        .with_hint("Change it in the file and call param.refresh_links, or cut the link with param.unlink."));
    }
    Ok(())
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    refuse_linked(&t, &i.name, "changed")?;
    if t.contains(&i.name) {
        t.set_expression(&i.name, &i.expression.0).map_err(err)?;
        // a new expression makes it a parameter with one value again
        t.make_plain(&i.name);
        t.set_meta(&i.name, i.unit.as_deref(), i.comment.as_deref())
            .map_err(err)?;
    } else {
        t.add(
            &i.name,
            &i.expression.0,
            i.unit.as_deref().unwrap_or("mm"),
            i.comment.as_deref().unwrap_or(""),
        )
        .map_err(err)?;
    }
    let p = t.get(&i.name).cloned();
    s.document_mut(Some(&doc))?.set_parameters(&t);
    let mut out = noted(Output::new(effect(s, &doc, &t)?));
    if let Some(p) = p
        && !p.error.is_empty()
    {
        out = out.with_warning(format!("`{}` has an error: {}", p.name, p.error));
    }
    Ok(out)
}

fn rename(s: &mut Session, i: RenameInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    refuse_linked(&t, &i.name, "renamed")?;
    t.rename(&i.name, &i.new_name).map_err(err)?;
    s.document_mut(Some(&doc))?.set_parameters(&t);
    // feature fields are not rewritten: say which still use the old name
    let word = |text: &str| sf_core::expr::referenced_names(text).contains(&i.name);
    let (_, e) = s.entry(Some(&doc))?;
    let users: Vec<String> = features(&e.doc.model)
        .iter()
        .filter(|f| {
            f.as_object().is_some_and(|m| {
                m.iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "name" | "type" | "body_name" | "plane" | "base" | "path"
                        )
                    })
                    .any(|(_, v)| match v {
                        Value::String(t) => word(t),
                        Value::Array(a) => a.iter().any(|x| x.as_str().is_some_and(word)),
                        _ => false,
                    })
            })
        })
        .map(|f| super::state::feature_name(f).to_owned())
        .collect();
    let mut out = noted(Output::new(effect(s, &doc, &t)?));
    if !users.is_empty() {
        out = out.with_warning(format!(
            "Parameters that use `{}` were rewritten, but these features still mention it in their fields and need editing: {}.",
            i.name,
            users.join(", ")
        ));
    }
    Ok(out)
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    if !t.contains(&i.name) {
        return Err(CommandError::new(
            "unknown_parameter",
            format!("There is no parameter `{}`.", i.name),
        )
        .with_hint(format!("The parameters are: {}.", t.names().join(", "))));
    }
    let users = t.dependents(&i.name);
    if !users.is_empty() && !i.force {
        return Err(CommandError::new(
            "has_dependents",
            format!("`{}` is used by {}.", i.name, users.join(", ")),
        )
        .with_hint("Change those first, or pass force: true.")
        .with_details(json!({"dependents": users})));
    }
    t.remove(&i.name);
    s.document_mut(Some(&doc))?.set_parameters(&t);
    let mut out = noted(Output::new(effect(s, &doc, &t)?));
    if !users.is_empty() {
        out = out.with_warning(format!("Now without it: {}.", users.join(", ")));
    }
    Ok(out)
}

// ------------------------------------------------------------------ several values, links, files

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetValuesInput {
    doc: Option<String>,
    /// The parameter's name. Made if it is not there; an existing one becomes multi-value.
    name: String,
    /// The values it can take, at least 2: numbers or expressions over other parameters.
    values: Vec<Expr>,
    /// Which one is in use, counting from 0. 0 when left out.
    selected: Option<usize>,
    unit: Option<String>,
    comment: Option<String>,
}

fn set_values(s: &mut Session, i: SetValuesInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    refuse_linked(&t, &i.name, "given a list of values")?;
    let values: Vec<String> = i.values.iter().map(|v| v.0.clone()).collect();
    t.set_values(
        &i.name,
        &values,
        i.selected.unwrap_or(0),
        i.unit.as_deref(),
        i.comment.as_deref(),
    )
    .map_err(|e| CommandError::new("invalid_input", format!("{e}.")))?;
    s.document_mut(Some(&doc))?.set_parameters(&t);
    Ok(noted(Output::new(effect(s, &doc, &t)?)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SelectInput {
    doc: Option<String>,
    name: String,
    /// The index of the value to use, counting from 0.
    index: Option<usize>,
    /// Or the value itself, as one of the listed values (compared as text, then as a number).
    value: Option<Expr>,
}

fn select(s: &mut Session, i: SelectInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    if i.index.is_some() == i.value.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "Give either `index` or `value`, not both and not neither.",
        ));
    }
    let Some(values) = t.get(&i.name).and_then(|p| p.values()) else {
        return Err(CommandError::new(
            "not_multi_value",
            match t.get(&i.name) {
                Some(_) => format!("`{}` has one value, so there is nothing to choose.", i.name),
                None => format!("There is no parameter `{}`.", i.name),
            },
        )
        .with_hint("Give a parameter a list of values with param.set_values."));
    };
    let index = match (i.index, &i.value) {
        (Some(n), _) => n,
        (None, Some(v)) => {
            let want = v.0.trim();
            let number = want.parse::<f64>().ok();
            values
                .iter()
                .position(|x| {
                    x.trim() == want
                        || number.is_some_and(|n| x.trim().parse::<f64>().ok() == Some(n))
                })
                .ok_or_else(|| {
                    CommandError::new(
                        "unknown_value",
                        format!("`{want}` is not one of the values of `{}`.", i.name),
                    )
                    .with_hint(format!("The values are: {}.", values.join(", ")))
                })?
        }
        (None, None) => 0,
    };
    t.select(&i.name, index)
        .map_err(|e| CommandError::new("invalid_input", format!("{e}.")))?;
    s.document_mut(Some(&doc))?.set_parameters(&t);
    Ok(noted(Output::new(effect(s, &doc, &t)?)))
}

/// The path to keep in a link: relative to the document's folder when it is inside it.
fn link_path(s: &Session, doc: &str, full: &std::path::Path) -> Result<String, CommandError> {
    let (_, entry) = s.entry(Some(doc))?;
    let base = super::state::base_dir(s, entry);
    Ok(full
        .strip_prefix(&base)
        .unwrap_or(full)
        .display()
        .to_string())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveSharedInput {
    doc: Option<String>,
    /// Where to write the shared parameter file, inside the project folder (`.sfparams` is added
    /// if there is no extension).
    path: String,
    /// The parameters to put in it. All that are not linked when left out.
    names: Option<Vec<String>>,
    #[serde(default)]
    overwrite: bool,
}

fn save_shared(s: &mut Session, i: SaveSharedInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut target = s.resolve_path(&i.path, true)?;
    if target.extension().is_none() {
        target.set_extension("sfparams");
    }
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let t = stored_table(s, &doc)?;
    let names = i.names.clone().unwrap_or_else(|| {
        t.iter()
            .filter(|p| p.link().is_none())
            .map(|p| p.name.clone())
            .collect()
    });
    let mut rows = Vec::new();
    for n in &names {
        let Some(p) = t.get(n) else {
            return Err(CommandError::new(
                "unknown_parameter",
                format!("There is no parameter `{n}`."),
            )
            .with_hint(format!("The parameters are: {}.", t.names().join(", "))));
        };
        rows.push(sf_core::paramlink::SourceParam {
            name: p.name.clone(),
            expression: p.expression.clone(),
            unit: p.unit.clone(),
            comment: p.comment.clone(),
        });
    }
    if rows.is_empty() {
        return Err(CommandError::new(
            "invalid_input",
            "There are no parameters to write.",
        ));
    }
    std::fs::write(&target, sf_core::paramlink::shared_json(&rows)).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    Ok(Output::new(json!({
        "doc": doc, "path": target.display().to_string(),
        "parameters": rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinkInput {
    doc: Option<String>,
    /// The file to read the parameters from, inside or next to the project. A shared parameter
    /// file (`.sfparams`, see param.save_shared) for `param.link`; a spreadsheet saved as CSV with
    /// the columns name, value, unit, comment for `param.import_csv`.
    path: String,
    /// Which of the file's parameters to take. All of them when left out.
    names: Option<Vec<String>>,
}

fn link_from(s: &mut Session, i: LinkInput, want: &str) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let full = s.resolve_path(&i.path, false)?;
    let kind = sf_core::paramlink::kind_of(&full);
    if kind != want {
        return Err(CommandError::new(
            "wrong_file_kind",
            if want == "csv" {
                format!(
                    "`{}` is not a CSV file: use param.link for a shared parameter file.",
                    i.path
                )
            } else {
                format!(
                    "`{}` is a spreadsheet file: use param.import_csv for it.",
                    i.path
                )
            },
        ));
    }
    let rows = sf_core::paramlink::read_source(&full)
        .map_err(|e| CommandError::new("cannot_read_parameters", e))?;
    let chosen: Vec<&sf_core::paramlink::SourceParam> = match &i.names {
        None => rows.iter().collect(),
        Some(names) => {
            let mut v = Vec::new();
            for n in names {
                let Some(r) = rows.iter().find(|r| r.name == *n) else {
                    return Err(CommandError::new(
                        "unknown_parameter",
                        format!("The file has no parameter `{n}`."),
                    )
                    .with_hint(format!(
                        "It has: {}.",
                        rows.iter()
                            .map(|r| r.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                };
                v.push(r);
            }
            v
        }
    };
    let file = link_path(s, &doc, &full)?;
    let mut t = stored_table(s, &doc)?;
    for r in &chosen {
        if let Some(p) = t.get(&r.name) {
            let same = p.link().is_some_and(|l| l.file == file && l.name == r.name);
            if !same {
                return Err(CommandError::new(
                    "name_taken",
                    format!("The part already has a parameter `{}` of its own.", r.name),
                )
                .with_hint("Remove or rename it first (param.remove, param.rename)."));
            }
        }
    }
    for r in &chosen {
        let link = sf_core::paramlink::Link {
            file: file.clone(),
            name: r.name.clone(),
            kind: kind.to_owned(),
        };
        t.set_link(&r.name, &link, r)
            .map_err(|e| CommandError::new("invalid_input", format!("{e}.")))?;
    }
    s.document_mut(Some(&doc))?.set_parameters(&t);
    let mut out = noted(Output::new(effect(s, &doc, &t)?));
    out.value["linked"] = json!(chosen.iter().map(|r| r.name.clone()).collect::<Vec<_>>());
    for p in t.iter().filter(|p| !p.error.is_empty()) {
        out = out.with_warning(format!(
            "`{}` has an error: {} (if it uses another parameter of the file, take that one too).",
            p.name, p.error
        ));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocOnly {
    doc: Option<String>,
}

fn refresh_links(s: &mut Session, i: DocOnly) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    if t.links().is_empty() {
        return Err(CommandError::new(
            "no_links",
            "No parameter of this document is read from a file.",
        )
        .with_hint("Link parameters with param.link or param.import_csv."));
    }
    let base = {
        let (_, entry) = s.entry(Some(&doc))?;
        super::state::base_dir(s, entry)
    };
    let report = t.refresh_links(std::path::Path::new(&base));
    s.document_mut(Some(&doc))?.set_parameters(&t);
    let mut out = noted(Output::new(effect(s, &doc, &t)?));
    out.value["changed"] = json!(report.changed);
    for n in report.notes {
        out = out.with_warning(n);
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UnlinkInput {
    doc: Option<String>,
    name: String,
}

fn unlink(s: &mut Session, i: UnlinkInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut t = stored_table(s, &doc)?;
    match t.get(&i.name) {
        None => {
            return Err(CommandError::new(
                "unknown_parameter",
                format!("There is no parameter `{}`.", i.name),
            ));
        }
        Some(p) if p.link().is_none() => {
            return Err(CommandError::new(
                "not_linked",
                format!("`{}` is not read from a file.", i.name),
            ));
        }
        Some(_) => {}
    }
    t.make_plain(&i.name);
    s.document_mut(Some(&doc))?.set_parameters(&t);
    Ok(noted(Output::new(effect(s, &doc, &t)?)))
}

// ------------------------------------------------------------------ document properties

fn properties_of(s: &Session, doc: &str) -> Result<serde_json::Map<String, Value>, CommandError> {
    Ok(s.entry(Some(doc))?
        .1
        .doc
        .model
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default())
}

fn property_rows(m: &serde_json::Map<String, Value>) -> Value {
    Value::Array(
        m.iter()
            .map(|(k, v)| {
                json!({
                    "key": k,
                    "value": sf_core::params::py_str(v),
                    "standard": matches!(k.as_str(), "Title" | "PartNumber" | "Designer"),
                })
            })
            .collect(),
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PropertySetInput {
    doc: Option<String>,
    /// The property's name: letters, digits and underscores, starting with a letter, at most 40
    /// characters. `Title`, `PartNumber` and `Designer` are the ones the title block already knows.
    key: String,
    /// Its text, at most 500 characters.
    value: String,
}

fn property_set(s: &mut Session, i: PropertySetInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let first_letter = i
        .key
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic());
    if !first_letter || !sf_core::params::is_identifier(&i.key) || i.key.len() > 40 {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "`{}` is not a valid property name: letters, digits and underscores, starting with a letter, at most 40 characters.",
                i.key
            ),
        ));
    }
    if i.value.chars().count() > 500 {
        return Err(CommandError::new(
            "invalid_input",
            "A property value is at most 500 characters.",
        ));
    }
    let mut m = properties_of(s, &doc)?;
    m.insert(i.key.clone(), Value::String(i.value.clone()));
    s.document_mut(Some(&doc))?
        .model
        .insert("properties".to_owned(), Value::Object(m.clone()));
    Ok(Output::new(
        json!({"doc": doc, "properties": property_rows(&m)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetTitleInput {
    doc: Option<String>,
    /// The new name of the document, at most 100 characters.
    title: String,
}

/// Name a part or assembly: the `Title` property, which the tab shows for a document that has not
/// been saved to a file yet (and the title block of a drawing reads).
fn set_title(s: &mut Session, i: SetTitleInput) -> CommandResult {
    let title = i.title.trim().to_owned();
    if title.is_empty() || title.chars().count() > 100 {
        return Err(CommandError::new(
            "invalid_input",
            "A title is 1 to 100 characters.",
        ));
    }
    property_set(
        s,
        PropertySetInput {
            doc: i.doc,
            key: "Title".to_owned(),
            value: title,
        },
    )
}

fn property_list(s: &mut Session, i: DocOnly) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let m = properties_of(s, &doc)?;
    Ok(Output::new(
        json!({"doc": doc, "properties": property_rows(&m)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PropertyRemoveInput {
    doc: Option<String>,
    key: String,
}

fn property_remove(s: &mut Session, i: PropertyRemoveInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut m = properties_of(s, &doc)?;
    if m.remove(&i.key).is_none() {
        return Err(CommandError::new(
            "unknown_property",
            format!("There is no property `{}`.", i.key),
        )
        .with_hint(format!(
            "The properties are: {}.",
            m.keys().cloned().collect::<Vec<_>>().join(", ")
        )));
    }
    let model = &mut s.document_mut(Some(&doc))?.model;
    if m.is_empty() {
        model.remove("properties");
    } else {
        model.insert("properties".to_owned(), Value::Object(m.clone()));
    }
    Ok(Output::new(
        json!({"doc": doc, "properties": property_rows(&m)}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "param.list",
        CommandKind::Read,
        "List the parameters (of a part or an assembly) with their expressions, evaluated values, units and any error.",
        |s: &mut Session, i: ListInput| {
            let doc = part_id(s, i.doc.as_deref())?;
            Ok(Output::new(
                json!({"parameters": show(&table_of(s, &doc)?)}),
            ))
        },
    );
    r.add(MODULE, "param.set", CommandKind::Write,
        "Create a parameter, or change an existing one's expression. Feature fields (and an assembly's constraint offsets) can use it by name in expressions; for a part the result shows it rebuilt with the new value.",
        set);
    r.add(MODULE, "param.rename", CommandKind::Write,
        "Rename a parameter and the other parameters that use it. Warns about features whose fields still use the old name.",
        rename);
    r.add(
        MODULE,
        "param.remove",
        CommandKind::Write,
        "Remove a parameter. Refused when other parameters use it, unless `force` is true.",
        remove,
    );
    r.mark_destructive("param.remove");
    r.add(MODULE, "param.set_values", CommandKind::Write,
        "Give a parameter a list of values (at least 2, numbers or expressions) with the index of the one in use, counting from 0: a multi-value parameter, for example a sheet thickness of 1, 1.5 or 2. It works in expressions like any parameter (its value is the one in use). An expression can also pick from a list itself: `[1, 1.5, 2][pick]` is the value at the index `pick`. Choose another value with param.select. Example: {\"name\": \"thickness\", \"values\": [1, 1.5, 2], \"selected\": 1}",
        set_values);
    r.add(MODULE, "param.select", CommandKind::Write,
        "Use another value of a multi-value parameter: by `index` (from 0) or by `value` (one of the listed values). The part is rebuilt with it. Example: {\"name\": \"thickness\", \"index\": 2}",
        select);
    r.add(MODULE, "param.save_shared", CommandKind::Session,
        "Write parameters of this document (all that are not linked, or `names`) to a shared parameter file (.sfparams) that several parts can link to with param.link. The path is inside the project folder. Example: {\"path\": \"shared.sfparams\", \"names\": [\"thickness\"]}",
        save_shared);
    r.mark_writes_files("param.save_shared");
    r.add(MODULE, "param.link", CommandKind::Write,
        "Link parameters to a shared parameter file (all of them, or `names`): the part takes their expressions, units and comments from the file, keeps the file's name and path, and reads the file again whenever it is rebuilt, so every part that links to it follows a change. A linked parameter cannot be changed in the part (param.unlink cuts the link). The part keeps the last values it read and still builds when the file is away. Example: {\"path\": \"shared.sfparams\"}",
        |s: &mut Session, i: LinkInput| link_from(s, i, "file"));
    r.add(MODULE, "param.import_csv", CommandKind::Write,
        "Read parameters from a spreadsheet saved as CSV (header row with name, value, unit, comment; commas, semicolons or tabs): read-only parameters linked to the file, like param.link. Values can be expressions. Read the file again with param.refresh_links after the spreadsheet changed. Example: {\"path\": \"sizes.csv\", \"names\": [\"width\"]}",
        |s: &mut Session, i: LinkInput| link_from(s, i, "csv"));
    r.add(MODULE, "param.refresh_links", CommandKind::Write,
        "Read every linked parameter (shared parameter files and CSV imports) from its file again and rebuild with what changed. A file that is away keeps the last values and is noted. Example: {}",
        refresh_links);
    r.add(MODULE, "param.unlink", CommandKind::Write,
        "Cut the link of a linked parameter: it keeps its current expression and can be edited again. Example: {\"name\": \"thickness\"}",
        unlink);
    r.add(MODULE, "part.property_set", CommandKind::Write,
        "Set a custom document property (a key and a text) on a part or assembly. Drawings can show it in the title block as `Model.<key>`, and the parts list (assembly.bom) lists the properties of each part. Title, PartNumber and Designer are the properties the title block already uses. Example: {\"key\": \"Supplier\", \"value\": \"Acme AS\"}",
        property_set);
    r.add(MODULE, "part.set_title", CommandKind::Write,
        "Name the part or assembly: sets its Title property, which the document's tab shows until it is saved to a file (the file name is shown after that) and which a drawing's title block reads. Example: {\"title\": \"Cover Plate\"}",
        set_title);
    r.add(
        MODULE,
        "part.property_list",
        CommandKind::Read,
        "List the document properties (key, value) of a part or assembly. Example: {}",
        property_list,
    );
    r.add(
        MODULE,
        "part.property_remove",
        CommandKind::Write,
        "Remove a document property. Example: {\"key\": \"Supplier\"}",
        property_remove,
    );
}

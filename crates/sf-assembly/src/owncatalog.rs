//! The commands of the user's own catalogue (`sf_catalog::own` is the data and the file format):
//! an entry made from the open part (some of its parameters become the columns of a table whose
//! rows are the variants), rows with the supplier's data (vendor, article number, cost, mass and
//! any other property), CSV in and out, and a variant placed in an assembly.
//!
//! Placing a variant writes a part file of its own next to the assembly (in `catalogue-parts`):
//! the entry's part with that row's cells in its parameters and the row's properties in its
//! document properties (`sf_core::properties`), so a parts list, a title block and any other
//! reader of the file sees them without knowing about catalogues. The file says which entry and
//! row it was made from (`catalogue_source`); placing the same variant again uses it again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_catalog::own::{self, Entry, Row};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::properties::{Properties, Property};
use sf_core::session::Session;

use crate::commands::{assembly_id, base_dir};

const MODULE: &str = "catalog";
/// The folder, next to the assembly, that placed variants are written into.
pub const PLACED_FOLDER: &str = "catalogue-parts";
/// The member of a placed variant's model that says where it came from.
pub const SOURCE_KEY: &str = "catalogue_source";

fn err(code: &str, message: impl Into<String>) -> CommandError {
    CommandError::new(code, message)
}

fn invalid(message: impl Into<String>) -> CommandError {
    err("invalid_input", message)
}

// ------------------------------------------------------------------ where

/// Which catalogue a command works on: `folder` when given, else `scope` (`project`, the
/// `catalogue` folder of the project, or `user`, the person's own in the settings folder), else
/// the project's when a project is open and the user's when not.
fn folder_of(
    s: &Session,
    scope: Option<&str>,
    folder: Option<&str>,
    for_write: bool,
) -> Result<PathBuf, CommandError> {
    if let Some(f) = folder {
        return s.resolve_path(f, for_write);
    }
    match scope {
        Some("user") => Ok(own::user_folder()),
        Some("project") => s
            .project_dir
            .as_deref()
            .map(own::project_folder)
            .ok_or_else(|| {
                err(
                    "no_project",
                    "No project is open, so there is no project catalogue.",
                )
                .with_hint("Use scope `user` for your own catalogue, or open a project.")
            }),
        None => Ok(s
            .project_dir
            .as_deref()
            .map_or_else(own::user_folder, own::project_folder)),
        Some(o) => Err(invalid(format!(
            "`{o}` is not a catalogue: use `project` or `user`."
        ))),
    }
}

fn find(folder: &Path, name: &str) -> Result<(PathBuf, Entry), CommandError> {
    own::find_entry(folder, name).map_err(|m| err("unknown_entry", m))
}

fn save(dir: &Path, e: &Entry) -> Result<(), CommandError> {
    own::write_entry(dir, e).map_err(|m| {
        err(
            "save_failed",
            format!("{} could not be written: {m}", dir.display()),
        )
    })
}

fn read_part(dir: &Path, e: &Entry) -> Result<Document, CommandError> {
    let path = dir.join(&e.part);
    sf_io::sforge::read(&path, Some(DocKind::Part)).map_err(|x| {
        err(
            "part_unreadable",
            format!(
                "The part of `{}` ({}) could not be read: {x}",
                e.name,
                path.display()
            ),
        )
    })
}

// ------------------------------------------------------------------ a variant as a document

/// The property of a row's value, with the type and unit it has: `Cost` a number in the entry's
/// currency, `Mass` a number in kilograms, the rest text.
fn property_of(e: &Entry, name: &str, value: &str) -> Property {
    match name {
        "Cost" => Property::number(name, value, &e.currency),
        "Mass" => Property::number(name, value, "kg"),
        _ => Property::text(name, value),
    }
}

/// Write the row's properties (and a title naming the variant, unless the row gives one) into a
/// model's document properties.
fn write_properties(e: &Entry, row: &Row, doc: &mut Document) -> Result<(), String> {
    let mut p = Properties::from_model(&doc.model);
    if !row.properties.contains_key("Title") {
        p.set(Property::text("Title", &format!("{} {}", e.name, row.name)))
            .map_err(|x| x.0)?;
    }
    for name in &e.properties {
        if let Some(v) = row.properties.get(name).filter(|v| !v.is_empty()) {
            p.set(property_of(e, name, v))
                .map_err(|x| format!("{name}: {}", x.0))?;
        }
    }
    p.write_to(&mut doc.model);
    Ok(())
}

/// The entry's part as the variant `row`: its cells in the parameters, its properties in the
/// document properties, no family table, and where it came from.
fn variant_document(dir: &Path, e: &Entry, row: &Row) -> Result<Document, CommandError> {
    let mut doc = read_part(dir, e)?;
    let mut t = doc.parameters();
    for c in &e.columns {
        let cell = e.cell(row, c);
        if cell.is_empty() {
            continue;
        }
        if !t.contains(c) {
            return Err(err(
                "unknown_parameter",
                format!("The part of `{}` has no parameter `{c}`.", e.name),
            ));
        }
        t.set_expression(c, &cell)
            .map_err(|x| invalid(format!("`{c}` = `{cell}`: {}", x.0)))?;
    }
    let wrong = t.errors();
    if !wrong.is_empty() {
        return Err(invalid(format!(
            "The variant `{}` of `{}` gives parameters that cannot be worked out: {}.",
            row.name,
            e.name,
            wrong.join("; ")
        )));
    }
    doc.set_parameters(&t);
    doc.model.remove(sf_part::commands::family::FAMILY);
    write_properties(e, row, &mut doc).map_err(invalid)?;
    doc.model.insert(
        SOURCE_KEY.to_owned(),
        json!({"entry": e.name, "variant": row.name}),
    );
    Ok(doc)
}

fn check_row(dir: &Path, e: &Entry, name: &str) -> Result<(), CommandError> {
    let row = e.row(name).ok_or_else(|| {
        err(
            "unknown_variant",
            format!("`{}` has no variant `{name}`.", e.name),
        )
    })?;
    variant_document(dir, e, row).map(|_| ())
}

// ------------------------------------------------------------------ answers

fn row_json(r: &Row) -> Value {
    json!({"name": r.name, "values": r.values, "properties": r.properties})
}

fn entry_json(dir: &Path, e: &Entry, with_parameters: bool) -> Value {
    let mut v = json!({
        "name": e.name,
        "slug": dir.file_name().map(|f| f.to_string_lossy().into_owned()),
        "folder": dir.display().to_string(),
        "description": e.description,
        "group": e.group,
        "source": e.source,
        "currency": e.currency,
        "columns": e.columns,
        "properties": e.properties,
        "rows": e.rows.iter().map(row_json).collect::<Vec<_>>(),
    });
    if with_parameters && let Ok(d) = read_part(dir, e) {
        v["parameters"] = d
            .parameters()
            .iter()
            .map(|p| json!({"name": p.name, "expression": p.expression, "unit": p.unit, "value": p.value}))
            .collect();
    }
    v
}

// ------------------------------------------------------------------ commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn list(s: &mut Session, i: ListInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), false)?;
    let (all, skipped) = own::load_folder(&folder);
    Ok(Output::new(json!({
        "folder": folder.display().to_string(),
        "entries": all.iter().map(|(d, e)| entry_json(d, e, true)).collect::<Vec<_>>(),
        "skipped": skipped,
        "supplier_properties": own::SUPPLIER_PROPERTIES,
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    /// The part to make the entry from. The active document when left out.
    doc: Option<String>,
    /// The entry's name: letters, digits, spaces and - _ . ( ) +, at most 80 characters.
    name: String,
    description: Option<String>,
    /// A group to list it under (`Brackets`, `Motors` ...).
    group: Option<String>,
    /// Where the supplier data comes from (a price list, a data sheet ...).
    source: Option<String>,
    /// The currency of `Cost` (`EUR`, `NOK` ...).
    currency: Option<String>,
    /// The parameters of the part that are the table's columns. Left out: the columns of the
    /// part's family table when it has one, else every parameter written as a plain number.
    columns: Option<Vec<String>>,
    /// The name of the first row, the part as it is now (when the part has no family table).
    /// `Default` when left out.
    variant: Option<String>,
    /// Replace an entry of the same name.
    #[serde(default)]
    overwrite: bool,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn create(s: &mut Session, i: CreateInput) -> CommandResult {
    own::check_name("entry", &i.name).map_err(invalid)?;
    let (_, entry) = s.entry(i.doc.as_deref())?;
    if entry.doc.kind != DocKind::Part {
        return Err(err(
            "not_a_part",
            "Only a part can be put in the catalogue; make the active document a part.",
        ));
    }
    let mut part = entry.doc.clone();
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let t = part.parameters();
    let family = sf_part::commands::family::Family::of(&part.model);
    // (an entry's rows are sizes: made from such a table without a word, they would be other parts)
    if let Some(what) = family.as_ref().and_then(|f| f.more_than_sizes())
        && i.columns.is_none()
    {
        return Err(err(
            "not_only_sizes",
            format!("The variants of this part differ in {what} too, and the catalogue keeps sizes only."),
        )
        .with_hint("Give `columns` (parameters) to make an entry of the part as it is now, or place the part's own file as a variant with assembly.set_variant."));
    }
    let columns: Vec<String> = match (&i.columns, &family) {
        (Some(c), _) => c.clone(),
        (None, Some(f)) => f.columns.clone(),
        (None, None) => t
            .iter()
            .filter(|p| p.expression.trim().parse::<f64>().is_ok())
            .map(|p| p.name.clone())
            .collect(),
    };
    for c in &columns {
        if !t.contains(c) {
            return Err(err(
                "unknown_parameter",
                format!("The part has no parameter `{c}`."),
            )
            .with_hint(format!("Its parameters are: {}.", t.names().join(", "))));
        }
    }
    let mut e = Entry::new(&i.name);
    e.description = i.description.unwrap_or_default();
    e.group = i.group.unwrap_or_default();
    e.source = i.source.unwrap_or_default();
    e.currency = i.currency.unwrap_or_default();
    e.set_columns(&columns).map_err(invalid)?;
    let blank = BTreeMap::new();
    match family.filter(|_| i.columns.is_none()) {
        Some(f) if !f.rows.is_empty() => {
            for r in &f.rows {
                let values: BTreeMap<String, String> = r.values.iter().cloned().collect();
                e.set_row(&r.name, &values, &blank).map_err(invalid)?;
            }
        }
        _ => {
            let name = i.variant.as_deref().unwrap_or("Default");
            let values: BTreeMap<String, String> = columns
                .iter()
                .filter_map(|c| t.get(c).map(|p| (c.clone(), p.expression.clone())))
                .collect();
            e.set_row(name, &values, &blank).map_err(invalid)?;
        }
    }
    let dir = folder.join(e.slug());
    if dir.join(own::ENTRY_FILE).exists() && !i.overwrite {
        return Err(err(
            "name_taken",
            format!("The catalogue has an entry `{}` already.", i.name),
        )
        .with_hint("Give another name, or overwrite: true to replace it."));
    }
    part.model.remove(sf_part::commands::family::FAMILY);
    std::fs::create_dir_all(&dir)
        .map_err(|x| err("save_failed", format!("{}: {x}", dir.display())))?;
    sf_io::sforge::write(&dir.join(&e.part), &part).map_err(|x| {
        err(
            "save_failed",
            format!("{} could not be written: {x}", dir.display()),
        )
    })?;
    save(&dir, &e)?;
    Ok(Output::new(entry_json(&dir, &e, true)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditInput {
    /// The entry, by name.
    entry: String,
    /// A new name for the entry.
    rename: Option<String>,
    description: Option<String>,
    group: Option<String>,
    source: Option<String>,
    currency: Option<String>,
    /// The parameter columns, all of them in order (cells of those left out are dropped).
    columns: Option<Vec<String>>,
    /// The property columns, all of them in order (values of those left out are dropped).
    properties: Option<Vec<String>>,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn edit(s: &mut Session, i: EditInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let (dir, mut e) = find(&folder, &i.entry)?;
    if let Some(c) = &i.columns {
        let t = read_part(&dir, &e)?.parameters();
        if let Some(bad) = c.iter().find(|c| !t.contains(c)) {
            return Err(err(
                "unknown_parameter",
                format!("The part of `{}` has no parameter `{bad}`.", e.name),
            )
            .with_hint(format!("Its parameters are: {}.", t.names().join(", "))));
        }
        e.set_columns(c).map_err(invalid)?;
    }
    if let Some(p) = &i.properties {
        e.set_property_columns(p).map_err(invalid)?;
    }
    for (field, v) in [
        (&mut e.description, i.description),
        (&mut e.group, i.group),
        (&mut e.source, i.source),
        (&mut e.currency, i.currency),
    ] {
        if let Some(v) = v {
            *field = v.trim().to_owned();
        }
    }
    let mut dir = dir;
    if let Some(n) = i.rename.as_deref().filter(|n| *n != e.name) {
        own::check_name("entry", n).map_err(invalid)?;
        let to = folder.join(own::slug(n));
        if to != dir && to.exists() {
            return Err(err(
                "name_taken",
                format!("The catalogue has an entry `{n}` already."),
            ));
        }
        if to != dir {
            std::fs::rename(&dir, &to)
                .map_err(|x| err("save_failed", format!("{}: {x}", dir.display())))?;
            dir = to;
        }
        e.name = n.to_owned();
    }
    save(&dir, &e)?;
    Ok(Output::new(entry_json(&dir, &e, true)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetRowInput {
    /// The entry, by name.
    entry: String,
    /// The variant: changed when it is there, added when not.
    variant: String,
    /// Cells by column: a number or an expression; an empty text leaves the parameter as the
    /// part has it.
    #[serde(default)]
    values: BTreeMap<String, Value>,
    /// Property values by name (`Vendor`, `ArticleNumber`, `Cost`, `Mass` or any other); a new
    /// name becomes a property column of the entry; an empty text clears one.
    #[serde(default)]
    properties: BTreeMap<String, Value>,
    /// A new name for the variant.
    rename: Option<String>,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

fn set_row(s: &mut Session, i: SetRowInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let (dir, mut e) = find(&folder, &i.entry)?;
    let values = i
        .values
        .iter()
        .map(|(k, v)| (k.clone(), text_of(v)))
        .collect();
    let props = i
        .properties
        .iter()
        .map(|(k, v)| (k.clone(), text_of(v)))
        .collect();
    e.set_row(&i.variant, &values, &props).map_err(invalid)?;
    let mut name = i.variant.clone();
    if let Some(n) = &i.rename {
        e.rename_row(&i.variant, n).map_err(invalid)?;
        name.clone_from(n);
    }
    check_row(&dir, &e, &name)?;
    save(&dir, &e)?;
    Ok(Output::new(entry_json(&dir, &e, false)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RowInput {
    entry: String,
    variant: String,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn delete_row(s: &mut Session, i: RowInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let (dir, mut e) = find(&folder, &i.entry)?;
    e.delete_row(&i.variant)
        .map_err(|m| err("unknown_variant", m))?;
    save(&dir, &e)?;
    Ok(Output::new(entry_json(&dir, &e, false)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EntryInput {
    entry: String,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn delete(s: &mut Session, i: EntryInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let (dir, e) = find(&folder, &i.entry)?;
    for f in [own::ENTRY_FILE, e.part.as_str()] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    // only the folder the entry made; anything else a person put there stays
    let _ = std::fs::remove_dir(&dir);
    Ok(Output::new(json!({"deleted": e.name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InsertInput {
    /// The assembly. The active document when left out.
    doc: Option<String>,
    entry: String,
    variant: String,
    /// Where to put the part's origin, in millimetres.
    position: Option<[f64; 3]>,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

/// Where a variant is written: `catalogue-parts/<entry> <variant>.sforge` next to the assembly.
pub fn placed_path(base: &Path, entry: &str, variant: &str) -> PathBuf {
    base.join(PLACED_FOLDER)
        .join(format!("{entry} {variant}.{}", sf_io::sforge::EXTENSION))
}

fn insert(s: &mut Session, i: InsertInput) -> CommandResult {
    let asm = assembly_id(s, i.doc.as_deref())?;
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), false)?;
    let (dir, e) = find(&folder, &i.entry)?;
    let row = e.row(&i.variant).ok_or_else(|| {
        err(
            "unknown_variant",
            format!("`{}` has no variant `{}`.", e.name, i.variant),
        )
        .with_hint(format!(
            "Its variants are: {}.",
            e.rows
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    let doc = variant_document(&dir, &e, row)?;
    let base = base_dir(s, &asm)?;
    let path = placed_path(&base, &e.name, &row.name);
    if path.exists() {
        let ours = sf_io::sforge::read(&path, None)
            .ok()
            .is_some_and(|d| d.model.get(SOURCE_KEY) == doc.model.get(SOURCE_KEY));
        if !ours {
            return Err(err(
                "name_taken",
                format!(
                    "{} is there already and was not made from this variant, so it is not written over.",
                    path.display()
                ),
            )
            .with_hint("Move or rename that file, then try again."));
        }
    }
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)
            .map_err(|x| err("save_failed", format!("{}: {x}", p.display())))?;
    }
    sf_io::sforge::write(&path, &doc).map_err(|x| {
        err(
            "save_failed",
            format!("{} could not be written: {x}", path.display()),
        )
    })?;
    let Some(reg) = s.registry() else {
        return Err(err(
            "no_registry",
            "Placing a variant uses assembly.place, and this session has no command registry attached.",
        ));
    };
    let mut args = json!({"doc": asm, "path": path.display().to_string()});
    if let Some(p) = i.position {
        args["position"] = json!(p);
    }
    let mut out = reg.run(s, "assembly.place", args)?;
    out.value["path"] = json!(path.display().to_string());
    out.value["entry"] = json!(e.name);
    out.value["variant"] = json!(row.name);
    out.value["properties"] = json!(row.properties);
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    entry: String,
    /// The CSV file to write, relative to the project folder or absolute.
    path: String,
    /// `,` (the default), `;` or `tab`.
    separator: Option<String>,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn separator(v: Option<&str>) -> Result<char, CommandError> {
    match v {
        None | Some(",") => Ok(','),
        Some(";") => Ok(';'),
        Some("tab" | "\t") => Ok('\t'),
        Some(o) => Err(invalid(format!(
            "`{o}` is not a separator: use `,`, `;` or `tab`."
        ))),
    }
}

fn export_csv(s: &mut Session, i: ExportInput) -> CommandResult {
    let sep = separator(i.separator.as_deref())?;
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), false)?;
    let (_, e) = find(&folder, &i.entry)?;
    let path = s.resolve_path(&i.path, true)?;
    let text = own::to_csv(&e, sep);
    std::fs::write(&path, &text).map_err(|x| {
        err(
            "save_failed",
            format!("{} could not be written: {x}", path.display()),
        )
    })?;
    Ok(Output::new(json!({
        "path": path.display().to_string(),
        "rows": e.rows.len(),
        "header": own::csv_header(&e),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportInput {
    entry: String,
    /// The CSV file to read (comma, semicolon or tab separated; the first line is the header,
    /// starting with `Variant`).
    path: String,
    /// Make the file's rows the entry's rows. Left out: rows of the same name are changed and the
    /// others added.
    #[serde(default)]
    replace: bool,
    /// `project` or `user` (see catalog.own_list).
    scope: Option<String>,
    /// A catalogue folder of its own, instead of `scope`.
    folder: Option<String>,
}

fn import_csv(s: &mut Session, i: ImportInput) -> CommandResult {
    let folder = folder_of(s, i.scope.as_deref(), i.folder.as_deref(), true)?;
    let (dir, mut e) = find(&folder, &i.entry)?;
    let path = s.resolve_path(&i.path, false)?;
    let text = std::fs::read_to_string(&path).map_err(|x| {
        err(
            "file_not_found",
            format!("{} could not be read: {x}", path.display()),
        )
    })?;
    let table = own::parse_csv(&text).map_err(|m| invalid(format!("{}: {m}", path.display())))?;
    let params = read_part(&dir, &e)?.parameters().names();
    let report = own::apply_csv(&mut e, &table, &params, i.replace)
        .map_err(|m| invalid(format!("{}: {m}", path.display())))?;
    for r in &e.rows {
        check_row(&dir, &e, &r.name)?;
    }
    save(&dir, &e)?;
    let mut v = entry_json(&dir, &e, false);
    v["added"] = json!(report.added);
    v["changed"] = json!(report.changed);
    v["new_columns"] = json!(report.new_columns);
    v["new_properties"] = json!(report.new_properties);
    Ok(Output::new(v))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "catalog.own_list", CommandKind::Read,
        "List the entries of the user's own catalogue (`scope`: `project`, the project's `catalogue` folder, or `user`, the person's own in the settings folder; the project's when one is open): for each its name, group, description, source, currency, parameter `columns`, property columns (`properties`: supplier data such as Vendor, ArticleNumber, Cost, Mass), the `rows` (variants, each with its cells and property values) and the part's `parameters`.",
        list);
    r.add(MODULE, "catalog.own_create", CommandKind::Session,
        "Put the open part in the user's own catalogue as a new entry: a copy of the part and a table whose columns are some of its parameters (`columns`; left out: the columns of its family table, or every parameter written as a plain number) and whose rows are variants (the family table's rows, or one row `variant` with the values it has now). The entry starts with the supplier property columns Vendor, ArticleNumber, Cost (in `currency`) and Mass (kg). Fill rows with catalog.own_set_row or catalog.own_import_csv.",
        create);
    r.mark_writes_files("catalog.own_create");
    r.add(MODULE, "catalog.own_edit", CommandKind::Session,
        "Change an entry of the own catalogue: its name (`rename`), description, group, source, currency, the parameter `columns` or the property columns (`properties`), each given in full and in order; cells and values of columns left out are dropped.",
        edit);
    r.mark_writes_files("catalog.own_edit");
    r.add(MODULE, "catalog.own_set_row", CommandKind::Session,
        "Add a variant to an entry of the own catalogue, or change one: its cells (`values`, by column, numbers or expressions over the part's parameters) and its supplier data (`properties`: Vendor, ArticleNumber, Cost, Mass or any property name; a new name becomes a column). The variant is checked against the part (every parameter must work out). Example: {\"entry\": \"Angle bracket\", \"variant\": \"AB-60\", \"values\": {\"w\": 60}, \"properties\": {\"ArticleNumber\": \"123-60\", \"Cost\": 3.1}}",
        set_row);
    r.mark_writes_files("catalog.own_set_row");
    r.add(
        MODULE,
        "catalog.own_delete_row",
        CommandKind::Session,
        "Take a variant out of an entry of the own catalogue.",
        delete_row,
    );
    r.mark_writes_files("catalog.own_delete_row");
    r.add(MODULE, "catalog.own_delete", CommandKind::Session,
        "Delete an entry of the own catalogue (its table and its copy of the part). Parts already placed from it stay as they are.",
        delete);
    r.mark_writes_files("catalog.own_delete");
    r.add(MODULE, "catalog.own_insert", CommandKind::Write,
        "Place a variant of an own-catalogue entry in an assembly: the entry's part with the variant's cells in its parameters and its supplier data in its document properties (a Title naming the variant unless the row gives one) is written to `catalogue-parts/<entry> <variant>.sforge` next to the assembly (used again when it is there) and placed like assembly.place (`position` in mm).",
        insert);
    r.mark_writes_files("catalog.own_insert");
    r.add(MODULE, "catalog.own_export_csv", CommandKind::Session,
        "Write the table of an own-catalogue entry to a CSV file: `Variant`, the parameter columns, the property columns; `separator` `,` (default), `;` or `tab`.",
        export_csv);
    r.mark_writes_files("catalog.own_export_csv");
    r.add(MODULE, "catalog.own_import_csv", CommandKind::Session,
        "Read rows of an own-catalogue entry from a CSV file (comma, semicolon or tab separated, the first line a header starting with `Variant`). A header that is a parameter of the part is a cell column, any other a property. Rows of the same name are changed and new ones added, or with `replace` the file's rows become the entry's rows. Nothing changes when a line is wrong (the answer names the line).",
        import_csv);
    r.mark_writes_files("catalog.own_import_csv");
}

//! The document properties of a part or assembly: set, get, list, remove and resolve, with
//! types, units and expressions (see `sf_core::properties`).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::properties::{Measures, Properties, Property, PropertyType};
use sf_core::session::Session;

use crate::Rebuilt;

use super::{MODULE, part_id};

/// What the part measures (mass from its volume and density, volume, area), or nothing for an
/// assembly or a part that does not build.
pub(crate) fn measures(s: &mut Session, doc: &str) -> Measures {
    let Ok((_, entry)) = s.entry(Some(doc)) else {
        return Measures::default();
    };
    if entry.doc.kind != DocKind::Part {
        return Measures::default();
    }
    match crate::commands::rebuilt(s, Some(doc)) {
        Ok((_, r)) => measures_of(s, doc, &r),
        Err(_) => Measures::default(),
    }
}

/// What a build of the part measures, with the part's density.
fn measures_of(s: &Session, doc: &str, r: &Rebuilt) -> Measures {
    let density = s
        .entry(Some(doc))
        .ok()
        .and_then(|(_, e)| e.doc.model.get("density").and_then(Value::as_f64));
    let mut volume = 0.0;
    let mut area = 0.0;
    let mut any = false;
    for b in r.bodies.iter().filter(|b| b.valid()) {
        if let Ok(p) = b.shape.properties() {
            volume += p.volume;
            area += p.area;
            any = true;
        }
    }
    if !any {
        return Measures::default();
    }
    Measures {
        // mm³ x g/cm³: 1 cm³ is 1000 mm³ and 1 kg is 1000 g
        mass_kg: density.map(|d| volume / 1000.0 * d / 1000.0),
        volume_mm3: Some(volume),
        area_mm2: Some(area),
    }
}

/// The properties of a document with what they can read (parameters, material, measures).
pub(crate) fn properties(s: &mut Session, doc: &str) -> Result<Properties, CommandError> {
    let m = measures(s, doc);
    let (_, entry) = s.entry(Some(doc))?;
    Ok(Properties::of_document(&entry.doc).with_measures(m))
}

/// Write the shown text of computed properties again (after a parameter changed), so readers of
/// the stored text (the parts list, older files) see the new value. Does nothing for a document
/// without computed properties, and changes the model only when a text changed. `built`: the
/// part as just rebuilt (inside a command that changed it the cached build is out of date).
pub(crate) fn refresh(s: &mut Session, doc: &str, built: Option<&Rebuilt>) {
    let computed = s.entry(Some(doc)).is_ok_and(|(_, e)| {
        e.doc
            .model
            .get(sf_core::properties::DEFS_KEY)
            .and_then(Value::as_object)
            .is_some_and(|d| d.values().any(|v| v.get("expression").is_some()))
    });
    if !computed {
        return;
    }
    let m = built.map_or_else(Measures::default, |r| measures_of(s, doc, r));
    let Ok((_, e)) = s.entry(Some(doc)) else {
        return;
    };
    let p = Properties::of_document(&e.doc).with_measures(m);
    let mut model = e.doc.model.clone();
    p.write_to(&mut model);
    if model != e.doc.model
        && let Ok(d) = s.document_mut(Some(doc))
    {
        d.model = model;
    }
}

fn rows(p: &Properties) -> Value {
    Value::Array(
        p.iter()
            .filter_map(|q| p.get(&q.name))
            .map(|v| v.to_json())
            .collect(),
    )
}

fn answer(doc: &str, p: &Properties) -> Output {
    let all: Vec<Value> = p.resolve_all().iter().map(|v| v.to_json()).collect();
    Output::new(json!({"doc": doc, "properties": rows(p), "all": all}))
}

fn invalid(e: impl ToString) -> CommandError {
    CommandError::new("invalid_input", e.to_string())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PropertySetInput {
    pub doc: Option<String>,
    /// The property's name: letters, digits and underscores, starting with a letter, at most 40
    /// characters. Standard ones: Title, PartNumber, Description, Revision, Author, Designer,
    /// Project, Vendor, Material, Mass (kg), Cost.
    pub key: String,
    /// What it is: a text, a number (in `unit`; `500 g` for a kg property is converted), a date
    /// `YYYY-MM-DD`, or yes/no. Leave out (or empty) when `expression` gives it.
    #[serde(default)]
    pub value: String,
    /// `text`, `number`, `date` or `yes_no`. Left out: what the property already is (text for a
    /// new one; Mass and Cost are numbers).
    #[serde(default)]
    pub r#type: Option<String>,
    /// The unit of a number: mm, cm, m, in, ft, g, kg, t, lb, mm², cm², m², in², mm³, cm³, m³,
    /// in³, l, or any label such as EUR. Left out: what it was.
    #[serde(default)]
    pub unit: Option<String>,
    /// Work the value out instead: for a number or yes/no an expression over parameters, number
    /// properties and Mass (kg), Volume (mm³), Area (mm²); for a text a template like
    /// `{PartNumber}-{Revision}`. An empty text removes the expression.
    #[serde(default)]
    pub expression: Option<String>,
}

pub(super) fn property_set(s: &mut Session, i: PropertySetInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut p = properties(s, &doc)?;
    let old = p.property(&i.key).cloned();
    let std = sf_core::properties::standard(&i.key);
    let kind = match &i.r#type {
        Some(t) => PropertyType::parse(t).ok_or_else(|| {
            invalid(format!(
                "`{t}` is not a property type: text, number, date or yes_no."
            ))
        })?,
        None => old
            .as_ref()
            .map(|o| o.kind)
            .or(std.map(|s| s.kind))
            .unwrap_or(PropertyType::Text),
    };
    let unit = match &i.unit {
        Some(u) => u.clone(),
        None if kind == PropertyType::Number => old
            .as_ref()
            .filter(|o| o.kind == PropertyType::Number)
            .map(|o| o.unit.clone())
            .or(std.map(|s| s.unit.to_owned()))
            .unwrap_or_default(),
        None => String::new(),
    };
    let expression = match &i.expression {
        Some(e) => e.clone(),
        // a typed value replaces an expression
        None if !i.value.is_empty() => String::new(),
        None => old.map(|o| o.expression).unwrap_or_default(),
    };
    let mut q = Property::new(&i.key, kind, &i.value).with_expression(&expression);
    q.unit = unit;
    p.set(q).map_err(invalid)?;
    p.write_to(&mut s.document_mut(Some(&doc))?.model);
    let mut out = answer(&doc, &p);
    if let Some(v) = p.get(&i.key)
        && !v.error.is_empty()
    {
        out = out.with_warning(format!("`{}`: {}", i.key, v.error));
    }
    Ok(out)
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
            r#type: Some("text".into()),
            unit: None,
            expression: Some(String::new()),
        },
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn property_list(s: &mut Session, i: DocInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let p = properties(s, &doc)?;
    Ok(answer(&doc, &p))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeyInput {
    doc: Option<String>,
    key: String,
}

fn property_get(s: &mut Session, i: KeyInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let p = properties(s, &doc)?;
    match p.get(&i.key) {
        Some(v) => Ok(Output::new(json!({"doc": doc, "property": v.to_json()}))),
        None => Err(unknown(&p, &i.key)),
    }
}

fn unknown(p: &Properties, key: &str) -> CommandError {
    CommandError::new("unknown_property", format!("There is no property `{key}`."))
        .with_hint(format!("The properties are: {}.", p.names().join(", ")))
}

fn property_remove(s: &mut Session, i: KeyInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let mut p = properties(s, &doc)?;
    if p.remove(&i.key).is_none() {
        return Err(unknown(&p, &i.key));
    }
    p.write_to(&mut s.document_mut(Some(&doc))?.model);
    Ok(answer(&doc, &p))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ResolveInput {
    doc: Option<String>,
    /// A template (`{PartNumber} rev {Revision}`) or a number expression (`Mass * 1000`).
    expression: String,
}

fn property_resolve(s: &mut Session, i: ResolveInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let p = properties(s, &doc)?;
    let text = p.resolve(&i.expression).map_err(invalid)?;
    Ok(Output::new(json!({"doc": doc, "text": text})))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "part.property_set", CommandKind::Write,
        "Set a document property of a part or assembly: a standard one (Title, PartNumber, Description, Revision, Author, Designer, Project, Vendor, Material, Mass, Cost) or your own, with a type (text, number, date, yes_no), a unit for numbers and, if wanted, an expression that reads parameters, other properties and the model's Mass, Volume and Area. Drawings show it in the title block as `Model.<key>`, and the parts list (assembly.bom) lists it. Example: {\"key\": \"Cost\", \"type\": \"number\", \"unit\": \"EUR\", \"expression\": \"Mass * 4\"}",
        property_set);
    r.add(MODULE, "part.set_title", CommandKind::Write,
        "Name the part or assembly: sets its Title property, which the document's tab shows until it is saved to a file (the file name is shown after that) and which a drawing's title block reads. Example: {\"title\": \"Cover Plate\"}",
        set_title);
    r.add(
        MODULE,
        "part.property_list",
        CommandKind::Read,
        "List the document properties of a part or assembly: `properties` are the ones it has set (key, type, shown value, number, unit, expression, error), `all` adds the standard ones, with Material and Mass from the model when not set. Example: {}",
        property_list,
    );
    r.add(
        MODULE,
        "part.property_get",
        CommandKind::Read,
        "One document property worked out (a standard one gives its model value when not set). Example: {\"key\": \"Mass\"}",
        property_get,
    );
    r.add(
        MODULE,
        "part.property_remove",
        CommandKind::Write,
        "Remove a document property. Example: {\"key\": \"Supplier\"}",
        property_remove,
    );
    r.add(
        MODULE,
        "part.property_resolve",
        CommandKind::Read,
        "Work out a template or expression over the document's properties and parameters, as a title block field would: {Name} is a property's text, anything else a number. Example: {\"expression\": \"{PartNumber} rev {Revision}\"}",
        property_resolve,
    );
}

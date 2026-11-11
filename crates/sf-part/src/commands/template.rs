//! Feature templates: features of a part, saved with their sketches and parameters under a name
//! in the user's template library, and inserted into any part later.
//!
//! A template is a JSON file (`<name>.sftemplate`) with the name, a description, the
//! **parameters** (the part's parameters the features use, and values lifted out of fields, each
//! with a default and a unit), the **inputs** (where the features are placed: a plane or a flat
//! face the person picks when inserting) and the **features** themselves, numbered from 1 inside
//! the template. Inserting adds the template's parameters to the part under the name of the
//! insertion (`Boss_width`), copies the features with new numbers and names, and writes the
//! name of the insertion (the group) on each. They are ordinary features and parameters after
//! that, so a change of a parameter rebuilds them like anything else.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::params::py_str;
use sf_core::session::Session;

use super::model::{FaceFilter, Pick, capture_face};
use super::state::{
    depends_on, feature_id, feature_name, feature_type, features, features_mut, find, next_id,
    part_id, rebuilt_first, rebuilt_now, settle_refs, unique_name,
};
use super::types::{Expr, FeatureRef};

const MODULE: &str = "feature";
/// File extension of a template, without the dot.
pub const EXTENSION: &str = "sftemplate";
/// A fixed identifier of the file format, so template files open in every version.
const FORMAT: &str = sf_core::names::TEMPLATE_FORMAT;

// ------------------------------------------------------------------------------------ the file

/// A value of the template that the person sets when inserting it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateParam {
    pub name: String,
    /// The default: a number or an expression over the other parameters of the template.
    pub expression: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub description: String,
}

/// A place the person picks when inserting: where a sketch of the template is drawn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateInput {
    pub name: String,
    /// `plane`: a standard plane, a work plane or a flat face of the part.
    #[serde(default = "plane_kind")]
    pub kind: String,
    /// The plane to use when none is picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default)]
    pub description: String,
}

fn plane_kind() -> String {
    "plane".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: Vec<TemplateParam>,
    #[serde(default)]
    pub inputs: Vec<TemplateInput>,
    pub features: Vec<Value>,
}

static FOLDER_OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Use this folder as the library instead of the settings folder (a test, so that it does not
/// touch the templates of a person); `None` goes back to the settings folder.
pub fn set_user_folder(folder: Option<PathBuf>) {
    if let Ok(mut o) = FOLDER_OVERRIDE.lock() {
        *o = folder;
    }
}

/// The folder of the user's templates: `SF_TEMPLATE_DIR`, else `templates` in the settings folder
/// (`SF_CONFIG_DIR`, or `norseparacad` in `XDG_CONFIG_HOME` / `~/.config`).
pub fn user_folder() -> PathBuf {
    if let Ok(o) = FOLDER_OVERRIDE.lock()
        && let Some(p) = o.as_ref()
    {
        return p.clone();
    }
    if let Some(p) = std::env::var_os("SF_TEMPLATE_DIR").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    sf_core::names::config_dir().join("templates")
}

fn folder_of(given: Option<&str>) -> PathBuf {
    given
        .filter(|s| !s.trim().is_empty())
        .map_or_else(user_folder, PathBuf::from)
}

fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "template".to_owned()
    } else {
        s
    }
}

fn bad(code: &str, message: impl Into<String>) -> CommandError {
    CommandError::new(code, message)
}

fn invalid(message: impl Into<String>) -> CommandError {
    bad("invalid_input", message)
}

/// Every template in a folder, by name; files that are not templates are listed apart, with why.
fn load_folder(folder: &Path) -> (Vec<(PathBuf, Template)>, Vec<String>) {
    let mut found = Vec::new();
    let mut skipped = Vec::new();
    let Ok(dir) = std::fs::read_dir(folder) else {
        return (found, skipped);
    };
    let mut paths: Vec<PathBuf> = dir
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
        })
        .collect();
    paths.sort();
    for p in paths {
        match read_file(&p) {
            Ok(t) => found.push((p, t)),
            Err(why) => skipped.push(format!("{}: {why}", p.display())),
        }
    }
    found.sort_by_key(|(_, t)| t.name.to_lowercase());
    (found, skipped)
}

fn read_file(path: &Path) -> Result<Template, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let t: Template = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if t.format != FORMAT {
        return Err(format!("not a template file (format `{}`)", t.format));
    }
    if t.version > 1 {
        return Err(format!(
            "made by a newer version (template version {})",
            t.version
        ));
    }
    Ok(t)
}

fn find_template(folder: &Path, name: &str) -> Result<(PathBuf, Template), CommandError> {
    let (all, _) = load_folder(folder);
    let wanted = name.trim().to_lowercase();
    if let Some(hit) = all
        .iter()
        .find(|(p, t)| {
            t.name.to_lowercase() == wanted
                || p.file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == wanted)
        })
        .cloned()
    {
        return Ok(hit);
    }
    let names: Vec<&str> = all.iter().map(|(_, t)| t.name.as_str()).collect();
    Err(bad(
        "unknown_template",
        format!("There is no template `{name}`."),
    )
    .with_hint(if names.is_empty() {
        format!("The library {} has no templates.", folder.display())
    } else {
        format!("The templates are: {}.", names.join(", "))
    }))
}

fn describe(t: &Template, file: Option<&Path>) -> Value {
    json!({
        "name": t.name,
        "description": t.description,
        "file": file.map(|f| f.display().to_string()),
        "parameters": t.parameters.iter().map(|p| json!({
            "name": p.name, "default": p.expression, "unit": p.unit, "description": p.description,
        })).collect::<Vec<_>>(),
        "inputs": t.inputs.iter().map(|i| json!({
            "name": i.name, "kind": i.kind, "default": i.default, "description": i.description,
        })).collect::<Vec<_>>(),
        "features": t.features.iter().map(|f| json!({
            "name": feature_name(f), "type": feature_type(f),
        })).collect::<Vec<_>>(),
    })
}

// ------------------------------------------------------------------------- words in expressions

/// Fields whose text is a word of the program and not an expression: never read for parameters.
const PLAIN: &[&str] = &[
    "name",
    "type",
    "plane",
    "body_name",
    "operation",
    "mode",
    "kind",
    "extent",
    "direction",
    "axis",
    "text",
    "path",
    "source",
    "language",
    "file",
    "label",
    "title",
    "description",
    "about",
    "orientation",
    "reference",
    "placement",
    "scope",
    "keep",
    "neutral",
    "handedness",
    "pull_direction",
    "base",
    "group",
    "template",
    "template_input",
    "font",
    "style",
    "id",
];

/// Parts of a feature that are not read for words at all: found-again references and projections.
fn opaque(key: &str) -> bool {
    key == "refs" || key == "projections" || key == "cache" || key.ends_with("_ref")
}

fn is_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The names in an expression, as written, with where each begins and ends.
fn words(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        if is_start(c) {
            let mut j = i;
            while j < chars.len() && is_word(chars[j].1) {
                j += 1;
            }
            let end = chars.get(j).map_or(text.len(), |x| x.0);
            out.push((at, end));
            i = j;
        } else if c.is_ascii_digit() || c == '.' {
            // a number, with its exponent: 1e5 is one thing, not a number and a name
            let mut j = i;
            while j < chars.len() && (is_word(chars[j].1) || chars[j].1 == '.') {
                j += 1;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// The text with each name in `map` replaced.
fn replace_words(text: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (a, b) in words(text) {
        if let Some(new) = map.get(&text[a..b]) {
            out.push_str(&text[last..a]);
            out.push_str(new);
            last = b;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Call `f` with every string of a feature that may hold an expression.
fn each_expression(v: &Value, key: &str, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => {
            if !PLAIN.contains(&key) {
                f(s);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| each_expression(x, key, f)),
        Value::Object(m) => {
            for (k, x) in m {
                if !opaque(k) {
                    each_expression(x, k, f);
                }
            }
        }
        _ => {}
    }
}

/// Replace the names of parameters in the expressions of a feature, and the names of work
/// geometry (planes, axes, points) wherever a field says exactly that name.
fn rewrite(
    v: &mut Value,
    key: &str,
    top: bool,
    params: &HashMap<String, String>,
    names: &HashMap<String, String>,
) {
    match v {
        Value::String(s) => {
            if !(top && key == "name")
                && let Some(new) = names.get(s.as_str())
            {
                *s = new.clone();
            } else if !PLAIN.contains(&key) {
                *s = replace_words(s, params);
            }
        }
        Value::Array(a) => a
            .iter_mut()
            .for_each(|x| rewrite(x, key, false, params, names)),
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if !opaque(k) {
                    rewrite(x, k, false, params, names);
                }
            }
        }
        _ => {}
    }
}

/// The fields that hold the number of another feature, and what they hold.
fn renumber(f: &mut Map<String, Value>, ids: &HashMap<i64, i64>) {
    let map = |v: &Value| v.as_i64().map(|n| ids.get(&n).copied().unwrap_or(n));
    for key in ["sketch_id", "path_id", "points_id"] {
        if let Some(n) = f.get(key).and_then(map) {
            f.insert(key.to_owned(), json!(n));
        }
    }
    for key in ["sections", "parents"] {
        if let Some(Value::Array(a)) = f.get_mut(key) {
            for x in a.iter_mut() {
                if let Some(n) = map(x) {
                    *x = json!(n);
                }
            }
        }
    }
    if let Some(Value::Array(a)) = f.get_mut("profiles") {
        for p in a.iter_mut() {
            if let Some(first) = p.get_mut(0)
                && let Some(n) = first.as_f64().map(|x| x as i64)
                && let Some(new) = ids.get(&n)
            {
                *first = json!(*new as f64);
            }
        }
    }
}

fn is_work(kind: &str) -> bool {
    matches!(kind, "workplane" | "work_axis" | "work_point" | "ucs")
}

// ------------------------------------------------------------------------------------- save

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The features to save, by id or name, with the sketches they are made from. Their order in
    /// the part is the order in the template.
    features: Vec<FeatureRef>,
    /// The template's name, shown in the list and used for the file.
    name: String,
    #[serde(default)]
    description: String,
    /// Parameters of the part to offer as well. The parameters the features use are always
    /// offered (with the ones those use in turn), so this is for the rest.
    #[serde(default)]
    parameters: Vec<String>,
    /// Values typed into fields that become parameters: `"Extrude1.distance=depth"` (feature,
    /// field and the name of the new parameter, whose default is what the field holds), or
    /// `{"feature": "Extrude1", "field": "distance", "name": "depth", "unit": "mm"}`.
    #[serde(default)]
    lift: Vec<Value>,
    /// Where each sketch is placed when the template is inserted: a name for the place of each
    /// sketch (`{"Sketch1": "Base"}`). Sketches given the same name share one place. A sketch
    /// left out is named after itself. A sketch on a work plane that is in the template needs none.
    #[serde(default)]
    inputs: BTreeMap<String, String>,
    /// The folder to save in. The user's template library when left out.
    folder: Option<String>,
    /// Replace a template of the same name.
    #[serde(default)]
    overwrite: bool,
}

struct Lift {
    feature: FeatureRef,
    field: String,
    name: String,
    unit: String,
}

fn parse_lift(v: &Value) -> Result<Lift, CommandError> {
    let usage = || {
        invalid(format!(
            "`lift` entry {v} is not of the form \"Feature.field=name\"."
        ))
        .with_hint("Or an object {\"feature\": ..., \"field\": ..., \"name\": ...}.")
    };
    let as_ref = |s: &str| -> FeatureRef {
        s.parse::<i64>()
            .map_or_else(|_| FeatureRef::Name(s.to_owned()), FeatureRef::Id)
    };
    match v {
        Value::String(s) => {
            let (left, name) = s.split_once('=').ok_or_else(usage)?;
            let (feature, field) = left.rsplit_once('.').ok_or_else(usage)?;
            Ok(Lift {
                feature: as_ref(feature.trim()),
                field: field.trim().to_owned(),
                name: name.trim().to_owned(),
                unit: "mm".to_owned(),
            })
        }
        Value::Object(m) => {
            let text = |k: &str| m.get(k).and_then(Value::as_str).map(str::to_owned);
            let feature = match m.get("feature") {
                Some(Value::Number(n)) => FeatureRef::Id(n.as_i64().ok_or_else(usage)?),
                Some(Value::String(s)) => as_ref(s),
                _ => return Err(usage()),
            };
            Ok(Lift {
                feature,
                field: text("field").ok_or_else(usage)?,
                name: text("name").ok_or_else(usage)?,
                unit: text("unit").unwrap_or_else(|| "mm".to_owned()),
            })
        }
        _ => Err(usage()),
    }
}

fn check_name(what: &str, name: &str) -> Result<(), CommandError> {
    if sf_core::params::is_identifier(name) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{what} `{name}` must be letters, digits and underscores, not starting with a digit."
        )))
    }
}

fn save(session: &mut Session, i: SaveInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if i.name.trim().is_empty() {
        return Err(invalid("A template needs a name."));
    }
    if i.features.is_empty() {
        return Err(invalid("Choose at least one feature to save."));
    }
    let (list, table): (Vec<Value>, sf_core::params::ParameterTable) = {
        let (_, e) = session.entry(Some(&doc))?;
        (features(&e.doc.model).to_vec(), e.doc.parameters())
    };
    // the chosen features, in the order of the part
    let mut chosen: Vec<usize> = Vec::new();
    for r in &i.features {
        let at = find(&list, r)?;
        if !chosen.contains(&at) {
            chosen.push(at);
        }
    }
    chosen.sort_unstable();
    let ids: Vec<i64> = chosen.iter().map(|&k| feature_id(&list[k])).collect();
    for &k in &chosen {
        for dep in depends_on(&list[k]) {
            if dep != 0 && !ids.contains(&dep) {
                let who = list
                    .iter()
                    .find(|f| feature_id(f) == dep)
                    .map_or_else(|| dep.to_string(), |f| feature_name(f).to_owned());
                return Err(invalid(format!(
                    "`{}` is made from `{who}`, which is not among the chosen features.",
                    feature_name(&list[k])
                ))
                .with_hint("Choose the sketch (or other feature) it is made from too."));
            }
        }
    }
    let local: HashMap<i64, i64> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| (*id, n as i64 + 1))
        .collect();
    let mut feats: Vec<Map<String, Value>> = chosen
        .iter()
        .map(|&k| list[k].as_object().cloned().unwrap_or_default())
        .collect();

    // values lifted out of fields become parameters
    let mut lifted: Vec<TemplateParam> = Vec::new();
    for entry in &i.lift {
        let l = parse_lift(entry)?;
        check_name("The parameter", &l.name)?;
        let at = find(&list, &l.feature)?;
        let Some(pos) = chosen.iter().position(|&k| k == at) else {
            return Err(invalid(format!(
                "`{}` is not among the chosen features.",
                feature_name(&list[at])
            )));
        };
        if table.contains(&l.name) || lifted.iter().any(|p| p.name == l.name) {
            return Err(invalid(format!("`{}` is already a parameter.", l.name)));
        }
        let Some(old) = feats[pos].get(&l.field).cloned() else {
            return Err(invalid(format!(
                "`{}` has no field `{}`.",
                feature_name(&list[at]),
                l.field
            ))
            .with_hint("Use the name of a field as feature.get shows it."));
        };
        if !matches!(old, Value::String(_) | Value::Number(_)) {
            return Err(invalid(format!(
                "The field `{}` of `{}` holds {old}, not a number or an expression.",
                l.field,
                feature_name(&list[at])
            )));
        }
        feats[pos].insert(l.field.clone(), json!(l.name));
        lifted.push(TemplateParam {
            name: l.name,
            expression: py_str(&old),
            unit: l.unit,
            description: format!("{} of {}", l.field, feature_name(&list[at])),
        });
    }

    // the parameters the features use, with those they use
    let mut used: Vec<String> = Vec::new();
    let note = |text: &str, used: &mut Vec<String>| {
        for (a, b) in words(text) {
            let n = &text[a..b];
            if table.contains(n) && !used.iter().any(|u| u == n) {
                used.push(n.to_owned());
            }
        }
    };
    for f in &feats {
        for (k, v) in f {
            if !opaque(k) {
                each_expression(v, k, &mut |t| note(t, &mut used));
            }
        }
    }
    for p in &i.parameters {
        if !table.contains(p) {
            return Err(bad(
                "unknown_parameter",
                format!("There is no parameter `{p}`."),
            ));
        }
        if !used.contains(p) {
            used.push(p.clone());
        }
    }
    let mut k = 0;
    while k < used.len() {
        if let Some(p) = table.get(&used[k]) {
            let expression = p.expression.clone();
            note(&expression, &mut used);
        }
        k += 1;
    }
    let mut parameters: Vec<TemplateParam> = table
        .iter()
        .filter(|p| used.contains(&p.name))
        .map(|p| TemplateParam {
            name: p.name.clone(),
            expression: p.expression.clone(),
            unit: p.unit.clone(),
            description: p.comment.clone(),
        })
        .collect();
    parameters.extend(lifted);

    // a name of a parameter that is also a word the features use would be mistaken for it
    let mut plain: Vec<String> = Vec::new();
    for f in &feats {
        collect_plain(&Value::Object(f.clone()), "", &mut plain);
    }
    for p in &parameters {
        if plain.iter().any(|w| w == &p.name) {
            return Err(invalid(format!(
                "The parameter `{}` has the name of a word the features use (an operation, a plane or a feature name).",
                p.name
            ))
            .with_hint("Rename the parameter before saving the template."));
        }
    }

    // where the sketches go
    let work_here: Vec<String> = chosen
        .iter()
        .filter(|&&k| is_work(feature_type(&list[k])))
        .map(|&k| feature_name(&list[k]).to_owned())
        .collect();
    let mut inputs: Vec<TemplateInput> = Vec::new();
    for (pos, f) in feats.iter_mut().enumerate() {
        let renumbered = local.clone();
        renumber(f, &renumbered);
        f.insert("id".into(), json!(pos as i64 + 1));
        f.remove("suppressed");
        if f.get("type").and_then(Value::as_str) != Some("sketch") {
            continue;
        }
        let plane_name = f
            .get("sketch")
            .and_then(|s| s.pointer("/plane/name"))
            .and_then(Value::as_str)
            .unwrap_or("XY")
            .to_owned();
        let on_face = f.get("face_ref").is_some_and(|v| !v.is_null());
        if !on_face && work_here.contains(&plane_name) {
            continue;
        }
        let own = f
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Sketch")
            .to_owned();
        let input = i.inputs.get(&own).cloned().unwrap_or(own);
        check_input_name(&input)?;
        if !inputs.iter().any(|x| x.name == input) {
            inputs.push(TemplateInput {
                name: input.clone(),
                kind: plane_kind(),
                default: (!on_face).then_some(plane_name),
                description: String::new(),
            });
        }
        f.insert("template_input".into(), json!(input));
        f.remove("face_ref");
        f.remove("reverse_face");
    }
    // the features, without what only this part's session knew
    let features_out: Vec<Value> = feats.into_iter().map(Value::Object).collect();

    let template = Template {
        format: FORMAT.to_owned(),
        version: 1,
        name: i.name.trim().to_owned(),
        description: i.description.trim().to_owned(),
        parameters,
        inputs,
        features: features_out,
    };
    let folder = folder_of(i.folder.as_deref());
    std::fs::create_dir_all(&folder).map_err(|e| {
        bad(
            "cannot_write",
            format!(
                "The template folder {} cannot be made: {e}",
                folder.display()
            ),
        )
    })?;
    let (existing, _) = load_folder(&folder);
    let file = folder.join(format!("{}.{EXTENSION}", slug(&template.name)));
    let clash = existing
        .iter()
        .find(|(p, t)| *p == file || t.name.to_lowercase() == template.name.to_lowercase());
    if let Some((p, _)) = clash
        && !i.overwrite
    {
        return Err(bad(
            "template_exists",
            format!(
                "A template called `{}` already exists ({}).",
                template.name,
                p.display()
            ),
        )
        .with_hint("Choose another name, or give overwrite: true."));
    }
    let target = clash.map_or(file, |(p, _)| p.clone());
    let text = serde_json::to_string_pretty(&template)
        .map_err(|e| bad("internal_error", e.to_string()))?;
    let part = target.with_extension("sftemplate.part");
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, &target))
        .map_err(|e| bad("cannot_write", format!("{}: {e}", target.display())))?;

    let mut out = Output::new(describe(&template, Some(&target)));
    let held: Vec<&str> = template
        .features
        .iter()
        .filter(|f| {
            f.as_object().is_some_and(|m| {
                m.keys()
                    .any(|k| k == "refs" || (k.ends_with("_ref") && k != "face_ref"))
            })
        })
        .filter_map(|f| f.get("name").and_then(Value::as_str))
        .collect();
    if !held.is_empty() {
        out = out.with_warning(format!(
            "{} point at faces or edges: they are found again by what they are like when the template is inserted, which may pick another face.",
            held.join(", ")
        ));
    }
    Ok(out)
}

fn check_input_name(name: &str) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        Err(invalid("The name of an input cannot be empty."))
    } else {
        Ok(())
    }
}

/// The words of the program that stand in fields and names in a feature.
fn collect_plain(v: &Value, key: &str, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            if PLAIN.contains(&key) {
                out.push(s.clone());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_plain(x, key, out)),
        Value::Object(m) => {
            for (k, x) in m {
                if !opaque(k) {
                    collect_plain(x, k, out);
                }
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------------------------ insert

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InsertInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The template's name (see feature.template_list).
    template: Option<String>,
    /// Or the template itself, as feature.template_list shows it with its `features` (a template
    /// that is not in the library).
    definition: Option<Value>,
    /// Values for the template's parameters: `{"width": 30, "depth": "2 * w"}`. A parameter left
    /// out has its default. A value is an expression over the parameters of the part.
    #[serde(default)]
    values: BTreeMap<String, Expr>,
    /// Where each input goes: a plane (`"XY"`, `"XZ"`, `"YZ"` or the name of a work plane), or a
    /// flat face of the part (`{"index": 3}`, `{"near": [x, y, z]}` or `{"where": {...}}`, as in
    /// model.faces). An input with a default plane may be left out.
    #[serde(default)]
    inputs: BTreeMap<String, Value>,
    /// The name of this insertion (the group). The template's name when left out; a number is
    /// added if it is taken. It also begins the names of the parameters: `Boss_width`.
    name: Option<String>,
    /// Where in the list to put the features. At the end when left out.
    index: Option<usize>,
    /// The folder of the library. The user's template library when left out.
    folder: Option<String>,
}

struct Place {
    plane: sf_sketch::Plane,
    reference: Option<Value>,
    flip: bool,
}

fn place(
    before: &crate::Rebuilt,
    input: &TemplateInput,
    given: Option<&Value>,
    upright: bool,
) -> Result<Place, CommandError> {
    let value = match (given, &input.default) {
        (Some(v), _) => v.clone(),
        (None, Some(d)) => json!(d),
        (None, None) => {
            return Err(invalid(format!("The input `{}` needs a plane or a face.", input.name))
                .with_hint(
                    "Give a plane name (XY, XZ, YZ or a work plane) or a face such as {\"near\": [x, y, z]} in `inputs`.",
                ));
        }
    };
    match value {
        Value::String(name) => {
            let Some(base) = before.planes.get(&name) else {
                let names: Vec<&str> = before.planes.keys().map(String::as_str).collect();
                return Err(bad("unknown_plane", format!("There is no plane `{name}`."))
                    .with_hint(format!("The planes are: {}.", names.join(", "))));
            };
            let plane = sf_sketch::Plane::new(base.origin, base.normal, base.xdir, &name)
                .map_err(|e| invalid(e.to_string()))?;
            Ok(Place {
                plane,
                reference: None,
                flip: false,
            })
        }
        other => {
            let pick: Pick<FaceFilter> = serde_json::from_value(other.clone()).map_err(|_| {
                invalid(format!(
                    "The input `{}` is {other}: a plane name or a face was expected.",
                    input.name
                ))
            })?;
            let (reference, face) = capture_face(before, &pick)?;
            let Some(mut plane) = crate::planes::plane_from_face(&face) else {
                return Err(bad(
                    "not_flat",
                    "That face is not flat, so a sketch cannot be drawn on it.",
                )
                .with_hint("Pick a flat face: its type is `plane` in model.faces."));
            };
            let flip = face.is_reversed();
            if flip {
                plane = crate::planes::reversed_plane(&plane);
            }
            if upright {
                plane = crate::planes::upright_plane(&plane);
            }
            Ok(Place {
                plane,
                reference: Some(reference),
                flip,
            })
        }
    }
}

fn insert(session: &mut Session, i: InsertInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let template: Template = match (&i.definition, &i.template) {
        (Some(d), _) => {
            let mut t: Template = serde_json::from_value(d.clone())
                .map_err(|e| invalid(format!("`definition` is not a template: {e}")))?;
            if t.format.is_empty() {
                t.format = FORMAT.to_owned();
            }
            t
        }
        (None, Some(name)) => find_template(&folder_of(i.folder.as_deref()), name)?.1,
        (None, None) => {
            return Err(invalid("Give the `template` to insert, by name."));
        }
    };
    for k in i.values.keys() {
        if !template.parameters.iter().any(|p| &p.name == k) {
            let names: Vec<&str> = template
                .parameters
                .iter()
                .map(|p| p.name.as_str())
                .collect();
            return Err(bad(
                "unknown_parameter",
                format!("The template has no parameter `{k}`."),
            )
            .with_hint(format!("Its parameters are: {}.", names.join(", "))));
        }
    }
    for k in i.inputs.keys() {
        if !template.inputs.iter().any(|p| &p.name == k) {
            let names: Vec<&str> = template.inputs.iter().map(|p| p.name.as_str()).collect();
            return Err(
                bad("unknown_input", format!("The template has no input `{k}`."))
                    .with_hint(format!("Its inputs are: {}.", names.join(", "))),
            );
        }
    }
    let (count, groups, mut table) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let groups: Vec<String> = list
            .iter()
            .filter_map(|f| f.get("group").and_then(Value::as_str).map(str::to_owned))
            .collect();
        (list.len(), groups, e.doc.parameters())
    };
    let index = i.index.unwrap_or(count);
    if index > count {
        return Err(invalid(format!(
            "index {index} is past the end: the part has {count} features."
        )));
    }

    // the name of this insertion, and with it the names of the parameters
    let base = i.name.clone().unwrap_or_else(|| template.name.clone());
    if base.trim().is_empty() {
        return Err(invalid("The name of the insertion cannot be empty."));
    }
    let taken = |name: &str| {
        let prefix = format!("{}_", ident(name));
        groups.iter().any(|g| g == name)
            || template
                .parameters
                .iter()
                .any(|p| table.contains(&format!("{prefix}{}", p.name)))
    };
    let instance = if taken(&base) {
        (2..)
            .map(|n| format!("{base}{n}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| base.clone())
    } else {
        base.clone()
    };
    let prefix = format!("{}_", ident(&instance));
    let rename: HashMap<String, String> = template
        .parameters
        .iter()
        .map(|p| (p.name.clone(), format!("{prefix}{}", p.name)))
        .collect();

    // where the sketches go, against the part as it is at this place
    let before = rebuilt_first(session, Some(&doc), index)?;
    let mut places: HashMap<String, Place> = HashMap::new();
    for input in &template.inputs {
        let upright = template.features.iter().any(|f| {
            f.get("template_input").and_then(Value::as_str) == Some(input.name.as_str())
                && f.get("upright_frame").and_then(Value::as_bool) == Some(true)
        });
        places.insert(
            input.name.clone(),
            place(&before, input, i.inputs.get(&input.name), upright)?,
        );
    }

    // the parameters
    let mut added: Vec<String> = Vec::new();
    for p in &template.parameters {
        let expression = match i.values.get(&p.name) {
            Some(e) => e.0.clone(),
            None => replace_words(&p.expression, &rename),
        };
        let own = format!("{prefix}{}", p.name);
        table
            .add(
                &own,
                &expression,
                &p.unit,
                &format!("{} ({})", p.description, template.name),
            )
            .map_err(|e| invalid(e.0))?;
        added.push(own);
    }
    for name in &added {
        if let Some(p) = table.get(name)
            && !p.error.is_empty()
        {
            return Err(invalid(format!("`{}`: {}", p.name, p.error)).with_hint(
                "A value is a number or an expression over the parameters of the part.",
            ));
        }
    }
    session.document_mut(Some(&doc))?.set_parameters(&table);

    // the features
    let model = &mut session.document_mut(Some(&doc))?.model;
    let mut ids: HashMap<i64, i64> = HashMap::new();
    for f in &template.features {
        ids.insert(feature_id(f), next_id(model));
    }
    let mut names: HashMap<String, String> = HashMap::new();
    let mut made: Vec<(i64, String, String)> = Vec::new();
    let mut at = index;
    for f in &template.features {
        let old_name = feature_name(f).to_owned();
        let kind = feature_type(f).to_owned();
        let name = unique_name(features(model), &format!("{instance} {old_name}"));
        if is_work(&kind) {
            names.insert(old_name.clone(), name.clone());
        }
        let mut value = f.clone();
        rewrite(&mut value, "", true, &rename, &names);
        let Some(m) = value.as_object_mut() else {
            continue;
        };
        renumber(m, &ids);
        let id = ids[&feature_id(f)];
        m.insert("id".into(), json!(id));
        m.insert("name".into(), json!(name));
        m.insert("suppressed".into(), json!(false));
        m.insert("group".into(), json!(instance));
        m.insert("template".into(), json!(template.name));
        if let Some(input) = m
            .remove("template_input")
            .and_then(|v| v.as_str().map(str::to_owned))
            && let Some(p) = places.get(&input)
        {
            if let Some(Value::Object(sk)) = m.get_mut("sketch") {
                sk.insert(
                    "plane".into(),
                    json!({
                        "origin": p.plane.origin, "normal": p.plane.normal,
                        "xdir": p.plane.xdir, "name": p.plane.name,
                    }),
                );
            }
            if let Some(r) = &p.reference {
                m.insert("face_ref".into(), r.clone());
                if p.flip {
                    m.insert("reverse_face".into(), json!(true));
                }
            }
        }
        features_mut(model).insert(at, value);
        at += 1;
        made.push((id, name, kind));
    }

    let built = rebuilt_now(session, &doc)?;
    settle_refs(session, &doc, &built)?;
    let mut rows = Vec::new();
    let mut out_warnings = Vec::new();
    for (id, name, kind) in &made {
        let error = built
            .errors
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, m)| m.clone());
        if let Some(e) = &error {
            out_warnings.push(format!("{name} does not build: {e}"));
        }
        let mut row = json!({"id": id, "name": name, "type": kind, "built": error.is_none()});
        if let Some(e) = error {
            row["error"] = json!(e);
        }
        rows.push(row);
    }
    let table = session.entry(Some(&doc))?.1.doc.parameters();
    let mut table = table;
    table.evaluate_all();
    let parameters: Vec<Value> = added
        .iter()
        .filter_map(|n| table.get(n))
        .map(|p| json!({"name": p.name, "expression": p.expression, "value": p.value, "unit": p.unit}))
        .collect();
    let mut out = Output::new(json!({
        "group": instance,
        "template": template.name,
        "features": rows,
        "parameters": parameters,
        "bodies": super::state::bodies_summary(&built),
    }));
    for w in out_warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

/// A name as part of a parameter name.
fn ident(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

// ------------------------------------------------------------------------------- list, delete

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FolderInput {
    /// The folder of the library. The user's template library when left out.
    folder: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteInput {
    /// The template's name.
    name: String,
    /// The folder of the library. The user's template library when left out.
    folder: Option<String>,
}

fn list(_: &mut Session, i: FolderInput) -> CommandResult {
    let folder = folder_of(i.folder.as_deref());
    let (all, skipped) = load_folder(&folder);
    let mut out = Output::new(json!({
        "folder": folder.display().to_string(),
        "templates": all.iter().map(|(p, t)| describe(t, Some(p))).collect::<Vec<_>>(),
    }));
    for s in skipped {
        out = out.with_warning(format!("Not a usable template: {s}"));
    }
    Ok(out)
}

fn delete(_: &mut Session, i: DeleteInput) -> CommandResult {
    let folder = folder_of(i.folder.as_deref());
    let (path, t) = find_template(&folder, &i.name)?;
    std::fs::remove_file(&path)
        .map_err(|e| bad("cannot_write", format!("{}: {e}", path.display())))?;
    Ok(Output::new(
        json!({"deleted": t.name, "file": path.display().to_string()}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "feature.template_save",
        CommandKind::Session,
        "Save features of the part as a template in the user's template library (a .sftemplate file): the chosen `features` with the sketches they are made from, under a `name`. The parameters the features use become the template's parameters (with their current expressions as defaults); `lift` turns a value typed in a field into one (\"Extrude1.distance=depth\"). Each sketch becomes an input, a place picked when inserting (a plane or a flat face), named by `inputs` or after the sketch; a sketch on a work plane that is in the template needs none. Does not change the part. Example: {\"features\": [\"Sketch1\", \"Extrude1\"], \"name\": \"Boss\", \"lift\": [\"Extrude1.distance=height\"]}",
        save,
    );
    r.add(
        MODULE,
        "feature.template_list",
        CommandKind::Read,
        "List the templates of the user's template library (or of `folder`): name, description, parameters with defaults and units, inputs, and the features each holds.",
        list,
    );
    r.add(
        MODULE,
        "feature.template_insert",
        CommandKind::Write,
        "Insert a template into the part: its parameters are added as `<name>_<parameter>` (set with `values`, else their defaults), its features are added as a group called `name` (the template's name when left out), and each sketch is placed where `inputs` says (a plane name, or a face as {\"near\": [x, y, z]}). The features and parameters are ordinary ones after that: changing a parameter rebuilds them. Insert it twice with different values for two copies. Example: {\"template\": \"Boss\", \"values\": {\"width\": 30}, \"inputs\": {\"Sketch1\": \"XZ\"}}",
        insert,
    );
    r.add(
        MODULE,
        "feature.template_delete",
        CommandKind::Session,
        "Delete a template from the library (its file). Parts that used it keep their features.",
        delete,
    );
    r.mark_destructive("feature.template_delete");
    r.mark_writes_files("feature.template_save");
    r.mark_writes_files("feature.template_delete");
}

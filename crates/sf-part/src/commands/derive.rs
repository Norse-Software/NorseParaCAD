//! `part.derive` and `part.derive_refresh`: a part derived from another part file. The derived
//! feature keeps the path of the source and what it read of it, and follows the file.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::FeatureFields;
use super::state::{
    base_dir, build_report, feature_id, feature_name, feature_type, features, features_mut, find,
    next_id, part_id, rebuilt_now, settle_refs, unique_name,
};
use super::types::{Expr, FeatureRef};
use crate::features::derived;

const MODULE: &str = "part";

/// The plane a derived part is mirrored across (through the origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub enum DeriveMirror {
    /// Not mirrored.
    #[default]
    #[serde(rename = "none")]
    None,
    /// Across the XY plane (Z changes sign).
    #[serde(rename = "XY")]
    Xy,
    /// Across the XZ plane (Y changes sign).
    #[serde(rename = "XZ")]
    Xz,
    /// Across the YZ plane (X changes sign).
    #[serde(rename = "YZ")]
    Yz,
}

impl DeriveMirror {
    fn word(self) -> &'static str {
        match self {
            DeriveMirror::None => "none",
            DeriveMirror::Xy => "XY",
            DeriveMirror::Xz => "XZ",
            DeriveMirror::Yz => "YZ",
        }
    }
}

/// The fields of a derived feature, as the part file keeps them (for `feature.update`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DerivedFields {
    /// The source part file.
    #[serde(default)]
    pub source: String,
    /// The scale factor in every direction.
    #[serde(default = "one")]
    pub scale: Expr,
    /// A scale factor along X of its own (the one in `scale` when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_x: Option<Expr>,
    /// A scale factor along Y of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_y: Option<Expr>,
    /// A scale factor along Z of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_z: Option<Expr>,
    /// `none`, `XY`, `XZ` or `YZ`: the plane the scaled bodies are mirrored across.
    #[serde(default)]
    pub mirror: DeriveMirror,
    /// Follow the file when it changes (the default). Off: only `part.derive_refresh` reads it again.
    #[serde(default = "yes")]
    pub auto_refresh: bool,
    /// What was read of the file: kept by the program, not set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mtime: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<Value>,
}

fn one() -> Expr {
    Expr::of("1")
}

fn yes() -> bool {
    true
}

impl FeatureFields for DerivedFields {
    const TYPE: &'static str = "derived";
    const NAME: &'static str = "Derived";
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeriveInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The source part file (`.sforge`). A relative path is read from the folder this part is saved in.
    source: String,
    /// Scale factor in every direction (1 when left out).
    scale: Option<Expr>,
    /// A factor along X of its own, instead of `scale`.
    scale_x: Option<Expr>,
    /// A factor along Y of its own.
    scale_y: Option<Expr>,
    /// A factor along Z of its own.
    scale_z: Option<Expr>,
    /// Mirror across `XY`, `XZ` or `YZ` (through the origin) after scaling; `none` by default.
    #[serde(default)]
    mirror: DeriveMirror,
    /// Also copy the parameters of the source into this part, named `<source>_<name>`, as plain values
    /// to read (they do not drive the derived bodies). Off by default: bodies only.
    #[serde(default)]
    include_parameters: bool,
    /// Sketches of the source are not carried over in this version: giving true is an error.
    #[serde(default)]
    include_sketches: bool,
    /// Follow the file when it changes (true by default).
    #[serde(default = "yes")]
    auto_refresh: bool,
    /// The feature's name. `Derived (<source name>)` when left out.
    name: Option<String>,
    /// Where in the list to put it. At the end when left out.
    index: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RefreshInput {
    doc: Option<String>,
    /// One derived feature, by id or name. Every derived feature of the part when left out.
    feature: Option<FeatureRef>,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn identifier(text: &str) -> String {
    let mut s: String = text
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

fn stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map_or_else(|| path.to_owned(), |s| s.to_string_lossy().into_owned())
}

fn derive(session: &mut Session, i: DeriveInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    if i.include_sketches {
        return Err(CommandError::new(
            "not_supported",
            "Sketches of the source cannot be carried over yet.",
        )
        .with_hint("Derive the bodies (the default) and sketch on their faces."));
    }
    if i.source.trim().is_empty() {
        return Err(invalid("`source` is the part file to derive from."));
    }
    let (base, own_path, count) = {
        let (_, e) = session.entry(Some(&doc))?;
        (
            base_dir(session, e),
            e.path.clone(),
            features(&e.doc.model).len(),
        )
    };
    let path = derived::resolve(&i.source, &base);
    if own_path
        .as_deref()
        .is_some_and(|own| std::path::absolute(own).ok() == std::path::absolute(&path).ok())
    {
        return Err(invalid("A part cannot be derived from itself."));
    }
    let stamp = derived::stamp(&path).map_err(|e| {
        CommandError::new(
            "source_unreadable",
            format!("The source part cannot be read: {e}"),
        )
        .with_hint("Give the path of a .sforge part file.")
    })?;
    let read = derived::read_source(&path).map_err(|e| {
        CommandError::new(
            "source_unusable",
            format!("The source part cannot be used: {e}"),
        )
    })?;
    let index = i.index.unwrap_or(count);
    if index > count {
        return Err(invalid(format!(
            "index {index} is past the end: the part has {count} features."
        )));
    }
    let mut fields = Map::new();
    fields.insert("source".into(), json!(i.source));
    fields.insert(
        "scale".into(),
        json!(i.scale.as_ref().map_or("1", |e| e.0.as_str())),
    );
    for (key, v) in [
        ("scale_x", &i.scale_x),
        ("scale_y", &i.scale_y),
        ("scale_z", &i.scale_z),
    ] {
        if let Some(v) = v {
            fields.insert(key.into(), json!(v.0));
        }
    }
    fields.insert("mirror".into(), json!(i.mirror.word()));
    fields.insert("auto_refresh".into(), json!(i.auto_refresh));
    fields.insert("source_hash".into(), json!(stamp.hash));
    fields.insert("source_mtime".into(), json!(stamp.mtime));
    fields.insert("cache".into(), derived::cache_json(&read.bodies));

    let source_name = stem(&i.source);
    let model = &mut session.document_mut(Some(&doc))?.model;
    let base_name = i
        .name
        .clone()
        .unwrap_or_else(|| format!("Derived ({source_name})"));
    let name = unique_name(features(model), &base_name);
    let id = next_id(model);
    let mut feature = Map::new();
    feature.insert("id".into(), json!(id));
    feature.insert("name".into(), json!(name));
    feature.insert("type".into(), json!("derived"));
    feature.insert("suppressed".into(), json!(false));
    feature.extend(fields);
    features_mut(model).insert(index, Value::Object(feature));

    let mut copied = Vec::new();
    if i.include_parameters {
        let mut table = session.entry(Some(&doc))?.1.doc.parameters();
        let prefix = identifier(&source_name);
        for (pname, value, unit) in &read.parameters {
            let own = format!("{prefix}_{}", identifier(pname));
            if !table.contains(&own)
                && table
                    .add(&own, value, unit, &format!("from {source_name}"))
                    .is_ok()
            {
                copied.push(own);
            }
        }
        session.document_mut(Some(&doc))?.set_parameters(&table);
    }

    let (mut report, error, notes) = build_report(session, &doc, id)?;
    report["feature"] = json!(id);
    report["name"] = json!(name);
    report["type"] = json!("derived");
    report["index"] = json!(index);
    report["source_bodies"] = json!(read.bodies.len());
    report["parameters_copied"] = json!(copied);
    let mut out = Output::new(report);
    if let Some(e) = error {
        out = out.with_warning(format!("The feature was added but does not build: {e}"));
    }
    for n in notes {
        out = out.with_warning(n);
    }
    Ok(out)
}

fn refresh(session: &mut Session, i: RefreshInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let (base, targets): (String, Vec<(usize, i64, String, String)>) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let which: Vec<usize> = match &i.feature {
            Some(r) => {
                let at = find(list, r)?;
                if feature_type(&list[at]) != "derived" {
                    return Err(invalid(format!(
                        "`{}` is not a derived feature.",
                        feature_name(&list[at])
                    )));
                }
                vec![at]
            }
            None => (0..list.len())
                .filter(|&k| feature_type(&list[k]) == "derived")
                .collect(),
        };
        (
            base_dir(session, e),
            which
                .into_iter()
                .map(|k| {
                    let f = &list[k];
                    (
                        k,
                        feature_id(f),
                        feature_name(f).to_owned(),
                        f.get("source")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    )
                })
                .collect(),
        )
    };
    if targets.is_empty() {
        return Err(
            CommandError::new("no_derived_feature", "The part has no derived feature.")
                .with_hint("Make one with part.derive."),
        );
    }
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    for (at, id, name, source) in targets {
        let path = derived::resolve(&source, &base);
        let stamp = match derived::stamp(&path) {
            Ok(s) => s,
            Err(_) => {
                warnings.push(format!(
                    "{name}: the source part {source} is missing - the last result is kept"
                ));
                rows.push(json!({"feature": id, "name": name, "missing": true, "changed": false}));
                continue;
            }
        };
        let read = match derived::read_source(&path) {
            Ok(r) => r,
            Err(why) => {
                warnings.push(format!(
                    "{name}: the source part cannot be built ({why}) - the last result is kept"
                ));
                rows.push(json!({"feature": id, "name": name, "missing": false, "changed": false, "error": why}));
                continue;
            }
        };
        let m = &mut session.document_mut(Some(&doc))?.model;
        let Some(f) = features_mut(m)[at].as_object_mut() else {
            continue;
        };
        let changed = f.get("source_hash").and_then(Value::as_str) != Some(stamp.hash.as_str());
        f.insert("source_hash".into(), json!(stamp.hash));
        f.insert("source_mtime".into(), json!(stamp.mtime));
        f.insert("cache".into(), derived::cache_json(&read.bodies));
        rows.push(json!({"feature": id, "name": name, "missing": false, "changed": changed}));
    }
    let r = rebuilt_now(session, &doc)?;
    settle_refs(session, &doc, &r)?;
    let mut out = Output::new(json!({
        "refreshed": rows,
        "bodies": super::state::bodies_summary(&r),
        "errors": r.errors.iter().map(|(i, m)| json!({"feature": i, "message": m})).collect::<Vec<_>>(),
    }));
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "part.derive",
        CommandKind::Write,
        "Derive bodies from another part file: add one `Derived` feature that holds the bodies of `source` (a .sforge part), scaled by `scale` (one factor, or `scale_x`/`scale_y`/`scale_z`) about the origin and then mirrored across `mirror` (XY, XZ or YZ through the origin). The feature keeps the path, a hash and the time of the file and the last result it read. By default it follows the file (`auto_refresh`): a rebuild reads the source again when it has changed; part.derive_refresh reads it on demand. When the file is missing the last result is kept and a warning says so. `include_parameters` copies the source's parameters as plain values `<source>_<name>`. Make a new part first with part.new for a part of its own. Example: {\"source\": \"/parts/bracket.sforge\", \"scale\": 0.5, \"mirror\": \"YZ\"}",
        derive,
    );
    r.add(
        MODULE,
        "part.derive_refresh",
        CommandKind::Write,
        "Read the source part files of derived features again (every derived feature, or the one in `feature`) and keep the new result. Says which changed. A source that is missing leaves the last result and gives a warning.",
        refresh,
    );
}

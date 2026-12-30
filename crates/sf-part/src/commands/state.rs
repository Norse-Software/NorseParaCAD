//! What the part commands share: finding the part and its features, rebuilding
//! it (and remembering the answer while the document is unchanged), and
//! describing the result.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use serde_json::{Map, Value, json};
use sf_core::command::CommandError;
use sf_core::model::DocKind;
use sf_core::session::{DocEntry, Session};

use super::types::FeatureRef;
use crate::{Body, CodeWho, Rebuilt, rebuild_as};

/// Rebuilds already done, by document, against the generation they were done for.
#[derive(Default)]
pub struct PartCache {
    /// The generation and the epoch of what code may run it was built for.
    done: HashMap<String, (u64, u64, Rc<Rebuilt>)>,
}

/// The id of the part a command means, refusing other kinds of document.
pub fn part_id(session: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let (id, entry) = session.entry(doc)?;
    if entry.doc.kind != DocKind::Part {
        return Err(CommandError::new(
            "not_a_part",
            format!("`{id}` is a {}, not a part.", entry.doc.kind.as_str()),
        )
        .with_hint("This command works on part documents."));
    }
    Ok(id.to_owned())
}

/// The folder relative file names in the part are relative to: where the part is
/// saved, else the project folder.
pub(crate) fn base_dir(session: &Session, entry: &DocEntry) -> String {
    entry
        .path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| session.project_dir.clone())
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

/// Rebuild the part as it stands now. Not remembered: a command that has just
/// changed the model has not yet got its new generation.
pub fn rebuilt_now(session: &Session, id: &str) -> Result<Rebuilt, CommandError> {
    let (_, entry) = session.entry(Some(id))?;
    let mut built = rebuild_as(
        &entry.doc.model,
        &base_dir(session, entry),
        &who(session, id, entry),
    );
    crate::meshref::attach(&mut built, &entry.doc);
    Ok(built)
}

/// Whose code the part's code features would be, for the question whether it may run.
fn who(session: &Session, id: &str, entry: &DocEntry) -> CodeWho {
    CodeWho {
        doc: Some(id.to_owned()),
        path: entry.path.clone(),
        from_disk: session.arrived_from_disk(id),
    }
}

/// The rebuild of a part, done once for each state it has been in.
pub fn rebuilt(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Rc<Rebuilt>), CommandError> {
    let id = part_id(session, doc)?;
    let generation = session.entry(Some(&id))?.1.generation;
    let epoch = crate::code_epoch();
    if let Some((g, e, r)) = session.ext::<PartCache>().done.get(&id)
        && *g == generation
        && *e == epoch
    {
        return Ok((id, Rc::clone(r)));
    }
    let r = Rc::new(rebuilt_now(session, &id)?);
    session
        .ext::<PartCache>()
        .done
        .insert(id.clone(), (generation, epoch, Rc::clone(&r)));
    Ok((id, r))
}

/// The part as it stood before a feature was built: the first N features, where the
/// feature is number N. Not remembered, as it is asked for rarely. `None` is the part
/// as it is now.
pub fn rebuilt_before(
    session: &mut Session,
    doc: Option<&str>,
    which: Option<&FeatureRef>,
) -> Result<(String, Rc<Rebuilt>), CommandError> {
    let Some(which) = which else {
        return rebuilt(session, doc);
    };
    let id = part_id(session, doc)?;
    let (_, entry) = session.entry(Some(&id))?;
    let at = find(features(&entry.doc.model), which)?;
    let mut model = entry.doc.model.clone();
    model.insert("rollback".into(), json!(at));
    let mut built = rebuild_as(&model, &base_dir(session, entry), &who(session, &id, entry));
    crate::meshref::attach(&mut built, &entry.doc);
    Ok((id, Rc::new(built)))
}

/// The part (as it stood before `which`, or now) rebuilt keeping which feature made each face.
/// Not remembered.
pub fn rebuilt_with_lineage(
    session: &mut Session,
    doc: Option<&str>,
    which: Option<&FeatureRef>,
) -> Result<(String, Rebuilt), CommandError> {
    let id = part_id(session, doc)?;
    let (_, entry) = session.entry(Some(&id))?;
    let mut model = entry.doc.model.clone();
    if let Some(which) = which {
        let at = find(features(&entry.doc.model), which)?;
        model.insert("rollback".into(), json!(at));
    }
    let built =
        crate::rebuild_with_lineage(&model, &base_dir(session, entry), &who(session, &id, entry));
    Ok((id, built))
}

/// The part as it stands when the first `count` features are built. Not remembered.
pub fn rebuilt_first(
    session: &mut Session,
    doc: Option<&str>,
    count: usize,
) -> Result<Rebuilt, CommandError> {
    let id = part_id(session, doc)?;
    let (_, entry) = session.entry(Some(&id))?;
    let mut model = entry.doc.model.clone();
    model.insert("rollback".into(), json!(count));
    let mut built = rebuild_as(&model, &base_dir(session, entry), &who(session, &id, entry));
    crate::meshref::attach(&mut built, &entry.doc);
    Ok(built)
}

// ---------------------------------------------------------------- features

pub fn features(model: &Map<String, Value>) -> &[Value] {
    model
        .get("features")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub fn features_mut(model: &mut Map<String, Value>) -> &mut Vec<Value> {
    let entry = model
        .entry("features")
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    entry.as_array_mut().expect("made an array above")
}

pub fn feature_id(f: &Value) -> i64 {
    f.get("id").and_then(Value::as_i64).unwrap_or(0)
}

pub fn feature_name(f: &Value) -> &str {
    f.get("name").and_then(Value::as_str).unwrap_or("")
}

pub fn feature_type(f: &Value) -> &str {
    f.get("type").and_then(Value::as_str).unwrap_or("")
}

/// Where in the list a feature is, by id or name.
pub fn find(features: &[Value], r: &FeatureRef) -> Result<usize, CommandError> {
    let found = features.iter().position(|f| match r {
        FeatureRef::Id(i) => feature_id(f) == *i,
        FeatureRef::Name(n) => feature_name(f) == n,
    });
    found.ok_or_else(|| {
        let list: Vec<String> = features
            .iter()
            .map(|f| format!("{} ({})", feature_id(f), feature_name(f)))
            .collect();
        CommandError::new("unknown_feature", format!("There is no feature `{r}`.")).with_hint(
            if list.is_empty() {
                "The part has no features yet.".to_owned()
            } else {
                format!("The features are: {}.", list.join(", "))
            },
        )
    })
}

/// A name no other feature has: the base, else the base with the first free number.
pub fn unique_name(features: &[Value], base: &str) -> String {
    let taken = |n: &str| features.iter().any(|f| feature_name(f) == n);
    if !taken(base) {
        return base.to_owned();
    }
    (1..)
        .map(|i| format!("{base}{i}"))
        .find(|n| !taken(n))
        .expect("an endless range")
}

/// The next feature id, and the counter left for the one after.
pub fn next_id(model: &mut Map<String, Value>) -> i64 {
    let highest = features(model).iter().map(feature_id).max().unwrap_or(0);
    let counter = model.get("next_id").and_then(Value::as_i64).unwrap_or(1);
    let id = counter.max(highest + 1);
    model.insert("next_id".into(), json!(id + 1));
    id
}

/// The ids of the features this one is built from.
pub fn depends_on(f: &Value) -> Vec<i64> {
    let ints = |key: &str| -> Vec<i64> {
        f.get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default()
    };
    let profile_sketches = || -> Vec<i64> {
        let mut seen: Vec<i64> = Vec::new();
        for p in f
            .get("profiles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = p.get(0).and_then(Value::as_f64).map(|x| x as i64)
                && !seen.contains(&id)
            {
                seen.push(id);
            }
        }
        if seen.is_empty() {
            let sk = f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0);
            if sk != 0 {
                seen.push(sk);
            }
        }
        seen
    };
    match feature_type(f) {
        "extrude" | "revolve" => profile_sketches(),
        "sweep" => {
            let mut ids = profile_sketches();
            ids.push(f.get("path_id").and_then(Value::as_i64).unwrap_or(0));
            if let Some(g) = f
                .get("guide_id")
                .and_then(Value::as_i64)
                .filter(|g| *g != 0)
            {
                ids.push(g);
            }
            ids
        }
        "loft" => {
            let mut ids = ints("sections");
            ids.extend(
                ["rail1", "rail2"]
                    .iter()
                    .filter_map(|k| f.get(*k).and_then(Value::as_i64))
                    .filter(|id| *id != 0),
            );
            ids
        }
        "surface" => ["sketch_id", "path_id"]
            .iter()
            .filter_map(|k| f.get(*k).and_then(Value::as_i64))
            .filter(|id| *id != 0)
            .collect(),
        "frame" | "plastic" => f
            .get("sketch_id")
            .and_then(Value::as_i64)
            .filter(|id| *id != 0)
            .into_iter()
            .collect(),
        "hole" => vec![f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0)],
        "pattern" => ints("parents"),
        "mirror" if f.get("scope").and_then(Value::as_str) != Some("body") => ints("parents"),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------- describing

pub fn body_summary(b: &Body) -> Value {
    match b.shape.properties() {
        Ok(p) => {
            let bbox = p.bbox.map(|b| json!({"min": b.min, "max": b.max}));
            json!({
                "name": b.name, "volume": p.volume, "area": p.area, "centre_of_mass": p.centre,
                "bbox": bbox, "solids": p.solids, "faces": p.faces, "edges": p.edges,
            })
        }
        Err(e) => json!({"name": b.name, "error": e.to_string()}),
    }
}

pub fn bodies_summary(r: &Rebuilt) -> Vec<Value> {
    r.bodies
        .iter()
        .filter(|b| b.valid())
        .map(body_summary)
        .collect()
}

/// The reference meshes, as `part.rebuild` and `part.measure` list them beside the bodies.
pub(crate) fn meshes_summary(r: &Rebuilt) -> Vec<Value> {
    r.meshes
        .iter()
        .map(crate::meshref::MeshBody::summary)
        .collect()
}

/// The build errors of one feature, if any.
pub fn feature_error(r: &Rebuilt, id: i64) -> Option<String> {
    r.errors
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, m)| m.clone())
}

/// What a command that changed a feature says about the result: whether that
/// feature built, and what the part is like now.
///
/// The third answer is what the rebuild noted about that feature (a reference that could
/// not be found with confidence, say), for the command to give as warnings.
pub fn build_report(
    session: &mut Session,
    doc: &str,
    id: i64,
) -> Result<(Value, Option<String>, Vec<String>), CommandError> {
    // the features that failed in the last build the program made of this part (before this
    // change, as the generation moves on only when the command is done)
    let failed_before: Option<Vec<i64>> = session
        .ext::<PartCache>()
        .done
        .get(doc)
        .map(|(_, _, r)| r.errors.iter().map(|(i, _)| *i).collect());
    let r = rebuilt_now(session, doc)?;
    settle_refs(session, doc, &r)?;
    let name = {
        let (_, e) = session.entry(Some(doc))?;
        features(&e.doc.model)
            .iter()
            .find(|f| feature_id(f) == id)
            .map(|f| feature_name(f).to_owned())
            .unwrap_or_default()
    };
    let prefix = format!("{name}:");
    let mut notes: Vec<String> = r
        .log
        .iter()
        .filter(|l| l.starts_with(&prefix))
        .cloned()
        .collect();
    let error = feature_error(&r, id);
    let mut v = json!({"built": error.is_none(), "bodies": bodies_summary(&r)});
    if let Some(e) = &error {
        v["error"] = json!(e);
        v["error_code"] = json!(crate::problems::error_code(e));
    }
    // features after it that built before this change and do not now (`rebuild.broke_later`)
    if let Some(before) = failed_before {
        let names: HashMap<i64, String> = {
            let (_, e) = session.entry(Some(doc))?;
            features(&e.doc.model)
                .iter()
                .map(|f| (feature_id(f), feature_name(f).to_owned()))
                .collect()
        };
        let broke: Vec<Value> = r
            .errors
            .iter()
            .filter(|(i, _)| *i >= 0 && *i != id && !before.contains(i))
            .map(|(i, m)| {
                let mut b = crate::problems::error_json(*i, m);
                b["name"] = json!(names.get(i).cloned().unwrap_or_default());
                b["doc"] = json!(doc);
                b["changed"] = json!(name);
                b
            })
            .collect();
        for b in &broke {
            notes.push(format!(
                "The change to {name} stopped {} from building: {}",
                b["name"].as_str().unwrap_or("a later feature"),
                b["words"].as_str().unwrap_or_default()
            ));
        }
        if !broke.is_empty() {
            v["broke_later"] = Value::Array(broke);
        }
    }
    Ok((v, error, notes))
}

/// Write what the references found again now say into the features that hold them, so
/// the next change starts from where things are now and not from where they once were.
/// Only references found with confidence are written, and only when they differ.
pub fn settle_refs(session: &mut Session, doc: &str, built: &Rebuilt) -> Result<(), CommandError> {
    let changes: Vec<(usize, &str, &Value)> = {
        let (_, e) = session.entry(Some(doc))?;
        let list = features(&e.doc.model);
        built
            .ref_updates
            .iter()
            .filter_map(|u| {
                let at = list.iter().position(|f| feature_id(f) == u.feature)?;
                let now = list[at].pointer(&u.pointer)?;
                (now != &u.value).then_some((at, u.pointer.as_str(), &u.value))
            })
            .collect()
    };
    if changes.is_empty() {
        return Ok(());
    }
    let list = features_mut(&mut session.document_mut(Some(doc))?.model);
    for (at, pointer, value) in changes {
        if let Some(slot) = list[at].pointer_mut(pointer) {
            *slot = value.clone();
        }
    }
    Ok(())
}

//! Changing the feature list: look at a feature, edit its fields, take it away,
//! move it, switch it off, stop the build part-way.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::add::regions_to_profiles;
use super::fields::*;
use super::model::{EdgeFilter, FaceFilter, Pick, capture_edge, capture_face, capture_refs};
use super::state::{
    build_report, depends_on, feature_id, feature_name, feature_type, features, features_mut, find,
    part_id, rebuilt_first, unique_name,
};
use super::types::FeatureRef;

const MODULE: &str = "part";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    doc: Option<String>,
    /// The feature, by id or name.
    feature: FeatureRef,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateInput {
    doc: Option<String>,
    /// The feature, by id or name.
    feature: FeatureRef,
    /// The fields to change, by the names `feature.get` shows (and `name`, `suppressed`). Only
    /// the ones given are changed. Which fields a kind takes is in the input schema of its
    /// `feature.add_…` command.
    set: Map<String, Value>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveInput {
    doc: Option<String>,
    feature: FeatureRef,
    /// Remove it even though other features are built from it. They are then left without it.
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveInput {
    doc: Option<String>,
    feature: FeatureRef,
    /// The place it should have in the list, counting from 0.
    index: usize,
    /// Refuse the move (and leave the order as it was) when it would put the feature above one
    /// it is built from, below one built from it, or stop a feature that builds now from
    /// building. Without it the move is made and a feature that does not build is a warning.
    #[serde(default)]
    strict: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SuppressInput {
    doc: Option<String>,
    feature: FeatureRef,
    /// True to leave the feature out of the build, false to put it back.
    #[serde(default = "yes")]
    suppressed: bool,
}
fn yes() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RollbackInput {
    doc: Option<String>,
    /// How many features, from the start, to build. Left out, all of them.
    index: Option<usize>,
}

/// What the edit of a field comes to, with the field set `provided` only: checked
/// against the kind's own fields, with their types, and written in the form the
/// file keeps.
fn checked<F: FeatureFields>(
    provided: &Map<String, Value>,
) -> Result<Map<String, Value>, CommandError> {
    let typed: F = serde_json::from_value(Value::Object(provided.clone())).map_err(|e| {
        CommandError::new("invalid_input", e.to_string()).with_hint(format!(
            "The fields of a {} are in the input schema of feature.add_{} in commands.list.",
            F::TYPE,
            F::TYPE
        ))
    })?;
    let Value::Object(all) = serde_json::to_value(&typed).unwrap_or(Value::Null) else {
        return Err(CommandError::new(
            "internal_error",
            "fields did not become an object",
        ));
    };
    let mut kept: Map<String, Value> = all
        .into_iter()
        .filter(|(k, _)| provided.contains_key(k))
        .collect();
    // a value that is left out of the written fields when it is the default (`flip: false`,
    // `radius_end: null`) must still be written when it is given, or it could not be changed back
    for (k, v) in provided {
        kept.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Ok(kept)
}

fn canonical(
    kind: &str,
    provided: &Map<String, Value>,
) -> Result<Map<String, Value>, CommandError> {
    match kind {
        "code" => {
            let mut fields = checked::<CodeFields>(provided)?;
            if fields.get("language").is_some_and(|l| l != "rhai") {
                return Err(CommandError::new("invalid_input", "The language of a code feature is `rhai`.")
                    .with_hint("Code from the old program is in Python and does not run; write it again in Rhai."));
            }
            // a new script is a script in Rhai, whatever language the one it replaces was in
            if provided.contains_key("source") {
                fields.insert("language".to_owned(), Value::String("rhai".to_owned()));
            }
            Ok(fields)
        }
        "primitive" => checked::<PrimitiveFields>(provided),
        "workplane" => checked::<WorkPlaneFields>(provided),
        "thread" => checked::<ThreadFields>(provided),
        "coil" => checked::<CoilFields>(provided),
        "sheet_base" => checked::<super::sheetmetal::BaseFields>(provided),
        "sheet_flange" => checked::<super::sheetmetal::FlangeFields>(provided),
        "sheet_hem" => checked::<super::sheetmetal::HemFields>(provided),
        "sheet_bend" => checked::<super::sheetmetal::BendFields>(provided),
        "sheet_contour" => checked::<super::sheetmetal::ContourFields>(provided),
        "sheet_corner" => checked::<super::sheetmetal::CornerFields>(provided),
        "sheet_cutout" => checked::<super::sheetmetal::CutoutFields>(provided),
        "sheet_form" => checked::<super::sheetmetal::FormFields>(provided),
        "sheet_cut" => checked::<super::sheet_cut::SheetCutFields>(provided),
        "extrude" => checked::<ExtrudeFields>(provided),
        "revolve" => checked::<RevolveFields>(provided),
        "sweep" => checked::<SweepFields>(provided),
        "loft" => checked::<LoftFields>(provided),
        "hole" => checked::<HoleFields>(provided),
        "move" => checked::<MoveFields>(provided),
        "mirror" => checked::<MirrorFields>(provided),
        "pattern" => checked::<PatternFields>(provided),
        "import" => checked::<ImportFields>(provided),
        "fillet" => checked::<FilletFields>(provided),
        "chamfer" => checked::<ChamferFields>(provided),
        "shell" => checked::<ShellFields>(provided),
        "draft" => checked::<DraftFields>(provided),
        "split" => checked::<SplitFields>(provided),
        "thicken" => checked::<ThickenFields>(provided),
        "combine" => checked::<super::combine::CombineFields>(provided),
        "rib" => checked::<super::rib::RibFields>(provided),
        "emboss" => checked::<super::emboss::EmbossFields>(provided),
        "face_edit" => checked::<super::face_edit::FaceEditFields>(provided),
        "scale" => checked::<super::scale::ScaleFields>(provided),
        "bend_body" => checked::<super::bend_body::BendBodyFields>(provided),
        "derived" => checked::<super::derive::DerivedFields>(provided),
        "surface" => checked::<super::surface_cmd::SurfaceFields>(provided),
        "work_axis" => checked::<super::workgeo_cmd::WorkAxisFields>(provided),
        "work_point" => checked::<super::workgeo_cmd::WorkPointFields>(provided),
        "ucs" => checked::<super::workgeo_cmd::UcsFields>(provided),
        "weld" => checked::<super::weld::WeldFields>(provided),
        "frame" => checked::<super::frame::FrameFields>(provided),
        "plastic" => checked::<super::plastic::PlasticFields>(provided),
        "mould_split" => checked::<super::mould::MouldSplitFields>(provided),
        "mesh" => checked::<super::mesh_cmd::MeshFields>(provided),
        other => Err(CommandError::new(
            "not_editable",
            format!("The fields of a {other} feature cannot be edited with this command."),
        )
        .with_hint("Only `name` and `suppressed` can be changed on it.")),
    }
}

fn set_general(
    f: &mut Map<String, Value>,
    other: &mut Map<String, Value>,
    taken: &mut Vec<String>,
) -> Result<(), CommandError> {
    for key in ["name", "suppressed"] {
        let Some(v) = other.remove(key) else { continue };
        let ok = if key == "name" {
            v.as_str().is_some_and(|s| !s.trim().is_empty())
        } else {
            v.is_boolean()
        };
        if !ok {
            return Err(CommandError::new(
                "invalid_input",
                format!(
                    "`{key}` must be {}.",
                    if key == "name" {
                        "a non-empty text"
                    } else {
                        "true or false"
                    }
                ),
            ));
        }
        f.insert(key.to_owned(), v);
        taken.push(key.to_owned());
    }
    Ok(())
}

fn update(session: &mut Session, i: UpdateInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let (at, kind, current, id, sketch_now) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let at = find(list, &i.feature)?;
        let f = &list[at];
        (
            at,
            feature_type(f).to_owned(),
            list.to_vec(),
            feature_id(f),
            f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0),
        )
    };
    let mut provided = i.set;
    // a new name must be free
    let mut general = Map::new();
    let mut changed: Vec<String> = Vec::new();
    set_general(&mut general, &mut provided, &mut changed)?;
    if let Some(n) = general.get("name").and_then(Value::as_str)
        && current
            .iter()
            .enumerate()
            .any(|(j, f)| j != at && feature_name(f) == n)
    {
        let free = unique_name(&current, n);
        return Err(CommandError::new(
            "name_taken",
            format!("Another feature is already called `{n}`."),
        )
        .with_hint(format!("Use another name, for example `{free}`.")));
    }

    // a mesh read again from a file: its triangles go into the document
    let mut mesh_notes = Vec::new();
    if kind == "mesh" {
        let (remember, notes) = super::mesh_cmd::replace(session, &doc, &mut provided)?;
        general.extend(remember);
        mesh_notes = notes;
    }

    // new edges or faces to point at are remembered against the part as it was before
    let mut new_refs = None;
    let which = match kind.as_str() {
        "fillet" | "chamfer" => Some("edges"),
        "shell" | "draft" | "thicken" | "face_edit" | "pattern" => Some("faces"),
        _ => None,
    };
    if let Some(key) = which
        && let Some(v) = provided.remove(key)
    {
        let bad = |e: serde_json::Error| {
            CommandError::new("invalid_input", format!("`{key}`: {e}")).with_hint(
                "Give a list of {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}.",
            )
        };
        let built = rebuilt_first(session, Some(&doc), at)?;
        let all = provided
            .get("all_edges")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                current[at]
                    .get("all_edges")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
        let refs = if key == "edges" {
            let picks: Vec<Pick<EdgeFilter>> = serde_json::from_value(v).map_err(bad)?;
            capture_refs(&built, &Picks::Edges { picks: &picks, all })?
        } else {
            let picks: Vec<Pick<FaceFilter>> = serde_json::from_value(v).map_err(bad)?;
            capture_refs(&built, &Picks::Faces(&picks))?
        };
        new_refs = Some(refs);
    }

    // a second list of faces (a shell's walls of their own thickness), kept under its own key
    let mut new_thick = None;
    if kind == "shell"
        && let Some(v) = provided.remove("thick_faces")
    {
        let picks: Vec<Pick<FaceFilter>> = serde_json::from_value(v).map_err(|e| {
            CommandError::new("invalid_input", format!("`thick_faces`: {e}")).with_hint(
                "Give a list of {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}.",
            )
        })?;
        let built = rebuilt_first(session, Some(&doc), at)?;
        new_thick = Some(if picks.is_empty() {
            Vec::new()
        } else {
            capture_refs(&built, &Picks::Faces(&picks))?
        });
    }

    // faces a work plane or an extrude is measured from or ends on
    let face_keys: &[(&str, &str)] = match kind.as_str() {
        "workplane" => &[("face", "face_ref"), ("face2", "face2_ref")],
        "work_axis" => &[("face", "face_ref")],
        "thread" => &[("face", "face_ref")],
        "draft" => &[("neutral_face", "neutral_ref")],
        "emboss" => &[("face", "face_ref")],
        "hole" => &[("face", "face_ref")],
        "face_edit" => &[("target_face", "target_ref")],
        "extrude" => &[("end_face", "end_ref"), ("start_face", "start_ref")],
        "fillet" => &[
            ("side_face1", "side1_ref"),
            ("middle_face", "middle_ref"),
            ("side_face2", "side2_ref"),
            ("face1", "face1_ref"),
            ("face2", "face2_ref"),
        ],
        _ => &[],
    };
    let mut new_faces: Vec<(&str, Value)> = Vec::new();
    for (input, stored) in face_keys {
        let Some(v) = provided.remove(*input) else {
            continue;
        };
        if v.is_null() {
            new_faces.push((stored, Value::Null));
            continue;
        }
        let pick: Pick<FaceFilter> = serde_json::from_value(v).map_err(|e| {
            CommandError::new("invalid_input", format!("`{input}`: {e}")).with_hint(
                "Give {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}, or null for none.",
            )
        })?;
        let built = rebuilt_first(session, Some(&doc), at)?;
        new_faces.push((stored, capture_face(&built, &pick)?.0));
    }

    // the axis of a revolve: one way of naming it at a time
    let mut axis_now: Vec<(&str, Value)> = Vec::new();
    let mut axis_gone: Vec<&str> = Vec::new();
    if kind == "revolve" {
        let named = |k: &str| provided.get(k).is_some_and(|v| !v.is_null());
        let ways = ["axis", "axis_line", "axis_edge"]
            .iter()
            .filter(|k| named(k))
            .count();
        if ways > 1 {
            return Err(CommandError::new(
                "invalid_input",
                "Give one way to name the axis: `axis`, `axis_line` or `axis_edge`, not several.",
            ));
        }
        // the new way replaces the old one (an older feature keeps `axis` "X" in the file)
        let drops: &[&str] = if named("axis") {
            &["axis_line", "axis_ref", "axis_entity"]
        } else if named("axis_line") {
            &["axis", "axis_entity", "axis_ref"]
        } else if named("axis_edge") {
            &["axis", "axis_entity", "axis_line"]
        } else {
            &[]
        };
        axis_gone.extend(drops);
        for key in ["axis_line", "axis_edge", "axis"] {
            if provided.get(key).is_some_and(Value::is_null) {
                provided.remove(key);
                axis_gone.push(if key == "axis_edge" { "axis_ref" } else { key });
            }
        }
        if let Some(v) = provided.remove("axis_edge") {
            let pick: Pick<EdgeFilter> = serde_json::from_value(v).map_err(|e| {
                CommandError::new("invalid_input", format!("`axis_edge`: {e}")).with_hint(
                    "Give {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}, or null for none.",
                )
            })?;
            let built = rebuilt_first(session, Some(&doc), at)?;
            axis_now.push(("axis_ref", capture_edge(&built, &pick)?.0));
        }
    }

    // edges of any kind a work feature or a path pattern points at
    for (input, stored) in super::workgeo_cmd::curve_keys(&kind) {
        let Some(v) = provided.remove(*input) else {
            continue;
        };
        if v.is_null() {
            axis_gone.push(stored);
            continue;
        }
        let pick: Pick<EdgeFilter> = serde_json::from_value(v).map_err(|e| {
            CommandError::new("invalid_input", format!("`{input}`: {e}")).with_hint(
                "Give {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}, or null for none.",
            )
        })?;
        let built = rebuilt_first(session, Some(&doc), at)?;
        axis_now.push((stored, super::workgeo_cmd::capture_curve(&built, &pick)?.0));
    }

    let regions = provided.remove("regions");
    let mut fields = Map::new();
    if !provided.is_empty() || regions.is_some() {
        // check what was given, with the regions turned into points first
        let mut to_check = provided.clone();
        if let Some(r) = regions {
            let wanted: Vec<usize> = serde_json::from_value(r).map_err(|e| {
                CommandError::new(
                    "invalid_input",
                    format!("`regions` must be a list of region numbers: {e}"),
                )
            })?;
            let sketch = provided
                .get("sketch_id")
                .and_then(Value::as_i64)
                .unwrap_or(sketch_now);
            to_check.insert(
                "profiles".into(),
                Value::Array(regions_to_profiles(session, &doc, sketch, &wanted)?),
            );
        }
        fields = canonical(&kind, &to_check)?;
    }
    if let Some(refs) = new_refs {
        fields.insert("refs".into(), Value::Array(refs));
    }
    if let Some(refs) = new_thick {
        fields.insert("thick_refs".into(), Value::Array(refs));
    }
    for (key, value) in new_faces {
        fields.insert(key.into(), value);
    }
    for (key, value) in axis_now {
        fields.insert(key.into(), value);
    }

    let feature = features_mut(&mut session.document_mut(Some(&doc))?.model)
        .get_mut(at)
        .and_then(Value::as_object_mut)
        .expect("found above");
    for key in axis_gone {
        feature.shift_remove(key);
    }
    for (k, v) in general.into_iter().chain(fields) {
        feature.insert(k, v);
    }
    if kind == "mesh" {
        crate::meshref::prune(session.document_mut(Some(&doc))?);
    }

    let (mut report, error, notes) = build_report(session, &doc, id)?;
    report["feature"] = json!(id);
    let mut out = Output::new(report);
    if let Some(e) = error {
        out = out.with_warning(format!("The feature does not build: {e}"));
    }
    for note in notes.into_iter().chain(mesh_notes) {
        out = out.with_warning(note);
    }
    Ok(out)
}

fn remove(session: &mut Session, i: RemoveInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let model = &mut session.document_mut(Some(&doc))?.model;
    let at = find(features(model), &i.feature)?;
    let id = feature_id(&features(model)[at]);
    let name = feature_name(&features(model)[at]).to_owned();
    let dependents: Vec<String> = features(model)
        .iter()
        .filter(|f| depends_on(f).contains(&id))
        .map(|f| format!("{} ({})", feature_id(f), feature_name(f)))
        .collect();
    if !dependents.is_empty() && !i.force {
        return Err(CommandError::new(
            "has_dependents",
            format!("`{name}` is used by {}.", dependents.join(", ")),
        )
        .with_hint("Remove or change those first, or pass force: true to remove it anyway.")
        .with_details(json!({"dependents": dependents})));
    }
    keep_mark(model, at, None);
    let list = features_mut(model);
    list.remove(at);
    // patterns and mirrors that copied it forget it
    for f in list.iter_mut() {
        if let Some(parents) = f.get_mut("parents").and_then(Value::as_array_mut) {
            parents.retain(|p| p.as_i64() != Some(id));
        }
    }
    crate::meshref::prune(session.document_mut(Some(&doc))?);
    let r = super::state::rebuilt_now(session, &doc)?;
    let mut out = Output::new(json!({
        "removed": id, "name": name,
        "bodies": super::state::bodies_summary(&r),
        "errors": r.errors.iter().map(|(i, m)| json!({"feature": i, "message": m})).collect::<Vec<_>>(),
    }));
    if !dependents.is_empty() {
        out = out.with_warning(format!("Left without it: {}.", dependents.join(", ")));
    }
    Ok(out)
}

/// Keep the roll-back mark between the same features when the feature at `at` is removed
/// (`to` is `None`) or moved to the final place `to`. The mark is a count of the features built:
/// a feature leaving the built part lowers it, one entering raises it, and a move inside either
/// side leaves it.
fn keep_mark(model: &mut Map<String, Value>, at: usize, to: Option<usize>) {
    let Some(n) = model.get("rollback").and_then(Value::as_u64) else {
        return;
    };
    let n = n as usize;
    let was_in = at < n;
    let new = match to {
        None if was_in => n - 1,
        Some(t) if was_in && t >= n => n - 1,
        Some(t) if !was_in && t < n => n + 1,
        _ => n,
    };
    if new != n {
        model.insert("rollback".into(), json!(new));
    }
}

/// Why moving the feature at `at` to `index` would put it out of order with what it is built
/// from (or what is built from it), by `depends_on`: the words of the refusal, or `None`.
pub(crate) fn out_of_order(list: &[Value], at: usize, index: usize) -> Option<String> {
    let f = list.get(at)?;
    let (id, name) = (feature_id(f), feature_name(f));
    if index < at {
        let uses = depends_on(f);
        list[index..at]
            .iter()
            .find(|g| uses.contains(&feature_id(g)))
            .map(|g| {
                format!(
                    "{name} cannot go above {}: it is built from it.",
                    feature_name(g)
                )
            })
    } else {
        list[at + 1..=index.min(list.len() - 1)]
            .iter()
            .find(|g| depends_on(g).contains(&id))
            .map(|g| {
                format!(
                    "{name} cannot go below {}: {} is built from it.",
                    feature_name(g),
                    feature_name(g)
                )
            })
    }
}

/// The references a rebuild's log says were lost or replaced, by feature.
fn lost_refs(log: &[String], list: &[Value]) -> Vec<(i64, crate::problems::Note)> {
    let named: Vec<(i64, &str)> = list
        .iter()
        .map(|f| (feature_id(f), feature_name(f)))
        .collect();
    crate::problems::notes_of(log, &named)
}

fn move_feature(session: &mut Session, i: MoveInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    // what does not build now, and which references are lost now (the build the program
    // already has of the part)
    let before: Vec<(i64, &'static str)> = if i.strict {
        let (_, r) = super::state::rebuilt(session, Some(&doc))?;
        let (_, e) = session.entry(Some(&doc))?;
        let mut v: Vec<(i64, &'static str)> = r.errors.iter().map(|(f, _)| (*f, "")).collect();
        v.extend(
            lost_refs(&r.log, features(&e.doc.model))
                .into_iter()
                .map(|(f, n)| (f, n.code)),
        );
        v
    } else {
        Vec::new()
    };
    let model = &mut session.document_mut(Some(&doc))?.model;
    let list = features_mut(model);
    let at = find(list, &i.feature)?;
    if i.index >= list.len() {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "index {} is past the end: the part has {} features.",
                i.index,
                list.len()
            ),
        ));
    }
    let refused = |words: String, broken: Value, id: i64| {
        CommandError::new("reorder_breaks", words)
            .with_hint("Leave it where it is, or change the feature that needs it first.")
            .with_details(json!({"doc": doc, "feature": id, "index": i.index, "broken": broken}))
    };
    if i.strict
        && let Some(words) = out_of_order(list, at, i.index)
    {
        let id = feature_id(&list[at]);
        return Err(refused(words, json!([]), id));
    }
    let f = list.remove(at);
    let id = feature_id(&f);
    let name = feature_name(&f).to_owned();
    list.insert(i.index, f);
    keep_mark(model, at, Some(i.index));
    if i.strict && at != i.index {
        // a feature that builds now and would not in the new order, or would lose what it is
        // built on: put it back
        let r = super::state::rebuilt_now(session, &doc)?;
        let failed: Vec<(i64, String)> = r
            .errors
            .iter()
            .filter(|(f, _)| *f >= 0 && !before.contains(&(*f, "")))
            .cloned()
            .collect();
        let lost: Vec<(i64, String)> = {
            let (_, e) = session.entry(Some(&doc))?;
            lost_refs(&r.log, features(&e.doc.model))
                .into_iter()
                .filter(|(f, n)| !before.contains(&(*f, n.code)))
                .map(|(f, n)| (f, n.text))
                .collect()
        };
        if !failed.is_empty() || !lost.is_empty() {
            let list = features_mut(&mut session.document_mut(Some(&doc))?.model);
            let names: std::collections::HashMap<i64, String> = list
                .iter()
                .map(|g| (feature_id(g), feature_name(g).to_owned()))
                .collect();
            let back = list.remove(i.index);
            list.insert(at, back);
            let name_of = |f: &i64| names.get(f).cloned().unwrap_or_default();
            let words = match (failed.first(), lost.first()) {
                (Some((f, m)), _) if failed.len() == 1 && *f == id => format!(
                    "{name} does not build in that place: {}",
                    crate::problems::error_words(m)
                ),
                (Some((_, m)), _) => format!(
                    "Moving {name} there stops {} from building: {}",
                    failed
                        .iter()
                        .map(|(f, _)| name_of(f))
                        .collect::<Vec<_>>()
                        .join(", "),
                    crate::problems::error_words(m)
                ),
                (None, Some((_, t))) => {
                    let who: Vec<String> = lost.iter().map(|(f, _)| name_of(f)).collect();
                    let verb = if who.len() == 1 { "is" } else { "are" };
                    format!(
                        "Moving {name} there loses what {} {verb} built on: {t}",
                        who.join(", ")
                    )
                }
                (None, None) => format!("Moving {name} there breaks a later feature."),
            };
            let broken = Value::Array(
                failed
                    .iter()
                    .chain(&lost)
                    .map(|(f, m)| json!({"feature": f, "name": name_of(f), "message": m}))
                    .collect(),
            );
            return Err(refused(words, broken, id));
        }
    }
    let (mut report, error, notes) = build_report(session, &doc, id)?;
    report["feature"] = json!(id);
    report["index"] = json!(i.index);
    let mut out = Output::new(report);
    if let Some(e) = error {
        out = out.with_warning(format!("The feature does not build in its new place: {e}"));
    }
    for note in notes {
        out = out.with_warning(note);
    }
    Ok(out)
}

fn suppress(session: &mut Session, i: SuppressInput) -> CommandResult {
    let mut set = Map::new();
    set.insert("suppressed".into(), json!(i.suppressed));
    update(
        session,
        UpdateInput {
            doc: i.doc,
            feature: i.feature,
            set,
        },
    )
}

fn rollback(session: &mut Session, i: RollbackInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let model = &mut session.document_mut(Some(&doc))?.model;
    let count = features(model).len();
    if let Some(n) = i.index
        && n > count
    {
        return Err(CommandError::new(
            "invalid_input",
            format!("index {n} is past the end: the part has {count} features."),
        ));
    }
    model.insert("rollback".into(), i.index.map_or(Value::Null, |n| json!(n)));
    let r = super::state::rebuilt_now(session, &doc)?;
    Ok(Output::new(json!({
        "built_features": i.index.unwrap_or(count),
        "bodies": super::state::bodies_summary(&r),
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "feature.get", CommandKind::Read,
        "Show one feature exactly as the part file keeps it: its type, name, whether it is suppressed, and all its fields.",
        |s: &mut Session, i: GetInput| {
            let doc = part_id(s, i.doc.as_deref())?;
            let (_, e) = s.entry(Some(&doc))?;
            let list = features(&e.doc.model);
            let at = find(list, &i.feature)?;
            Ok(Output::new(json!({"index": at, "feature": list[at]})))
        });
    r.add(MODULE, "feature.update", CommandKind::Write,
        "Change fields of a feature, or rename or suppress it. Only the fields given are changed; each is checked against what that kind of feature takes. The result says whether the feature still builds.",
        update);
    r.add(
        MODULE,
        "feature.remove",
        CommandKind::Write,
        "Remove a feature. Refused when other features are built from it, unless `force` is true.",
        remove,
    );
    r.add(
        MODULE,
        "feature.move",
        CommandKind::Write,
        "Move a feature to another place in the list (the build order). With `strict` the move is refused (code reorder_breaks, the order left as it was) when the feature would go above one it is built from, below one built from it, or would stop a feature that builds now from building; the error's details name them.",
        move_feature,
    );
    r.add(
        MODULE,
        "feature.suppress",
        CommandKind::Write,
        "Leave a feature out of the build (or put it back) without deleting it.",
        suppress,
    );
    r.add(MODULE, "part.rollback", CommandKind::Write,
        "Build only the first N features, to look at the part as it was at that point. Left out, everything is built.",
        rollback);
    r.mark_destructive("feature.remove");
}

#[cfg(test)]
mod tests {
    use super::out_of_order;
    use serde_json::json;

    #[test]
    fn out_of_order_reads_the_list_both_ways() {
        let list = vec![
            json!({"id": 1, "name": "Sketch1", "type": "sketch"}),
            json!({"id": 2, "name": "Extrude1", "type": "extrude", "sketch_id": 1}),
            json!({"id": 3, "name": "Box1", "type": "primitive"}),
        ];
        assert_eq!(
            out_of_order(&list, 1, 0).as_deref(),
            Some("Extrude1 cannot go above Sketch1: it is built from it.")
        );
        let down = out_of_order(&list, 0, 2).unwrap();
        assert!(
            down.starts_with("Sketch1 cannot go below Extrude1"),
            "{down}"
        );
        assert!(out_of_order(&list, 2, 0).is_none());
        assert!(out_of_order(&list, 1, 2).is_none());
        assert!(out_of_order(&list, 1, 1).is_none());
    }
}

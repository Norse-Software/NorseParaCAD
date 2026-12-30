//! How the components of an assembly are seen, kept in the assembly's file: hidden or shown,
//! isolated (every other component hidden, and given back as it was when the isolation ends),
//! see-through (an opacity per component), and a section view that cuts every component with one
//! plane.
//!
//! A hidden component is the `visible: false` the file always had: it is not drawn and does not
//! count in the whole shape, but it is still in the bill of materials. The opacity is kept on the
//! component (`opacity`, written only below 1). The isolation is kept on the assembly
//! (`isolate`: the components it kept, the ones it hid and the ones it showed), so ending it gives
//! back exactly what was seen before. The section is kept on the assembly (`section`: axis,
//! position, keep) and cuts with the same code as a part's section view (`sf_part::cut_open`).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{
    Ref, assembly_id, built, find_occurrence, invalid, load, placed_parts, store,
};
use crate::model::{Assembly, Occurrence};

const MODULE: &str = "assembly";

/// The faintest a component can be made: below this it cannot be found again by eye.
pub const MIN_OPACITY: f64 = 0.05;

const ISOLATE: &str = "isolate";
const SECTION: &str = "section";

/// How solid a component is drawn: 1 is solid.
pub fn opacity_of(o: &Occurrence) -> f64 {
    o.extra
        .get("opacity")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map_or(1.0, |v| v.clamp(MIN_OPACITY, 1.0))
}

fn model<'a>(session: &'a Session, doc: &str) -> Result<&'a Map<String, Value>, CommandError> {
    Ok(&session.entry(Some(doc))?.1.doc.model)
}

fn model_mut<'a>(
    session: &'a mut Session,
    doc: &str,
) -> Result<&'a mut Map<String, Value>, CommandError> {
    Ok(&mut session.document_mut(Some(doc))?.model)
}

/// The section the assembly keeps, as a part's view takes it.
pub fn saved_section(session: &Session, doc: &str) -> Option<sf_part::commands::Section> {
    let s = model(session, doc).ok()?.get(SECTION)?.clone();
    serde_json::from_value(s).ok()
}

/// The opacity of every drawn component below 1, by the name the view gives its body.
pub fn placed_opacity(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<(String, f32)>, CommandError> {
    let (_, b) = built(session, doc)?;
    Ok(b.assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
        .map(|o| (o.name.clone(), opacity_of(o)))
        .filter(|(_, a)| *a < 1.0)
        .map(|(n, a)| (n, a as f32))
        .collect())
}

fn ids_of(asm: &Assembly, which: &[Ref]) -> Result<Vec<usize>, CommandError> {
    if which.is_empty() {
        return Err(invalid("Give at least one component."));
    }
    which.iter().map(|r| find_occurrence(asm, r)).collect()
}

fn id_list(v: Option<&Value>) -> Vec<i64> {
    v.and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

/// Give back what an isolation hid and showed. True when there was one.
fn end_isolation(asm: &mut Assembly, model: &mut Map<String, Value>) -> bool {
    let Some(rec) = model.remove(ISOLATE) else {
        return false;
    };
    for id in id_list(rec.get("hidden")) {
        if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
            o.visible = true;
        }
    }
    for id in id_list(rec.get("shown")) {
        if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
            o.visible = false;
        }
    }
    true
}

fn names(asm: &Assembly, ids: &[i64]) -> Vec<String> {
    ids.iter()
        .filter_map(|id| asm.occurrences.iter().find(|o| o.id == *id))
        .map(|o| o.name.clone())
        .collect()
}

fn state_json(asm: &Assembly, model: &Map<String, Value>) -> Value {
    let comps: Vec<Value> = asm
        .occurrences
        .iter()
        .map(|o| {
            json!({"id": o.id, "name": o.name, "visible": o.visible, "suppressed": o.suppressed,
                   "opacity": opacity_of(o), "bom_type": crate::bom_table::bom_type(o)})
        })
        .collect();
    let isolate = model.get(ISOLATE).map(|r| {
        json!({"kept": names(asm, &id_list(r.get("kept"))),
               "hidden": names(asm, &id_list(r.get("hidden")))})
    });
    json!({"components": comps, "isolate": isolate, "section": model.get(SECTION)})
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn visibility(session: &mut Session, i: DocInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let asm = load(session, &doc)?;
    let mut out = state_json(&asm, model(session, &doc)?);
    out["doc"] = json!(doc);
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HideInput {
    doc: Option<String>,
    /// The components, by name or id.
    components: Vec<Ref>,
    /// True (the default) to hide them, false to show them again.
    #[serde(default = "yes")]
    hidden: bool,
}

fn yes() -> bool {
    true
}

fn hide(session: &mut Session, i: HideInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    for at in ids_of(&asm, &i.components)? {
        asm.occurrences[at].visible = !i.hidden;
    }
    store(session, &doc, &asm)?;
    let mut out = state_json(&asm, model(session, &doc)?);
    out["doc"] = json!(doc);
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IsolateInput {
    doc: Option<String>,
    /// The components to keep in sight; every other one is hidden. Leave out (or give `off`) to
    /// end the isolation.
    #[serde(default)]
    components: Vec<Ref>,
    /// End the isolation: what it hid is shown and what it showed is hidden again.
    #[serde(default)]
    off: bool,
}

fn isolate(session: &mut Session, i: IsolateInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let mut m = model(session, &doc)?.clone();
    let ended = end_isolation(&mut asm, &mut m);
    if i.off || i.components.is_empty() {
        if !ended {
            return Err(
                CommandError::new("not_isolated", "Nothing is isolated in this assembly.")
                    .with_hint("Give `components` to isolate them."),
            );
        }
    } else {
        let keep: Vec<i64> = ids_of(&asm, &i.components)?
            .into_iter()
            .map(|k| asm.occurrences[k].id)
            .collect();
        let (mut hidden, mut shown) = (Vec::new(), Vec::new());
        for o in asm.occurrences.iter_mut().filter(|o| !o.suppressed) {
            let wanted = keep.contains(&o.id);
            if wanted && !o.visible {
                o.visible = true;
                shown.push(o.id);
            } else if !wanted && o.visible {
                o.visible = false;
                hidden.push(o.id);
            }
        }
        m.insert(
            ISOLATE.into(),
            json!({"kept": keep, "hidden": hidden, "shown": shown}),
        );
    }
    store(session, &doc, &asm)?;
    let target = model_mut(session, &doc)?;
    match m.get(ISOLATE) {
        Some(r) => {
            target.insert(ISOLATE.into(), r.clone());
        }
        None => {
            target.remove(ISOLATE);
        }
    }
    let mut out = state_json(&asm, model(session, &doc)?);
    out["doc"] = json!(doc);
    Ok(Output::new(out))
}

fn show_all(session: &mut Session, i: DocInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    for o in &mut asm.occurrences {
        o.visible = true;
    }
    store(session, &doc, &asm)?;
    model_mut(session, &doc)?.remove(ISOLATE);
    let mut out = state_json(&asm, model(session, &doc)?);
    out["doc"] = json!(doc);
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpacityInput {
    doc: Option<String>,
    components: Vec<Ref>,
    /// 1 is solid, 0.05 the faintest; 0.3 shows clearly what is behind.
    opacity: f64,
}

fn transparency(session: &mut Session, i: OpacityInput) -> CommandResult {
    if !i.opacity.is_finite() || i.opacity < MIN_OPACITY || i.opacity > 1.0 {
        return Err(invalid(format!(
            "`opacity` must be from {MIN_OPACITY} (faintest) to 1 (solid)."
        )));
    }
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    for at in ids_of(&asm, &i.components)? {
        let o = &mut asm.occurrences[at];
        if i.opacity >= 1.0 {
            o.extra.remove("opacity");
        } else {
            o.extra.insert("opacity".into(), json!(i.opacity));
        }
    }
    store(session, &doc, &asm)?;
    let mut out = state_json(&asm, model(session, &doc)?);
    out["doc"] = json!(doc);
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Axis {
    X,
    Y,
    Z,
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
enum Keep {
    #[default]
    Below,
    Above,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SectionInput {
    doc: Option<String>,
    /// The axis the cutting plane is square to: x, y or z.
    axis: Option<Axis>,
    /// Where along the axis, in millimetres.
    position: Option<f64>,
    /// below (keep the smaller coordinates, the default) or above.
    #[serde(default)]
    keep: Keep,
    /// Take the section away.
    #[serde(default)]
    off: bool,
}

fn section(session: &mut Session, i: SectionInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    if i.off {
        if model_mut(session, &doc)?.remove(SECTION).is_none() {
            return Err(CommandError::new(
                "no_section",
                "The assembly is not cut open.",
            ));
        }
        return Ok(Output::new(json!({"doc": doc, "section": null})));
    }
    let (Some(axis), Some(position)) = (i.axis, i.position) else {
        return Err(invalid(
            "Give `axis` (x, y or z) and `position`, or `off: true`.",
        ));
    };
    if !position.is_finite() {
        return Err(invalid("`position` must be a number."));
    }
    let saved = json!({
        "axis": match axis { Axis::X => "x", Axis::Y => "y", Axis::Z => "z" },
        "position": position,
        "keep": match i.keep { Keep::Below => "below", Keep::Above => "above" },
    });
    let cut: sf_part::commands::Section =
        serde_json::from_value(saved.clone()).map_err(|e| invalid(e.to_string()))?;
    // what the cut leaves of each component, before it is kept: a cut the kernel refuses is
    // said, not stored
    let (_, b) = built(session, Some(&doc))?;
    let mut comps = Vec::new();
    for (_, name, shape) in placed_parts(&b) {
        let whole = shape.properties().map(|p| p.volume).unwrap_or(0.0);
        let left = sf_part::commands::cut_open(&shape, &cut)?;
        let kept = match &left {
            Some(s) => s.properties().map(|p| p.volume).unwrap_or(0.0),
            None => 0.0,
        };
        let state = if left.is_none() || kept <= 1e-9 * whole.max(1.0) {
            "removed"
        } else if (whole - kept).abs() <= 1e-6 * whole.max(1.0) {
            "whole"
        } else {
            "cut"
        };
        comps.push(json!({"name": name, "volume": whole, "kept_volume": kept, "state": state}));
    }
    model_mut(session, &doc)?.insert(SECTION.into(), saved.clone());
    Ok(Output::new(
        json!({"doc": doc, "section": saved, "components": comps}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.visibility", CommandKind::Read,
        "How the components of an assembly are seen, as its file keeps it: each one shown or hidden, its opacity (1 is solid) and its type in the bill of materials; what an isolation kept and hid; the section the assembly is cut open with.",
        visibility);
    r.add(MODULE, "assembly.hide", CommandKind::Write,
        "Hide components (or show them again with hidden: false). A hidden component is not drawn and is not in the whole shape, but stays in the bill of materials. Kept in the file. Example: {\"components\": [\"cover:1\"], \"hidden\": true}",
        hide);
    r.add(MODULE, "assembly.isolate", CommandKind::Write,
        "Keep only these components in sight: every other one is hidden. Isolating again first gives back what the last isolation changed; off: true (or no components) ends it and shows exactly what was seen before. Kept in the file. Example: {\"components\": [\"shaft:1\", \"bearing:2\"]}",
        isolate);
    r.add(MODULE, "assembly.show_all", CommandKind::Write,
        "Show every component again and forget the isolation. Opacity is left as it is. Example: {}",
        show_all);
    r.add(MODULE, "assembly.transparency", CommandKind::Write,
        "Make components see-through: opacity 1 is solid, 0.05 the faintest. The view draws them blended with what is behind; picking, measuring and the bill of materials are not changed. Kept in the file. Example: {\"components\": [\"housing:1\"], \"opacity\": 0.3}",
        transparency);
    r.add(MODULE, "assembly.section", CommandKind::Write,
        "Cut the whole assembly open with one plane square to x, y or z (keep below or above it), the same cut as a part's section view, applied to every visible component; off: true takes it away. Kept in the file: assembly.render uses it when no section is given. The answer gives each component's volume and what the cut leaves of it (whole, cut or removed). Example: {\"axis\": \"x\", \"position\": 40, \"keep\": \"below\"}",
        section);
}

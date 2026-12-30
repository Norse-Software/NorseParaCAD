//! Which parts of an assembly a section view cuts and which it draws whole. The rules live on the
//! view (`crate::cutparts`); a change draws the view again.

use super::markup::Work;
use super::*;
use crate::cutparts::SectionParts;
use crate::model::BROKEN_OUT;
use crate::projection::{CutPart, Projection};

/// The model a view shows: its file, the variant, and whether it is an assembly.
fn model_of(
    d: &Drawing,
    sheet: &Sheet,
    v: &View,
    base: &Path,
) -> Option<(PathBuf, Option<String>, bool)> {
    let origin = d.view_model(sheet, v)?;
    let path = origin.reference.resolve(base)?;
    let document = sf_assembly::read_document(&path).ok()?;
    Some((
        path,
        origin.variant().map(str::to_owned),
        document.kind == DocKind::Assembly,
    ))
}

/// A new section of an assembly leaves fasteners whole; a section of a part has no such rule.
pub(super) fn start(d: &Drawing, sheet: &Sheet, parent: &View, v: &mut View, base: &Path) {
    if model_of(d, sheet, parent, base).is_some_and(|m| m.2) {
        SectionParts::starting().put_on(v);
    }
}

/// The parts the plane goes through, for an answer.
pub(super) fn parts_json(p: &Projection) -> Value {
    Value::Array(
        p.parts
            .iter()
            .map(|c| json!({"name": c.name, "key": c.key, "state": if c.whole { "whole" } else { "cut" }}))
            .collect(),
    )
}

/// The key of the part or sub-assembly called this: its whole name (`gearbox:1/bolt:2`), its key,
/// or the last piece of its name when no other part ends the same.
pub(super) fn key_named(parts: &[(String, String)], which: &str) -> Result<String, CommandError> {
    let which = which.trim();
    // a sub-assembly is the first pieces of the names of its parts
    let mut all: Vec<(String, String)> = Vec::new();
    for (key, name) in parts {
        let (k, n): (Vec<&str>, Vec<&str>) = (key.split('/').collect(), name.split('/').collect());
        // (a name with a stroke in it cannot be taken apart: the part is named whole)
        let levels = if k.len() == n.len() { 1 } else { k.len() };
        for depth in levels..=k.len() {
            let name = if depth == k.len() {
                name.clone()
            } else {
                n[..depth].join("/")
            };
            let entry = (k[..depth].join("/"), name);
            if !all.contains(&entry) {
                all.push(entry);
            }
        }
    }
    if let Some((k, _)) = all.iter().find(|(k, n)| n == which || k == which) {
        return Ok(k.clone());
    }
    let ends: Vec<&(String, String)> = all
        .iter()
        .filter(|(_, n)| n.rsplit('/').next() == Some(which))
        .collect();
    if let [(k, _)] = ends[..] {
        return Ok(k.clone());
    }
    let names: Vec<&str> = parts.iter().map(|(_, n)| n.as_str()).take(40).collect();
    Err(CommandError::new(
        "unknown_component",
        if ends.is_empty() {
            format!("There is no component `{which}` in the assembly.")
        } else {
            format!("More than one component is called `{which}`: give the whole name.")
        },
    )
    .with_hint(format!("The components are: {}.", names.join(", "))))
}

/// One name, some names, or names in one text with commas between them (as a window sends them).
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Names {
    Text(String),
    List(Vec<String>),
}

impl Names {
    fn list(self) -> Vec<String> {
        match self {
            Names::Text(t) => t.split(',').map(|x| x.trim().to_owned()).collect(),
            Names::List(l) => l,
        }
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PartsInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// A section view or a broken-out section of an assembly.
    view: Ref,
    /// Leave the catalogue's bolts, screws, nuts, washers and pins whole where the plane runs along them: `whole`, or `cut` to cut them like any part. Left as it is when left out or blank.
    fasteners: Option<String>,
    /// Components to draw whole whatever they are (a shaft, a key, a ball), by name: a list, or one text with commas. A sub-assembly's name (`gearbox:1`) stands for everything in it; `gearbox:1/shaft:1` is one part in it.
    whole: Option<Names>,
    /// Components to cut after all, whatever they are.
    cut: Option<Names>,
    /// Forget both lists first.
    reset: Option<bool>,
}

fn set_section_parts(session: &mut Session, i: PartsInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = w.view()?.clone();
    if !matches!(view.kind.as_str(), SECTION | BROKEN_OUT) {
        return Err(invalid(format!(
            "{} is a {} view and cuts nothing: only a section view or a broken-out section leaves parts whole.",
            view.label(),
            view.kind
        )));
    }
    let base = base_dir(session, &w.doc)?;
    let (path, variant, is_assembly) = model_of(&w.d, &w.d.sheets[w.at], &view, &base)
        .ok_or_else(|| invalid("The file the view shows cannot be read."))?;
    if !is_assembly {
        return Err(invalid(format!(
            "{} shows a part: it is one body, and is always cut.",
            view.label()
        )));
    }
    let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
    let found = sf_assembly::leaves::of_file(&mut generator.library, &path, variant.as_deref());
    session.ext::<DrawCache>().generator = generator;
    let names: Vec<(String, String)> = found
        .map_err(|e| CommandError::new("not_readable", e))?
        .parts
        .into_iter()
        .map(|l| (l.key, l.name))
        .collect();

    let mut rules = SectionParts::of(&view);
    match i.fasteners.as_deref().unwrap_or("") {
        "" => {}
        "whole" => rules.fasteners = true,
        "cut" => rules.fasteners = false,
        other => {
            return Err(invalid(format!(
                "`fasteners` is `whole` or `cut`; `{other}` is not."
            )));
        }
    }
    if i.reset == Some(true) {
        rules.whole.clear();
        rules.cut.clear();
    }
    let keys = |n: Option<Names>| -> Result<Vec<String>, CommandError> {
        n.map(Names::list)
            .unwrap_or_default()
            .iter()
            .map(|x| key_named(&names, x))
            .collect()
    };
    let (whole, cut) = (keys(i.whole)?, keys(i.cut)?);
    if let Some(k) = whole.iter().find(|k| cut.contains(k)) {
        let name = names.iter().find(|(x, _)| x == k).map_or(k, |(_, n)| n);
        return Err(invalid(format!(
            "`{name}` is named both to leave whole and to cut."
        )));
    }
    for k in whole {
        rules.cut.retain(|c| *c != k);
        if !rules.whole.contains(&k) {
            rules.whole.push(k);
        }
    }
    for k in cut {
        rules.whole.retain(|c| *c != k);
        if !rules.cut.contains(&k) {
            rules.cut.push(k);
        }
    }
    let (id, at) = (w.view, w.at);
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == id) {
        rules.put_on(v);
    }
    let b = super::viewfx::redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    let name = |k: &String| {
        // a part by its name; a sub-assembly by the names of the way down to it
        let depth = k.split('/').count();
        names
            .iter()
            .find(|(x, _)| x == k)
            .map(|(_, n)| n.clone())
            .or_else(|| {
                let inside = format!("{k}/");
                let (_, n) = names.iter().find(|(x, _)| x.starts_with(&inside))?;
                Some(n.split('/').take(depth).collect::<Vec<_>>().join("/"))
            })
            .unwrap_or_else(|| k.clone())
    };
    let parts: &[CutPart] = b
        .state
        .get(&id)
        .and_then(|s| s.projection.as_ref())
        .map_or(&[], |p| &p.parts);
    let count = |whole: bool| parts.iter().filter(|p| p.whole == whole).count();
    let out = json!({"view": id, "fasteners": if rules.fasteners { "whole" } else { "cut" },
        "always_whole": rules.whole.iter().map(name).collect::<Vec<_>>(),
        "always_cut": rules.cut.iter().map(name).collect::<Vec<_>>(),
        "drawn_whole": count(true), "drawn_cut": count(false)});
    Ok(effect(&b, out))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.set_section_parts", CommandKind::Write,
        "Choose which components of an assembly a section view (or broken-out section) cuts and which it draws whole. A new section leaves the catalogue's bolts, screws, nuts, washers and pins whole where the plane runs along them, and cuts one the plane runs across; `fasteners: \"cut\"` cuts them all. `whole` names other components to leave whole (a shaft, a key), `cut` names those to cut after all, `reset` forgets both lists. drawing.info lists the components the plane goes through under `parts`, each `cut` or `whole`. Example: {\"view\": \"Section A-A\", \"whole\": [\"shaft:1\"], \"fasteners\": \"whole\"}",
        set_section_parts);
}

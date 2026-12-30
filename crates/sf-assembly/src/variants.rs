//! Which variant of its family table a placed part or sub-assembly is (F13.7): kept on the
//! occurrence, so one file can be placed as `small` here and `wide` there. The assembly builds a
//! copy of the file with that variant's values, features and material; the file is not changed.
//!
//! Everything that asks a placed file something (its body, its material, its properties, what is
//! inside it) reads it through [`read_variant`], so the parts list, the masses, the colours and
//! the drawings all speak of the variant that is placed.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

use crate::commands::{Ref, assembly_id, base_dir, effect, find_occurrence, load, settle, store};
use crate::library::{ComponentError, read_document};
use crate::model::Occurrence;
use crate::rebuild::component_path;

const MODULE: &str = "assembly";

/// The variant a placed part is, when one was chosen.
pub fn variant_of(o: &Occurrence) -> Option<String> {
    o.extra
        .get("variant")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// A file as one variant of its family table (as it is, when none is named), and what in that
/// variant needs a look, in words. The file is not changed.
pub fn read_noted(
    path: &Path,
    variant: Option<&str>,
) -> Result<(Document, Vec<String>), ComponentError> {
    let mut doc = read_document(path)?;
    let Some(v) = variant else {
        return Ok((doc, Vec::new()));
    };
    let notes = match doc.kind {
        DocKind::Part => {
            use sf_part::commands::family::{Family, apply_variant};
            apply_variant(&mut doc.model, v).inspect(|_| {
                // a material typed into the properties speaks of the file's own material, not of
                // the one this variant is made of
                if Family::of(&doc.model).is_some_and(|f| f.material) {
                    for key in ["properties", "property_defs"] {
                        if let Some(p) = doc.model.get_mut(key).and_then(Value::as_object_mut) {
                            p.retain(|k, _| !k.eq_ignore_ascii_case("material"));
                        }
                    }
                }
            })
        }
        DocKind::Assembly => crate::asm_family::apply_variant(&mut doc.model, v),
        other => Err(format!("a {} has no variants", other.as_str())),
    };
    match notes {
        Ok(notes) => Ok((doc, notes)),
        Err(e) => {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            Err(ComponentError(format!("{name}: {e}")))
        }
    }
}

/// [`read_noted`] without the notes.
pub fn read_variant(path: &Path, variant: Option<&str>) -> Result<Document, ComponentError> {
    read_noted(path, variant).map(|(doc, _)| doc)
}

/// What tells two variants of one file apart in a list: the file's key, and the variant after a
/// `#` when there is one.
pub fn variant_key(key: &str, variant: Option<&str>) -> String {
    match variant {
        Some(v) => format!("{key}#{v}"),
        None => key.to_owned(),
    }
}

/// The variants a file can be placed as, by name.
fn names_in(kind: DocKind, model: &Map<String, Value>) -> Vec<String> {
    match kind {
        DocKind::Part => sf_part::commands::family::variant_names(model),
        DocKind::Assembly => crate::asm_family::variant_names(model),
        _ => Vec::new(),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct VariantInput {
    doc: Option<String>,
    /// The placed part or sub-assembly, by id or name.
    occurrence: Ref,
    /// The variant of its family table. Left out: as its file has it.
    variant: Option<String>,
}

fn set_variant(session: &mut Session, i: VariantInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let base = base_dir(session, &doc)?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    let o = &asm.occurrences[at];
    let file = component_path(o, &base)
        .and_then(|p| read_document(&p).ok())
        .filter(|d| matches!(d.kind, DocKind::Part | DocKind::Assembly))
        .ok_or_else(|| {
            CommandError::new(
                "not_a_part",
                format!(
                    "The file of `{}` cannot be read: only a part or an assembly has variants.",
                    o.name
                ),
            )
        })?;
    let names = names_in(file.kind, &file.model);
    if let Some(v) = &i.variant
        && !names.contains(v)
    {
        let set = if file.kind == DocKind::Part {
            "part.family_set on the part"
        } else {
            "assembly.family_set on that assembly"
        };
        return Err(CommandError::new(
            "unknown_variant",
            format!("The file of `{}` has no variant `{v}`.", o.name),
        )
        .with_hint(if names.is_empty() {
            format!("It has no family table: make one with {set}.")
        } else {
            format!("Its variants are: {}.", names.join(", "))
        }));
    }
    let o = &mut asm.occurrences[at];
    match &i.variant {
        Some(v) => {
            o.extra.insert("variant".into(), json!(v));
        }
        None => {
            o.extra.remove("variant");
        }
    }
    let name = o.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let notes = b
        .rebuild
        .occurrences
        .get(at)
        .map_or_else(Vec::new, |s| s.notes.clone());
    let mut out = effect(
        &b,
        json!({"occurrence": name, "variant": i.variant, "variants": names, "notes": notes}),
    );
    for n in notes {
        out = out.with_warning(format!("{name}: {n}"));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct VariantsInput {
    doc: Option<String>,
    /// The placed part, by id or name.
    occurrence: Ref,
}

/// The variants a placed part can be, and the one it is.
fn variants(session: &mut Session, i: VariantsInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let base = base_dir(session, &doc)?;
    let asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    let o = &asm.occurrences[at];
    let names = component_path(o, &base)
        .and_then(|p| read_document(&p).ok())
        .map(|d| names_in(d.kind, &d.model))
        .unwrap_or_default();
    Ok(sf_core::command::Output::new(
        json!({"occurrence": o.name, "variants": names, "current": variant_of(o)}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.variants", CommandKind::Read,
        "List the variants a placed part or sub-assembly can be placed as (the rows of its family table; empty when it has none) and the one it is now (`current`, null for as its file has it). Use it to choose a value for assembly.set_variant.",
        variants);
    r.add(MODULE, "assembly.set_variant", CommandKind::Write,
        "Place a part (or a sub-assembly) as one variant of its family table (see part.family_set and assembly.family_set): the assembly builds this copy with that variant's values, features and material, the file and its other copies stay as they are. Leave `variant` out for as its file has it. The parts list counts each variant as its own part, with its own material and mass. `notes` in the answer says what in the variant did not build. Example: {\"occurrence\": \"block:2\", \"variant\": \"wide\"}",
        set_variant);
}

//! Which variant of a part family a placed part is (F13.7): kept on the occurrence, so one file
//! can be placed as `small` here and `wide` there. The assembly builds a copy of the part with
//! that variant's values; the part file is not changed.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::DocKind;
use sf_core::session::Session;

use crate::commands::{Ref, assembly_id, base_dir, effect, find_occurrence, load, settle, store};
use crate::library::read_document;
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct VariantInput {
    doc: Option<String>,
    /// The placed part, by id or name.
    occurrence: Ref,
    /// The variant of the part's family table. Left out: the part as its file has it.
    variant: Option<String>,
}

fn set_variant(session: &mut Session, i: VariantInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let base = base_dir(session, &doc)?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    let o = &asm.occurrences[at];
    let part = component_path(o, &base)
        .and_then(|p| read_document(&p).ok())
        .filter(|d| d.kind == DocKind::Part)
        .ok_or_else(|| {
            CommandError::new(
                "not_a_part",
                format!("`{}` is not a part: only a part has variants.", o.name),
            )
        })?;
    let names = sf_part::commands::family::variant_names(&part.model);
    if let Some(v) = &i.variant
        && !names.contains(v)
    {
        return Err(CommandError::new(
            "unknown_variant",
            format!("The part of `{}` has no variant `{v}`.", o.name),
        )
        .with_hint(if names.is_empty() {
            "The part has no family table: make one with part.family_set on the part.".to_owned()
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
    Ok(effect(
        &b,
        json!({"occurrence": name, "variant": i.variant, "variants": names}),
    ))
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
        .filter(|d| d.kind == DocKind::Part)
        .map(|d| sf_part::commands::family::variant_names(&d.model))
        .unwrap_or_default();
    Ok(sf_core::command::Output::new(
        json!({"occurrence": o.name, "variants": names, "current": variant_of(o)}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.variants", CommandKind::Read,
        "List the variants a placed part can be placed as (the rows of its family table; empty when the part has none) and the one it is now (`current`, null for the part as its file has it). Use it to choose a value for assembly.set_variant.",
        variants);
    r.add(MODULE, "assembly.set_variant", CommandKind::Write,
        "Place a part as one variant of its family table (see part.family_set): the assembly builds this copy with that variant's values, the part file and its other copies stay as they are. Leave `variant` out for the part as its file has it. The parts list counts each variant as its own part. Example: {\"occurrence\": \"block:2\", \"variant\": \"wide\"}",
        set_variant);
}

//! Sub-assemblies (F13.8b): an assembly placed in an assembly is rebuilt first, with its own
//! constraints solved in its own file, and placed as one rigid body. Made *flexible*, one placed
//! copy of it can stand in a pose of its own: its joints are driven to values kept on that copy
//! (a cylinder out on one side of a machine and in on the other), the file itself unchanged.
//! The parent's constraints reach in: a constraint on a face of a part inside a flexible copy
//! moves that part through the copy's joints (the flexible solve, `crate::flex`).
//!
//! The structured parts list goes down level by level, numbering the items `1`, `1.1`, `1.1.2`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::DocKind;
use sf_core::session::Session;

use crate::bom::property;
use crate::commands::{
    Ref, assembly_id, base_dir, effect, find_occurrence, invalid, load, settle, store,
};
use crate::joint::{CYLINDRICAL, REVOLUTE, SLIDER};
use crate::library::{key_for, read_document};
use crate::model::{Assembly, Occurrence};
use crate::rebuild::{component_path, label_of};
use crate::variants::{read_variant, variant_key, variant_of};

const MODULE: &str = "assembly";

/// Whether a placed sub-assembly is flexible.
pub fn flexible(o: &Occurrence) -> bool {
    o.extra
        .get("flexible")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The joint values a flexible copy stands at, by joint name (empty when it is rigid).
pub fn joint_values(o: &Occurrence) -> Map<String, Value> {
    if !flexible(o) {
        return Map::new();
    }
    o.extra
        .get("joint_values")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// A sub-assembly with its joints moved to these values (joints not named stay as they are).
/// An unknown joint is an error, said in words.
pub fn posed(sub: &mut Assembly, values: &Map<String, Value>) -> Result<(), String> {
    for (name, v) in values {
        let Some(at) = sub.joints.iter().position(|j| &j.name == name) else {
            return Err(format!("it has no joint `{name}` any more"));
        };
        let value = v
            .as_f64()
            .ok_or(format!("the value of `{name}` is not a number"))?;
        let kind = sub.joints[at].kind.clone();
        let (turn, slide) = if kind == SLIDER {
            (None, Some(value))
        } else {
            (Some(value), None)
        };
        crate::joint_commands::pose_joint(sub, at, turn, slide).map_err(|e| e.message.clone())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ the command

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FlexibleInput {
    doc: Option<String>,
    /// The placed sub-assembly, by id or name.
    occurrence: Ref,
    /// True to let this copy stand in a pose of its own, false to make it rigid again (its own
    /// values are forgotten). True when left out.
    flexible: Option<bool>,
    /// A joint of the sub-assembly to move in this copy only.
    joint: Option<String>,
    /// Where that joint stands in this copy: degrees for a turn, mm for a slider.
    value: Option<f64>,
}

fn set_flexible(session: &mut Session, i: FlexibleInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let base = base_dir(session, &doc)?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    let o = &asm.occurrences[at];
    let sub = component_path(o, &base)
        .and_then(|p| read_document(&p).ok())
        .filter(|d| d.kind == DocKind::Assembly)
        .ok_or_else(|| {
            CommandError::new(
                "not_a_subassembly",
                format!(
                    "`{}` is not an assembly: only a placed assembly can be flexible.",
                    o.name
                ),
            )
        })?;
    let sub = Assembly::from_model(&sub.model);
    let on = i.flexible.unwrap_or(true);
    if i.joint.is_some() != i.value.is_some() {
        return Err(invalid("Give `joint` and `value` together."));
    }
    if !on && i.joint.is_some() {
        return Err(invalid("A rigid copy has no joint values of its own."));
    }
    let o = &mut asm.occurrences[at];
    if on {
        o.extra.insert("flexible".into(), json!(true));
    } else {
        o.extra.remove("flexible");
        o.extra.remove("joint_values");
    }
    if let (Some(name), Some(v)) = (&i.joint, i.value) {
        let Some(j) = sub.joints.iter().find(|j| &j.name == name) else {
            let names: Vec<&str> = sub.joints.iter().map(|j| j.name.as_str()).collect();
            return Err(CommandError::new(
                "unknown_joint",
                format!("The sub-assembly has no joint `{name}`."),
            )
            .with_hint(if names.is_empty() {
                "It has no joints: make them in its own file with assembly.joint.".to_owned()
            } else {
                format!("Its joints are: {}.", names.join(", "))
            }));
        };
        if !matches!(j.kind.as_str(), REVOLUTE | SLIDER | CYLINDRICAL) {
            return Err(CommandError::new(
                "not_drivable",
                format!("`{name}` is a {} joint: it has no single value.", j.kind),
            ));
        }
        let range = if j.kind == SLIDER {
            j.slide_limits.or(j.limits)
        } else {
            j.limits
        };
        if !v.is_finite() || range.is_some_and(|[lo, hi]| v < lo - 1e-9 || v > hi + 1e-9) {
            return Err(CommandError::new(
                "outside_limits",
                format!("`{name}` cannot stand at {v}: its limits are {range:?}."),
            ));
        }
        let mut values = joint_values(o);
        values.insert(name.clone(), json!(v));
        o.extra.insert("joint_values".into(), Value::Object(values));
    }
    let (name, values) = (o.name.clone(), joint_values(o));
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"occurrence": name, "flexible": on, "joint_values": values}),
    ))
}

// ------------------------------------------------------------------ the structured list

struct Group {
    path: Option<PathBuf>,
    variant: Option<String>,
    name: String,
    quantity: i64,
    ids: Vec<i64>,
}

fn structured(asm: &Assembly, base: &Path, prefix: &str, level: usize, out: &mut Vec<Value>) {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for o in asm.occurrences.iter().filter(|o| !o.suppressed) {
        let path = component_path(o, base);
        let key = path
            .as_ref()
            .map_or_else(|| label_of(o).to_lowercase(), |p| key_for(p));
        // two variants of one file are two parts
        let variant = variant_of(o);
        let key = variant_key(&key, variant.as_deref());
        if let Some(&g) = index.get(&key) {
            groups[g].quantity += 1;
            groups[g].ids.push(o.id);
            continue;
        }
        let mut name = label_of(o);
        if let Some(i) = name.rfind(':') {
            name.truncate(i);
        }
        index.insert(key, groups.len());
        groups.push(Group {
            path,
            variant,
            name,
            quantity: 1,
            ids: vec![o.id],
        });
    }
    for (k, g) in groups.iter().enumerate() {
        let item = if prefix.is_empty() {
            format!("{}", k + 1)
        } else {
            format!("{prefix}.{}", k + 1)
        };
        let doc = g
            .path
            .as_ref()
            .and_then(|p| read_variant(p, g.variant.as_deref()).ok());
        let kind = doc.as_ref().map_or("part", |d| {
            if d.kind == DocKind::Assembly {
                "assembly"
            } else {
                "part"
            }
        });
        let model = doc.as_ref().map(|d| &d.model);
        let number = property(model, "part_number", &g.name);
        out.push(json!({
            "item": item, "level": level, "quantity": g.quantity, "kind": kind,
            "part_number": match &g.variant {
                Some(v) => format!("{number} [{v}]"),
                None => number,
            },
            "description": property(model, "description", ""),
            "material": property(model, "material", ""),
            "path": g.path.as_ref().map_or_else(String::new, |p| p.display().to_string()),
            "occurrences": g.ids,
        }));
        if let (Some(d), Some(p)) = (&doc, &g.path)
            && d.kind == DocKind::Assembly
            && level < crate::library::MAX_NESTING
        {
            let inner = Assembly::from_model(&d.model);
            let inner_base = std::path::absolute(p)
                .ok()
                .and_then(|a| a.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            structured(&inner, &inner_base, &item, level + 1, out);
        }
    }
}

/// The parts list level by level: each row with its item number (`1.2.1`), its level (1 for what
/// the assembly itself places), how many times it is placed in its parent, and whether it is a
/// part or a sub-assembly, whose own rows follow it.
pub fn structured_rows(asm: &Assembly, base: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    structured(asm, base, "", 1, &mut out);
    out
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.flexible", CommandKind::Write,
        "Make a placed sub-assembly flexible (or rigid again with flexible: false) and move one of its joints in this copy only: the sub-assembly's own file and its other copies stay as they are. A sub-assembly is always rebuilt first, with its own constraints, and placed as one body; in a flexible copy the parent's constraints on faces of the parts inside it also move those parts through the copy's joints (revolute, slider, cylindrical, within their limits), and the values found are kept on the copy. Example: {\"occurrence\": \"cylinder:2\", \"joint\": \"Stroke\", \"value\": 40}",
        set_flexible);
}

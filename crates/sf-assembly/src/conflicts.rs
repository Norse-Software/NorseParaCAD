//! Over-constrained: which constraints fight (F13.8b). When the solver cannot satisfy them all
//! it can say which are left unsatisfied, but the one it gives up on is not always the one to
//! remove. This tries the assembly once without each constraint that shares a component with an
//! unsatisfied one (transitively), and says which of them, taken away alone, lets everything
//! else be satisfied: remove one of those.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{built, compute_asm};

/// The most constraints tried one by one.
pub const MAX_TRIED: usize = 80;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConflictsInput {
    doc: Option<String>,
}

fn conflicts(session: &mut Session, i: ConflictsInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let asm = b.assembly.clone();
    let unsatisfied: Vec<i64> = asm
        .constraints
        .iter()
        .filter(|c| {
            b.rebuild
                .constraint_errors
                .get(&c.id)
                .is_some_and(|e| e.contains("cannot be satisfied"))
        })
        .map(|c| c.id)
        .collect();
    if unsatisfied.is_empty() {
        return Ok(Output::new(json!({
            "doc": doc, "ok": true, "unsatisfied": [], "remove_one_of": [], "tried": [],
            "message": "No constraints fight each other.",
        })));
    }
    // the constraints tied to the unsatisfied ones through the components they share
    let mut touched: Vec<i64> = Vec::new();
    for id in &unsatisfied {
        if let Some(c) = asm.constraint(*id) {
            for o in [c.a.occurrence, c.b.occurrence] {
                if !touched.contains(&o) {
                    touched.push(o);
                }
            }
        }
    }
    loop {
        let before = touched.len();
        for c in asm.constraints.iter().filter(|c| !c.suppressed) {
            let ends = [c.a.occurrence, c.b.occurrence];
            // (what only shares the assembly's own origin is not tied through it)
            let grounded_end = |o: i64| {
                o == crate::datum::ASSEMBLY || asm.occurrence(o).is_some_and(|x| x.grounded)
            };
            if ends
                .iter()
                .any(|o| touched.contains(o) && !grounded_end(*o))
            {
                for o in ends {
                    if !touched.contains(&o) {
                        touched.push(o);
                    }
                }
            }
        }
        if touched.len() == before {
            break;
        }
    }
    let candidates: Vec<i64> = asm
        .constraints
        .iter()
        .filter(|c| !c.suppressed && touched.iter().any(|o| c.uses(*o)))
        .map(|c| c.id)
        .take(MAX_TRIED)
        .collect();
    let mut fixes = Vec::new();
    let mut tried = Vec::new();
    for id in &candidates {
        let mut trial = asm.clone();
        if let Some(c) = trial.constraints.iter_mut().find(|c| c.id == *id) {
            c.suppressed = true;
        }
        let t = compute_asm(session, &doc, trial)?;
        let name = asm
            .constraint(*id)
            .map_or_else(String::new, |c| c.name.clone());
        let solved = t
            .rebuild
            .constraint_errors
            .values()
            .all(|e| !e.contains("cannot be satisfied"));
        tried.push(json!({"constraint": name, "fixes": solved}));
        if solved {
            fixes.push(name);
        }
    }
    let names = |ids: &[i64]| -> Vec<Value> {
        ids.iter()
            .filter_map(|id| asm.constraint(*id))
            .map(|c| json!(c.name))
            .collect()
    };
    let message = if fixes.is_empty() {
        "No single constraint is to blame: more than one has to go, or a distance changed."
            .to_owned()
    } else {
        format!(
            "These fight each other; remove or change one of: {}.",
            fixes.join(", ")
        )
    };
    Ok(Output::new(json!({
        "doc": doc, "ok": false, "unsatisfied": names(&unsatisfied),
        "remove_one_of": fixes, "tried": tried, "message": message,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.conflicts", CommandKind::Read,
        "When the constraints cannot all be satisfied (over-constrained): which fight each other. Tries the assembly without each constraint tied to an unsatisfied one and lists in `remove_one_of` those whose removal alone lets the rest be satisfied, with `unsatisfied` (what the solver gave up on) and every one tried. Nothing is changed. Example: {}",
        conflicts);
}

const MODULE: &str = "assembly";

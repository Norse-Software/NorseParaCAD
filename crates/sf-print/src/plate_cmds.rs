//! Several plates per document: `print.plate_add`, `print.plate_remove`, `print.plate_list`,
//! `print.plate_set` and `print.assign`. A plate has a number (from 1, unique) and a bed (its
//! own, or the same as plate 1's). Every body stands on one plate; its supports, brim, raft and
//! colour regions go with it. Placing, the print check and the export work per plate.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::bodies::body_names;
use crate::commands::{PlateInput, answer, apply_plate, plate_json};
use crate::model::{MAX_PLATES, PlateSpec, Recipe};
use crate::store::{self, invalid};

const MODULE: &str = "print";

/// The plates as the answers give them: number, bed, whether it shares plate 1's bed, and the
/// bodies of the part on it.
pub fn plates_json(recipe: &Recipe, names: &[&str]) -> Value {
    let list: Vec<Value> = recipe
        .plate_numbers()
        .into_iter()
        .map(|n| {
            let bodies: Vec<&str> = names
                .iter()
                .copied()
                .filter(|b| recipe.plate_of(b) == n)
                .collect();
            json!({
                "number": n,
                "bed": plate_json(&recipe.bed_of(n)),
                "own_bed": recipe.has_own_bed(n),
                "same_as_plate_1": n != 1 && !recipe.has_own_bed(n),
                "count": bodies.len(),
                "bodies": bodies,
            })
        })
        .collect();
    Value::Array(list)
}

pub(crate) fn no_plate(n: u32, recipe: &Recipe) -> CommandError {
    CommandError::new("unknown_plate", format!("There is no plate {n}.")).with_hint(format!(
        "Plates: {}. Add one with print.plate_add.",
        recipe
            .plate_numbers()
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocInput {
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddInput {
    doc: Option<String>,
    /// The number of the new plate (2 to 99). The lowest free number when left out.
    number: Option<u32>,
    /// A bed of its own for this plate (`width`, `depth`, `height`, `shape`, `front`; what is
    /// left out is taken from plate 1's bed). Left out: the same bed as plate 1.
    bed: Option<PlateInput>,
}

fn add(s: &mut Session, i: AddInput) -> CommandResult {
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let number = match i.number {
            Some(n) => n,
            None => (2..=MAX_PLATES)
                .find(|n| !r.has_plate(*n))
                .ok_or_else(|| invalid(format!("There are already {MAX_PLATES} plates.")))?,
        };
        if number == 0 || number > MAX_PLATES {
            return Err(invalid(format!(
                "`number` must be from 1 to {MAX_PLATES}, not {number}."
            )));
        }
        if r.has_plate(number) {
            return Err(CommandError::new(
                "plate_exists",
                format!("Plate {number} exists already."),
            )
            .with_hint("Plate numbers are unique; leave `number` out for the next free one."));
        }
        let bed = match &i.bed {
            Some(b) => {
                let mut p = r.plate;
                apply_plate(&mut p, b)?;
                Some(p)
            }
            None => None,
        };
        r.plates.push(PlateSpec { number, bed });
        r.plates.sort_by_key(|p| p.number);
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveInput {
    doc: Option<String>,
    /// The plate to remove (not plate 1).
    number: u32,
    /// Where the bodies on it go (a plate that exists). Without it the plate must be empty.
    move_to: Option<u32>,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let live = body_names(s, i.doc.as_deref())?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        if i.number == 1 {
            return Err(CommandError::new("plate_one", "Plate 1 cannot be removed.")
                .with_hint("Every document has a plate 1."));
        }
        if !r.has_plate(i.number) {
            return Err(no_plate(i.number, r));
        }
        let here: Vec<String> = live
            .iter()
            .filter(|b| r.plate_of(b) == i.number)
            .cloned()
            .collect();
        let target = match i.move_to {
            Some(t) => {
                if t == i.number || !r.has_plate(t) {
                    return Err(no_plate(t, r));
                }
                Some(t)
            }
            None if here.is_empty() => None,
            None => {
                return Err(CommandError::new(
                    "plate_not_empty",
                    format!(
                        "Plate {} still has bodies on it: {}.",
                        i.number,
                        here.join(", ")
                    ),
                )
                .with_hint("Move them with print.assign, or give `move_to`."));
            }
        };
        // bodies the part no longer has go with the others (to plate 1 when nothing is said)
        for b in r.bodies.iter_mut().filter(|b| b.plate == i.number) {
            b.plate = target.unwrap_or(1);
        }
        r.plates.retain(|p| p.number != i.number);
        Ok(())
    })?;
    answer(s, Some(&id))
}

fn list(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, recipe, exists) = store::load(s, i.doc.as_deref())?;
    let names = body_names(s, Some(&id))?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let plates = plates_json(&recipe, &refs);
    Ok(Output::new(json!({
        "doc": id,
        "exists": exists,
        "count": plates.as_array().map_or(0, Vec::len),
        "plates": plates,
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    doc: Option<String>,
    /// The plate to change.
    number: u32,
    /// The bed (`width`, `depth`, `height`, `shape`, `front`; what is left out stays). For
    /// plate 1 this is print.set_plate.
    bed: Option<PlateInput>,
    /// Use plate 1's bed (not for plate 1).
    same_as_plate_1: Option<bool>,
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    if i.bed.is_none() && i.same_as_plate_1.is_none() {
        return Err(invalid("Say `bed` or `same_as_plate_1`."));
    }
    if i.bed.is_some() && i.same_as_plate_1 == Some(true) {
        return Err(invalid("Give `bed` or `same_as_plate_1: true`, not both."));
    }
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        if !r.has_plate(i.number) {
            return Err(no_plate(i.number, r));
        }
        if i.number == 1 {
            if i.same_as_plate_1 == Some(true) {
                return Err(invalid("Plate 1 is the reference: it has no other bed."));
            }
            if let Some(b) = &i.bed {
                apply_plate(&mut r.plate, b)?;
            }
            return Ok(());
        }
        let mut bed = Some(r.bed_of(i.number));
        if i.same_as_plate_1 == Some(true) {
            bed = None;
        }
        if let (Some(b), Some(p)) = (&i.bed, bed.as_mut()) {
            apply_plate(p, b)?;
        }
        if let Some(sp) = r.plates.iter_mut().find(|p| p.number == i.number) {
            sp.bed = bed;
        }
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignInput {
    doc: Option<String>,
    /// The body (its name in the part); may be left out when the part has one body.
    body: Option<String>,
    /// A support by its id (print.support_list): it follows its body, so this assigns that body.
    support: Option<u32>,
    /// The plate (a number that exists) the body, its supports, brim, raft and colour regions
    /// stand on from now on.
    plate: u32,
}

fn assign(s: &mut Session, i: AssignInput) -> CommandResult {
    let names = body_names(s, i.doc.as_deref())?;
    let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
    let body = match (&i.body, i.support) {
        (Some(_), Some(_)) => return Err(invalid("Give `body` or `support`, not both.")),
        (None, Some(id)) => recipe
            .supports
            .iter()
            .find(|sp| sp.id == id)
            .map(|sp| sp.body.clone())
            .ok_or_else(|| {
                CommandError::new("unknown_support", format!("There is no support {id}."))
            })?,
        (b, None) => crate::commands::which_body(&names, b.as_deref())?,
    };
    if !recipe.has_plate(i.plate) {
        return Err(no_plate(i.plate, &recipe));
    }
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        r.plan_mut(&body).plate = i.plate;
        Ok(())
    })?;
    answer(s, Some(&id))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.plate_add",
        CommandKind::Write,
        "Add a plate to the print recipe, so parts can be split over several plates (each is exported as its own 3MF). `number` (2 to 99; the lowest free one when left out); `bed` gives it a bed of its own (`width`, `depth`, `height`, `shape`, `front`; what is left out comes from plate 1), without it the plate has the same bed as plate 1. Move bodies onto it with print.assign. Example: {\"bed\": {\"width\": 180, \"depth\": 180}}.",
        add,
    );
    r.add(
        MODULE,
        "print.plate_remove",
        CommandKind::Write,
        "Remove a plate (not plate 1). Refused while bodies are on it unless `move_to` names a plate they go to. Plate numbers of the others stay as they are. Example: {\"number\": 2}.",
        remove,
    );
    r.add(
        MODULE,
        "print.plate_list",
        CommandKind::Read,
        "List the plates: number, bed, whether it shares plate 1's bed, and the bodies on it. A document without extra plates has plate 1 only. Example: {}.",
        list,
    );
    r.add(
        MODULE,
        "print.plate_set",
        CommandKind::Write,
        "Change the bed of a plate: `bed` (`width`, `depth`, `height`, `shape`, `front`; what is left out stays) or `same_as_plate_1: true`. For plate 1 this is print.set_plate. Bodies outside the bed of their plate are reported by print.check. Example: {\"number\": 2, \"bed\": {\"shape\": \"round\"}}.",
        set,
    );
    r.add(
        MODULE,
        "print.assign",
        CommandKind::Write,
        "Put a body on a plate (`plate`, a number that exists; see print.plate_add). Its supports, brim, raft and colour regions follow it; `support` (an id) assigns the body that support belongs to. Its place on the plate (`at`) is kept: set it with print.place on the new plate. Bodies on different plates never overlap. Example: {\"body\": \"Solid2\", \"plate\": 2}.",
        assign,
    );
}

//! Assembly instructions from an exploded view: the order the parts go together in, one step at
//! a time, each with a note, and how far the exploded view is played for the picture of a step.
//!
//! An exploded view takes an assembly apart in its playing order (see [`crate::explode`]), so the
//! assembly order is that order turned round: the step that came off last goes on first. With
//! `n` steps in playing order, assembly step `k` (from 1) is exploded step `j = n - k` (from 0).
//! Its picture shows the view played to `t = (j + 1) / n`: every step up to and including that one
//! has pulled its parts away, the later ones (already fitted) have not, so the parts of this step
//! are the ones standing off with their trail. The note of a step is kept on the exploded step
//! (`note`), so it travels with the file, is undone with the rest, and follows the step when the
//! view is reordered.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::commands::{Ref, assembly_id, invalid};
use crate::explode::{Explosion, Explosions, Step};

const MODULE: &str = "presentation";
/// The key on an exploded step that holds its note.
pub const NOTE_KEY: &str = "note";

/// One step of the assembly instructions.
#[derive(Debug, Clone, PartialEq)]
pub struct AssemblyStep {
    /// The place in the assembly order, from 1.
    pub number: usize,
    /// The id of the exploded step it is.
    pub step: i64,
    /// The components fitted in this step (occurrence names).
    pub components: Vec<String>,
    /// What the person wrote for the step; empty for none.
    pub note: String,
    /// How far the exploded view is played for the step's picture (0 assembled, 1 apart).
    pub t: f64,
    /// The number of the exploded step in playing order (from 1): the trail its picture draws.
    pub trail: usize,
}

impl AssemblyStep {
    /// The line written under the step's picture: `Step 2: fit bolt:1, bolt:2. <note>`.
    pub fn text(&self) -> String {
        let fit = if self.components.is_empty() {
            "nothing to fit".to_owned()
        } else {
            format!("fit {}", self.components.join(", "))
        };
        if self.note.trim().is_empty() {
            format!("Step {}: {fit}.", self.number)
        } else {
            format!("Step {}: {fit}. {}", self.number, self.note.trim())
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"number": self.number, "step": self.step, "components": self.components,
               "note": self.note, "t": self.t, "trail": self.trail, "text": self.text()})
    }
}

/// The note of an exploded step (empty for none).
pub fn note_of(step: &Step) -> String {
    step.extra
        .get(NOTE_KEY)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// Write the note of an exploded step; an empty text takes it off.
pub fn set_note(step: &mut Step, note: &str) {
    if note.trim().is_empty() {
        step.extra.remove(NOTE_KEY);
    } else {
        step.extra.insert(NOTE_KEY.into(), json!(note.trim()));
    }
}

/// The assembly instructions of an exploded view: its steps turned round.
pub fn assembly_order(explosion: &Explosion) -> Vec<AssemblyStep> {
    let sorted = explosion.sorted();
    let n = sorted.len();
    (1..=n)
        .map(|k| {
            let j = n - k;
            let s = sorted[j];
            AssemblyStep {
                number: k,
                step: s.id,
                components: s.components.clone(),
                note: note_of(s),
                t: (j + 1) as f64 / n as f64,
                trail: j + 1,
            }
        })
        .collect()
}

// ------------------------------------------------------------------ the commands

fn explosions(session: &Session, doc: &str) -> Result<Explosions, CommandError> {
    Ok(Explosions::from_model(
        &session.entry(Some(doc))?.1.doc.model,
    ))
}

fn find(ex: &Explosions, which: &Ref) -> Result<usize, CommandError> {
    ex.list
        .iter()
        .position(|e| match which {
            Ref::Id(i) => e.id == *i,
            Ref::Name(n) => e.name.to_lowercase() == n.trim().to_lowercase(),
        })
        .ok_or_else(|| {
            let names: Vec<String> = ex.list.iter().map(|e| e.name.clone()).collect();
            CommandError::new(
                "unknown_explosion",
                format!("There is no exploded view `{which}`."),
            )
            .with_hint(if names.is_empty() {
                "The assembly has no exploded view yet: make one with explode.new and explode.add_step.".to_owned()
            } else {
                format!("The exploded views are: {}.", names.join(", "))
            })
        })
}

fn order_json(doc: &str, e: &Explosion) -> Value {
    let steps = assembly_order(e);
    json!({"doc": doc, "explosion": e.id, "name": e.name, "step_count": steps.len(),
           "steps": steps.iter().map(AssemblyStep::to_json).collect::<Vec<_>>()})
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StepsInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// The exploded view, by id or name.
    explosion: Ref,
}

fn steps(session: &mut Session, i: StepsInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    Ok(Output::new(order_json(&doc, &ex.list[at])))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoteInput {
    /// The assembly's document id. The active document when left out.
    doc: Option<String>,
    /// The exploded view, by id or name.
    explosion: Ref,
    /// The assembly step, from 1 (the order of presentation.steps: the reverse of the exploded order).
    number: usize,
    /// What to write for the step. An empty text takes the note off.
    note: String,
}

fn set_step_note(session: &mut Session, i: NoteInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut ex = explosions(session, &doc)?;
    let at = find(&ex, &i.explosion)?;
    let order = assembly_order(&ex.list[at]);
    let Some(step) = order.iter().find(|s| s.number == i.number) else {
        return Err(invalid(if order.is_empty() {
            format!(
                "The exploded view `{}` has no steps yet, so it has no assembly step {}.",
                ex.list[at].name, i.number
            )
        } else {
            format!(
                "There is no assembly step {}: the steps are 1 to {}.",
                i.number,
                order.len()
            )
        }));
    };
    let id = step.step;
    if let Some(s) = ex.list[at].steps.iter_mut().find(|s| s.id == id) {
        set_note(s, &i.note);
    }
    ex.write_into(&mut session.document_mut(Some(&doc))?.model);
    Ok(Output::new(order_json(&doc, &ex.list[at])))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "presentation.steps", CommandKind::Read,
        "The assembly instructions of an exploded view: its steps turned round (the step that comes off last goes on first), each with its number, the components it fits, its note, the parameter t its picture is played to and the trail it shows, and a line of text for the step.",
        steps);
    r.add(MODULE, "presentation.set_note", CommandKind::Write,
        "Write the note of an assembly step (its number from presentation.steps). The note is kept on the exploded step and written under the step's picture by drawing.add_assembly_steps. An empty note takes it off.",
        set_step_note);
}

//! The assembly instructions of an exploded view on a sheet: one picture per assembly step.
//!
//! `drawing.add_assembly_steps` reads the exploded view's steps turned round (see
//! `sf_assembly::presentation`), and puts one view per step on the sheet in a grid, in reading
//! order (left to right, then down). Each is the exploded view played to the step's `t`, so the
//! parts of that step stand off while the steps before it (in assembly order) are fitted, and only
//! that step's trail is drawn. The view is called `STEP n`, and the step's text (what it fits and
//! its note) is written under it. The scale, when not given, is the largest standard one at which
//! the widest picture fits its cell.

use super::*;
use crate::flatview::TRAIL_KEY;
use crate::fx::ViewFx;
use crate::layout::{LABEL_ROOM, SCALES};
use sf_assembly::presentation::{AssemblyStep, assembly_order};

/// Room under a picture for its label and the line of text, in millimetres on the sheet.
const TEXT_ROOM: f64 = LABEL_ROOM + 8.0;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StepsInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The assembly: a file, relative to the project folder or absolute.
    file: String,
    /// The exploded view of the assembly, by name (or id).
    explosion: String,
    /// The direction the pictures look from: `iso` when left out (also `front`, `top`, `right`, `left`, `back`, `bottom`).
    orientation: Option<String>,
    /// 1 is full size. The largest standard scale at which every picture fits its cell when left out.
    scale: Option<f64>,
    /// How many pictures in a row (a whole number, at least 1). As many as make the grid about square when left out.
    columns: Option<f64>,
    /// `visible` (only what can be seen) or `hidden` (hidden lines dashed). The sheet's when left out.
    display: Option<String>,
    /// Write each step's text (what it fits and its note) under its picture. True when left out.
    notes: Option<bool>,
}

/// The centre of each cell of a grid of `n` pictures in `columns` columns over the box
/// `(x0, y0, x1, y1)`, in reading order, and the size of a cell.
pub(crate) fn grid(
    area: (f64, f64, f64, f64),
    n: usize,
    columns: usize,
) -> (Vec<(f64, f64)>, (f64, f64)) {
    let columns = columns.clamp(1, n.max(1));
    let rows = n.div_ceil(columns).max(1);
    let cw = (area.2 - area.0) / columns as f64;
    let ch = (area.3 - area.1) / rows as f64;
    let centres = (0..n)
        .map(|k| {
            let (c, r) = (k % columns, k / columns);
            (
                area.0 + cw * (c as f64 + 0.5),
                area.3 - ch * (r as f64 + 0.5),
            )
        })
        .collect();
    (centres, (cw, ch))
}

fn step_view(step: &AssemblyStep, explosion: &str, base: &View) -> View {
    let mut v = base.clone();
    v.name = format!("STEP {}", step.number);
    v.set_fx(&ViewFx {
        exploded: Some((explosion.to_owned(), step.t)),
        ..ViewFx::default()
    });
    v.extra.insert(TRAIL_KEY.to_owned(), json!([step.trail]));
    v
}

fn add_assembly_steps(session: &mut Session, i: StepsInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    if i.scale.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
        return Err(invalid("`scale` must be more than zero (1 is full size)."));
    }
    if i.columns
        .is_some_and(|c| !(c.is_finite() && c >= 1.0 && c.fract() == 0.0))
    {
        return Err(invalid("`columns` is a whole number, at least 1."));
    }
    if let Some(dp) = &i.display
        && dp != "visible"
        && dp != "hidden"
    {
        return Err(invalid("`display` is `visible` or `hidden`."));
    }
    let orientation = i.orientation.clone().unwrap_or_else(|| "iso".to_owned());
    if crate::hlr::orientation(&orientation).is_none() {
        let names: Vec<&str> = crate::hlr::ORIENTATIONS.iter().map(|o| o.0).collect();
        return Err(invalid(format!("There is no direction `{orientation}`."))
            .with_hint(format!("The directions are: {}.", names.join(", "))));
    }
    // the assembly and its exploded view are looked at first, so a mistake changes nothing
    let target = session.resolve_path(&i.file, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give an assembly file, relative to the project folder or absolute."));
    }
    let document = sf_assembly::read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?;
    if document.kind != DocKind::Assembly {
        return Err(CommandError::new(
            "not_an_assembly",
            format!(
                "{} is a {}, not an assembly.",
                target.display(),
                document.kind.as_str()
            ),
        )
        .with_hint("Only an assembly has exploded views and assembly steps."));
    }
    let explosions = sf_assembly::explode::Explosions::from_model(&document.model);
    let wanted = i.explosion.trim().to_lowercase();
    let Some(explosion) = explosions
        .list
        .iter()
        .find(|e| e.name.to_lowercase() == wanted || e.id.to_string() == wanted)
    else {
        let names: Vec<String> = explosions.list.iter().map(|e| e.name.clone()).collect();
        return Err(CommandError::new(
            "unknown_explosion",
            format!(
                "The assembly has no exploded view called `{}`.",
                i.explosion
            ),
        )
        .with_hint(if names.is_empty() {
            "It has none yet: make one with explode.new and explode.add_step.".to_owned()
        } else {
            format!("It has: {}.", names.join(", "))
        }));
    };
    let steps = assembly_order(explosion);
    if steps.is_empty() {
        return Err(CommandError::new(
            "no_steps",
            format!("The exploded view `{}` has no steps.", explosion.name),
        )
        .with_hint(
            "Add steps with explode.add_step (or explode.auto); each becomes an assembly step.",
        ));
    }
    let name = explosion.name.clone();

    let (_, _) = built(session, Some(&doc))?;
    let old = load(session, &doc)?;
    let mut d = old.clone();
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let sheet = &d.sheets[at];
    if let Some(taken) = steps
        .iter()
        .map(|s| format!("STEP {}", s.number))
        .find(|n| sheet.views.iter().any(|v| &v.name == n))
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A view is already called `{taken}`."),
        )
        .with_hint("Put the steps on a sheet of their own (drawing.add_sheet), or take the old pictures off."));
    }
    // the grid: the frame above the title block
    let (w, h) = sheet.extent();
    let frame = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |b| b.frame(w, h));
    let reserve = d
        .title_blocks
        .get(&sheet.title_block)
        .map_or(0.0, |t| t.height);
    let area = (frame.0, frame.1 + reserve, frame.2, frame.3);
    let n = steps.len();
    let columns = i
        .columns
        .map_or_else(|| (n as f64).sqrt().ceil() as usize, |c| c as usize);
    let (centres, (cw, ch)) = grid(area, n, columns);
    let mut base = View::new(BASE);
    base.reference = file_ref(session, &doc, &i.file)?;
    base.orientation = orientation;
    base.display = i.display.clone().unwrap_or_default();
    base.scale = i.scale.unwrap_or(1.0);
    let mut ids = Vec::new();
    for (s, c) in steps.iter().zip(&centres) {
        let mut v = step_view(s, &name, &base);
        v.id = d.new_id();
        // the picture sits above the room for its label and text
        (v.x, v.y) = (c.0, c.1 + TEXT_ROOM / 2.0);
        ids.push(v.id);
        d.sheets[at].views.push(v);
    }
    store(session, &doc, &d)?;
    let mut b = settle(session, &doc, false)?;
    let failed: Vec<String> = ids
        .iter()
        .filter_map(|id| b.state.get(id))
        .map(|s| s.error.clone())
        .filter(|e| !e.is_empty())
        .collect();
    if let Some(e) = failed.first() {
        store(session, &doc, &old)?;
        settle(session, &doc, false)?;
        return Err(CommandError::new(
            "view_not_drawn",
            format!("The steps could not be drawn: {e}."),
        )
        .with_hint("Nothing was changed."));
    }
    let size = |b: &Built, id: i64| {
        b.state
            .get(&id)
            .and_then(|s| s.projection.as_ref())
            .map_or((0.0, 0.0), |p| (p.width(), p.height()))
    };
    let mut scale = base.scale;
    if i.scale.is_none() {
        // drawn at full size first: the largest standard scale at which every picture fits
        let (mw, mh) = ids.iter().fold((0.0_f64, 0.0_f64), |m, id| {
            let (pw, ph) = size(&b, *id);
            (m.0.max(pw), m.1.max(ph))
        });
        let room = ((cw - 6.0).max(1.0), (ch - TEXT_ROOM - 4.0).max(1.0));
        scale = SCALES
            .iter()
            .copied()
            .find(|s| mw * s <= room.0 && mh * s <= room.1)
            .unwrap_or(SCALES[SCALES.len() - 1]);
        if (scale - 1.0).abs() > 1e-12 {
            let mut d2 = b.drawing.clone();
            for v in d2.sheets[at].views.iter_mut() {
                if ids.contains(&v.id) {
                    v.scale = scale;
                }
            }
            store(session, &doc, &d2)?;
            forget_lines(session, &doc, &ids)?;
            b = settle(session, &doc, false)?;
        }
    }
    // the text of each step under its picture, from its lower left corner
    let mut notes = Vec::new();
    if i.notes.unwrap_or(true) {
        let mut d2 = b.drawing.clone();
        for (s, id) in steps.iter().zip(&ids) {
            let (pw, ph) = size(&b, *id);
            let mut note = Annotation::new(NOTE);
            note.id = d2.new_id();
            note.view = *id;
            note.points = vec![vec![-pw / 2.0, -ph / 2.0 - LABEL_ROOM - 4.0]];
            note.offset = vec![0.0, 0.0];
            note.text = s.text();
            notes.push(note.id);
            d2.sheets[at].annotations.push(note);
        }
        store(session, &doc, &d2)?;
        b = settle(session, &doc, false)?;
    }
    let listed: Vec<Value> = steps
        .iter()
        .zip(&ids)
        .map(|(s, id)| {
            let mut v = s.to_json();
            v["view"] = json!(id);
            v
        })
        .collect();
    Ok(effect(
        &b,
        json!({"views": ids, "notes": notes, "scale": scale, "columns": columns.clamp(1, n),
               "explosion": name, "steps": listed}),
    ))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.add_assembly_steps", CommandKind::Write,
        "Put the assembly instructions of an exploded view on the sheet: one picture per assembly step (the exploded steps turned round), in a grid in reading order. Each picture is the exploded view played to that step, with only that step's trail, called STEP n, with the step's text (what it fits and its note from presentation.set_note) under it.",
        add_assembly_steps);
}

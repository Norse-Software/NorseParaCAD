//! The flat pattern of a sheet-metal part on a drawing, and its bend table.
//!
//! `drawing.add_flat_pattern_view` puts the flat blank of a sheet-metal part on the sheet, seen
//! from above (see `crate::flatview`). `drawing.add_bend_table` lists the bends of such a view in
//! a table: a tag for each (`B1`, `B2`, ... in the order the part made them), the direction it
//! folds (up or down), the angle, the inside radius, the K-factor, the bend allowance and the
//! length of the bend line. The tag is written beside the middle of the bend line in the view and
//! the bend line itself is drawn as a thin chain line; both belong to the table, so taking the
//! table off takes them too. The numbers come from the part's own flat pattern (the bend
//! allowance is `angle x (radius + K x thickness)`, the angle in radians), read when the table is
//! made.

use super::markup::{Work, point_json};
use super::*;
use crate::flatview::{FLAT_KEY, flat_pattern_of, is_flat};
use crate::hlr::{camera, to_paper};
use crate::layout::fit_scale;
use crate::model::{CENTRELINE, Table, fitted_widths, trim};

/// The kind of a bend table.
pub const BEND_TABLE: &str = "bend";
/// How far from the middle of its bend line a tag is written, in millimetres on the sheet.
const TAG_LEAN: f64 = 2.0;

/// A number as a table says it: two decimals at most, no trailing zeros, no minus zero.
fn num(v: f64) -> String {
    if v.abs() < 0.005 {
        "0".to_owned()
    } else {
        trim(v)
    }
}

fn no_flat(e: String) -> CommandError {
    CommandError::new("no_flat_pattern", e).with_hint(
        "Give a sheet-metal part: one with a sheet base (feature.add_sheet_base) and its flanges or bends.",
    )
}

/// The view's model file, as the drawing finds it.
fn model_path(w: &Work) -> Result<PathBuf, CommandError> {
    let sheet = w.sheet()?;
    let view = w.view()?;
    let origin = w
        .prior
        .drawing
        .view_model(sheet, view)
        .ok_or_else(|| invalid("The view shows no model."))?;
    origin
        .reference
        .resolve(&w.prior.base)
        .filter(|p| p.exists())
        .ok_or_else(|| invalid("The view's model file cannot be found."))
}

// ------------------------------------------------------------------ the flat view

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FlatViewInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The sheet-metal part: a file, relative to the project folder or absolute.
    file: String,
    /// Where the middle of the view goes on the sheet, in millimetres from its lower left corner. The middle of the frame when left out.
    at: Option<[f64; 2]>,
    /// 1 is full size. The largest standard scale at which the blank fills at most half the frame when left out.
    scale: Option<f64>,
    /// `visible` (only what can be seen) or `hidden` (hidden lines dashed). The sheet's when left out.
    display: Option<String>,
    /// The view's name. `Flat Pattern` when left out.
    name: Option<String>,
}

fn add_flat_pattern_view(session: &mut Session, i: FlatViewInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    if let Some(p) = i.at {
        finite2("`at`", p)?;
    }
    if i.scale.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
        return Err(invalid("`scale` must be more than zero (1 is full size)."));
    }
    if let Some(dp) = &i.display
        && dp != "visible"
        && dp != "hidden"
    {
        return Err(invalid("`display` is `visible` or `hidden`."));
    }
    // the part is asked for its flat pattern first, so a part with none changes nothing
    let target = session.resolve_path(&i.file, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give a sheet-metal part file, relative to the project folder or absolute."));
    }
    let flat = flat_pattern_of(&target, None).map_err(no_flat)?;
    let (bw, bh) = (
        flat["blank"]["width"].as_f64().unwrap_or(0.0),
        flat["blank"]["height"].as_f64().unwrap_or(0.0),
    );
    let (_, _) = built(session, Some(&doc))?;
    let old = load(session, &doc)?;
    let mut d = old.clone();
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let name = i.name.clone().unwrap_or_else(|| "Flat Pattern".to_owned());
    if d.sheets[at].views.iter().any(|x| x.name == name) {
        return Err(CommandError::new(
            "name_taken",
            format!("A view is already called `{name}`."),
        ));
    }
    let sheet = &d.sheets[at];
    let (w, h) = sheet.extent();
    let frame = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |b| b.frame(w, h));
    let scale = i
        .scale
        .unwrap_or_else(|| fit_scale(frame.2 - frame.0, frame.3 - frame.1, bw, bh, 0.5));
    let mut v = View::new(BASE);
    v.reference = file_ref(session, &doc, &i.file)?;
    v.orientation = "top".to_owned();
    v.scale = scale;
    v.display = i.display.clone().unwrap_or_default();
    v.name = name;
    (v.x, v.y) = i.at.map_or(frame_middle(&d, sheet), |p| (p[0], p[1]));
    v.extra.insert(FLAT_KEY.to_owned(), json!(true));
    v.id = d.new_id();
    let id = v.id;
    d.sheets[at].views.push(v);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    if let Some(e) = b
        .state
        .get(&id)
        .map(|s| s.error.clone())
        .filter(|e| !e.is_empty())
    {
        store(session, &doc, &old)?;
        settle(session, &doc, false)?;
        return Err(CommandError::new(
            "view_not_drawn",
            format!("The flat pattern could not be drawn: {e}."),
        )
        .with_hint("Nothing was changed."));
    }
    Ok(effect(
        &b,
        json!({"view": id, "scale": scale, "blank": flat["blank"].clone(),
               "bend_count": flat["bend_count"].clone()}),
    ))
}

// ------------------------------------------------------------------ the table

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BendTableInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The flat-pattern view (drawing.add_flat_pattern_view) whose bends are listed.
    view: Ref,
    /// Where the table goes on the sheet, in millimetres from its lower left corner. The top right of the frame, under any table already there, when left out.
    at: Option<[f64; 2]>,
    /// Which corner of the table `at` is: `bottom-left` (the default with `at`), `bottom-right`, `top-right` (the default without), `top-left`.
    corner: Option<String>,
    /// The title row. `BEND TABLE` when left out; an empty text leaves the row out.
    title: Option<String>,
    /// Write each bend's tag beside the middle of its bend line. True when left out.
    tags: Option<bool>,
    /// Draw the bend lines on the flat pattern as thin chain lines. True when left out.
    bend_lines: Option<bool>,
}

/// One bend of a flat pattern as the table has it.
struct BendRow {
    tag: String,
    direction: String,
    angle: f64,
    radius: f64,
    k: f64,
    allowance: f64,
    length: f64,
    from: [f64; 2],
    to: [f64; 2],
}

fn pair(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0)]
}

/// The bends of a flat-pattern answer, in the order the part made them.
fn bends_of(flat: &Value) -> Vec<BendRow> {
    let k = flat["sheet"]["k_factor"].as_f64().unwrap_or(0.0);
    flat["bend_lines"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|b| BendRow {
                    tag: format!("B{}", b["bend"].as_u64().unwrap_or(0)),
                    direction: b["direction"].as_str().unwrap_or("").to_uppercase(),
                    angle: b["angle"].as_f64().unwrap_or(0.0),
                    radius: b["radius"].as_f64().unwrap_or(0.0),
                    k,
                    allowance: b["allowance"].as_f64().unwrap_or(0.0),
                    length: b["length"].as_f64().unwrap_or(0.0),
                    from: pair(&b["from"]),
                    to: pair(&b["to"]),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn add_bend_table(session: &mut Session, i: BendTableInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let view = w.view()?.clone();
    let origin = {
        let sheet = w.sheet()?;
        w.prior.drawing.view_model(sheet, &view).cloned()
    };
    if !origin.as_ref().is_some_and(is_flat) {
        return Err(CommandError::new(
            "not_a_flat_pattern",
            format!("{} does not show a flat pattern.", view.label()),
        )
        .with_hint("Put the part on the sheet flat with drawing.add_flat_pattern_view and list the bends of that view."));
    }
    let path = model_path(&w)?;
    let flat =
        flat_pattern_of(&path, origin.as_ref().and_then(|o| o.variant())).map_err(no_flat)?;
    let bends = bends_of(&flat);
    if bends.is_empty() {
        return Err(CommandError::new(
            "no_bend",
            format!("The flat pattern in {} has no bends.", view.label()),
        )
        .with_hint("A sheet with flanges, hems or bends has bend lines; a plain plate has none."));
    }
    let scale = w.scale()?;
    let (centre, (direction, up)) = {
        let sheet = w.sheet()?;
        (
            w.projection()?.centre,
            resolved_orientation(&w.prior.drawing, sheet, &view),
        )
    };
    let frame = camera(direction, up);
    let z = flat["z"].as_f64().unwrap_or(0.0)
        + flat["sheet"]["thickness"].as_f64().unwrap_or(0.0) * 0.5;
    // a point of the flat pattern on the view's paper, in millimetres from its middle
    let paper = |p: [f64; 2]| {
        let q = to_paper([p[0], p[1], z], &frame, centre);
        (q.0 * scale, q.1 * scale)
    };
    let columns: Vec<String> = [
        "TAG",
        "DIRECTION",
        "ANGLE",
        "RADIUS",
        "K-FACTOR",
        "ALLOWANCE",
        "LENGTH",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let rows: Vec<Vec<String>> = bends
        .iter()
        .map(|b| {
            vec![
                b.tag.clone(),
                b.direction.clone(),
                format!("{}\u{b0}", num(b.angle)),
                num(b.radius),
                num(b.k),
                num(b.allowance),
                num(b.length),
            ]
        })
        .collect();
    let mut t = Table::new(BEND_TABLE);
    t.title = i.title.unwrap_or_else(|| "BEND TABLE".to_owned());
    t.view = w.view;
    t.widths = fitted_widths(&columns, &rows, t.text_height);
    t.columns = columns;
    t.rows = rows.clone();
    // where it goes: as asked, or the top right of the frame under the tables there
    let spot = match i.at {
        Some(a) => {
            finite2("`at`", a)?;
            (a[0], a[1])
        }
        None => {
            let sheet = &w.d.sheets[w.at];
            let (sw, sh) = sheet.extent();
            let f =
                w.d.borders
                    .get(&sheet.border)
                    .map_or((10.0, 10.0, sw - 10.0, sh - 10.0), |b| b.frame(sw, sh));
            let used: f64 = sheet.tables.iter().map(|t| t.height() + 4.0).sum();
            (f.2, f.3 - used)
        }
    };
    let corner = i.corner.clone().unwrap_or_else(|| {
        if i.at.is_some() {
            "bottom-left"
        } else {
            "top-right"
        }
        .to_owned()
    });
    if !["bottom-right", "bottom-left", "top-right", "top-left"].contains(&corner.as_str()) {
        return Err(invalid(
            "The corner is `bottom-right`, `bottom-left`, `top-right` or `top-left`.",
        ));
    }
    t.id = w.d.new_id();
    (t.x, t.y) = spot;
    t.corner = corner;
    let id = t.id;
    w.d.sheets[w.at].tables.push(t);
    let mut tags = Vec::new();
    let mut lines = Vec::new();
    for b in &bends {
        let (a, e) = (paper(b.from), paper(b.to));
        if i.bend_lines.unwrap_or(true) {
            let mut n = Annotation::new(CENTRELINE);
            n.id = w.d.new_id();
            n.view = w.view;
            n.points = vec![vec![a.0, a.1], vec![e.0, e.1]];
            n.shape = "line".to_owned();
            n.owner = id;
            lines.push(n.id);
            w.d.sheets[w.at].annotations.push(n);
        }
        if i.tags.unwrap_or(true) {
            // beside the middle of the bend line, off to its left as it runs
            let mid = ((a.0 + e.0) / 2.0, (a.1 + e.1) / 2.0);
            let len = (e.0 - a.0).hypot(e.1 - a.1).max(1e-9);
            let side = (-(e.1 - a.1) / len, (e.0 - a.0) / len);
            let mut note = Annotation::new(NOTE);
            note.id = w.d.new_id();
            note.view = w.view;
            note.points = vec![vec![mid.0, mid.1]];
            note.offset = vec![side.0 * TAG_LEAN, side.1 * TAG_LEAN];
            note.text = b.tag.clone();
            note.owner = id;
            tags.push(note.id);
            w.d.sheets[w.at].annotations.push(note);
        }
    }
    let listed: Vec<Value> = bends
        .iter()
        .map(|b| {
            json!({"tag": b.tag, "direction": b.direction.to_lowercase(), "angle": b.angle,
                   "radius": b.radius, "k_factor": b.k, "allowance": b.allowance,
                   "length": b.length, "from": point_json(paper(b.from)),
                   "to": point_json(paper(b.to))})
        })
        .collect();
    let thickness = flat["sheet"]["thickness"].clone();
    let at = w.at;
    w.finish(session, |b| {
        let table = b.drawing.sheets[at].table(id).map_or(Value::Null, |t| {
            json!({"id": t.id, "kind": t.kind, "title": t.title, "at": [t.x, t.y],
                   "corner": t.corner, "columns": t.columns, "rows": t.rows,
                   "size": [t.width(), t.height()], "view": t.view})
        });
        json!({"table": id, "rows": rows, "bends": listed, "tags": tags, "bend_lines": lines,
               "thickness": thickness, "bend_table": table})
    })
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.add_flat_pattern_view", CommandKind::Write,
        "Put the flat blank of a sheet-metal part on the sheet, seen from above: the outline of its flat pattern (with its cut-outs and the ordinary holes that go square through the sheet) as a plate of the sheet's thickness. A cut that cannot be laid flat (across a bend, slanted, a pocket) is not drawn: the answer warns of it and a note under the view names it. A part with no sheet-metal base is refused and the drawing is not changed. List its bends with drawing.add_bend_table.",
        add_flat_pattern_view);
    r.add(MODULE, "drawing.add_bend_table", CommandKind::Write,
        "Put a bend table for a flat-pattern view on the sheet: a row per bend with its tag (B1, B2, ...), direction (UP or DOWN), angle, inside radius, K-factor, bend allowance (angle x (radius + K x thickness)) and the length of the bend line. The tags are written beside the bend lines and the bend lines are drawn as chain lines; taking the table off takes them.",
        add_bend_table);
}

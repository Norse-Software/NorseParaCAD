//! The colour region commands (F16.7, F16.10g) and the zero-gap interface option (F16.10h):
//! `print.region_add`, `print.region_set`, `print.region_remove`, `print.region_list`,
//! `print.region_interface` and `print.region_preview`. Call [`register`] beside the rest.
//!
//! The regions are kept in the print recipe (`extra/print.json`), so undo, redo and save carry
//! them. They are worked out again every time they are asked about or exported, from the part as
//! it is then (see [`crate::split`] for what survives a rebuild).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_naming::{RefKind, RefSet};
use sf_part::commands::{FaceFilter, PartShape, Pick, rebuilt, resolve_faces};

use crate::bodies::{body_names, part_bodies};
use crate::model::{MAX_SLOTS, Recipe, Role, colour_text, parse_colour};
use crate::regions::{self, Interface, Mode, Region, Stroke};
use crate::split::{self, Piece, Split};
use crate::store::{self, invalid};

const MODULE: &str = "print";

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// How a region is stated, as the answers give it (the recipe only, nothing worked out).
pub fn region_json(recipe: &Recipe, r: &Region) -> Value {
    let mut v = json!({
        "id": r.id,
        "body": r.body,
        "name": r.name,
        "slot": r.slot,
        "colour": recipe.colour_of(r.slot),
        "mode": r.mode.word(),
    });
    match &r.mode {
        Mode::Body => {}
        Mode::Faces {
            faces,
            angle_deg,
            depth,
        } => {
            v["faces"] = json!(faces.len());
            v["angle_deg"] = json!(angle_deg);
            v["depth"] = json!(depth);
        }
        Mode::Height { from, to } => {
            v["from"] = json!(from);
            v["to"] = json!(to);
        }
        Mode::Brush { strokes, depth } => {
            v["strokes"] = json!(strokes.len());
            v["points"] = json!(strokes.iter().map(|s| s.points.len()).sum::<usize>());
            v["erasing_strokes"] = json!(strokes.iter().filter(|s| s.erase).count());
            v["radius"] = json!(strokes.iter().rev().find(|s| !s.erase).map(|s| s.radius));
            v["depth"] = json!(depth);
        }
    }
    v
}

/// The regions and interfaces of a recipe (nothing worked out): for `print.get`.
pub fn regions_json(recipe: &Recipe) -> Value {
    json!(
        recipe
            .regions
            .iter()
            .map(|r| region_json(recipe, r))
            .collect::<Vec<_>>()
    )
}

pub fn interfaces_json(recipe: &Recipe) -> Value {
    json!(
        recipe
            .interfaces
            .iter()
            .map(|i| json!({
                "body": i.body, "target": i.target.as_str(), "enabled": i.enabled, "slot": i.slot, "colour": recipe.colour_of(i.slot),
                "layers": i.layers, "layer_height": i.layer_height, "gap_mm": i.gap_mm,
                "thickness_mm": r3(i.thickness()),
            }))
            .collect::<Vec<_>>()
    )
}

fn piece_json(recipe: &Recipe, p: &Piece) -> Value {
    json!({
        "name": p.name, "body": p.body, "kind": p.kind.as_str(), "region": p.region,
        "slot": p.slot, "colour": recipe.colour_of(p.slot),
        "volume_mm3": r3(p.volume), "triangles": p.mesh.triangles.len(),
    })
}

/// Everything about the regions, worked out against the part as it is now.
fn worked_out(s: &mut Session, doc: Option<&str>, warnings: &mut Vec<String>) -> CommandResult {
    let (id, recipe, exists) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let split = split::split_all(s, Some(&id), &recipe, &bodies)?;
    warnings.extend(split.warnings.iter().cloned());
    let list: Vec<Value> = recipe
        .regions
        .iter()
        .map(|r| {
            let mut v = region_json(&recipe, r);
            if let Some(st) = split.status.iter().find(|st| st.id == r.id) {
                v["volume_mm3"] = json!(r3(st.volume));
                v["problem"] = json!(st.problem);
                if matches!(r.mode, Mode::Faces { .. }) {
                    v["faces_found"] = json!(st.faces_found);
                    v["unsure"] = json!(st.unsure);
                }
                if matches!(r.mode, Mode::Brush { .. }) {
                    v["faces_reached"] = json!(st.faces_found);
                    v["points_lost"] = json!(st.unsure);
                }
            }
            v
        })
        .collect();
    let mut bodies_out: Vec<Value> = Vec::new();
    for (name, _) in &bodies {
        let parts: Vec<Value> = split
            .pieces_of(name)
            .map(|p| piece_json(&recipe, p))
            .collect();
        if !parts.is_empty() {
            bodies_out.push(json!({"body": name, "parts": parts}));
        }
    }
    let mut out = Output::new(json!({
        "doc": id,
        "exists": exists,
        "regions": list,
        "interfaces": interfaces_json(&recipe),
        "split_bodies": bodies_out,
        "units": "mm",
    }));
    out.warnings = std::mem::take(warnings);
    Ok(out)
}

fn answer(s: &mut Session, doc: Option<&str>) -> CommandResult {
    worked_out(s, doc, &mut Vec::new())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

/// How a region says which part of the body it covers.
#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModeWord {
    /// The whole body.
    Body,
    /// The skin under faces of the body.
    Faces,
    /// A band of heights above the plate.
    Height,
    /// The skin under a patch painted with a round brush.
    Brush,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddInput {
    doc: Option<String>,
    /// `body` (the whole body), `faces` (the skin under chosen faces), `height` (a band of
    /// heights above the plate) or `brush` (the skin under a patch painted with a round brush).
    mode: ModeWord,
    /// The filament slot the region is printed in, 1 to 16.
    slot: u32,
    /// The body (its name in the part). Left out: the body the faces are on, or the only body.
    body: Option<String>,
    /// A name for the region (the object's name in the file is "<body> - <name>").
    name: Option<String>,
    /// `faces`: the faces, as `{"index": n}`, `{"near": [x, y, z]}` or `{"where": {...}}` (as
    /// model.faces gives them). They must be on one body.
    faces: Option<Vec<Pick<FaceFilter>>>,
    /// `faces`: take faces next to these too when their direction differs by at most this many
    /// degrees (measured at the middle of each face; 0 to 180). Left out: only the faces given.
    angle_deg: Option<f64>,
    /// `faces` and `brush`: how thick the coloured skin under the faces or the painted patch
    /// is, mm (default 1.2).
    depth: Option<f64>,
    /// `height`: the band starts this many mm above the plate (0: at the plate).
    from: Option<f64>,
    /// `height`: the band ends this many mm above the plate.
    to: Option<f64>,
    /// `brush`: the first stroke, points `[x, y, z]` on the surface of the body in the body's
    /// own modelled coordinates (what model.faces and print.get measure), joined by straight
    /// steps. One point is a round dab.
    stroke: Option<Vec<[f64; 3]>>,
    /// `brush`: the brush radius, mm (default 3).
    radius: Option<f64>,
}

fn check_slot(slot: u32) -> Result<(), CommandError> {
    if slot == 0 || slot > MAX_SLOTS {
        return Err(invalid(format!(
            "`slot` must be from 1 to {MAX_SLOTS}, not {slot}."
        )));
    }
    Ok(())
}

/// The body the picked faces are on and sf-naming references to them.
fn capture_faces(
    s: &mut Session,
    doc: Option<&str>,
    picks: &[Pick<FaceFilter>],
) -> Result<(String, Vec<Value>), CommandError> {
    let (_, built) = rebuilt(s, doc)?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(CommandError::new("no_body", "The part has no body."));
    };
    let found = resolve_faces(&part, picks)?;
    if found.is_empty() {
        return Err(invalid("No face fits that description."));
    }
    let mut body: Option<String> = None;
    for &f in &found {
        let Some(b) = part.face_body(f) else {
            return Err(invalid("A face is not on a body of the part."));
        };
        match &body {
            None => body = Some(b.to_owned()),
            Some(o) if o != b => {
                return Err(invalid(format!(
                    "The faces are on two bodies (`{o}` and `{b}`); make one region for each."
                )));
            }
            _ => {}
        }
    }
    let body = body.unwrap_or_default();
    let shape = built
        .bodies
        .iter()
        .find(|b| b.valid() && b.name == body)
        .map(|b| b.shape.clone())
        .ok_or_else(|| invalid("The face is not on a body."))?;
    let mut set = RefSet::new();
    let faces: Vec<_> = found.iter().map(|&f| part.face_pool[f].clone()).collect();
    set.capture_from(&shape, RefKind::Face, &faces)
        .map_err(|e| CommandError::new("region_failed", e.to_string()))?;
    Ok((body, set.to_json()))
}

fn which_body(names: &[String], body: Option<&str>) -> Result<String, CommandError> {
    match body {
        Some(b) if names.iter().any(|n| n == b) => Ok(b.to_owned()),
        Some(b) => Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{b}`."),
        )
        .with_hint(format!("Bodies: {}.", names.join(", ")))),
        None => match names {
            [one] => Ok(one.clone()),
            [] => Err(CommandError::new(
                "no_body",
                "The part has no body to colour.",
            )),
            _ => Err(CommandError::new(
                "ambiguous_body",
                "The part has more than one body, so `body` must say which.",
            )
            .with_hint(format!("Bodies: {}.", names.join(", ")))),
        },
    }
}

/// The default brush radius, mm.
pub const DEFAULT_RADIUS: f64 = 3.0;

/// The body a stroke is on: the one named, the only one, or the body nearest to the stroke's
/// first point.
fn body_for_stroke(
    s: &mut Session,
    doc: Option<&str>,
    names: &[String],
    asked: Option<&str>,
    stroke: &Stroke,
) -> Result<String, CommandError> {
    if asked.is_some() || names.len() <= 1 {
        return which_body(names, asked);
    }
    let (_, built) = rebuilt(s, doc)?;
    let p = stroke.points[0];
    let mut best: Option<(f64, String)> = None;
    for b in built.bodies.iter().filter(|b| b.valid()) {
        if let Ok(d) = b.shape.distance_to(p)
            && best.as_ref().is_none_or(|x| d < x.0)
        {
            best = Some((d, b.name.clone()));
        }
    }
    match best {
        Some((d, n)) if d <= stroke.radius => Ok(n),
        _ => Err(CommandError::new(
            "ambiguous_body",
            "The part has more than one body and the stroke is not on any of them, so `body` must say which.",
        )
        .with_hint(format!("Bodies: {}.", names.join(", ")))),
    }
}

/// Refuse a stroke none of whose points is on the body; say how many are not.
fn on_body(
    s: &mut Session,
    doc: Option<&str>,
    body: &str,
    stroke: &Stroke,
    warnings: &mut Vec<String>,
) -> Result<(), CommandError> {
    let (_, built) = rebuilt(s, doc)?;
    let Some(b) = built.bodies.iter().find(|b| b.valid() && b.name == body) else {
        return Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{body}`."),
        ));
    };
    let found = crate::brush::resolve(&b.shape, std::slice::from_ref(stroke))?;
    if found.lost == found.total {
        return Err(invalid(format!(
            "None of the {} stroke point(s) is on the body `{body}` (within the radius {} mm of a face). Points are in the body's own modelled coordinates.",
            found.total, stroke.radius
        )));
    }
    if found.lost > 0 {
        warnings.push(format!(
            "{} of {} stroke point(s) are not on `{body}` (farther than the radius from every face) and are left out.",
            found.lost, found.total
        ));
    }
    Ok(())
}

fn add(s: &mut Session, i: AddInput) -> CommandResult {
    check_slot(i.slot)?;
    if let Some(n) = &i.name
        && n.trim().is_empty()
    {
        return Err(invalid("`name` must not be empty."));
    }
    let names = body_names(s, i.doc.as_deref())?;
    let mut brush_warnings: Vec<String> = Vec::new();
    let (body, mode) = match i.mode {
        ModeWord::Body => (which_body(&names, i.body.as_deref())?, Mode::Body),
        ModeWord::Height => {
            let (Some(from), Some(to)) = (i.from, i.to) else {
                return Err(invalid(
                    "A height region needs `from` and `to` (mm above the plate).",
                ));
            };
            (
                which_body(&names, i.body.as_deref())?,
                Mode::Height { from, to },
            )
        }
        ModeWord::Brush => {
            let Some(points) = &i.stroke else {
                return Err(invalid(
                    "A brush region needs `stroke`: points [x, y, z] on the surface of the body, and `radius` (mm).",
                ));
            };
            let stroke = Stroke {
                radius: i.radius.unwrap_or(DEFAULT_RADIUS),
                points: points.clone(),
                erase: false,
            };
            regions::check_stroke(&stroke).map_err(invalid)?;
            let body = body_for_stroke(s, i.doc.as_deref(), &names, i.body.as_deref(), &stroke)?;
            on_body(s, i.doc.as_deref(), &body, &stroke, &mut brush_warnings)?;
            (
                body,
                Mode::Brush {
                    strokes: vec![stroke],
                    depth: i.depth.unwrap_or(regions::DEFAULT_DEPTH),
                },
            )
        }
        ModeWord::Faces => {
            let Some(picks) = &i.faces else {
                return Err(invalid(
                    "A faces region needs `faces`: {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": ...}.",
                ));
            };
            let (b, refs) = capture_faces(s, i.doc.as_deref(), picks)?;
            if let Some(asked) = &i.body
                && *asked != b
            {
                return Err(invalid(format!(
                    "The faces are on the body `{b}`, not on `{asked}`."
                )));
            }
            (
                b,
                Mode::Faces {
                    faces: refs,
                    angle_deg: i.angle_deg,
                    depth: i.depth.unwrap_or(regions::DEFAULT_DEPTH),
                },
            )
        }
    };
    let (id, new_id) = store::edit(s, i.doc.as_deref(), |r| {
        if r.sculpt_printed(&body).is_some() {
            return Err(CommandError::new(
                "sculpt_no_regions",
                format!("The body `{body}` is printed as its sculpted shape, and colour regions are cut on the CAD solid, which a sculpt skin does not have."),
            )
            .with_hint("Switch `Use sculpt shape` off for this body (print.set_sculpt) to colour parts of the CAD body, or give the whole body another slot with print.set_colour."));
        }
        let id = regions::next_id(&r.regions);
        r.ensure_slot(i.slot);
        r.regions.push(Region {
            id,
            body: body.clone(),
            name: i
                .name
                .as_deref()
                .map_or_else(|| format!("Region {id}"), |n| n.trim().to_owned()),
            slot: i.slot,
            mode: mode.clone(),
        });
        r.validate().map_err(invalid)?;
        Ok(id)
    })?;
    let mut out = worked_out(s, Some(&id), &mut brush_warnings)?;
    out.value["added"] = json!(new_id);
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    doc: Option<String>,
    /// The region's number (print.region_list).
    id: u32,
    slot: Option<u32>,
    name: Option<String>,
    /// `faces`: new faces for the region (they replace the old ones; same body).
    faces: Option<Vec<Pick<FaceFilter>>>,
    angle_deg: Option<f64>,
    depth: Option<f64>,
    /// `height`: the band.
    from: Option<f64>,
    to: Option<f64>,
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    if i.slot.is_none()
        && i.name.is_none()
        && i.faces.is_none()
        && i.angle_deg.is_none()
        && i.depth.is_none()
        && i.from.is_none()
        && i.to.is_none()
    {
        return Err(invalid(
            "Say what changes: `slot`, `name`, `faces`, `angle_deg`, `depth`, `from` or `to`.",
        ));
    }
    if let Some(k) = i.slot {
        check_slot(k)?;
    }
    let new_faces = match &i.faces {
        Some(p) => Some(capture_faces(s, i.doc.as_deref(), p)?),
        None => None,
    };
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let Some(at) = r.regions.iter().position(|x| x.id == i.id) else {
            return Err(CommandError::new(
                "unknown_region",
                format!("There is no colour region number {}.", i.id),
            )
            .with_hint("print.region_list shows them."));
        };
        if let Some(k) = i.slot {
            r.ensure_slot(k);
        }
        let reg = &mut r.regions[at];
        if let Some(k) = i.slot {
            reg.slot = k;
        }
        if let Some(n) = &i.name {
            if n.trim().is_empty() {
                return Err(invalid("`name` must not be empty."));
            }
            reg.name = n.trim().to_owned();
        }
        match &mut reg.mode {
            Mode::Body => {
                if i.faces.is_some()
                    || i.angle_deg.is_some()
                    || i.depth.is_some()
                    || i.from.is_some()
                    || i.to.is_some()
                {
                    return Err(invalid(
                        "A body region has only a slot and a name to change.",
                    ));
                }
            }
            Mode::Faces {
                faces,
                angle_deg,
                depth,
            } => {
                if i.from.is_some() || i.to.is_some() {
                    return Err(invalid("`from` and `to` belong to a height region."));
                }
                if let Some((b, refs)) = new_faces {
                    if b != reg.body {
                        return Err(invalid(format!(
                            "The new faces are on `{b}`, but the region is on `{}`.",
                            reg.body
                        )));
                    }
                    *faces = refs;
                }
                if let Some(a) = i.angle_deg {
                    *angle_deg = Some(a);
                }
                if let Some(d) = i.depth {
                    *depth = d;
                }
            }
            Mode::Brush { depth, .. } => {
                if i.faces.is_some() || i.angle_deg.is_some() || i.from.is_some() || i.to.is_some()
                {
                    return Err(invalid(
                        "A brush region has a slot, a name and a depth to change (print.region_stroke_add paints more).",
                    ));
                }
                if let Some(d) = i.depth {
                    *depth = d;
                }
            }
            Mode::Height { from, to } => {
                if i.faces.is_some() || i.angle_deg.is_some() || i.depth.is_some() {
                    return Err(invalid(
                        "`faces`, `angle_deg` and `depth` belong to a faces region.",
                    ));
                }
                if let Some(f) = i.from {
                    *from = f;
                }
                if let Some(t) = i.to {
                    *to = t;
                }
            }
        }
        r.validate().map_err(invalid)?;
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeInput {
    doc: Option<String>,
    /// The brush region's number (print.region_list).
    id: u32,
    /// The points `[x, y, z]` of one more drag, on the surface of the body, in the body's own
    /// modelled coordinates. One point is a round dab.
    stroke: Vec<[f64; 3]>,
    /// The brush radius, mm. Default: the radius of the region's last stroke.
    radius: Option<f64>,
    /// `true`: the stroke erases, it takes its patch away from what was painted before it
    /// (default `false`: it paints).
    erase: Option<bool>,
}

fn stroke_add(s: &mut Session, i: StrokeInput) -> CommandResult {
    let body = {
        let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
        recipe
            .regions
            .iter()
            .find(|r| r.id == i.id)
            .map(|r| (r.body.clone(), matches!(r.mode, Mode::Brush { .. })))
    };
    let Some((body, is_brush)) = body else {
        return Err(CommandError::new(
            "unknown_region",
            format!("There is no colour region number {}.", i.id),
        )
        .with_hint("print.region_list shows them."));
    };
    if !is_brush {
        return Err(invalid(
            "Only a brush region takes strokes (print.region_add with mode `brush`).",
        ));
    }
    let mut warnings = Vec::new();
    let (id, ()) = {
        let radius_of_last = {
            let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
            recipe
                .regions
                .iter()
                .find(|r| r.id == i.id)
                .and_then(|r| match &r.mode {
                    Mode::Brush { strokes, .. } => strokes.last().map(|x| x.radius),
                    _ => None,
                })
        };
        let stroke = Stroke {
            radius: i.radius.or(radius_of_last).unwrap_or(DEFAULT_RADIUS),
            points: i.stroke.clone(),
            erase: i.erase == Some(true),
        };
        regions::check_stroke(&stroke).map_err(invalid)?;
        on_body(s, i.doc.as_deref(), &body, &stroke, &mut warnings)?;
        store::edit(s, i.doc.as_deref(), |r| {
            let Some(reg) = r.regions.iter_mut().find(|x| x.id == i.id) else {
                return Err(CommandError::new(
                    "unknown_region",
                    format!("There is no colour region number {}.", i.id),
                ));
            };
            if let Mode::Brush { strokes, .. } = &mut reg.mode {
                strokes.push(stroke.clone());
            }
            r.validate().map_err(invalid)?;
            Ok(())
        })?
    };
    let mut out = worked_out(s, Some(&id), &mut warnings)?;
    out.value["stroked"] = json!(i.id);
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveInput {
    doc: Option<String>,
    /// The region's number.
    id: Option<u32>,
    /// Every region of this body.
    body: Option<String>,
    /// Every region.
    all: Option<bool>,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let given = [i.id.is_some(), i.body.is_some(), i.all == Some(true)]
        .iter()
        .filter(|x| **x)
        .count();
    if given != 1 {
        return Err(invalid("Give one of `id`, `body` or `all: true`."));
    }
    let (id, gone) = store::edit(s, i.doc.as_deref(), |r| {
        let before = r.regions.len();
        if let Some(n) = i.id {
            if !r.regions.iter().any(|x| x.id == n) {
                return Err(CommandError::new(
                    "unknown_region",
                    format!("There is no colour region number {n}."),
                ));
            }
            r.regions.retain(|x| x.id != n);
        } else if let Some(b) = &i.body {
            r.regions.retain(|x| x.body != *b);
        } else {
            r.regions.clear();
        }
        Ok(before - r.regions.len())
    })?;
    let mut out = answer(s, Some(&id))?;
    out.value["removed"] = json!(gone);
    Ok(out)
}

fn list(s: &mut Session, i: DocInput) -> CommandResult {
    answer(s, i.doc.as_deref())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InterfaceInput {
    doc: Option<String>,
    /// The support body (its name in the part); with `target` `supports` or `raft`, the body
    /// whose supports or raft it is on.
    body: Option<String>,
    /// What it is on: `body` (the default: a body whose role is `support`), `supports` (the
    /// supports print.support_add and print.support_suggest make under the body: the top layers
    /// of every tine and tip, and they meet the model with `gap_mm`) or `raft` (the raft
    /// print.raft makes under the body: its top layers under the model, meeting it).
    target: Option<regions::Target>,
    /// On or off (default on when the option is made).
    enabled: Option<bool>,
    /// The filament slot of the contact layers (default: the first slot that is not the body's).
    slot: Option<u32>,
    /// How many layers from the top of the body (default 2).
    layers: Option<u32>,
    /// The layer height they are counted in, mm (default 0.2).
    layer_height: Option<f64>,
    /// The clearance between the contact layers and the model, mm; 0 (the default) is zero
    /// gap. The support generator reads it when it builds the body.
    gap_mm: Option<f64>,
}

fn interface(s: &mut Session, i: InterfaceInput) -> CommandResult {
    if i.enabled.is_none()
        && i.slot.is_none()
        && i.layers.is_none()
        && i.layer_height.is_none()
        && i.gap_mm.is_none()
    {
        return Err(invalid(
            "Say `enabled`, `slot`, `layers`, `layer_height` or `gap_mm`.",
        ));
    }
    if let Some(k) = i.slot {
        check_slot(k)?;
    }
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let target = i.target.unwrap_or_default();
    let mut warnings = Vec::new();
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let own = r.plan(&body).slot;
        match target {
            regions::Target::Body if r.plan(&body).role != Role::Support => {
                warnings.push(format!(
                    "`{body}` is not a support yet: the option is kept, but nothing is split until its role is `support` (print.set_role)."
                ));
            }
            regions::Target::Supports
                if !r.supports.iter().any(|x| x.body == body && !x.kind.flat()) =>
            {
                warnings.push(format!(
                    "`{body}` has no supports under it yet: the option is kept and is used by the ones that are added (mouse ears and brims lie beside the model and have no contact layers)."
                ));
            }
            regions::Target::Raft if crate::bottom::raft_of(r, &body).is_none() => {
                warnings.push(format!(
                    "`{body}` has no raft yet: the option is kept and is used when one is made (print.raft)."
                ));
            }
            _ => {}
        }
        let at = match r
            .interfaces
            .iter()
            .position(|x| x.body == body && x.target == target)
        {
            Some(at) => at,
            None => {
                let mut made = Interface::new(&body, target, own);
                made.enabled = true;
                r.interfaces.push(made);
                r.interfaces.len() - 1
            }
        };
        let f = &mut r.interfaces[at];
        if let Some(v) = i.enabled {
            f.enabled = v;
        }
        if let Some(v) = i.slot {
            f.slot = v;
        }
        if let Some(v) = i.layers {
            f.layers = v;
        }
        if let Some(v) = i.layer_height {
            f.layer_height = v;
        }
        if let Some(v) = i.gap_mm {
            f.gap_mm = v;
        }
        let slot = f.slot;
        // "all": the switch on the body's supports sets each support's own flag, so the
        // supports keep it apart from each other afterwards
        if let (regions::Target::Supports, Some(v)) = (target, i.enabled) {
            for sp in r
                .supports
                .iter_mut()
                .filter(|x| x.body == body && !x.kind.flat())
            {
                sp.interface = Some(v);
            }
        }
        r.ensure_slot(slot);
        r.validate().map_err(invalid)?;
        Ok(())
    })?;
    worked_out(s, Some(&id), &mut warnings)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// Also give the solids the cavities took out (`cavity_solids`, in plate coordinates), for
    /// the x-ray view. Default false.
    cavities: Option<bool>,
}

/// The triangles of every part of the split bodies, for the 3D view: per part its faces as
/// flat arrays (positions, normals, indices) in the part's own coordinates; the window places
/// them with the body's transform from print.get.
fn preview(s: &mut Session, i: PreviewInput) -> CommandResult {
    let (id, recipe, _) = store::load(s, i.doc.as_deref())?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let split: Split = split::split_all(s, Some(&id), &recipe, &bodies)?;
    let mut parts: Vec<Value> = Vec::new();
    for p in &split.pieces {
        let data = sf_kernel::mesh::mesh_data(&p.shape, None)
            .map_err(|e| CommandError::new("mesh_failed", e.to_string()))?;
        let faces: Vec<Value> = data
            .faces
            .iter()
            .flatten()
            .map(|f| {
                json!({
                    "positions": f.positions.iter().map(|v| (v * 1e5).round() / 1e5).collect::<Vec<_>>(),
                    "normals": f.normals.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>(),
                    "indices": f.indices,
                })
            })
            .collect();
        let mut v = piece_json(&recipe, p);
        v["faces"] = json!(faces);
        parts.push(v);
    }
    // A body with a sculpt skin is drawn from the mesh that is printed: the window's own view
    // of such a body is the skin, so the plain CAD body (the choice off) has to come from here
    // too. Smooth shaded.
    for (name, mesh) in &bodies {
        if recipe.skin_of(name).is_none() {
            continue;
        }
        let kind = if recipe.sculpt_printed(name).is_some() {
            "sculpt"
        } else {
            "cad"
        };
        let normals = crate::bodies::vertex_normals(mesh);
        let slot = recipe.plan(name).slot;
        parts.push(json!({
            "name": name, "body": name, "kind": kind, "region": null,
            "slot": slot, "colour": recipe.colour_of(slot),
            "triangles": mesh.triangles.len(),
            "faces": [{
                "positions": mesh.points.iter().flatten().map(|v| (v * 1e5).round() / 1e5).collect::<Vec<_>>(),
                "normals": normals.iter().flatten().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>(),
                "indices": mesh.triangles.iter().flatten().collect::<Vec<_>>(),
            }],
        }));
    }
    // what the cavities took out (x-ray), in plate coordinates: the kernel's solids, meshed
    let mut solids: Vec<Value> = Vec::new();
    if i.cavities == Some(true) {
        for bc in &split.cavities {
            for (kind, shape) in bc.removed_solids() {
                let data = sf_kernel::mesh::mesh_data(&shape, None)
                    .map_err(|e| CommandError::new("mesh_failed", e.to_string()))?;
                let faces: Vec<Value> = data
                    .faces
                    .iter()
                    .flatten()
                    .map(|f| {
                        json!({
                            "positions": f.positions.iter().map(|v| (v * 1e5).round() / 1e5).collect::<Vec<_>>(),
                            "normals": f.normals.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>(),
                            "indices": f.indices,
                        })
                    })
                    .collect();
                solids.push(json!({"body": bc.body, "kind": kind, "faces": faces}));
            }
        }
    }
    let mut out = Output::new(json!({"doc": id, "parts": parts, "cavity_solids": solids}));
    out.warnings = split.warnings;
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.region_add",
        CommandKind::Write,
        "Print a part of a body in another filament slot (a colour region). The body is cut along the region into separate solids, so the slicer gets each colour area as its own object with its slot; nothing is painted on triangles. `mode`: `body` (the whole body), `faces` (the skin `depth` mm thick, default 1.2, under the faces given by `faces`; with `angle_deg` the faces next to them that look the same way within that angle are taken too) `height` (the band `from` to `to` mm above the plate, measured with the body turned and dropped as it stands, so turning the body moves the band along the body) or `brush` (a patch painted with a round brush: `stroke` = points [x, y, z] on the surface of the body in its own modelled coordinates, `radius` mm, default 3, `depth` mm, default 1.2; the region is the skin of that thickness under the patch, cut with a kernel boolean from prisms swept along the stroke, exact on flat faces and approximate on curved ones; print.region_stroke_add paints more, also with erase). `slot` 1 to 16. A later region takes from the earlier ones. Regions are kept in the print recipe and worked out again when the part changes; faces are found again by sf-naming references (a guess: print.region_list says how many were found and how many are unsure). Example: {\"mode\": \"height\", \"body\": \"Solid1\", \"from\": 12, \"to\": 20, \"slot\": 2}.",
        add,
    );
    r.add(
        MODULE,
        "print.region_set",
        CommandKind::Write,
        "Change a colour region (its number is in print.region_list): `slot`, `name`, and by mode `faces` (replacement faces), `angle_deg`, `depth`, `from`, `to`. Example: {\"id\": 1, \"slot\": 3}.",
        set,
    );
    r.add(
        MODULE,
        "print.region_stroke_add",
        CommandKind::Write,
        "Paint more on a brush region (print.region_add with mode `brush`): one more drag of the round brush, `stroke` = points [x, y, z] on the surface of the body in the body's own modelled coordinates, `radius` mm (default: the last stroke's). With `erase: true` the stroke takes its patch away from what was painted before it. Strokes are kept as parameters (not as triangles) and the skin under the painted patch is cut again whenever the part changes. One call is one undo step. Example: {\"id\": 1, \"stroke\": [[5, 5, 10], [10, 5, 10]], \"radius\": 2, \"erase\": false}.",
        stroke_add,
    );
    r.add(
        MODULE,
        "print.region_remove",
        CommandKind::Write,
        "Remove colour regions: one by `id`, every one of a `body`, or `all: true`. The body is whole again (undo brings them back). Example: {\"id\": 1}.",
        remove,
    );
    r.add(
        MODULE,
        "print.region_list",
        CommandKind::Read,
        "List the colour regions and the zero-gap interface options, worked out against the part as it is now: per region its mode, slot, colour, volume in mm3, for faces how many faces were found and how many are unsure, and why it covers nothing if so; and the parts every split body is cut into (name, kind rest/region/interface, slot, volume). The volumes of the parts of a body add up to the volume of the body. Example: {}.",
        list,
    );
    r.add(
        MODULE,
        "print.region_interface",
        CommandKind::Write,
        "AMS zero-gap interface: the top `layers` contact layers (default 2, of `layer_height` 0.2 mm) are exported as their own object in their own filament `slot`, and `gap_mm` (default 0.0 = zero gap) is the clearance between those layers and the model. `target`: `body` (default; a body whose role is `support`, its top counted from its highest point, a slab square to the plate's Z axis), `supports` (every support print.support_* makes under `body`: each tine or tip gets its own top layers, and the supports are made `gap_mm` from the model) or `raft` (the raft print.raft makes under `body`: its top layers under the model, and the raft meets the model with `gap_mm`). `enabled: false` switches it off. Example: {\"body\": \"Solid1\", \"target\": \"supports\", \"slot\": 2}.",
        interface,
    );
    r.add(
        MODULE,
        "print.region_preview",
        CommandKind::Read,
        "The triangles of every part of the bodies that have colour regions or an interface (per part: name, slot, colour and faces as positions, normals and indices in the part's own coordinates), for the 3D view of the plate; place them with the body's rotation and translation from print.get. A body with cavities (print.cavity_*) is given as it is printed, cut. With `cavities: true` it also gives `cavity_solids` (what each cavity kind took out, in plate coordinates) for an x-ray view. Example: {}.",
        preview,
    );
}

/// Used by the tests and the window: the colour of a slot as `#RRGGBB`.
pub fn slot_colour(recipe: &Recipe, slot: u32) -> [u8; 3] {
    parse_colour(&recipe.colour_of(slot)).unwrap_or([200, 200, 200])
}

/// The colour text of a slot.
pub fn slot_colour_text(recipe: &Recipe, slot: u32) -> String {
    colour_text(slot_colour(recipe, slot))
}

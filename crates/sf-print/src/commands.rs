//! The `print.*` commands: everything the Print tab does is one of these, so an agent can do the
//! same. Call [`register`] beside the other modules.
//!
//! `print.create`, `print.get`, `print.list`, `print.set_plate`, `print.place`, `print.orient`,
//! `print.set_colour`, `print.set_role`, `print.clear`, `print.check`, `print.export`.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_part::commands::{FaceFilter, PartShape, Pick, rebuilt, resolve_faces};
use sf_sculpt::export::Mesh;

use crate::bodies::{body_names, part_bodies};
use crate::check::{BodyCheck, CheckOptions, TRIANGLE_CAP, check_body, overlaps};
use crate::model::{
    IDENTITY, M3, MAX_SLOTS, Plate, Recipe, Role, V3, colour_text, from_angles, lay_flat, mul,
    orthonormal, parse_colour,
};
use crate::place::{Placed, place_all};
use crate::store::{self, invalid};
use crate::threemf::{self, ExportObject, SlotMaterial};
use crate::{slicer_hints, store::MEMBER};

const MODULE: &str = "print";

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn p3(p: V3) -> Value {
    json!([r3(p[0]), r3(p[1]), r3(p[2])])
}

fn rot_json(m: &M3) -> Value {
    json!(m.map(|r| r.map(|v| (v * 1e9).round() / 1e9)))
}

/// The body a command is about: the one named, or the only one.
pub(crate) fn which_body(names: &[String], body: Option<&str>) -> Result<String, CommandError> {
    match body {
        Some(b) => {
            if names.iter().any(|n| n == b) {
                Ok(b.to_owned())
            } else {
                Err(CommandError::new(
                    "unknown_body",
                    format!("The part has no body called `{b}`."),
                )
                .with_hint(if names.is_empty() {
                    "The part has no bodies yet: make one first.".to_owned()
                } else {
                    format!("Bodies: {}.", names.join(", "))
                }))
            }
        }
        None => match names.len() {
            1 => Ok(names[0].clone()),
            0 => Err(
                CommandError::new("no_body", "The part has no body to put on the plate.")
                    .with_hint("Make the part first (an extrusion or a primitive)."),
            ),
            _ => Err(CommandError::new(
                "ambiguous_body",
                "The part has more than one body, so `body` must say which.",
            )
            .with_hint(format!("Bodies: {}.", names.join(", ")))),
        },
    }
}

/// What a body says about its sculpt: `has_sculpt` (a sculpt skin hangs on it), `sculpt` (its
/// name), `use_sculpt` (the stored choice, true by default), `shape` (`sculpt` or `cad`: what is
/// printed) and, when it is the sculpted shape, the triangles of the mesh.
fn sculpt_fields(v: &mut Value, recipe: &Recipe, name: &str, bodies: &[(String, Mesh)]) {
    let skin = recipe.skin_of(name);
    v["has_sculpt"] = json!(skin.is_some());
    v["sculpt"] = json!(skin);
    v["use_sculpt"] = json!(recipe.plan(name).use_sculpt);
    let sculpted = recipe.sculpt_printed(name).is_some();
    v["shape"] = json!(if sculpted { "sculpt" } else { "cad" });
    if sculpted && let Some((_, m)) = bodies.iter().find(|(n, _)| n == name) {
        v["triangles"] = json!(m.triangles.len());
    }
}

/// The plate as the answers give it.
pub(crate) fn plate_json(p: &Plate) -> Value {
    json!({
        "width": p.width, "depth": p.depth, "height": p.height,
        "shape": p.shape.as_str(), "front": p.front.as_str(),
    })
}

/// The plate and every body on it, as the answers give it.
fn state_json(
    recipe: &Recipe,
    exists: bool,
    id: &str,
    bodies: &[(String, Mesh)],
) -> (Value, Vec<Placed>) {
    let placed = place_all(recipe, bodies);
    let names: Vec<&str> = bodies.iter().map(|(n, _)| n.as_str()).collect();
    let list: Vec<Value> = names
        .iter()
        .map(|name| {
            let plan = recipe.plan(name);
            let mut v = json!({
                "body": name,
                "include": plan.include,
                "role": plan.role.as_str(),
                "slot": plan.slot,
                "colour": recipe.colour_of(plan.slot),
                "rotation": rot_json(&plan.rotation),
                "at": plan.at,
                "auto_place": plan.at.is_none(),
                "plate": plan.plate,
                "scale": plan.scale,
            });
            sculpt_fields(&mut v, recipe, name, bodies);
            if let Some(p) = placed.iter().find(|p| p.plan.body == *name) {
                v["footprint"] = json!({
                    "min": [r3(p.min[0]), r3(p.min[1])],
                    "max": [r3(p.max[0]), r3(p.max[1])],
                });
                v["height"] = json!(r3(p.max[2]));
                v["centre"] = json!([r3(p.centre()[0]), r3(p.centre()[1])]);
                v["translation"] = p3(p.translation);
            }
            v
        })
        .collect();
    let missing: Vec<&str> = recipe
        .bodies
        .iter()
        .filter(|b| !names.contains(&b.body.as_str()))
        .map(|b| b.body.as_str())
        .collect();
    let v = json!({
        "doc": id,
        "exists": exists,
        "member": format!("extra/{MEMBER}"),
        "plate": plate_json(&recipe.plate),
        "plates": crate::plate_cmds::plates_json(recipe, &names),
        "filaments": recipe.filaments.iter().map(|f| json!({"slot": f.slot, "name": f.name, "colour": f.colour})).collect::<Vec<_>>(),
        "bodies": list,
        "missing": missing,
        "writer": recipe.writer.as_str(),
        "regions": crate::region_cmds::regions_json(recipe),
        "interfaces": crate::region_cmds::interfaces_json(recipe),
        "units": "mm",
    });
    let mut v = v;
    let bottoms = crate::bottom::options_json(recipe);
    v["chamfer_brims"] = bottoms["chamfer_brims"].clone();
    v["rafts"] = bottoms["rafts"].clone();
    v["cavities"] = crate::cavity::options_json(recipe);
    (v, placed)
}

pub(crate) fn answer(s: &mut Session, doc: Option<&str>) -> CommandResult {
    let (id, recipe, exists) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let (v, _) = state_json(&recipe, exists, &id, &bodies);
    let mut out = Output::new(v);
    if !recipe.bodies.is_empty() {
        let names: Vec<&str> = bodies.iter().map(|(n, _)| n.as_str()).collect();
        for b in &recipe.bodies {
            if !names.contains(&b.body.as_str()) {
                out.warnings.push(format!(
                    "The recipe names the body `{}`, which the part no longer has; it is left out.",
                    b.body
                ));
            }
        }
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct PlateInput {
    /// Along X, mm.
    pub(crate) width: Option<f64>,
    /// Along Y, mm.
    pub(crate) depth: Option<f64>,
    /// The tallest print, mm.
    pub(crate) height: Option<f64>,
    /// `rectangle` or `round`.
    pub(crate) shape: Option<crate::model::BedShape>,
    /// The front edge: `south` (y = 0), `north`, `east` or `west`.
    pub(crate) front: Option<crate::model::FrontEdge>,
}

pub(crate) fn apply_plate(p: &mut Plate, i: &PlateInput) -> Result<(), CommandError> {
    for (what, v, slot) in [
        ("width", i.width, &mut p.width),
        ("depth", i.depth, &mut p.depth),
        ("height", i.height, &mut p.height),
    ] {
        if let Some(v) = v {
            if !(v.is_finite() && v > 0.0 && v <= 10_000.0) {
                return Err(invalid(format!(
                    "`{what}` must be above 0 and at most 10000 mm, not {v}."
                )));
            }
            *slot = v;
        }
    }
    if let Some(s) = i.shape {
        p.shape = s;
    }
    if let Some(f) = i.front {
        p.front = f;
    }
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInput {
    doc: Option<String>,
    /// The build plate; 256 x 256 x 256 mm when left out.
    plate: Option<PlateInput>,
}

fn create(s: &mut Session, i: CreateInput) -> CommandResult {
    let (id, _, exists) = store::load(s, i.doc.as_deref())?;
    if exists {
        return Err(CommandError::new(
            "print_exists",
            "The part already has a print recipe.",
        )
        .with_hint("Change it with print.set_plate, print.place and the rest, or start again with print.clear."));
    }
    let mut r = Recipe::default();
    if let Some(p) = &i.plate {
        apply_plate(&mut r.plate, p)?;
    }
    store::write(&r, s.document_mut(Some(&id))?)?;
    answer(s, Some(&id))
}

fn get(s: &mut Session, i: DocInput) -> CommandResult {
    answer(s, i.doc.as_deref())
}

fn list(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, recipe, exists) = store::load(s, i.doc.as_deref())?;
    let names = body_names(s, Some(&id))?;
    let bodies: Vec<Value> = names
        .iter()
        .map(|n| {
            let p = recipe.plan(n);
            let mut v = json!({"body": n, "include": p.include, "role": p.role.as_str(), "slot": p.slot, "colour": recipe.colour_of(p.slot)});
            sculpt_fields(&mut v, &recipe, n, &[]);
            v
        })
        .collect();
    Ok(Output::new(json!({
        "doc": id,
        "exists": exists,
        "count": bodies.len(),
        "bodies": bodies,
        "filaments": recipe.filaments.iter().map(|f| json!({"slot": f.slot, "name": f.name, "colour": f.colour})).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPlateInput {
    doc: Option<String>,
    #[serde(flatten)]
    plate: PlateInput,
}

fn set_plate(s: &mut Session, i: SetPlateInput) -> CommandResult {
    let p = &i.plate;
    if p.width.is_none()
        && p.depth.is_none()
        && p.height.is_none()
        && p.shape.is_none()
        && p.front.is_none()
    {
        return Err(invalid(
            "Say `width`, `depth` or `height` (mm), `shape` or `front`.",
        ));
    }
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| apply_plate(&mut r.plate, &i.plate))?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceInput {
    doc: Option<String>,
    /// The body (its name in the part); may be left out when the part has one body.
    body: Option<String>,
    /// Where the middle of the body's footprint stands: x, y on the plate (mm from its front
    /// left corner).
    at: Option<[f64; 2]>,
    /// Go back to the automatic layout (a row across the middle of the plate).
    auto: Option<bool>,
    /// On the plate and in the exported file (true), or left off (false).
    include: Option<bool>,
}

fn place(s: &mut Session, i: PlaceInput) -> CommandResult {
    if i.at.is_none() && i.auto.is_none() && i.include.is_none() {
        return Err(invalid("Say `at` ([x, y] mm), `auto: true` or `include`."));
    }
    if i.at.is_some() && i.auto == Some(true) {
        return Err(invalid("Give `at` or `auto: true`, not both."));
    }
    if let Some(a) = i.at
        && !(a[0].is_finite() && a[1].is_finite())
    {
        return Err(invalid("`at` must be two numbers."));
    }
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let p = r.plan_mut(&body);
        if let Some(a) = i.at {
            p.at = Some(a);
        }
        if i.auto == Some(true) {
            p.at = None;
        }
        if let Some(inc) = i.include {
            p.include = inc;
        }
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// How large the body is printed, one factor all round (0.1 to 10; 1 is as modelled).
    factor: f64,
}

fn scale(s: &mut Session, i: ScaleInput) -> CommandResult {
    let (lo, hi) = crate::model::SCALE_RANGE;
    if !(i.factor.is_finite() && (lo..=hi).contains(&i.factor)) {
        return Err(invalid(format!(
            "`factor` must be a number from {lo} to {hi}, not {}.",
            i.factor
        )));
    }
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        r.plan_mut(&body).scale = i.factor;
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrientInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// Turn further: about the plate's X, then Y, then Z, degrees.
    rotate: Option<[f64; 3]>,
    /// Turn to exactly this: about X, then Y, then Z, degrees from the body as modelled.
    set: Option<[f64; 3]>,
    /// Back to the body as modelled.
    reset: Option<bool>,
    /// Lay the body flat on this face (it faces down onto the plate): `{"index": n}`,
    /// `{"near": [x, y, z]}` (a point of the part as modelled) or `{"where": {...}}`.
    face: Option<Pick<FaceFilter>>,
    /// Lay the body flat with this direction of the body (as modelled) pointing down.
    down: Option<[f64; 3]>,
}

/// The outward normal of a face of the part (part-wide face number) and the body it is on.
fn face_normal(
    s: &mut Session,
    doc: Option<&str>,
    pick: Pick<FaceFilter>,
) -> Result<(String, V3), CommandError> {
    let (_, built) = rebuilt(s, doc)?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(CommandError::new("no_body", "The part has no body."));
    };
    let found = resolve_faces(&part, &[pick])?;
    let [face] = found[..] else {
        return Err(invalid(format!(
            "Point at one face; this points at {}.",
            found.len()
        )));
    };
    let ranges = part.body_ranges().unwrap_or_default();
    let bodies: Vec<&sf_part::Body> = built.bodies.iter().filter(|b| b.valid()).collect();
    let (k, range) = ranges
        .iter()
        .enumerate()
        .find(|(_, (f, _))| f.contains(&face))
        .map(|(k, (f, _))| (k, f.clone()))
        .ok_or_else(|| invalid("The face is not on a body."))?;
    let body = bodies
        .get(k)
        .ok_or_else(|| invalid("The face is not on a body."))?;
    let mesh = sf_kernel::mesh::mesh_data(&body.shape, None)
        .map_err(|e| CommandError::new("mesh_failed", e.to_string()))?;
    let local = face - range.start;
    let mut area = [0.0; 3];
    if let Some(Some(m)) = mesh.faces.get(local) {
        for t in m.triangles() {
            let n = crate::model::cross(
                [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]],
                [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]],
            );
            for j in 0..3 {
                area[j] += n[j];
            }
        }
    }
    let n = crate::model::unit(area).ok_or_else(|| {
        invalid("The face is not flat enough to lie on (its sides point every way).")
            .with_hint("Choose a flat face, or give `down` as a direction.")
    })?;
    Ok((body.name.clone(), n))
}

fn orient(s: &mut Session, i: OrientInput) -> CommandResult {
    let given = [
        i.rotate.is_some(),
        i.set.is_some(),
        i.reset == Some(true),
        i.face.is_some(),
        i.down.is_some(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if given != 1 {
        return Err(invalid(
            "Give one of `rotate`, `set`, `reset: true`, `face` or `down`.",
        ));
    }
    for v in [i.rotate, i.set, i.down].into_iter().flatten() {
        if v.iter().any(|x| !x.is_finite()) {
            return Err(invalid("The angles and directions must be numbers."));
        }
    }
    let names = body_names(s, i.doc.as_deref())?;
    // a face says which body it is on
    let (body, down) = match i.face {
        Some(pick) => {
            let (b, n) = face_normal(s, i.doc.as_deref(), pick)?;
            if let Some(asked) = &i.body
                && *asked != b
            {
                return Err(invalid(format!(
                    "The face is on the body `{b}`, not on `{asked}`."
                )));
            }
            (b, Some(n))
        }
        None => (which_body(&names, i.body.as_deref())?, i.down),
    };
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let p = r.plan_mut(&body);
        let next: M3 = if let Some(a) = i.rotate {
            mul(&from_angles(a), &p.rotation)
        } else if let Some(a) = i.set {
            from_angles(a)
        } else if let Some(d) = down {
            lay_flat(&p.rotation, d)
                .ok_or_else(|| invalid("`down` must not be the zero vector."))?
        } else {
            IDENTITY
        };
        p.rotation = orthonormal(&next);
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColourInput {
    doc: Option<String>,
    /// The body whose filament slot is set. Left out: only the slot's colour or name changes.
    body: Option<String>,
    /// The filament slot, 1 to 16. With `body`: the slot the body is printed in; without, the
    /// slot whose colour or name changes. With `body` and only `colour`, the body's own slot.
    slot: Option<u32>,
    /// The slot's display colour, `#RRGGBB`.
    colour: Option<String>,
    /// The slot's name (for example "Filament 2").
    name: Option<String>,
}

fn set_colour(s: &mut Session, i: ColourInput) -> CommandResult {
    if let Some(k) = i.slot
        && (k == 0 || k > MAX_SLOTS)
    {
        return Err(invalid(format!(
            "`slot` must be from 1 to {MAX_SLOTS}, not {k}."
        )));
    }
    let colour = match &i.colour {
        Some(c) => Some(colour_text(parse_colour(c).map_err(invalid)?)),
        None => None,
    };
    if i.body.is_none() && i.slot.is_none() {
        return Err(invalid("Say `body`, `slot` or both."));
    }
    if i.body.is_none() && colour.is_none() && i.name.is_none() {
        return Err(invalid(
            "Without `body`, say the slot's `colour` or `name`.",
        ));
    }
    if let Some(n) = &i.name
        && n.trim().is_empty()
    {
        return Err(invalid("`name` must not be empty."));
    }
    let body = match &i.body {
        Some(b) => {
            let names = body_names(s, i.doc.as_deref())?;
            Some(which_body(&names, Some(b))?)
        }
        None => None,
    };
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let slot = match (&body, i.slot) {
            (Some(b), Some(k)) => {
                r.plan_mut(b).slot = k;
                k
            }
            (Some(b), None) => r.plan(b).slot,
            (None, Some(k)) => k,
            (None, None) => 1,
        };
        r.ensure_slot(slot);
        let f = &mut r.filaments[slot as usize - 1];
        if let Some(c) = &colour {
            f.colour = c.clone();
        }
        if let Some(n) = &i.name {
            f.name = n.trim().to_owned();
        }
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoleInput {
    doc: Option<String>,
    body: Option<String>,
    /// `model` (part of what is made) or `support` (printed with it and broken off).
    role: Role,
}

fn set_role(s: &mut Session, i: RoleInput) -> CommandResult {
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        r.plan_mut(&body).role = i.role;
        Ok(())
    })?;
    answer(s, Some(&id))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SculptInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// `true`: print the sculpted shape of the body (the default for a body that has a sculpt
    /// skin); `false`: print the plain CAD body.
    use_sculpt: bool,
}

fn set_sculpt(s: &mut Session, i: SculptInput) -> CommandResult {
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let (id, has) = store::edit(s, i.doc.as_deref(), |r| {
        r.plan_mut(&body).use_sculpt = i.use_sculpt;
        Ok(r.skin_of(&body).is_some())
    })?;
    let mut out = answer(s, Some(&id))?;
    if !has {
        out.warnings.push(format!(
            "The body `{body}` has no sculpt skin, so the choice has no effect (make one with sculpt.create and `frame`: {{\"kind\": \"body\"}})."
        ));
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionsInput {
    doc: Option<String>,
    /// Who the exported 3MF says wrote it: `bambu_studio` (the default) or `norse_paracad`.
    writer: Option<crate::model::Writer>,
}

fn set_options(s: &mut Session, i: OptionsInput) -> CommandResult {
    let Some(w) = i.writer else {
        return Err(invalid(
            "Say `writer`: \"bambu_studio\" or \"norse_paracad\".",
        ));
    };
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        r.writer = w;
        Ok(())
    })?;
    answer(s, Some(&id))
}

fn clear(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, _, exists) = store::load(s, i.doc.as_deref())?;
    if !exists {
        return Err(CommandError::new(
            "no_print",
            "The part has no print recipe to clear.",
        ));
    }
    store::remove(s.document_mut(Some(&id))?);
    Ok(Output::new(json!({"doc": id, "cleared": true})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    doc: Option<String>,
    /// The thinnest wall that prints, mm (default 1.2).
    min_wall: Option<f64>,
    /// The largest overhang that prints without support, degrees from the vertical (default 45).
    max_overhang_angle: Option<f64>,
    /// How far from its contact points a support holds the overhang, mm (default 4): the
    /// overhang further from every support is reported as not reached.
    support_reach: Option<f64>,
    /// Check only this plate (a number). Left out: every plate, with a status per plate in
    /// `plates` and the worst one overall.
    plate: Option<u32>,
}

fn check_json(
    name: &str,
    p: &Placed,
    c: &BodyCheck,
    opt: &CheckOptions,
    cover: Option<&crate::support_check::Cover>,
    reach: f64,
) -> (Value, Vec<String>, Vec<String>) {
    let mut issues: Vec<String> = Vec::new();
    let mut attention: Vec<String> = Vec::new();
    if !c.on_plate {
        issues.push(format!("`{name}` is not inside the build plate."));
    }
    if !c.watertight {
        issues.push(format!("`{name}` is not closed (its mesh has open edges)."));
    }
    if c.self_intersections > 0 {
        issues.push(format!(
            "`{name}` crosses itself ({} pairs of triangles).",
            c.self_intersections
        ));
    }
    let mut notes: Vec<String> = Vec::new();
    match cover {
        // the supports hold what is within their reach
        Some(cv) if p.plan.role == Role::Model => {
            let left = (cv.overhang - cv.covered).max(0.0);
            if left > crate::check::ATTENTION_AREA_MM2 {
                attention.push(format!(
                    "`{name}` has {left:.1} mm2 of overhang that no support holds."
                ));
            }
            if left > 0.05 {
                notes.push(format!(
                    "`{name}` has {left:.1} mm2 of overhang steeper than {} degrees that no support reaches (more than {reach} mm from every contact); {:.1} mm2 is held by its {} support(s).",
                    opt.max_overhang_deg, cv.covered, cv.supports
                ));
            } else if cv.overhang > 0.0 {
                notes.push(format!(
                    "`{name}`: all its {:.1} mm2 of overhang is within {reach} mm of its supports.",
                    cv.overhang
                ));
            }
        }
        _ => {
            if c.overhang_area > crate::check::ATTENTION_AREA_MM2 && p.plan.role == Role::Model {
                attention.push(format!(
                    "`{name}` has {:.1} mm2 of overhang and no support under it.",
                    c.overhang_area
                ));
            }
            if c.overhang_area > 0.0 && p.plan.role == Role::Model {
                notes.push(format!(
                    "`{name}` has {:.1} mm2 of overhang steeper than {} degrees: it needs support there, or another orientation.",
                    c.overhang_area, opt.max_overhang_deg
                ));
            }
        }
    }
    if let Some(w) = &c.wall
        && w.thin_triangles > 0
    {
        if w.thin_area > crate::check::ATTENTION_AREA_MM2 {
            attention.push(format!(
                "`{name}` has {:.1} mm2 of wall thinner than {} mm.",
                w.thin_area, opt.min_wall
            ));
        }
        notes.push(format!(
            "`{name}` has walls thinner than {} mm (thinnest {:.3} mm).",
            opt.min_wall,
            w.min.unwrap_or(0.0)
        ));
    }
    if c.tiny_triangles > 0 {
        notes.push(format!(
            "`{name}` has {} tiny triangles (no area).",
            c.tiny_triangles
        ));
    }
    let wall = match &c.wall {
        Some(w) => json!({
            "min_mm": w.min.map(r3n),
            "limit_mm": opt.min_wall,
            "thin_triangles": w.thin_triangles,
            "thin_area_mm2": r3(w.thin_area),
            "thinnest_at": w.thinnest_at.map(p3),
        }),
        None => Value::Null,
    };
    let v = json!({
        "body": name,
        "role": p.plan.role.as_str(),
        "slot": p.plan.slot,
        "triangles": c.triangles,
        "watertight": c.watertight,
        "printable_mesh": c.printable_mesh,
        "self_intersections": c.self_intersections,
        "tiny_triangles": c.tiny_triangles,
        "volume_mm3": r3(c.volume),
        "on_plate": c.on_plate,
        "footprint": {"min": [r3(p.min[0]), r3(p.min[1])], "max": [r3(p.max[0]), r3(p.max[1])]},
        "height": r3(p.max[2]),
        "overhang": {
            "area_mm2": r3(c.overhang_area),
            "triangles": c.overhang_triangles,
            "max_angle_deg": c.overhang_worst_deg.map(r3),
            "limit_angle_deg": opt.max_overhang_deg,
            "lowest_at": c.overhang_lowest.map(p3),
            "supported_mm2": cover.map(|cv| r3(cv.covered)),
            "unsupported_mm2": cover.map(|cv| r3((cv.overhang - cv.covered).max(0.0))),
            "supports": cover.map_or(0, |cv| cv.supports),
        },
        "wall_thickness": wall,
        "issues": issues,
        "attention": attention,
        "notes": notes,
    });
    (v, issues, attention)
}

fn r3n(x: f64) -> f64 {
    r3(x)
}

fn check(s: &mut Session, i: CheckInput) -> CommandResult {
    let mut opt = CheckOptions::default();
    if let Some(w) = i.min_wall {
        if !(w.is_finite() && w > 0.0) {
            return Err(invalid(format!("`min_wall` must be above 0 mm, not {w}.")));
        }
        opt.min_wall = w;
    }
    if let Some(a) = i.max_overhang_angle {
        if !(0.0..=90.0).contains(&a) {
            return Err(invalid(format!(
                "`max_overhang_angle` must be from 0 to 90 degrees, not {a}."
            )));
        }
        opt.max_overhang_deg = a;
    }
    let reach = i
        .support_reach
        .unwrap_or(crate::support_check::DEFAULT_REACH);
    if !(reach.is_finite() && (0.0..=100.0).contains(&reach)) {
        return Err(invalid(format!(
            "`support_reach` must be from 0 to 100 mm, not {reach}."
        )));
    }
    let (id, recipe, exists) = store::load(s, i.doc.as_deref())?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let all_placed = place_all(&recipe, &bodies);
    let several = recipe.plate_numbers().len() > 1;
    let wanted_plates: Vec<u32> = match i.plate {
        Some(n) if recipe.has_plate(n) => vec![n],
        Some(n) => return Err(crate::plate_cmds::no_plate(n, &recipe)),
        None => recipe.plate_numbers(),
    };
    if !all_placed
        .iter()
        .any(|p| wanted_plates.contains(&p.plan.plate))
    {
        return Err(CommandError::new(
            "nothing_on_plate",
            "There is nothing on the plate to check.",
        )
        .with_hint("Make a body, or put one back with print.place and `include: true`."));
    }
    let mut warnings: Vec<String> = Vec::new();
    let mut list: Vec<Value> = Vec::new();
    let mut all_issues: Vec<String> = Vec::new();
    let mut all_attention: Vec<String> = Vec::new();
    let mut over: Vec<Value> = Vec::new();
    let mut plate_rows: Vec<Value> = Vec::new();
    let mut sup_json: Vec<Value> = Vec::new();
    // the brims and rafts, as they stand on the plate
    let mut extras: Vec<(String, String, Mesh)> = Vec::new();
    let mut cavities: Vec<crate::cavity::BodyCavities> = Vec::new();
    if !recipe.chamfer_brims.is_empty() || !recipe.rafts.is_empty() || !recipe.cavities.is_empty() {
        let split = crate::split::split_all(s, Some(&id), &recipe, &bodies)?;
        warnings.extend(split.warnings.iter().cloned());
        cavities = split.cavities.clone();
        for piece in split.pieces.iter().filter(|x| x.kind.is_support()) {
            if let Some(p) = all_placed.iter().find(|p| p.plan.body == piece.body) {
                extras.push((piece.body.clone(), piece.name.clone(), p.mesh(&piece.mesh)));
            }
        }
    }
    for &number in &wanted_plates {
        let bed = recipe.bed_of(number);
        let placed: Vec<Placed> = all_placed
            .iter()
            .filter(|p| p.plan.plate == number)
            .cloned()
            .collect();
        // the supports of the bodies on this plate only
        let mut here = recipe.clone();
        here.supports
            .retain(|sp| recipe.plate_of(&sp.body) == number);
        let extras_here: Vec<(String, String, Mesh)> = extras
            .iter()
            .filter(|(b, _, _)| recipe.plate_of(b) == number)
            .cloned()
            .collect();
        let sup = crate::support_check::check_supports(
            &here,
            &bodies,
            &placed,
            &extras_here,
            &bed,
            opt.max_overhang_deg,
            reach,
        );
        let mut issues_here: Vec<String> = Vec::new();
        let mut attention_here: Vec<String> = Vec::new();
        for p in &placed {
            let Some((_, model)) = bodies.iter().find(|(n, _)| *n == p.plan.body) else {
                continue;
            };
            let mesh = p.mesh(model);
            let c = check_body(&mesh, p, &bed, &opt);
            if c.wall.is_none() {
                warnings.push(format!(
                    "The wall thickness of `{}` was not measured: {} triangles is more than {TRIANGLE_CAP}.",
                    p.plan.body, c.triangles
                ));
            }
            let cover = sup.cover.iter().find(|x| x.body == p.plan.body);
            let (mut v, issues, att) = check_json(&p.plan.body, p, &c, &opt, cover, reach);
            v["plate"] = json!(number);
            if let Some(sc) = recipe.sculpt_printed(&p.plan.body) {
                v["shape"] = json!("sculpt");
                v["sculpt"] = json!(sc);
                if let Some(n) = v["notes"].as_array_mut() {
                    n.push(json!(format!(
                        "`{}` is checked as its sculpted shape (sculpt `{sc}`, {} triangles).",
                        p.plan.body, c.triangles
                    )));
                }
                if c.triangles > crate::support::build::MODEL_TRIANGLE_CAP {
                    warnings.push(format!(
                        "The sculpted shape of `{}` has {} triangles: supports are refused above {}. Make the skin coarser with sculpt.remesh (a lower `resolution`), or switch `Use sculpt shape` off.",
                        p.plan.body, c.triangles, crate::support::build::MODEL_TRIANGLE_CAP
                    ));
                }
            } else {
                v["shape"] = json!("cad");
            }
            let mut att = att;
            // the cavities cut into the printed body and the strength they cost (F16.10k)
            if let Some(bc) = cavities.iter().find(|c| c.body == p.plan.body) {
                v["cavities"] = bc.to_json();
                let left = bc.remaining();
                if bc.strength.is_some() && left < crate::cavity::WARN_BELOW {
                    att.push(format!(
                        "`{}`: the cavities leave only {:.0} % of the cross-section at the weakest layer ({:.2} mm over the bottom); the part is weaker there.",
                        p.plan.body,
                        100.0 * left,
                        bc.strength.as_ref().map_or(0.0, |x| x.weakest_z)
                    ));
                }
                if let Some(n) = v["notes"].as_array_mut() {
                    for r in bc.reports.iter().filter(|r| r.applied()) {
                        n.push(json!(format!(
                            "`{}` has {} cavities ({}): {:.2} mm3 are cut out of the printed object (experimental).",
                            p.plan.body, r.kind.replace('_', " "), r.count, r.removed_mm3
                        )));
                    }
                    if let Some(sx) = &bc.strength {
                        n.push(json!(format!(
                            "`{}`: {:.1} % of the cross-section is left at the weakest layer ({:.2} mm over the bottom).",
                            p.plan.body, 100.0 * sx.remaining, sx.weakest_z
                        )));
                    }
                }
            }
            issues_here.extend(issues);
            attention_here.extend(att);
            list.push(v);
        }
        for (a, b) in overlaps(&placed) {
            issues_here.push(format!(
                "`{}` and `{}` overlap on the plate.",
                placed[a].plan.body, placed[b].plan.body
            ));
            over.push(json!([placed[a].plan.body, placed[b].plan.body]));
        }
        issues_here.extend(sup.issues.iter().cloned());
        // supports in the recipe that could not be made
        let wanted = sup.json["count"].as_u64().unwrap_or(0);
        let made = sup.json["made"].as_u64().unwrap_or(0);
        if wanted > made {
            attention_here.push(format!(
                "{} of {wanted} supports were not made (see print.support_list for why).",
                wanted - made
            ));
        }
        let level = crate::check::Level::of(issues_here.len(), attention_here.len());
        plate_rows.push(json!({
            "number": number,
            "status": level.name(),
            "ready": issues_here.is_empty(),
            "bodies": placed.iter().map(|p| p.plan.body.clone()).collect::<Vec<_>>(),
            "issues": issues_here,
            "attention": attention_here,
            "bed": plate_json(&bed),
        }));
        let tag = |t: &String| {
            if several {
                format!("Plate {number}: {t}")
            } else {
                t.clone()
            }
        };
        all_issues.extend(issues_here.iter().map(tag));
        all_attention.extend(attention_here.iter().map(tag));
        sup_json.push(sup.json);
    }
    let level = crate::check::Level::of(all_issues.len(), all_attention.len());
    let supports = merge_support_json(sup_json);
    let mut out = Output::new(json!({
        "doc": id,
        "recipe": exists,
        "status": level.name(),
        "ready": all_issues.is_empty(),
        "issues": all_issues,
        "attention": all_attention,
        "bodies": list,
        "overlaps": over,
        "supports": supports,
        "plates": plate_rows,
        "plate": plate_json(&recipe.plate),
        "options": {"min_wall_mm": opt.min_wall, "max_overhang_angle_deg": opt.max_overhang_deg, "triangle_cap": TRIANGLE_CAP, "support_reach_mm": reach},
    }));
    out.warnings = warnings;
    Ok(out)
}

/// The support answers of the plates as one: counts added, lists joined.
fn merge_support_json(mut parts: Vec<Value>) -> Value {
    if parts.len() <= 1 {
        return parts.pop().unwrap_or_else(|| json!({"count": 0}));
    }
    let mut out =
        json!({"count": 0, "made": 0, "touching": [], "supports": [], "brims_and_rafts": []});
    for p in &parts {
        for k in ["count", "made"] {
            out[k] = json!(out[k].as_u64().unwrap_or(0) + p[k].as_u64().unwrap_or(0));
        }
        for k in ["touching", "supports", "brims_and_rafts"] {
            if let (Some(dst), Some(src)) = (out[k].as_array_mut(), p[k].as_array()) {
                dst.extend(src.iter().cloned());
            }
        }
        if out.get("reach_mm").is_none() && p.get("reach_mm").is_some() {
            out["reach_mm"] = p["reach_mm"].clone();
        }
    }
    out
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    doc: Option<String>,
    /// The file to write, inside the project folder; `.3mf` is put on.
    path: String,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
    /// Who the file says wrote it, for this export only (the recipe's choice when left out;
    /// set it for the document with print.set_options): `bambu_studio` (the default: the
    /// slicer's name as writer and its project files under `Metadata/`, so it reads the
    /// filament slots and colours without a warning; Norse ParaCAD stays in `paracad:writer`) or
    /// `norse_paracad` (a plain core 3MF; the slicer loads the shapes only).
    writer: Option<crate::model::Writer>,
    /// The slicer presets the project names (printer model, printer, process and filament
    /// preset names as the slicer lists them). Default: the set that was checked.
    slicer_profile: Option<slicer_hints::SlicerProfile>,
    /// Write only this plate (its number) as its own 3MF, at `path`. With several plates one of
    /// `plate` and `all` is needed.
    plate: Option<u32>,
    /// Write every plate that has bodies on it, one 3MF each: `path` with `-plate1`, `-plate2`,
    /// ... put on the name. (One project file with several plates is not written: it is not
    /// known that the 3MF/slicer project format carries plates.)
    #[serde(default)]
    all: bool,
}

/// One object of the file: a body whole, or one solid of a split body.
struct Printed {
    owner: usize,
    name: String,
    slot: u32,
    role: Role,
    mesh: Mesh,
    meta: Vec<(String, String)>,
}

/// What [`export_bytes`] gives: the document id, the package, the objects in it (name, slot,
/// triangles) and warnings from cutting the bodies (regions, brims, rafts).
pub type Exported = (String, Vec<u8>, Vec<Value>, Vec<String>);

/// The 3MF package of a part's plate, and the objects in it (name, slot, triangles).
pub fn export_bytes(
    s: &mut Session,
    doc: Option<&str>,
    hints: Option<&slicer_hints::SlicerProfile>,
    plate: Option<u32>,
) -> Result<Exported, CommandError> {
    let (id, mut recipe, _) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let mut placed = place_all(&recipe, &bodies);
    match plate {
        Some(n) if !recipe.has_plate(n) => return Err(crate::plate_cmds::no_plate(n, &recipe)),
        Some(n) => placed.retain(|p| p.plan.plate == n),
        None if recipe.plate_numbers().len() > 1 => {
            return Err(CommandError::new(
                "several_plates",
                "The document has several plates: say which one to export.",
            )
            .with_hint("Give `plate` (a number) or `all: true` (one file per plate)."));
        }
        None => {}
    }
    if placed.is_empty() {
        return Err(CommandError::new(
            "nothing_on_plate",
            "There is nothing on the plate to export.",
        )
        .with_hint("Make a body, or put one back with print.place and `include: true`."));
    }
    let split = crate::split::split_all(s, Some(&id), &recipe, &bodies)?;
    // a body whose corners could not be chamfered keeps plain ears (they would overlap it)
    for sp in recipe.supports.iter_mut() {
        let failed = split
            .bottoms
            .iter()
            .any(|r| r.what == "ear_chamfer" && r.problem.is_some() && r.body == sp.body);
        if let (true, crate::support::model::Kind::MouseEar(e)) = (failed, &mut sp.kind) {
            e.chamfer = false;
        }
    }
    // what is printed: a body whole, or the solids it is cut into
    let mut printed: Vec<Printed> = Vec::new();
    for (k, p) in placed.iter().enumerate() {
        if split.has(&p.plan.body) {
            for piece in split.pieces_of(&p.plan.body) {
                let mut meta = vec![
                    ("piece".to_owned(), piece.kind.as_str().to_owned()),
                    ("parent_body".to_owned(), piece.body.clone()),
                ];
                if let Some(r) = piece.region {
                    meta.push(("region".to_owned(), r.to_string()));
                }
                // the cavities cut into the body (the exact kinds that were made)
                if !piece.kind.is_support()
                    && let Some(bc) = split.cavities.iter().find(|c| c.body == piece.body)
                {
                    let kinds = bc.applied_kinds();
                    if !kinds.is_empty() {
                        meta.push(("cavity".to_owned(), kinds.join(",")));
                    }
                }
                let target = match piece.kind {
                    crate::split::PieceKind::Interface => Some(crate::regions::Target::Body),
                    crate::split::PieceKind::RaftInterface => Some(crate::regions::Target::Raft),
                    _ => None,
                };
                if let Some(t) = target
                    && let Some(i) =
                        crate::regions::interface_on(&recipe.interfaces, &piece.body, t)
                {
                    meta.push(("interface_gap_mm".to_owned(), i.gap_mm.to_string()));
                    meta.push(("interface_layers".to_owned(), i.layers.to_string()));
                }
                printed.push(Printed {
                    owner: k,
                    name: piece.name.clone(),
                    slot: piece.slot,
                    // a brim or a raft holds the body up whatever the body is
                    role: if piece.kind.is_support() {
                        Role::Support
                    } else {
                        p.plan.role
                    },
                    mesh: piece.mesh.clone(),
                    meta,
                });
            }
        } else if let Some((_, mesh)) = bodies.iter().find(|(n, _)| *n == p.plan.body) {
            printed.push(Printed {
                owner: k,
                name: p.plan.body.clone(),
                slot: p.plan.slot,
                role: p.plan.role,
                mesh: mesh.clone(),
                meta: match recipe.sculpt_printed(&p.plan.body) {
                    Some(sc) => vec![
                        ("shape".to_owned(), "sculpt".to_owned()),
                        ("sculpt".to_owned(), sc.to_owned()),
                    ],
                    None => Vec::new(),
                },
            });
        }
    }
    // the supports, made against the bodies as they stand (crate::support)
    for (owner, name, slot, mesh, meta) in
        crate::support::commands::printed_supports(&recipe, &bodies, &placed)
    {
        printed.push(Printed {
            owner,
            name,
            slot,
            role: Role::Support,
            mesh,
            meta,
        });
    }
    let top = printed.iter().map(|o| o.slot).max().unwrap_or(1);
    recipe.ensure_slot(top);
    // the slots up to the highest one a body is printed in: a slicer makes a filament of each
    let slots: Vec<SlotMaterial> = recipe.filaments[..top as usize]
        .iter()
        .map(|f| SlotMaterial {
            name: f.name.clone(),
            colour: parse_colour(&f.colour).unwrap_or([200, 200, 200]),
        })
        .collect();
    let mut objects = Vec::new();
    let mut owners = Vec::new();
    for Printed {
        owner: k,
        name,
        slot,
        role,
        mesh,
        meta,
    } in printed
    {
        owners.push(k);
        objects.push(ExportObject {
            name,
            role,
            slot,
            colour: slots[slot as usize - 1].colour,
            mesh,
            transform: placed[k].three_mf_transform(),
            meta,
        });
    }
    let title = s
        .entry(Some(&id))?
        .1
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map_or_else(|| id.clone(), |n| n.to_string_lossy().into_owned());
    let application = match hints {
        Some(_) => slicer_hints::PROJECT_APPLICATION.to_owned(),
        None => threemf::writer(),
    };
    // a body printed as several objects (its cut solids, brim, raft, supports) is one object of
    // components, so a slicer keeps the pieces where they are to each other (it drops an object
    // that does not rest on the plate onto it)
    let mut groups: Vec<threemf::Group> = Vec::new();
    for (k, p) in placed.iter().enumerate() {
        let members: Vec<usize> = (0..objects.len()).filter(|&i| owners[i] == k).collect();
        if members.len() > 1 {
            groups.push(threemf::Group {
                name: p.plan.body.clone(),
                slot: p.plan.slot,
                members,
            });
        }
    }
    let model = threemf::model_xml_grouped(&title, &application, &slots, &objects, &groups)
        .map_err(|e| CommandError::new("export_failed", e))?;
    let extra = if let Some(profile) = hints {
        let grouped = |i: usize| groups.iter().any(|g| g.members.contains(&i));
        let h: Vec<slicer_hints::HintObject> = objects
            .iter()
            .enumerate()
            .filter(|(k, _)| !grouped(*k))
            .map(|(k, o)| slicer_hints::HintObject {
                id: k as u32 + 2,
                name: o.name.clone(),
                slot: o.slot,
                role: o.role,
                triangles: o.mesh.triangles.len(),
            })
            .collect();
        let hg: Vec<slicer_hints::HintGroup> = groups
            .iter()
            .enumerate()
            .map(|(g, group)| slicer_hints::HintGroup {
                id: threemf::group_id(objects.len(), g),
                name: group.name.clone(),
                slot: group.slot,
                parts: group
                    .members
                    .iter()
                    .map(|&i| (i as u32 + 2, objects[i].name.clone(), objects[i].slot))
                    .collect(),
            })
            .collect();
        let colours: Vec<String> = slots.iter().map(|s| colour_text(s.colour)).collect();
        slicer_hints::parts_grouped(&h, &hg, profile, &colours)
    } else {
        Vec::new()
    };
    let bytes =
        threemf::package(&model, &extra).map_err(|e| CommandError::new("export_failed", e))?;
    let listed = objects
        .iter()
        .zip(owners.iter().map(|&k| &placed[k]))
        .map(|(o, p)| {
            json!({"name": o.name, "slot": o.slot, "colour": colour_text(o.colour), "role": o.role.as_str(),
                   "vertices": o.mesh.points.len(), "triangles": o.mesh.triangles.len(),
                   "centre": [r3(p.centre()[0]), r3(p.centre()[1])], "height": r3(p.max[2])})
        })
        .collect();
    Ok((id, bytes, listed, split.warnings))
}

fn export_3mf(s: &mut Session, i: ExportInput) -> CommandResult {
    if i.plate.is_some() && i.all {
        return Err(invalid("Give `plate` or `all: true`, not both."));
    }
    let base = s.resolve_path(&i.path, true)?.with_extension("3mf");
    let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
    // what is written: (plate, file)
    let jobs: Vec<(Option<u32>, std::path::PathBuf)> = if i.all {
        let (_, bodies) = part_bodies(s, i.doc.as_deref())?;
        let placed = place_all(&recipe, &bodies);
        let stem = base
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        recipe
            .plate_numbers()
            .into_iter()
            .filter(|n| placed.iter().any(|p| p.plan.plate == *n))
            .map(|n| (Some(n), base.with_file_name(format!("{stem}-plate{n}.3mf"))))
            .collect()
    } else {
        vec![(i.plate, base)]
    };
    if jobs.is_empty() {
        return Err(CommandError::new(
            "nothing_on_plate",
            "There is nothing on any plate to export.",
        )
        .with_hint("Make a body, or put one back with print.place and `include: true`."));
    }
    for (_, target) in &jobs {
        if target.exists() && !i.overwrite {
            return Err(CommandError::new(
                "file_exists",
                format!("{} already exists.", target.display()),
            )
            .with_hint("Choose another name, or set overwrite: true."));
        }
    }
    let profile = i.slicer_profile.clone().unwrap_or_default();
    profile.validate().map_err(invalid)?;
    let writer = i.writer.unwrap_or(recipe.writer);
    let hints = writer == crate::model::Writer::BambuStudio;
    let mut written: Vec<Value> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut doc_id = String::new();
    for (plate, target) in &jobs {
        let (id, bytes, objects, cut_warnings) =
            export_bytes(s, i.doc.as_deref(), hints.then_some(&profile), *plate)?;
        std::fs::write(target, &bytes).map_err(|e| {
            CommandError::new(
                "file_error",
                format!("could not write {}: {e}", target.display()),
            )
        })?;
        written.push(json!({
            "plate": plate.unwrap_or(1),
            "file": target.display().to_string(),
            "bytes": bytes.len(),
            "objects": objects,
        }));
        warnings.extend(cut_warnings);
        doc_id = id;
    }
    let first = written[0].clone();
    let mut out = Output::new(json!({
        "doc": doc_id,
        "file": first["file"],
        "bytes": first["bytes"],
        "objects": first["objects"],
        "files": written,
        "writer": writer.as_str(),
    }));
    out.warnings.extend(warnings);
    out.warnings
        .extend(crate::support::commands::export_warnings(s, Some(&doc_id))?);
    if hints {
        out.warnings.push(
            format!("The file names `{}` as its writer (Application) and carries that slicer's project files under Metadata/ (not part of the 3MF standard), with the presets `{}`, `{}`, `{}`, so it reads the filament slots and colours without a warning. Norse ParaCAD's own name is in `paracad:writer`. Choose `writer: \"norse_paracad\"` for a plain file. See docs/PRINT.md for what is checked.", slicer_hints::PROJECT_APPLICATION, profile.printer_preset, profile.process_preset, profile.filament_preset),
        );
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.create",
        CommandKind::Write,
        "Start the print recipe of a part (kept in the document as extra/print.json; undo takes it back): the build plate (default 256 x 256 x 256 mm) and every body of the part on it as a model in filament slot 1, laid out in a row. Not a slicer: the plate is exported as 3MF for one. Example: {\"plate\": {\"width\": 220, \"depth\": 220, \"height\": 250}}.",
        create,
    );
    r.add(
        MODULE,
        "print.get",
        CommandKind::Read,
        "The print recipe of a part and where every body stands on the plate: plate size, filament slots with colours, and per body whether it is included, its role, slot, colour, rotation, place (`at`, or the automatic layout), footprint and height. Bodies always rest on the plate (lowest point at Z = 0). A part without a recipe answers with the defaults and `exists: false`. Example: {}.",
        get,
    );
    r.add(
        MODULE,
        "print.list",
        CommandKind::Read,
        "List the bodies of a part with their print role, filament slot and colour, and the filament slots. Example: {}.",
        list,
    );
    r.add(
        MODULE,
        "print.set_plate",
        CommandKind::Write,
        "Set the build plate of the print recipe: `width` (X), `depth` (Y), `height` (Z), mm, and `shape` (`rectangle` or `round`) and `front` (`south`, `north`, `east`, `west`: the edge facing the person at the printer). For saved and starter beds see print.bed_use. Example: {\"width\": 220, \"depth\": 220}.",
        set_plate,
    );
    r.add(
        MODULE,
        "print.place",
        CommandKind::Write,
        "Place a body on the plate: `at` [x, y] puts the middle of its footprint there (mm from the plate's front left corner), `auto: true` goes back to the automatic layout, `include: false` leaves it off the plate and out of the export. The body always rests on the plate. Example: {\"body\": \"Solid1\", \"at\": [60, 80]}.",
        place,
    );
    r.add(
        MODULE,
        "print.scale",
        CommandKind::Write,
        "Print a body larger or smaller: `factor` (0.1 to 10, one factor all round, about the model origin; 1 is as modelled). The footprint, height, layers, supports, check and the exported mesh are of the scaled body, and the body still rests on the plate. Colour regions, interface, chamfer with brim, raft and cavities are made on the solid as modelled and are left out (with a warning) while the factor is not 1. Undo takes it back. Example: {\"body\": \"Solid1\", \"factor\": 0.5}.",
        scale,
    );
    r.add(
        MODULE,
        "print.orient",
        CommandKind::Write,
        "Turn a body on the plate. One of: `rotate` [x, y, z] degrees about the plate's axes on top of the present turn, `set` [x, y, z] degrees from the body as modelled, `reset: true`, `face` (lay flat on this face: `{\"index\": n}`, `{\"near\": [x, y, z]}` or `{\"where\": ...}` as model.faces gives them) or `down` (a direction of the body that is to point down). The lowest point is always dropped onto the plate. Example: {\"body\": \"Solid1\", \"face\": {\"near\": [10, 0, 5]}}.",
        orient,
    );
    r.add(
        MODULE,
        "print.set_colour",
        CommandKind::Write,
        "Choose the filament slot (1 to 16) a body is printed in, and the display colour or name of a slot: `body` with `slot` sets the body's slot; `colour` (#RRGGBB) and `name` change the slot (the body's own when only `body` is given). The colour is only what is shown: which plastic is in the slot is the slicer's business. Example: {\"body\": \"Solid2\", \"slot\": 2, \"colour\": \"#D62828\"}.",
        set_colour,
    );
    r.add(
        MODULE,
        "print.set_role",
        CommandKind::Write,
        "Say what a body is on the plate: `model` or `support` (printed with the model and broken off afterwards). A support body is left out of the overhang notes and marked as support in the exported file. Example: {\"body\": \"Solid2\", \"role\": \"support\"}.",
        set_role,
    );
    r.add(
        MODULE,
        "print.set_sculpt",
        CommandKind::Write,
        "Choose the shape that is printed for a body that has a sculpt skin (sculpt.create with a `frame` of kind body): `use_sculpt: true` (the default) prints the sculpted shape, the same closed outward mesh as sculpt.mesh; `false` prints the plain CAD body. The print check, the placing, the supports and the 3MF all use the chosen shape; the sculpt follows the body when its dimensions change. Colour regions (faces, height), the interface, the chamfer with brim and the raft are made on the CAD solid and are left out for a sculpted shape. Supports are refused above 100000 triangles (make the skin coarser with sculpt.remesh). Without a sculpt on the body the choice has no effect. print.get and print.list show `has_sculpt`, `sculpt`, `use_sculpt` and `shape`. Example: {\"body\": \"Solid1\", \"use_sculpt\": false}.",
        set_sculpt,
    );
    r.add(
        MODULE,
        "print.set_options",
        CommandKind::Write,
        "Set the export options of the print recipe, kept in the document: `writer`, who the exported 3MF says wrote it. `bambu_studio` (the default) names that slicer as the writer and adds its project files, so it reads the filament slots and colours without a warning; Norse ParaCAD's own name is kept in `paracad:writer`. `norse_paracad` writes a plain core 3MF that names Norse ParaCAD; the slicer then loads the shapes only. Example: {\"writer\": \"norse_paracad\"}.",
        set_options,
    );
    r.add(
        MODULE,
        "print.clear",
        CommandKind::Write,
        "Remove the print recipe of a part (undo brings it back). Example: {}.",
        clear,
    );
    r.add(
        MODULE,
        "print.check",
        CommandKind::Read,
        "Check the bodies as they stand on the plate, with the checks of sculpt.health: closed mesh, crossings, tiny triangles, wall thickness (`min_wall`, default 1.2 mm; skipped above 30000 triangles) and overhang steeper than `max_overhang_angle` (default 45 degrees from the vertical; faces resting on the plate need no support) for the body's turn on the plate, and whether bodies are inside the plate and apart. The supports (print.support_*), brims and rafts too: outside the plate, touching each other or another body, or nearer their body than their gap stops the print; per body the overhang within `support_reach` (default 4 mm) of a support's contacts is held (`supported_mm2`) and the rest is not (`unsupported_mm2`). `status` is the headline: `ready` (nothing to warn about), `needs_attention` (overhang no support holds, supports not made, thin walls: `attention` lists them) or `stopped` (the blockers in `issues`); `ready` stays true when nothing stops the print. Example: {\"max_overhang_angle\": 45}.",
        check,
    );
    r.add(
        MODULE,
        "print.export",
        CommandKind::Session,
        "Write the plate as a 3MF file for a slicer (inside the project folder; not replaced unless `overwrite`): one object per included body with its name, its filament slot as a base material with the display colour, its role in object metadata, and a build item that places it as the recipe says. `writer` (default: the document's choice, see print.set_options; out of the box `bambu_studio`): `bambu_studio` names that slicer as the writer and adds its project files under Metadata/ (per-object filament slot, slot colours, the slicer's presets by name from `slicer_profile`) so it reads them without a warning, Norse ParaCAD's name kept in `paracad:writer`; `norse_paracad` writes a plain core 3MF. See docs/PRINT.md. Several plates: `plate` (a number) writes that plate as its own 3MF at `path`; `all: true` writes one file per plate with bodies, `path` with -plate1, -plate2 ... on the name (no project file with several plates: not known to be carried). Example: {\"path\": \"plate.3mf\"}.",
        export_3mf,
    );
    r.mark_writes_files("print.export");
    crate::bed::register(r);
    crate::region_cmds::register(r);
    crate::support::commands::register(r);
    crate::bottom_cmds::register(r);
    crate::cavity_cmds::register(r);
    crate::layers::register(r);
    crate::plate_cmds::register(r);
}

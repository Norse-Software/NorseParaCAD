//! The `print.support_*` commands: supports as parameters in the print recipe, made against
//! the model whenever they are looked at or exported.
//!
//! `print.support_suggest`, `print.support_add`, `print.support_move`, `print.support_set`,
//! `print.support_remove`, `print.support_list`. Registered by [`crate::commands::register`].

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_sculpt::export::Mesh;

use super::build::{self, Built, bed_corners, model_point};
use super::clearance::Model;
use super::geom::{self, V2};
use super::model::{KINDS, Kind, Support, next_id};
use super::suggest::{self, Options, anchored, model_direction};
use super::tunnel::{REMOVALS, Removal};
use crate::bodies::part_bodies;
use crate::model::{MAX_SLOTS, Recipe, V3};
use crate::place::{Placed, place_all};
use crate::regions::{Interface, Target};
use crate::store::{self, invalid};

const MODULE: &str = "print";

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn p3(p: V3) -> Value {
    json!([r4(p[0]), r4(p[1]), r4(p[2])])
}

/// The part's recipe, bodies and where they stand.
struct Scene {
    id: String,
    recipe: Recipe,
    exists: bool,
    bodies: Vec<(String, Mesh)>,
    placed: Vec<Placed>,
}

fn scene(s: &mut Session, doc: Option<&str>) -> Result<Scene, CommandError> {
    let (id, recipe, exists) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let placed = place_all(&recipe, &bodies);
    Ok(Scene {
        id,
        recipe,
        exists,
        bodies,
        placed,
    })
}

impl Scene {
    fn names(&self) -> Vec<String> {
        self.bodies.iter().map(|(n, _)| n.clone()).collect()
    }

    /// The body as it stands on the plate (its placement and placed mesh).
    fn stand(&self, body: &str) -> Option<(&Placed, Mesh)> {
        let p = self.placed.iter().find(|p| p.plan.body == body)?;
        let (_, m) = self.bodies.iter().find(|(n, _)| n == body)?;
        Some((p, p.mesh(m)))
    }

    fn stand_or_err(&self, body: &str) -> Result<(&Placed, Mesh), CommandError> {
        self.stand(body).ok_or_else(|| {
            CommandError::new(
                "body_not_on_plate",
                format!("The body `{body}` is not on the plate."),
            )
            .with_hint("Put it back with print.place and `include: true`.")
        })
    }
}

/// The body a command is about: the one named, or the only one.
fn which_body(names: &[String], body: Option<&str>) -> Result<String, CommandError> {
    match body {
        Some(b) if names.iter().any(|n| n == b) => Ok(b.to_owned()),
        Some(b) => Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{b}`."),
        )
        .with_hint(format!("Bodies: {}.", names.join(", ")))),
        None => match names.len() {
            1 => Ok(names[0].clone()),
            0 => Err(CommandError::new("no_body", "The part has no body.")
                .with_hint("Make the part first (an extrusion or a primitive).")),
            _ => Err(CommandError::new(
                "ambiguous_body",
                "The part has more than one body, so `body` must say which.",
            )
            .with_hint(format!("Bodies: {}.", names.join(", ")))),
        },
    }
}

/// One support made against the model, as the answers give it.
pub fn support_json(sp: &Support, b: &Built) -> Value {
    let sizes: Map<String, Value> = sp
        .kind
        .sizes()
        .into_iter()
        .map(|z| (z.name.to_owned(), json!(z.value)))
        .collect();
    let mut v = json!({
        "id": sp.id,
        "type": sp.kind.name(),
        "body": sp.body,
        "gap": sp.gap,
        "slot": sp.slot,
        "include": sp.include,
        "suggested": sp.suggested,
        "interface_set": sp.interface,
        "anchor": p3(sp.anchor),
        "sizes": sizes,
        "status": b.status.as_str(),
        "made": b.status.made(),
        "detail": b.detail,
        "at": [r4(b.at[0]), r4(b.at[1])],
        "top": b.top.map(r4),
        "contacts": b.contacts.iter().map(|&c| p3(c)).collect::<Vec<_>>(),
        "air_under_model": b.contacts.iter().zip(&b.over).map(|(c, o)| r4(o - c[2])).collect::<Vec<_>>(),
        "pieces": b.pieces,
        "clearance_mm": b.clearance.map(r4),
        "notes": sp.notes(),
    });
    match &sp.kind {
        Kind::SharkFin(f) => v["along"] = p3(f.along),
        Kind::Brim(b) => v["mode"] = json!(b.mode.name()),
        Kind::MouseEar(e) => v["chamfer"] = json!(e.chamfer),
        Kind::Comb(c) => v["along"] = p3(c.along),
        Kind::Tunnel(t) => {
            v["along"] = p3(t.along);
            v["removal"] = json!(t.removal.name());
        }
        Kind::Tree(t) => {
            v["tree_contacts"] = json!(t.contacts.iter().map(|&c| p3(c)).collect::<Vec<_>>());
        }
        _ => {}
    }
    if let Some((a, c)) = b.span {
        v["span"] = json!([r4(a), r4(c)]);
    }
    if matches!(sp.kind, Kind::Pillar(_)) {
        v["on_model"] = json!(b.on_model);
    }
    if let Some(m) = &b.mesh {
        v["triangles"] = json!(m.triangles.len());
        v["volume_mm3"] = json!(r4(m.signed_volume()));
    }
    v
}

/// Every support of the recipe made against the model (in the recipe's order), with the
/// support. Supports of bodies the part no longer has are left out.
pub fn build_all(
    recipe: &Recipe,
    bodies: &[(String, Mesh)],
    placed: &[Placed],
) -> Vec<(Support, Built)> {
    let mut cache: Vec<(String, Mesh)> = Vec::new();
    let mut out = Vec::new();
    for sp in &recipe.supports {
        let Some((_, model)) = bodies.iter().find(|(n, _)| *n == sp.body) else {
            continue;
        };
        let b = match placed.iter().find(|p| p.plan.body == sp.body) {
            Some(p) => {
                let i = match cache.iter().position(|(n, _)| *n == sp.body) {
                    Some(i) => i,
                    None => {
                        cache.push((sp.body.clone(), p.mesh(model)));
                        cache.len() - 1
                    }
                };
                build::build(&super::interface::as_made(recipe, sp), p, &cache[i].1)
            }
            None => Built {
                id: sp.id,
                status: build::Status::LeftOut,
                detail: Some("the body is left off the plate".to_owned()),
                mesh: None,
                at: [0.0, 0.0],
                top: None,
                contacts: Vec::new(),
                over: Vec::new(),
                clearance: None,
                pieces: 0,
                span: None,
                on_model: false,
            },
        };
        out.push((sp.clone(), b));
    }
    out
}

/// Supports closer to each other than this touch (two objects that touch or overlap give
/// the slicer conflicting paths), mm.
pub const APART: f64 = 0.1;

/// Per support (in the order of `made`), the ids of the other made supports it touches.
pub fn touching(made: &[(Support, Built)]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); made.len()];
    for i in 0..made.len() {
        let Some(a) = made[i].1.mesh.as_ref() else {
            continue;
        };
        let ma = Model::new(a);
        for j in i + 1..made.len() {
            let Some(b) = made[j].1.mesh.as_ref() else {
                continue;
            };
            if ma.distance(b, APART) < APART {
                out[i].push(made[j].0.id);
                out[j].push(made[i].0.id);
            }
        }
    }
    out
}

/// The warnings for supports that touch each other.
/// Only the pairs with one of `only` in them, when given.
fn touch_warnings(
    made: &[(Support, Built)],
    touch: &[Vec<u32>],
    only: Option<&[u32]>,
) -> Vec<String> {
    let mut w = Vec::new();
    for (k, (sp, _)) in made.iter().enumerate() {
        for &o in &touch[k] {
            let asked = only.is_none_or(|ids| ids.contains(&sp.id) || ids.contains(&o));
            if o > sp.id && asked {
                w.push(format!(
                    "Supports {} and {o} touch (closer than {APART} mm): the slicer finds conflicting paths there. Move one (print.support_move) or make one smaller.",
                    sp.id
                ));
            }
        }
    }
    w
}

/// A support ready to be written as an object of the 3MF: its name, filament slot and closed
/// mesh in plate coordinates.
#[derive(Debug, Clone)]
pub struct ExportPiece {
    pub id: u32,
    pub name: String,
    pub body: String,
    pub kind: &'static str,
    pub slot: u32,
    pub mesh: Mesh,
    /// The tops of the pieces that hold the model up (for the zero-gap interface).
    pub contacts: Vec<V3>,
}

/// The supports that are made, as objects for the export, and warnings for the ones that
/// are not.
pub fn export_pieces(
    recipe: &Recipe,
    bodies: &[(String, Mesh)],
    placed: &[Placed],
) -> (Vec<ExportPiece>, Vec<String>) {
    let mut out = Vec::new();
    let made = build_all(recipe, bodies, placed);
    let mut warnings = touch_warnings(&made, &touching(&made), None);
    for (sp, b) in made {
        if b.status == build::Status::LeftOut {
            continue;
        }
        let Some(mesh) = b.mesh else {
            warnings.push(format!(
                "Support {} ({} under `{}`) is not exported: {}.",
                sp.id,
                sp.kind.name().replace('_', " "),
                sp.body,
                b.detail.unwrap_or_else(|| b.status.as_str().to_owned())
            ));
            continue;
        };
        let slot = sp.slot.unwrap_or_else(|| recipe.plan(&sp.body).slot);
        out.push(ExportPiece {
            id: sp.id,
            name: format!("{} {} {}", sp.body, sp.kind.name().replace('_', " "), sp.id),
            body: sp.body.clone(),
            kind: sp.kind.name(),
            slot,
            mesh,
            contacts: b.contacts,
        });
    }
    (out, warnings)
}

/// A mesh as the window draws it: corner positions (x, y, z in a row) and corner indices
/// (three per triangle), in the body's coordinates as modelled.
fn drawn_mesh(points: impl Iterator<Item = V3>, triangles: &[[u32; 3]]) -> Value {
    let positions: Vec<f64> = points.flat_map(|p| p.map(r4)).collect();
    let indices: Vec<u32> = triangles.iter().flatten().copied().collect();
    json!({"positions": positions, "indices": indices})
}

/// The direction of a shark fin, comb or tunnel block on the plate, degrees from +X.
fn plate_angle(sp: &Support, placed: &Placed) -> Option<f64> {
    let along = match &sp.kind {
        Kind::SharkFin(f) => f.along,
        Kind::Comb(c) => c.along,
        Kind::Tunnel(t) => t.along,
        _ => return None,
    };
    let d = crate::model::apply(&placed.rotation, along);
    Some(r4(d[1].atan2(d[0]).to_degrees()))
}

/// The answer of a dry run (`preview: true`): the support as it would be made against the model
/// (with its triangles, in the body's coordinates as modelled), nothing stored, no other
/// support built. The window shows it as a ghost while a support is dragged or a handle pulled.
fn preview_answer(sc: &Scene, sp: Support) -> CommandResult {
    let (placed, mesh) = sc.stand_or_err(&sp.body)?;
    let b = build::build(&super::interface::as_made(&sc.recipe, &sp), placed, &mesh);
    let mut v = support_json(&sp, &b);
    v["angle"] = json!(plate_angle(&sp, placed));
    if let Some(m) = &b.mesh {
        v["mesh"] = drawn_mesh(
            m.points.iter().map(|&q| model_point(placed, q)),
            &m.triangles,
        );
    }
    v["zero_gap"] = json!(super::interface::zero_gap(&sc.recipe, &sp));
    Ok(Output::new(json!({
        "doc": sc.id,
        "preview": true,
        "count": 1,
        "supports": [v],
        "units": "mm",
    })))
}

fn answer(s: &mut Session, doc: Option<&str>, only: Option<&[u32]>) -> CommandResult {
    answer_drawn(s, doc, only, false)
}

fn answer_drawn(
    s: &mut Session,
    doc: Option<&str>,
    only: Option<&[u32]>,
    meshes: bool,
) -> CommandResult {
    let sc = scene(s, doc)?;
    let made = build_all(&sc.recipe, &sc.bodies, &sc.placed);
    let touch = touching(&made);
    let mut warnings = Vec::new();
    let list: Vec<Value> = made
        .iter()
        .zip(&touch)
        .filter(|((sp, _), _)| only.is_none_or(|ids| ids.contains(&sp.id)))
        .map(|((sp, b), t)| {
            if !b.status.made() && b.status != build::Status::LeftOut {
                warnings.push(format!(
                    "Support {} is not made: {}.",
                    sp.id,
                    b.detail.clone().unwrap_or_default()
                ));
            }
            let mut v = support_json(sp, b);
            v["touches"] = json!(t);
            if let Some(p) = sc.placed.iter().find(|p| p.plan.body == sp.body) {
                v["angle"] = json!(plate_angle(sp, p));
            }
            v["zero_gap"] = json!(super::interface::zero_gap(&sc.recipe, sp));
            if let Some(i) = super::interface::interface_of(&sc.recipe, sp) {
                v["interface"] = super::interface::interface_json(i, b);
            }
            if meshes
                && let (Some(m), Some(p)) =
                    (&b.mesh, sc.placed.iter().find(|p| p.plan.body == sp.body))
            {
                v["mesh"] = drawn_mesh(m.points.iter().map(|&q| model_point(p, q)), &m.triangles);
            }
            v
        })
        .collect();
    warnings.extend(touch_warnings(&made, &touch, only));
    for sp in &sc.recipe.supports {
        if !sc.bodies.iter().any(|(n, _)| *n == sp.body) {
            warnings.push(format!(
                "Support {} holds up `{}`, which the part no longer has; it is left out.",
                sp.id, sp.body
            ));
        }
    }
    let mut out = Output::new(json!({
        "doc": sc.id,
        "exists": sc.exists,
        "count": list.len(),
        "supports": list,
        "units": "mm",
    }));
    out.warnings = warnings;
    Ok(out)
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct Sizes {
    /// Shark fin: along the fin, mm (default 20).
    length: Option<f64>,
    /// Shark fin: the upright wall, mm (recommended 0.8 to 1.2; default 1.0).
    thickness: Option<f64>,
    /// Shark fin and thumbtack: the foot plate's height, mm (recommended 0.4 to 0.6; default 0.5).
    foot_height: Option<f64>,
    /// Shark fin: the elliptical foot across the fin, mm (default 6).
    foot_width: Option<f64>,
    /// Shark fin: how far the foot reaches past each end, mm (default 1.5).
    foot_margin: Option<f64>,
    /// Shark fin: the level tines' height, mm (recommended 0.5).
    tine_height: Option<f64>,
    /// Shark fin: each tine along the fin, mm (recommended 0.5 to 1.0; default 0.8).
    tine_width: Option<f64>,
    /// Shark fin: the air between two tines, mm (default 0.6).
    tine_gap: Option<f64>,
    /// Thumbtack: the foot, mm (recommended 8 to 15; default 10).
    foot_diameter: Option<f64>,
    /// Thumbtack: the stem, mm (recommended 2 to 3; default 2.5).
    stem_diameter: Option<f64>,
    /// Thumbtack: the tip, mm (recommended 0.5 to 0.8; default 0.6). Pillar: its tip (default 1.0).
    tip_diameter: Option<f64>,
    /// Thumbtack and pillar: the cone up to the tip, mm (default 2.0 and 1.5).
    tip_length: Option<f64>,
    /// Thumbtack: 1 for a single one, more for a cluster on one foot (default 1).
    count: Option<u32>,
    /// Thumbtack cluster: between the thumbtacks, mm (default 4).
    spacing: Option<f64>,
    /// Mouse ear: the disc, mm (recommended 10 to 15; default 12). Pillar: the pillar (default 3).
    diameter: Option<f64>,
    /// Mouse ear: the disc's height, mm (recommended 0.20 to 0.32; default 0.24). Brim: its height
    /// (default 0.2).
    height: Option<f64>,
    /// Brim: how far it reaches out, mm (default 5). Comb and tunnel block: across, mm
    /// (default 20 and 40; the tunnel block is fitted to the walls).
    width: Option<f64>,
    /// Comb: how far down from the top it is split into lamellae, mm (recommended 3 to 5; default 4).
    depth: Option<f64>,
    /// Comb: each lamella's thickness, mm (recommended 0.8 to 1.0; default 0.9).
    lamella: Option<f64>,
    /// Comb: the air between two lamellae, mm (recommended 0.6 to 1.0; default 0.8).
    lamella_gap: Option<f64>,
    /// Comb and tunnel block: the steps in which the top follows the model, mm (default 1).
    cell: Option<f64>,
    /// Comb and tunnel block: the air beside the model, mm (recommended 0.3); `gap` is over it.
    side_gap: Option<f64>,
    /// Comb: the grip holes across the lamellae: width, height and the distance between two
    /// (0: none), mm (default 3, 2, 10).
    grip_width: Option<f64>,
    grip_height: Option<f64>,
    grip_spacing: Option<f64>,
    /// Tunnel block: `plain`, `labeled` ("Support" engraved and a screwdriver slot),
    /// `crushable` (thin walls round a diamond channel) or `twistable` (a hexagonal column).
    removal: Option<String>,
    /// Brim: `ring` (the default: a flat ring round the footprint), `mouse_ears` (a round ear
    /// on every sharp corner resting on the plate) or `single_pad` (one flat pad round the
    /// footprint, `width` wide, with the word "Remove" pressed into it).
    mode: Option<String>,
    /// Mouse ear: with a chamfer (default false): the model's two bottom edges at the corner
    /// are chamfered 0.5 mm x 45 degrees and the ear fills the chamfer, so it breaks off inside
    /// the model's outline (the gap must be 0). Not for a body printed as its sculpted shape.
    chamfer: Option<bool>,
    /// Tunnel block, crushable: the walls round the channel, mm (default 1.2).
    wall: Option<f64>,
    /// Tunnel block, twistable: the hexagon across its flats, mm (default 8).
    hex: Option<f64>,
    /// Sprue ear: the channel's width (recommended 1.5 to 2.0; default 1.8) and the distance from
    /// the tip to the disc (default 3), mm.
    sprue_width: Option<f64>,
    sprue_length: Option<f64>,
    /// Tree: the branches (default 2), the trunk (default 4), mm.
    branch_diameter: Option<f64>,
    trunk_diameter: Option<f64>,
    /// Tree: the hub where the branches meet, mm high (default 1).
    hub_height: Option<f64>,
    /// Tree: the most a branch leans from the vertical, degrees (default 40).
    branch_angle: Option<f64>,
}

impl Sizes {
    fn given(&self) -> Vec<(&'static str, f64)> {
        let mut v: Vec<(&'static str, f64)> = Vec::new();
        for (n, x) in [
            ("length", self.length),
            ("thickness", self.thickness),
            ("foot_height", self.foot_height),
            ("foot_width", self.foot_width),
            ("foot_margin", self.foot_margin),
            ("tine_height", self.tine_height),
            ("tine_width", self.tine_width),
            ("tine_gap", self.tine_gap),
            ("foot_diameter", self.foot_diameter),
            ("stem_diameter", self.stem_diameter),
            ("tip_diameter", self.tip_diameter),
            ("tip_length", self.tip_length),
            ("count", self.count.map(f64::from)),
            ("spacing", self.spacing),
            ("diameter", self.diameter),
            ("height", self.height),
            ("width", self.width),
            ("depth", self.depth),
            ("lamella", self.lamella),
            ("lamella_gap", self.lamella_gap),
            ("cell", self.cell),
            ("side_gap", self.side_gap),
            ("grip_width", self.grip_width),
            ("grip_height", self.grip_height),
            ("grip_spacing", self.grip_spacing),
            ("wall", self.wall),
            ("hex", self.hex),
            ("sprue_width", self.sprue_width),
            ("sprue_length", self.sprue_length),
            ("branch_diameter", self.branch_diameter),
            ("trunk_diameter", self.trunk_diameter),
            ("hub_height", self.hub_height),
            ("branch_angle", self.branch_angle),
        ] {
            if let Some(x) = x {
                v.push((n, x));
            }
        }
        v
    }

    fn any(&self) -> bool {
        !self.given().is_empty()
            || self.removal.is_some()
            || self.mode.is_some()
            || self.chamfer.is_some()
    }

    fn apply(&self, kind: &mut Kind) -> Result<(), CommandError> {
        if let Some(r) = &self.removal {
            let Kind::Tunnel(t) = kind else {
                return Err(invalid("`removal` is for a tunnel block."));
            };
            t.removal = Removal::from_name(r).ok_or_else(|| {
                invalid(format!(
                    "`removal` must be one of {}, not `{r}`.",
                    REMOVALS.join(", ")
                ))
            })?;
        }
        if let Some(c) = self.chamfer {
            let Kind::MouseEar(e) = kind else {
                return Err(invalid("`chamfer` is for a mouse ear."));
            };
            e.chamfer = c;
        }
        if let Some(m) = &self.mode {
            let Kind::Brim(b) = kind else {
                return Err(invalid("`mode` is for a brim."));
            };
            b.mode = super::model::BrimMode::from_name(m).ok_or_else(|| {
                invalid(format!(
                    "`mode` must be one of {}, not `{m}`.",
                    super::model::BrimMode::NAMES.join(", ")
                ))
            })?;
        }
        for (n, x) in self.given() {
            if !kind.set(n, x) {
                let has: Vec<&str> = kind.sizes().iter().map(|z| z.name).collect();
                return Err(invalid(format!(
                    "A {} has no `{n}`; its sizes are {}.",
                    kind.name().replace('_', " "),
                    has.join(", ")
                )));
            }
        }
        Ok(())
    }
}

/// Where a support goes: a place on the plate (`at`) or a point of the body as modelled
/// (`near`), as plate x, y.
fn place_xy(
    placed: &Placed,
    at: Option<[f64; 2]>,
    near: Option<[f64; 3]>,
    by: Option<[f64; 2]>,
    now: Option<V2>,
) -> Result<V2, CommandError> {
    let given = [at.is_some(), near.is_some(), by.is_some()]
        .iter()
        .filter(|x| **x)
        .count();
    if given > 1 {
        return Err(invalid("Give one of `at`, `near` or `by`."));
    }
    for v in at.iter().chain(by.iter()) {
        if v.iter().any(|x| !x.is_finite()) {
            return Err(invalid("The place must be numbers."));
        }
    }
    if let Some(v) = near
        && v.iter().any(|x| !x.is_finite())
    {
        return Err(invalid("`near` must be numbers."));
    }
    if let Some(a) = at {
        return Ok(a);
    }
    if let Some(p) = near {
        return Ok(build::plate_xy(placed, p));
    }
    match (by, now) {
        (Some(d), Some(n)) => Ok(geom::add(n, d)),
        (None, Some(n)) => Ok(n),
        _ => Err(invalid(
            "Say where: `at` [x, y] on the plate or `near` [x, y, z] on the body as modelled.",
        )),
    }
}

/// Put a support of this kind at plate x, y: its anchor is found against the model (the
/// model's face over it; for a mouse ear the corner of the plate outline near it).
fn anchor_at(sp: &mut Support, xy: V2, placed: &Placed, mesh: &Mesh) -> Result<(), CommandError> {
    match &sp.kind {
        Kind::Brim(_) => {
            sp.anchor = [0.0; 3];
        }
        Kind::MouseEar(e) => {
            let r = 0.5 * e.diameter;
            let k = bed_corners(mesh)
                .into_iter()
                .filter(|k| k.angle < 180.0 - 1e-3 && geom::dist(k.at, xy) <= r)
                .min_by(|a, b| geom::dist(a.at, xy).total_cmp(&geom::dist(b.at, xy)))
                .ok_or_else(|| {
                    CommandError::new(
                        "no_corner",
                        format!(
                            "No corner of `{}` rests on the plate within {r} mm of ({:.2}, {:.2}).",
                            sp.body, xy[0], xy[1]
                        ),
                    )
                    .with_hint("A mouse ear goes on a corner where the body stands on the plate; print.support_suggest finds the sharp ones.")
                })?;
            sp.anchor = model_point(placed, [k.at[0], k.at[1], 0.0]);
        }
        Kind::SprueEar(e) => {
            let r = e.reach();
            let k = bed_corners(mesh)
                .into_iter()
                .filter(|k| k.angle < 180.0 - 1e-3 && geom::dist(k.at, xy) <= r)
                .min_by(|a, b| geom::dist(a.at, xy).total_cmp(&geom::dist(b.at, xy)))
                .ok_or_else(|| {
                    CommandError::new(
                        "no_corner",
                        format!(
                            "No corner of `{}` rests on the plate within {r} mm of ({:.2}, {:.2}).",
                            sp.body, xy[0], xy[1]
                        ),
                    )
                    .with_hint(
                        "A sprue ear goes on a sharp tip where the body stands on the plate.",
                    )
                })?;
            sp.anchor = model_point(placed, [k.at[0], k.at[1], 0.0]);
        }
        Kind::Tree(_) => {
            let model = Model::new(mesh);
            let now = match &sp.kind {
                Kind::Tree(t) if !t.contacts.is_empty() => {
                    Some(build::plate_xy(placed, t.contacts[0]))
                }
                _ => None,
            };
            let points: Vec<V2> = match now {
                // moved: every contact by the same distance
                Some(first) => {
                    let Kind::Tree(t) = &sp.kind else {
                        unreachable!()
                    };
                    t.contacts
                        .iter()
                        .map(|&p| geom::add(build::plate_xy(placed, p), geom::sub(xy, first)))
                        .collect()
                }
                None => suggest::tree_contacts(placed, mesh, xy, 45.0, 5.0),
            };
            let mut contacts: Vec<V3> = Vec::new();
            for p in points {
                if let Some(found) = anchored(&sp.body, sp.kind.clone(), sp.gap, p, placed, &model)
                {
                    contacts.push(found.anchor);
                }
            }
            if contacts.is_empty() {
                return Err(CommandError::new(
                    "no_model_above",
                    format!(
                        "Nothing of `{}` is over ({:.2}, {:.2}) on the plate.",
                        sp.body, xy[0], xy[1]
                    ),
                ));
            }
            sp.anchor = contacts[0];
            if let Kind::Tree(t) = &mut sp.kind {
                t.contacts = contacts;
            }
        }
        _ => {
            let model = Model::new(mesh);
            let found = anchored(&sp.body, sp.kind.clone(), sp.gap, xy, placed, &model)
                .ok_or_else(|| {
                    CommandError::new(
                        "no_model_above",
                        format!(
                            "Nothing of `{}` is over ({:.2}, {:.2}) on the plate.",
                            sp.body, xy[0], xy[1]
                        ),
                    )
                    .with_hint("print.get gives where the body stands; print.check gives where it overhangs (`lowest_at`).")
                })?;
            sp.anchor = found.anchor;
        }
    }
    Ok(())
}

fn check_slot(slot: Option<u32>) -> Result<(), CommandError> {
    if let Some(k) = slot
        && (k == 0 || k > MAX_SLOTS)
    {
        return Err(invalid(format!(
            "`slot` must be from 1 to {MAX_SLOTS}, not {k}."
        )));
    }
    Ok(())
}

/// Why a mouse ear cannot have a chamfer on this body.
fn chamfer_refused(body: &str) -> CommandError {
    invalid(format!(
        "`{body}` is printed as its sculpted shape, or has a chamfer with brim or a raft, so a mouse ear on it cannot have its own chamfer (the chamfer is cut on the CAD solid)."
    ))
}

fn fin_along(placed: &Placed, angle: f64) -> Result<V3, CommandError> {
    if !angle.is_finite() {
        return Err(invalid("`angle` must be a number."));
    }
    let along = model_direction(placed, geom::dir(angle.to_radians()));
    if crate::model::norm(along) < 1e-9 {
        return Err(invalid("The fin's direction could not be found."));
    }
    Ok(along)
}

fn store_supports(
    s: &mut Session,
    id: &str,
    f: impl FnOnce(&mut Recipe) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    store::edit(s, Some(id), |r| {
        f(r)?;
        super::model::validate_all(&r.supports).map_err(invalid)
    })
    .map(|_| ())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddInput {
    doc: Option<String>,
    /// The body it holds up; may be left out when the part has one body.
    body: Option<String>,
    /// `shark_fin`, `thumbtack`, `mouse_ear`, `pillar`, `brim`, `comb`, `tunnel`, `sprue_ear`
    /// or `tree`.
    #[serde(rename = "type")]
    kind: String,
    /// Where on the plate (x, y mm from its front left corner): under this point the support
    /// meets the model (a mouse ear: the corner nearest it).
    at: Option<[f64; 2]>,
    /// Or a point of the body as modelled (x, y, z): the support goes under it on the plate.
    near: Option<[f64; 3]>,
    /// Shark fin, comb (the lamellae) and tunnel block: its direction on the plate, degrees
    /// from +X (default 0). It turns with the body afterwards.
    angle: Option<f64>,
    /// The air between support and model, mm (default 0.2; mouse ear and brim 0, touching
    /// the wall).
    gap: Option<f64>,
    /// The filament slot (the body's slot when left out).
    slot: Option<u32>,
    /// A dry run: answer with the support as it would be made (with `mesh`), store nothing.
    #[serde(default)]
    preview: bool,
    #[serde(flatten)]
    sizes: Sizes,
}

fn add(s: &mut Session, i: AddInput) -> CommandResult {
    let mut kind = Kind::new(&i.kind).ok_or_else(|| {
        invalid(format!(
            "`type` must be one of {}, not `{}`.",
            KINDS.join(", "),
            i.kind
        ))
    })?;
    i.sizes.apply(&mut kind)?;
    check_slot(i.slot)?;
    let sc = scene(s, i.doc.as_deref())?;
    let body = which_body(&sc.names(), i.body.as_deref())?;
    let (placed, mesh) = sc.stand_or_err(&body)?;
    if matches!(&kind, Kind::MouseEar(e) if e.chamfer)
        && !crate::bottom::ear_chamfer_applies(&sc.recipe, &body)
    {
        return Err(chamfer_refused(&body));
    }
    match &mut kind {
        Kind::SharkFin(f) => f.along = fin_along(placed, i.angle.unwrap_or(0.0))?,
        Kind::Comb(c) => c.along = fin_along(placed, i.angle.unwrap_or(0.0))?,
        Kind::Tunnel(t) => t.along = fin_along(placed, i.angle.unwrap_or(0.0))?,
        _ if i.angle.is_some() => {
            return Err(invalid(
                "`angle` is for a shark fin, a comb or a tunnel block.",
            ));
        }
        _ => {}
    }
    let gap = i.gap.unwrap_or_else(|| kind.default_gap());
    let mut sp = Support {
        id: next_id(&sc.recipe.supports),
        body: body.clone(),
        kind,
        anchor: [0.0; 3],
        gap,
        slot: i.slot,
        include: true,
        suggested: false,
        interface: None,
    };
    sp.validate().map_err(invalid)?;
    let xy = if matches!(sp.kind, Kind::Brim(_)) {
        [0.0, 0.0]
    } else {
        place_xy(placed, i.at, i.near, None, None)?
    };
    anchor_at(&mut sp, xy, placed, &mesh)?;
    if i.preview {
        return preview_answer(&sc, sp);
    }
    let new_id = sp.id;
    store_supports(s, &sc.id, |r| {
        r.supports.push(sp);
        Ok(())
    })?;
    answer(s, Some(&sc.id), Some(&[new_id]))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveInput {
    doc: Option<String>,
    /// The support's id (print.support_list).
    id: u32,
    /// To this place on the plate (x, y mm).
    at: Option<[f64; 2]>,
    /// Or by this much on the plate (dx, dy mm).
    by: Option<[f64; 2]>,
    /// Or under this point of the body as modelled.
    near: Option<[f64; 3]>,
    /// Shark fin: turn it to this direction on the plate, degrees from +X.
    angle: Option<f64>,
    /// A dry run: answer with the support as it would be made (with `mesh`), store nothing.
    #[serde(default)]
    preview: bool,
}

fn find(r: &Recipe, id: u32) -> Result<usize, CommandError> {
    r.supports.iter().position(|x| x.id == id).ok_or_else(|| {
        CommandError::new(
            "unknown_support",
            format!("The recipe has no support {id}."),
        )
        .with_hint("print.support_list gives the supports and their ids.")
    })
}

fn move_support(s: &mut Session, i: MoveInput) -> CommandResult {
    if i.at.is_none() && i.by.is_none() && i.near.is_none() && i.angle.is_none() {
        return Err(invalid("Say `at`, `by`, `near` or `angle`."));
    }
    let sc = scene(s, i.doc.as_deref())?;
    let k = find(&sc.recipe, i.id)?;
    let mut sp = sc.recipe.supports[k].clone();
    let (placed, mesh) = sc.stand_or_err(&sp.body)?;
    if matches!(sp.kind, Kind::Brim(_)) {
        return Err(invalid(
            "A brim goes round the whole body: it is not moved (change its `width` or `gap` with print.support_set).",
        ));
    }
    if let Some(a) = i.angle {
        let along = fin_along(placed, a)?;
        match &mut sp.kind {
            Kind::SharkFin(f) => f.along = along,
            Kind::Comb(c) => c.along = along,
            Kind::Tunnel(t) => t.along = along,
            _ => {
                return Err(invalid(
                    "`angle` is for a shark fin, a comb or a tunnel block.",
                ));
            }
        }
    }
    let now = build::plate_xy(placed, sp.anchor);
    let xy = place_xy(placed, i.at, i.near, i.by, Some(now))?;
    anchor_at(&mut sp, xy, placed, &mesh)?;
    sp.suggested = false;
    if i.preview {
        return preview_answer(&sc, sp);
    }
    store_supports(s, &sc.id, |r| {
        r.supports[k] = sp;
        Ok(())
    })?;
    answer(s, Some(&sc.id), Some(&[i.id]))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    doc: Option<String>,
    /// The support's id.
    id: u32,
    /// The air between support and model, mm.
    gap: Option<f64>,
    /// The filament slot; 0 goes back to the body's slot.
    slot: Option<u32>,
    /// Printed and exported (true) or kept but left out (false).
    include: Option<bool>,
    /// Zero-gap interface for this support alone (true: it meets the model with gap 0.0 and
    /// its top contact layers are an object of their own in the interface slot of its body,
    /// `print.region_interface`; false: it does not). Not for a mouse ear, brim or sprue ear
    /// (they have no contact layers).
    interface: Option<bool>,
    /// A dry run: answer with the support as it would be made (with `mesh`), store nothing.
    #[serde(default)]
    preview: bool,
    #[serde(flatten)]
    sizes: Sizes,
}

fn set(s: &mut Session, i: SetInput) -> CommandResult {
    if i.gap.is_none()
        && i.slot.is_none()
        && i.include.is_none()
        && i.interface.is_none()
        && !i.sizes.any()
    {
        return Err(invalid(
            "Say what to change: a size (print.support_list gives them), `gap`, `slot`, `include` or `interface`.",
        ));
    }
    let (id, recipe, _) = store::load(s, i.doc.as_deref())?;
    let k = find(&recipe, i.id)?;
    let mut sp = recipe.supports[k].clone();
    i.sizes.apply(&mut sp.kind)?;
    if let Some(g) = i.gap {
        sp.gap = g;
    }
    match i.slot {
        Some(0) => sp.slot = None,
        Some(n) => {
            check_slot(Some(n))?;
            sp.slot = Some(n);
        }
        None => {}
    }
    if let Some(inc) = i.include {
        sp.include = inc;
    }
    if i.sizes.chamfer == Some(true) && !crate::bottom::ear_chamfer_applies(&recipe, &sp.body) {
        return Err(chamfer_refused(&sp.body));
    }
    if let Some(on) = i.interface {
        if sp.kind.flat() {
            return Err(invalid(format!(
                "Support {} is a {}: it lies beside the model and has no contact layers, so `interface` does not apply.",
                sp.id,
                sp.kind.name().replace('_', " ")
            )));
        }
        sp.interface = Some(on);
    }
    sp.suggested = false;
    sp.validate().map_err(invalid)?;
    if i.preview {
        let sc = scene(s, Some(&id))?;
        return preview_answer(&sc, sp);
    }
    store_supports(s, &id, |r| {
        // the body's interface settings (slot, layers) are what the flagged support uses; a
        // body without them gets them switched off, so no other support changes
        if sp.interface == Some(true)
            && !r
                .interfaces
                .iter()
                .any(|x| x.body == sp.body && x.target == Target::Supports)
        {
            let own = r.plan(&sp.body).slot;
            let made = Interface::new(&sp.body, Target::Supports, own);
            let slot = made.slot;
            r.interfaces.push(made);
            r.ensure_slot(slot);
        }
        r.supports[k] = sp;
        Ok(())
    })?;
    answer(s, Some(&id), Some(&[i.id]))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveInput {
    doc: Option<String>,
    /// The support to remove.
    id: Option<u32>,
    /// Or these.
    ids: Option<Vec<u32>>,
    /// Or every support of this body.
    body: Option<String>,
    /// Or every support.
    #[serde(default)]
    all: bool,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let given = [i.id.is_some(), i.ids.is_some(), i.body.is_some(), i.all]
        .iter()
        .filter(|x| **x)
        .count();
    if given != 1 {
        return Err(invalid("Give one of `id`, `ids`, `body` or `all: true`."));
    }
    let (id, recipe, _) = store::load(s, i.doc.as_deref())?;
    let ids: Vec<u32> = if let Some(one) = i.id {
        find(&recipe, one)?;
        vec![one]
    } else if let Some(list) = &i.ids {
        for &x in list {
            find(&recipe, x)?;
        }
        list.clone()
    } else if let Some(b) = &i.body {
        recipe
            .supports
            .iter()
            .filter(|x| x.body == *b)
            .map(|x| x.id)
            .collect()
    } else {
        recipe.supports.iter().map(|x| x.id).collect()
    };
    store_supports(s, &id, |r| {
        r.supports.retain(|x| !ids.contains(&x.id));
        Ok(())
    })?;
    let mut ids = ids;
    ids.sort_unstable();
    Ok(Output::new(json!({"doc": id, "removed": ids})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    doc: Option<String>,
    /// Only the supports of this body.
    body: Option<String>,
    /// Also give each made support's triangles (`mesh`: `positions` and `indices`, in its
    /// body's coordinates as modelled), for drawing (default false).
    meshes: Option<bool>,
    /// Also give the overhang of every body on the plate (`overhang`: per body the triangles
    /// that need support, as print.check finds them, in the body's coordinates as modelled),
    /// for drawing (default false).
    overhang: Option<bool>,
    /// The overhang rule, degrees from the vertical (default 45, as print.check).
    max_overhang_angle: Option<f64>,
}

fn list(s: &mut Session, i: ListInput) -> CommandResult {
    let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
    let only: Option<Vec<u32>> = i.body.as_ref().map(|b| {
        recipe
            .supports
            .iter()
            .filter(|x| x.body == *b)
            .map(|x| x.id)
            .collect()
    });
    let mut out = answer_drawn(s, i.doc.as_deref(), only.as_deref(), i.meshes == Some(true))?;
    if i.overhang == Some(true) {
        let a = i.max_overhang_angle.unwrap_or(45.0);
        if !(a.is_finite() && (0.0..=89.0).contains(&a)) {
            return Err(invalid(format!(
                "`max_overhang_angle` must be from 0 to 89 degrees, not {a}."
            )));
        }
        let sc = scene(s, i.doc.as_deref())?;
        let mut list = Vec::new();
        for p in &sc.placed {
            let Some((_, model)) = sc.bodies.iter().find(|(n, _)| *n == p.plan.body) else {
                continue;
            };
            if model.triangles.len() > build::MODEL_TRIANGLE_CAP {
                out.warnings.push(format!(
                    "The overhang of `{}` is not given: {} triangles is more than {}.",
                    p.plan.body,
                    model.triangles.len(),
                    build::MODEL_TRIANGLE_CAP
                ));
                continue;
            }
            let o = sf_sculpt::export::overhangs(
                &p.mesh(model),
                &sf_sculpt::export::OverhangOptions {
                    build_direction: [0.0, 0.0, 1.0],
                    max_angle_deg: a,
                    bed_height: Some(p.min[2]),
                    bed_tolerance: crate::check::BED_TOLERANCE,
                },
            );
            let tris: Vec<[u32; 3]> = (0..o.triangles.len() as u32)
                .map(|k| [3 * k, 3 * k + 1, 3 * k + 2])
                .collect();
            let corners = o
                .triangles
                .iter()
                .flat_map(|&t| model.triangles[t as usize])
                .map(|c| model.points[c as usize]);
            let mut v = drawn_mesh(corners, &tris);
            v["body"] = json!(p.plan.body);
            v["area_mm2"] = json!(r4(o.area));
            list.push(v);
        }
        out.value["overhang"] = json!(list);
        out.value["max_overhang_angle_deg"] = json!(a);
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestInput {
    doc: Option<String>,
    /// The body; every body on the plate when left out.
    body: Option<String>,
    /// Faces steeper than this from the vertical need support, degrees (default 45, as
    /// print.check).
    max_overhang_angle: Option<f64>,
    /// Smaller overhang areas are left alone, mm2 (default 1).
    min_area: Option<f64>,
    /// Between fins (or pillars) across a wide overhang, mm (default 8).
    spacing: Option<f64>,
    /// The gap of the supports under the model, mm (default 0.2).
    gap: Option<f64>,
    /// Mouse ears on corners resting on the plate sharper than `corner_angle` (default true).
    mouse_ears: Option<bool>,
    /// Degrees (default 100).
    corner_angle: Option<f64>,
    /// Plain pillars instead of shark fins and thumbtacks (default false).
    pillars: Option<bool>,
    /// A brim round the body (default false).
    brim: Option<bool>,
    /// Combs under domes and arches (curved overhang wider than 12 mm) instead of fins
    /// (default true).
    combs: Option<bool>,
    /// Tunnel blocks under level bridges with walls on both sides instead of fins (default
    /// true).
    tunnels: Option<bool>,
    /// Sprue ears (a disc outside the tip, joined by a thin channel) instead of mouse ears on
    /// the sharp corners (default false).
    sprue_ears: Option<bool>,
    /// Tree supports under every overhang instead (default false).
    tree: Option<bool>,
    /// Mouse ears with a chamfer: the model's two bottom edges at each ear's corner are
    /// chamfered 0.5 mm x 45 degrees and the ear fills the chamfer (default false; not for
    /// sprue ears, and not for a body printed as its sculpted shape or with a chamfer with
    /// brim, which has its own chamfer).
    chamfer: Option<bool>,
    /// Put the proposal in the recipe (default true); false only answers with it.
    apply: Option<bool>,
    /// Remove the earlier suggestions that have not been changed since (default true).
    replace: Option<bool>,
}

fn suggest_cmd(s: &mut Session, i: SuggestInput) -> CommandResult {
    let mut opt = Options::default();
    if let Some(a) = i.max_overhang_angle {
        if !(0.0..=89.0).contains(&a) {
            return Err(invalid(format!(
                "`max_overhang_angle` must be from 0 to 89 degrees, not {a}."
            )));
        }
        opt.max_overhang_deg = a;
    }
    if let Some(a) = i.min_area {
        if !(a.is_finite() && a >= 0.0) {
            return Err(invalid("`min_area` must be 0 or more."));
        }
        opt.min_area = a;
    }
    if let Some(v) = i.spacing {
        if !(v.is_finite() && (1.0..=100.0).contains(&v)) {
            return Err(invalid("`spacing` must be from 1 to 100 mm."));
        }
        opt.spacing = v;
    }
    if let Some(g) = i.gap {
        if !(g.is_finite() && (super::model::MIN_RAISED_GAP..=2.0).contains(&g)) {
            return Err(invalid(format!(
                "`gap` must be from {} to 2 mm.",
                super::model::MIN_RAISED_GAP
            )));
        }
        opt.gap = Some(g);
    }
    if let Some(a) = i.corner_angle {
        if !(a.is_finite() && (1.0..=179.0).contains(&a)) {
            return Err(invalid("`corner_angle` must be from 1 to 179 degrees."));
        }
        opt.corner_angle = a;
    }
    opt.mouse_ears = i.mouse_ears.unwrap_or(true);
    opt.pillars = i.pillars.unwrap_or(false);
    opt.brim = i.brim.unwrap_or(false);
    opt.combs = i.combs.unwrap_or(true);
    opt.tunnels = i.tunnels.unwrap_or(true);
    opt.sprue_ears = i.sprue_ears.unwrap_or(false);
    opt.tree = i.tree.unwrap_or(false);
    opt.chamfer = i.chamfer.unwrap_or(false);
    let apply = i.apply.unwrap_or(true);
    let replace = i.replace.unwrap_or(true);
    let sc = scene(s, i.doc.as_deref())?;
    let bodies: Vec<String> = match &i.body {
        Some(b) => vec![which_body(&sc.names(), Some(b))?],
        None => sc.placed.iter().map(|p| p.plan.body.clone()).collect(),
    };
    if bodies.is_empty() {
        return Err(CommandError::new(
            "nothing_on_plate",
            "There is nothing on the plate to support.",
        ));
    }
    let mut proposals: Vec<(Support, Built)> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    // the supports that stay (changed by hand, or all with `replace: false`): new ones keep
    // away from them
    let staying: Vec<Mesh> = build_all(&sc.recipe, &sc.bodies, &sc.placed)
        .into_iter()
        .filter(|(sp, _)| !(replace && sp.suggested && bodies.contains(&sp.body)))
        .filter_map(|(_, b)| b.mesh)
        .collect();
    for b in &bodies {
        let (placed, mesh) = sc.stand_or_err(b)?;
        if mesh.triangles.len() > build::MODEL_TRIANGLE_CAP {
            warnings.push(format!(
                "`{b}` has {} triangles, more than {}: no supports are suggested for it.",
                mesh.triangles.len(),
                build::MODEL_TRIANGLE_CAP
            ));
            continue;
        }
        let mut here = opt.clone();
        if here.chamfer && !crate::bottom::ear_chamfer_applies(&sc.recipe, b) {
            here.chamfer = false;
            warnings.push(format!(
                "`{b}`: the ears get no chamfer, because the body is printed as its sculpted shape, or has a chamfer with brim or a raft."
            ));
        }
        let (got, n) = suggest::suggest(b, placed, &mesh, &here, &staying);
        notes.extend(n.into_iter().map(|x| format!("`{b}`: {x}")));
        proposals.extend(got);
    }
    let mut kept: Vec<Support> = sc.recipe.supports.clone();
    if replace {
        kept.retain(|x| !(x.suggested && bodies.contains(&x.body)));
    }
    let first = next_id(&sc.recipe.supports);
    for (k, (sp, _)) in proposals.iter_mut().enumerate() {
        sp.id = first + k as u32;
    }
    let list: Vec<Value> = proposals
        .iter()
        .map(|(sp, b)| support_json(sp, b))
        .collect();
    let removed: Vec<u32> = sc
        .recipe
        .supports
        .iter()
        .filter(|x| !kept.iter().any(|k| k.id == x.id))
        .map(|x| x.id)
        .collect();
    if apply {
        kept.extend(proposals.into_iter().map(|(sp, _)| sp));
        store_supports(s, &sc.id, |r| {
            r.supports = kept;
            Ok(())
        })?;
    }
    let mut out = Output::new(json!({
        "doc": sc.id,
        "applied": apply,
        "count": list.len(),
        "supports": list,
        "replaced": if apply { removed } else { Vec::new() },
        "notes": notes,
        "options": {
            "max_overhang_angle_deg": opt.max_overhang_deg,
            "min_area_mm2": opt.min_area,
            "spacing_mm": opt.spacing,
            "corner_angle_deg": opt.corner_angle,
            "mouse_ears": opt.mouse_ears,
            "pillars": opt.pillars,
            "brim": opt.brim,
            "combs": opt.combs,
            "tunnels": opt.tunnels,
            "sprue_ears": opt.sprue_ears,
            "chamfer": opt.chamfer,
            "tree": opt.tree,
        },
    }));
    out.warnings = warnings;
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.support_suggest",
        CommandKind::Write,
        "Propose supports for the bodies as they stand on the plate (half-automatic: change them afterwards with print.support_move, print.support_set, print.support_remove). The overhang (faces steeper than `max_overhang_angle` from the vertical, default 45, as print.check) is grouped into areas: a small one gets a thumbtack under its lowest point, a roundish one up to 12 mm a cluster of thumbtacks, a larger one shark fins along its long axis (`spacing` apart, default 8 mm); `pillars: true` uses plain pillars instead. Domes and arches wider than 12 mm get a comb, level bridges with walls on both sides a tunnel block (`combs: false`, `tunnels: false` give fins there); `tree: true` gives tree supports under every overhang instead. Corners resting on the plate sharper than `corner_angle` (default 100 degrees) get mouse ears (`sprue_ears: true`: sprue ears) (`mouse_ears: false` leaves them out); `brim: true` adds a brim. Each proposal is made against the model first (it keeps the gap, default 0.2 mm) and left out with a note if it cannot be. The supports are kept as parameters in the recipe (`apply: false` only answers) and replace earlier suggestions that were not changed (`replace`). Example: {\"max_overhang_angle\": 45}.",
        suggest_cmd,
    );
    r.add(
        MODULE,
        "print.support_add",
        CommandKind::Write,
        "Add a support under a body, kept as parameters in the print recipe and made against the model whenever it is used, so it follows the model when its parameters change or it is moved or turned on the plate. `type`: `shark_fin` (thin wall on an elliptical foot with level tines along its top; `length`, `thickness`, `angle` on the plate, foot and tine sizes), `thumbtack` (foot, stem and cone tip that stops `gap` under the model; `count` > 1 for a cluster), `mouse_ear` (a thin disc round a corner resting on the plate), `pillar` (plain round post from the plate or the model below), `brim` (a flat ring round what rests on the plate), `comb` (a block under a dome or arch whose top follows the model, its top `depth` split into `lamella`-thick lamellae with `lamella_gap` of air and grip holes across them; `gap` over the model, `side_gap` 0.3 beside it), `tunnel` (a block filling a bridge or tunnel opening, fitted to its walls with `side_gap`; `removal`: `plain`, `labeled`, `crushable` or `twistable`), `sprue_ear` (a disc outside a sharp tip on the plate, joined to it by a `sprue_width` channel) or `tree` (branches from contacts under the overhang near the place, merging into a hub on one trunk). Where: `at` [x, y] on the plate or `near` [x, y, z] on the body as modelled. `gap`: air to the model (default 0.2 mm; ear and brim 0, touching its wall). Sizes default to the numbers. `preview: true` only answers with the support as it would be made (its `mesh`), and stores nothing. Example: {\"type\": \"thumbtack\", \"at\": [120, 128]}.",
        add,
    );
    r.add(
        MODULE,
        "print.support_move",
        CommandKind::Write,
        "Move a support: `at` [x, y] on the plate, `by` [dx, dy], or `near` a point of the body as modelled; a shark fin is turned with `angle` (degrees on the plate); `preview: true` only answers with the support as it would be made, with its `mesh`, and stores nothing. Its height and the contour of its top are found again against the model. Example: {\"id\": 1, \"by\": [2, 0]}.",
        move_support,
    );
    r.add(
        MODULE,
        "print.support_set",
        CommandKind::Write,
        "Change a support's sizes (as print.support_add takes them, for example `length`, `thickness`, `foot_diameter`, `diameter`), `gap`, `slot` (0: the body's own) or `include`; `preview: true` only answers with the changed support and its `mesh`. Example: {\"id\": 1, \"length\": 30, \"gap\": 0.3}.",
        set,
    );
    r.add(
        MODULE,
        "print.support_remove",
        CommandKind::Write,
        "Remove supports from the print recipe: `id`, `ids`, every support of a `body`, or `all: true` (undo brings them back). Example: {\"id\": 2}.",
        remove,
    );
    r.add(
        MODULE,
        "print.support_list",
        CommandKind::Read,
        "The supports of the print recipe, each made against the model as it now stands: type, sizes, gap, slot, where it stands (`at`), its top, the points where it holds the model up (`contacts`) and the air over each, the shortest distance to the model (`clearance_mm`, never under the gap), triangles and volume, and `status` (`built`, `trimmed`, `no_model_above`, `blocked`, `no_corner`, `left_out`). For drawing: `meshes: true` adds each made support's triangles and `overhang: true` the overhang of every body (both in the body's coordinates as modelled). Example: {}.",
        list,
    );
}

/// The supports as objects of the 3MF, for the export: per made support the index of its body
/// in `placed` (the object gets that body's build transform), its name, filament slot, its
/// mesh in the body's own coordinates (so the body's transform puts it where it was made) and
/// its object metadata.
pub type PrintedSupport = (usize, String, u32, Mesh, Vec<(String, String)>);

pub fn printed_supports(
    recipe: &Recipe,
    bodies: &[(String, Mesh)],
    placed: &[Placed],
) -> Vec<PrintedSupport> {
    let (pieces, _) = export_pieces(recipe, bodies, placed);
    let mut out = Vec::new();
    for p in pieces {
        let Some(k) = placed.iter().position(|x| x.plan.body == p.body) else {
            continue;
        };
        let to_model = |m: &Mesh| -> Mesh {
            Mesh::new(
                m.points
                    .iter()
                    .map(|&q| model_point(&placed[k], q))
                    .collect(),
                m.triangles.clone(),
            )
        };
        let meta = vec![
            ("support_id".to_owned(), p.id.to_string()),
            ("support_type".to_owned(), p.kind.to_owned()),
            ("parent_body".to_owned(), p.body.clone()),
        ];
        // the zero-gap interface: the contact layers are an object of their own
        if let Some((Ok((rest, band)), i)) = super::interface::band_of(recipe, &p) {
            let mut band_meta = meta.clone();
            band_meta.push(("piece".to_owned(), "interface".to_owned()));
            band_meta.push(("interface_gap_mm".to_owned(), i.gap_mm.to_string()));
            band_meta.push(("interface_layers".to_owned(), i.layers.to_string()));
            out.push((k, p.name.clone(), p.slot, to_model(&rest), meta));
            out.push((
                k,
                format!("{} - Interface", p.name),
                i.slot,
                to_model(&band),
                band_meta,
            ));
            continue;
        }
        out.push((k, p.name, p.slot, to_model(&p.mesh), meta));
    }
    out
}

/// Warnings for the export about supports that are not made (and so not in the file).
pub fn export_warnings(s: &mut Session, doc: Option<&str>) -> Result<Vec<String>, CommandError> {
    let (_, recipe, _) = store::load(s, doc)?;
    if recipe.supports.is_empty() {
        return Ok(Vec::new());
    }
    let sc = scene(s, doc)?;
    let (pieces, mut warnings) = export_pieces(&sc.recipe, &sc.bodies, &sc.placed);
    for p in &pieces {
        if let Some((Err(e), _)) = super::interface::band_of(&sc.recipe, p) {
            warnings.push(format!(
                "Support {} is exported whole, without interface layers of its own: {e}.",
                p.id
            ));
        }
    }
    Ok(warnings)
}

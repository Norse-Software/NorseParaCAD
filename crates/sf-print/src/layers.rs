//! The layer preview (recommended: "we need a preview of the layers: where the layers fall"). Norse ParaCAD
//! is not a slicer and makes no toolpaths; this only says where the layers of a given height fall
//! on the plated objects and what each layer cuts.
//!
//! * [`table`]: the layer table. Layer 1 is `first_layer_height` thick, every other layer
//!   `layer_height`; the table has as many layers as it takes to reach the top of the print.
//! * [`loops`]: the section of a closed mesh at a height, as closed polygons (outer ones counter
//!   clockwise, holes clockwise). A layer is sampled at its middle, as a slicer does.
//! * `print.layers`, `print.layers_set`, `print.layer_section`: the commands. The pieces are the
//!   ones the 3MF export makes (the body as printed with its cavities cut, colour regions, the
//!   brim and raft, the supports), in plate coordinates.
//!
//! The settings (`layer_height`, `first_layer_height`) are kept in the recipe (`layers`).

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_sculpt::export::Mesh;

use crate::bodies::part_bodies;
use crate::model::{Recipe, Role};
use crate::place::{Placed, place_all};
use crate::store::{self, invalid};

const MODULE: &str = "print";

/// The thinnest and thickest layer the preview takes, mm.
pub const MIN_LAYER: f64 = 0.05;
pub const MAX_LAYER: f64 = 0.6;
/// The layer height a recipe starts with, mm.
pub const DEFAULT_LAYER: f64 = 0.2;

/// The layer settings of a recipe (`extra/print.json`, member `layers`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerSettings {
    pub layer_height: f64,
    /// `None`: as thick as the other layers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_layer_height: Option<f64>,
}

impl Default for LayerSettings {
    fn default() -> Self {
        LayerSettings {
            layer_height: DEFAULT_LAYER,
            first_layer_height: None,
        }
    }
}

impl LayerSettings {
    pub fn is_default(&self) -> bool {
        *self == LayerSettings::default()
    }

    /// The first layer's thickness.
    pub fn first(&self) -> f64 {
        self.first_layer_height.unwrap_or(self.layer_height)
    }

    pub fn validate(&self) -> Result<(), String> {
        let ok = |v: f64| v.is_finite() && (MIN_LAYER..=MAX_LAYER).contains(&v);
        if !ok(self.layer_height) {
            return Err(format!(
                "the layer height must be {MIN_LAYER} to {MAX_LAYER} mm, not {}",
                self.layer_height
            ));
        }
        if let Some(f) = self.first_layer_height
            && !ok(f)
        {
            return Err(format!(
                "the first layer height must be {MIN_LAYER} to {MAX_LAYER} mm, not {f}"
            ));
        }
        Ok(())
    }
}

/// Where the layers of a print fall.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub layer_height: f64,
    pub first_layer_height: f64,
    /// The height of the print, mm.
    pub height: f64,
    /// The top of each layer, mm over the plate (layer 1 first).
    pub tops: Vec<f64>,
}

impl Table {
    pub fn count(&self) -> usize {
        self.tops.len()
    }

    /// Bottom and top of layer `n` (1 to count).
    pub fn span(&self, n: usize) -> Option<(f64, f64)> {
        let top = *self.tops.get(n.checked_sub(1)?)?;
        let bottom = if n == 1 { 0.0 } else { self.tops[n - 2] };
        Some((bottom, top))
    }

    /// Where a slicer samples layer `n`: the middle.
    pub fn mid(&self, n: usize) -> Option<f64> {
        self.span(n).map(|(b, t)| 0.5 * (b + t))
    }
}

/// The layer table for a print `height` mm tall: layer 1 is `first` thick, the others `height`
/// each, as many as it takes for the last one to reach the top.
pub fn table(height: f64, layer_height: f64, first: f64) -> Table {
    let mut tops = Vec::new();
    if height > 0.0 && layer_height > 0.0 && first > 0.0 {
        let n = if height <= first + 1e-6 {
            1
        } else {
            1 + ((height - first) / layer_height - 1e-6).ceil() as usize
        };
        tops = (0..n).map(|i| first + i as f64 * layer_height).collect();
    }
    Table {
        layer_height,
        first_layer_height: first,
        height,
        tops,
    }
}

/// The key of a point on a grid of 1e-6 mm, for chaining the segments.
fn key(p: [f64; 2]) -> (i64, i64) {
    ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64)
}

/// The signed area of a polygon (positive: counter clockwise).
pub fn signed_area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    0.5 * (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
}

fn inside(poly: &[[f64; 2]], q: [f64; 2]) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            c = !c;
        }
    }
    c
}

/// One closed contour of a section.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub points: Vec<[f64; 2]>,
    /// Signed: positive for an outer contour, negative for a hole.
    pub area: f64,
    pub hole: bool,
}

/// The section of a mesh with the plane at height `z`: closed polygons, outer ones counter
/// clockwise, holes clockwise (nesting by the even-odd rule, so a loop inside one outer loop is a
/// hole, inside that a body again). A vertex at or over the plane counts as over, so a face lying
/// in it makes no segment.
pub fn loops(m: &Mesh, z: f64) -> Vec<Loop> {
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for t in &m.triangles {
        let v = t.map(|i| m.points[i as usize]);
        let over = v.map(|q| q[2] >= z);
        let n = over.iter().filter(|o| **o).count();
        if n == 0 || n == 3 {
            continue;
        }
        let mut pts: Vec<[f64; 2]> = Vec::with_capacity(2);
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            if over[i] == over[j] {
                continue;
            }
            // worked out from the endpoint that sorts first: neighbours get the same bits
            let (a, c) = if v[i].partial_cmp(&v[j]) == Some(std::cmp::Ordering::Less) {
                (v[i], v[j])
            } else {
                (v[j], v[i])
            };
            let u = (z - a[2]) / (c[2] - a[2]);
            pts.push([a[0] + u * (c[0] - a[0]), a[1] + u * (c[1] - a[1])]);
        }
        if pts.len() == 2 && key(pts[0]) != key(pts[1]) {
            segs.push((pts[0], pts[1]));
        }
    }
    let mut ends: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        ends.entry(key(s.0)).or_default().push(i);
        ends.entry(key(s.1)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut polys: Vec<Vec<[f64; 2]>> = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let first = segs[start].0;
        let mut poly = vec![first];
        let mut at = segs[start].1;
        while key(at) != key(first) {
            poly.push(at);
            let next = ends
                .get(&key(at))
                .and_then(|l| l.iter().copied().find(|&k| !used[k]));
            let Some(k) = next else {
                break;
            };
            used[k] = true;
            at = if key(segs[k].0) == key(at) {
                segs[k].1
            } else {
                segs[k].0
            };
        }
        if key(at) == key(first) && poly.len() >= 3 {
            polys.push(poly);
        }
    }
    let areas: Vec<f64> = polys.iter().map(|p| signed_area(p)).collect();
    let boxes: Vec<([f64; 2], [f64; 2])> = polys
        .iter()
        .map(|p| {
            p.iter()
                .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| {
                    (
                        [lo[0].min(q[0]), lo[1].min(q[1])],
                        [hi[0].max(q[0]), hi[1].max(q[1])],
                    )
                })
        })
        .collect();
    let mut out = Vec::new();
    for (i, mut p) in polys.iter().cloned().enumerate() {
        let q = p[0];
        let depth = (0..areas.len())
            .filter(|&j| {
                j != i
                    && areas[j].abs() > areas[i].abs()
                    && (0..2).all(|k| boxes[j].0[k] <= q[k] && q[k] <= boxes[j].1[k])
                    && inside(&polys[j], q)
            })
            .count();
        let hole = depth % 2 == 1;
        let ccw = areas[i] > 0.0;
        if ccw == hole {
            p.reverse();
        }
        let area = signed_area(&p);
        out.push(Loop {
            points: p,
            area,
            hole,
        });
    }
    out
}

/// One piece of the print, in plate coordinates.
#[derive(Debug, Clone)]
pub struct PlatePiece {
    pub body: String,
    pub name: String,
    /// `body`, `region`, `interface`, `brim`, `raft`, `raft_interface`, `support` or
    /// `support_interface`.
    pub kind: &'static str,
    pub role: Role,
    pub slot: u32,
    pub mesh: Mesh,
}

fn to_plate(p: &Placed, m: &Mesh) -> Mesh {
    p.mesh(m)
}

/// Everything that is printed, in plate coordinates: what the 3MF export holds.
pub fn plate_pieces(
    s: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Recipe, Vec<PlatePiece>), CommandError> {
    let (id, mut recipe, _) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let placed = place_all(&recipe, &bodies);
    if placed.is_empty() {
        return Err(CommandError::new(
            "nothing_on_plate",
            "There is nothing on the plate to show layers of.",
        )
        .with_hint("Make a body, or put one back with print.place and `include: true`."));
    }
    let split = crate::split::split_all(s, Some(&id), &recipe, &bodies)?;
    for sp in recipe.supports.iter_mut() {
        let failed = split
            .bottoms
            .iter()
            .any(|r| r.what == "ear_chamfer" && r.problem.is_some() && r.body == sp.body);
        if let (true, crate::support::model::Kind::MouseEar(e)) = (failed, &mut sp.kind) {
            e.chamfer = false;
        }
    }
    let mut out: Vec<PlatePiece> = Vec::new();
    for p in &placed {
        if split.has(&p.plan.body) {
            for piece in split.pieces_of(&p.plan.body) {
                out.push(PlatePiece {
                    body: piece.body.clone(),
                    name: piece.name.clone(),
                    kind: match piece.kind {
                        crate::split::PieceKind::Rest => "body",
                        crate::split::PieceKind::Region => "region",
                        crate::split::PieceKind::Interface => "interface",
                        crate::split::PieceKind::Brim => "brim",
                        crate::split::PieceKind::Raft => "raft",
                        crate::split::PieceKind::RaftInterface => "raft_interface",
                    },
                    role: if piece.kind.is_support() {
                        Role::Support
                    } else {
                        p.plan.role
                    },
                    slot: piece.slot,
                    mesh: to_plate(p, &piece.mesh),
                });
            }
        } else if let Some((_, mesh)) = bodies.iter().find(|(n, _)| *n == p.plan.body) {
            out.push(PlatePiece {
                body: p.plan.body.clone(),
                name: p.plan.body.clone(),
                kind: "body",
                role: p.plan.role,
                slot: p.plan.slot,
                mesh: to_plate(p, mesh),
            });
        }
    }
    for (owner, name, slot, mesh, meta) in
        crate::support::commands::printed_supports(&recipe, &bodies, &placed)
    {
        let interface = meta.iter().any(|(k, v)| k == "piece" && v == "interface");
        out.push(PlatePiece {
            body: placed[owner].plan.body.clone(),
            name,
            kind: if interface {
                "support_interface"
            } else {
                "support"
            },
            role: Role::Support,
            slot,
            mesh: to_plate(&placed[owner], &mesh),
        });
    }
    Ok((id, recipe, out))
}

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn height_of(pieces: &[PlatePiece]) -> f64 {
    pieces
        .iter()
        .flat_map(|p| p.mesh.points.iter().map(|q| q[2]))
        .fold(0.0, f64::max)
}

fn z_range(p: &PlatePiece) -> (f64, f64) {
    p.mesh
        .points
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), q| {
            (lo.min(q[2]), hi.max(q[2]))
        })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayersInput {
    doc: Option<String>,
    /// Layer thickness, mm (0.05 to 0.6). Default: the stored setting, else 0.2.
    layer_height: Option<f64>,
    /// The first layer's thickness, mm (0.05 to 0.6). Default: the stored setting, else the
    /// layer height.
    first_layer_height: Option<f64>,
    /// The plate (number). Only plate 1 until the document holds several.
    plate: Option<u32>,
}

fn settings_for(
    recipe: &Recipe,
    layer_height: Option<f64>,
    first: Option<f64>,
    plate: Option<u32>,
) -> Result<LayerSettings, CommandError> {
    if let Some(p) = plate
        && p != 1
    {
        return Err(
            CommandError::new("unknown_plate", format!("The document has no plate {p}."))
                .with_hint("Plate 1 is the only plate."),
        );
    }
    let mut l = recipe.layers;
    if let Some(h) = layer_height {
        l.layer_height = h;
    }
    if let Some(f) = first {
        l.first_layer_height = Some(f);
    }
    l.validate().map_err(invalid)?;
    Ok(l)
}

fn pieces_json(pieces: &[PlatePiece], recipe: &Recipe) -> Vec<Value> {
    pieces
        .iter()
        .map(|p| {
            let (lo, hi) = z_range(p);
            json!({"name": p.name, "body": p.body, "kind": p.kind, "role": p.role.as_str(),
                   "slot": p.slot, "colour": recipe.colour_of(p.slot),
                   "z_min": r4(lo), "z_max": r4(hi)})
        })
        .collect()
}

fn layers(s: &mut Session, i: LayersInput) -> CommandResult {
    let (id, recipe, pieces) = plate_pieces(s, i.doc.as_deref())?;
    let l = settings_for(&recipe, i.layer_height, i.first_layer_height, i.plate)?;
    let t = table(height_of(&pieces), l.layer_height, l.first());
    Ok(Output::new(json!({
        "doc": id,
        "layer_height": l.layer_height,
        "first_layer_height": l.first(),
        "count": t.count(),
        "height": r4(t.height),
        "top_z": t.tops.last().map(|v| r4(*v)),
        "tops": t.tops.iter().map(|v| r4(*v)).collect::<Vec<_>>(),
        "pieces": pieces_json(&pieces, &recipe),
        "stored": !recipe.layers.is_default(),
        "units": "mm",
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionInput {
    doc: Option<String>,
    /// The layer, 1 for the first.
    layer: usize,
    /// As for print.layers.
    layer_height: Option<f64>,
    first_layer_height: Option<f64>,
    plate: Option<u32>,
}

fn layer_section(s: &mut Session, i: SectionInput) -> CommandResult {
    let (id, recipe, pieces) = plate_pieces(s, i.doc.as_deref())?;
    let l = settings_for(&recipe, i.layer_height, i.first_layer_height, i.plate)?;
    let t = table(height_of(&pieces), l.layer_height, l.first());
    let (Some((bottom, top)), Some(mid)) = (t.span(i.layer), t.mid(i.layer)) else {
        return Err(CommandError::new(
            "layer_out_of_range",
            format!(
                "There is no layer {}: the print has {}.",
                i.layer,
                t.count()
            ),
        )
        .with_hint("Layers count from 1."));
    };
    let mut cut = Vec::new();
    for p in &pieces {
        let ls = loops(&p.mesh, mid);
        if ls.is_empty() {
            continue;
        }
        let area: f64 = ls.iter().map(|l| l.area).sum();
        cut.push(json!({
            "name": p.name, "body": p.body, "kind": p.kind, "role": p.role.as_str(),
            "slot": p.slot, "colour": recipe.colour_of(p.slot),
            "area_mm2": r4(area),
            "loops": ls.iter().map(|l| json!({
                "hole": l.hole, "area_mm2": r4(l.area),
                "points": l.points.iter().map(|q| json!([r4(q[0]), r4(q[1])])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }));
    }
    Ok(Output::new(json!({
        "doc": id, "layer": i.layer, "count": t.count(),
        "bottom": r4(bottom), "top": r4(top), "mid": r4(mid),
        "pieces": cut, "units": "mm",
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    doc: Option<String>,
    layer_height: Option<f64>,
    first_layer_height: Option<f64>,
    /// Back to 0.2 mm and a first layer as thick as the others.
    reset: Option<bool>,
}

fn layers_set(s: &mut Session, i: SetInput) -> CommandResult {
    let (id, l) = store::edit(s, i.doc.as_deref(), |r| {
        let mut l = if i.reset == Some(true) {
            LayerSettings::default()
        } else {
            r.layers
        };
        if let Some(h) = i.layer_height {
            l.layer_height = h;
        }
        if let Some(f) = i.first_layer_height {
            l.first_layer_height = Some(f);
        }
        l.validate().map_err(invalid)?;
        r.layers = l;
        Ok(l)
    })?;
    Ok(Output::new(json!({
        "doc": id, "layer_height": l.layer_height, "first_layer_height": l.first(), "units": "mm",
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.layers",
        CommandKind::Read,
        "Where the layers fall on the plated print (the layer preview; not a slicer, no toolpaths): layer 1 is `first_layer_height` thick, the others `layer_height` (0.05 to 0.6 mm; default the stored setting, else 0.2), as many as reach the top of everything printed (bodies, supports, brim, raft). Answers `count`, `height`, `tops` (the top of each layer) and the printed `pieces` with their kind, role, colour and height range. Example: {\"layer_height\": 0.2}.",
        layers,
    );
    r.add(
        MODULE,
        "print.layer_section",
        CommandKind::Read,
        "What one layer cuts, as a slicer samples it at the layer's middle height: per printed piece (body as printed with its cavities cut, colour region, interface, brim, raft, support) its closed contours in plate coordinates (outer counter clockwise, holes clockwise) with area and colour. `layer` counts from 1; the settings are as for print.layers. Example: {\"layer\": 10}.",
        layer_section,
    );
    r.add(
        MODULE,
        "print.layers_set",
        CommandKind::Write,
        "Keep the layer settings in the print recipe (undo takes it back): `layer_height` and `first_layer_height`, mm, 0.05 to 0.6; `reset: true` goes back to the defaults. The model is not changed. Example: {\"layer_height\": 0.16, \"first_layer_height\": 0.2}.",
        layers_set,
    );
}

//! The commands that change a sculpt: make and delete it, its layers, strokes, the frame,
//! loose offsets, re-bake, retarget and remesh.

use super::live;
use super::store::{
    self, Entry, Store, check_new_layer_name, edit, edit_rig, finite3, layer_index, layer_json,
    layer_targets, mesh_of, place, positive, resolution, rig_for, summary, summary_of,
};
use crate::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
use crate::collide::Guard;
use crate::frame::{BodyFrame, BoxFrame, CylinderFrame, FrameSpec, SphereFrame};
use crate::layer::Reach;
use crate::rig::{Rig, brep_hooks, reach_of};
use crate::{Document as Sculpt, Layer, Region, StretchMode};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandResult, Output};
use sf_core::session::Session;

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[serde(rename = "box")]
    Cuboid,
    Cylinder,
    Sphere,
}

/// How the offsets of a layer follow the frame when its size changes.
#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A 2 mm emboss stays 2 mm deep when the frame grows.
    KeepDepth,
    /// A bump a fifth of the height stays a fifth of the height.
    KeepProportions,
    /// The offsets are frozen as they were made and do not follow.
    Free,
}

impl Mode {
    fn stretch(self) -> StretchMode {
        match self {
            Mode::KeepDepth => StretchMode::AbsoluteDepth,
            Mode::KeepProportions => StretchMode::Proportional,
            Mode::Free => StretchMode::Free,
        }
    }
}

// ------------------------------------------------------------------ create, delete

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The name of the new sculpt (unique in the document).
    name: String,
    /// The frame the skin hangs on: `box`, `cylinder` (around the Z axis) or `sphere`. Give
    /// this or `frame`.
    shape: Option<Shape>,
    /// A real body as the frame: `{"kind": "body", "body": "Body1"}` (the name of a body of
    /// the part, or its number; the only body when `body` is left out). The skin follows the
    /// body when the part is rebuilt. Give this or `shape`.
    frame: Option<FrameInput>,
    /// Box: size along X in millimetres.
    width: Option<f64>,
    /// Box: size along Y in millimetres.
    depth: Option<f64>,
    /// Box and cylinder: size along Z in millimetres.
    height: Option<f64>,
    /// Cylinder and sphere: the radius in millimetres.
    radius: Option<f64>,
    /// Cells along an edge of a box, or along the height of a cylinder, or along the longest
    /// side of a body (1 to 96, default 16). A finer skin takes finer strokes and more time.
    resolution: Option<u32>,
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum FrameKindName {
    Body,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameInput {
    /// `body`.
    kind: FrameKindName,
    /// The body of the part: its name, or its number (0 is the first).
    body: Option<Value>,
}

pub fn create(s: &mut Session, i: CreateInput) -> CommandResult {
    if i.name.trim().is_empty() {
        return Err(CommandError::new(
            "invalid_input",
            "The sculpt name is empty.",
        ));
    }
    let n = resolution(i.resolution.unwrap_or(16))?;
    let id = s.resolve(i.doc.as_deref())?;
    {
        let st = Store::read(&s.entry(Some(&id))?.1.doc)?;
        if st.sculpts.iter().any(|e| e.name == i.name) {
            return Err(CommandError::new(
                "sculpt_exists",
                format!("A sculpt called `{}` already exists.", i.name),
            )
            .with_hint(format!("Sculpts: {}.", st.names().join(", "))));
        }
    }
    let (sculpt, rig) = match (i.shape, &i.frame) {
        (Some(_), Some(_)) => {
            return Err(CommandError::new(
                "invalid_input",
                "Give `shape` or `frame`, not both.",
            ));
        }
        (None, None) => {
            return Err(CommandError::new(
                "invalid_input",
                "Say what the skin hangs on: `shape` (box, cylinder or sphere) or `frame` (a body).",
            )
            .with_hint("Example: {\"name\": \"vase\", \"shape\": \"cylinder\", \"radius\": 30, \"height\": 80} or {\"name\": \"skin\", \"frame\": {\"kind\": \"body\", \"body\": \"Body1\"}}."));
        }
        (Some(shape), None) => {
            let shape = match shape {
                Shape::Cuboid => "box",
                Shape::Cylinder => "cylinder",
                Shape::Sphere => "sphere",
            };
            let frame = store::frame_from(shape, i.width, i.depth, i.height, i.radius)?;
            let sculpt = Sculpt::new(frame, n);
            let rig = Rig::analytic(&sculpt).expect("an analytic frame has a rig");
            (sculpt, rig)
        }
        (None, Some(f)) => {
            for (what, v) in [
                ("width", i.width),
                ("depth", i.depth),
                ("height", i.height),
                ("radius", i.radius),
            ] {
                if v.is_some() {
                    return Err(CommandError::new(
                        "invalid_input",
                        format!("`{what}` does not apply to a body: its size is the body's."),
                    ));
                }
            }
            let FrameKindName::Body = f.kind;
            let (binding, frame) = (brep_hooks()?.bind)(s, &id, f.body.as_ref(), n)?;
            let mut sculpt = Sculpt::new(
                FrameSpec::Brep(BodyFrame {
                    edge_mm: binding.edge_mm,
                }),
                n,
            );
            let skin = std::rc::Rc::new(binding.skin(n));
            sculpt.brep = Some(binding.into());
            (sculpt, Rig { frame, skin })
        }
    };
    let d = s.document_mut(Some(&id))?;
    let mut st = Store::read(d)?;
    let out = summary(&i.name, &sculpt, &rig);
    st.sculpts.push(Entry {
        name: i.name,
        sculpt,
    });
    st.write(d)?;
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteInput {
    doc: Option<String>,
    /// The sculpt to delete.
    sculpt: String,
}

pub fn delete(s: &mut Session, i: DeleteInput) -> CommandResult {
    let d = s.document_mut(i.doc.as_deref())?;
    let mut st = Store::read(d)?;
    let at = st.find(Some(&i.sculpt))?;
    let gone = st.sculpts.remove(at);
    st.write(d)?;
    Ok(Output::new(json!({
        "deleted": gone.name, "layers": gone.sculpt.layers.len(), "remaining": st.names(),
    })))
}

// ------------------------------------------------------------------ layers

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerAddInput {
    doc: Option<String>,
    /// The sculpt; the only one of the document when left out.
    sculpt: Option<String>,
    /// The name of the layer (unique in the sculpt).
    name: String,
    /// What the layer does when the frame changes size (default `keep_depth`).
    mode: Option<Mode>,
    /// How much of the layer is applied, 0 to 1 (default 1).
    weight: Option<f64>,
    /// Whether the layer is shown (default true).
    visible: Option<bool>,
}

fn unit_weight(w: f64) -> Result<f64, CommandError> {
    if w.is_finite() && (0.0..=1.0).contains(&w) {
        Ok(w)
    } else {
        Err(CommandError::new(
            "invalid_input",
            format!("`weight` must be from 0 to 1, not {w}."),
        ))
    }
}

pub fn layer_add(s: &mut Session, i: LayerAddInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        check_new_layer_name(&e.sculpt, &i.name)?;
        let mut l = Layer::new(
            &i.name,
            i.mode.map_or(StretchMode::AbsoluteDepth, Mode::stretch),
        );
        if let Some(w) = i.weight {
            l.weight = unit_weight(w)?;
        }
        l.visible = i.visible.unwrap_or(true);
        let out = layer_json(&l, rig);
        e.sculpt.layers.push(l);
        Ok(Output::new(json!({"sculpt": e.name, "layer": out})))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerRemoveInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The layer to remove, with its offsets and strokes.
    layer: String,
}

pub fn layer_remove(s: &mut Session, i: LayerRemoveInput) -> CommandResult {
    edit(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        let gone = e.sculpt.layers.remove(at);
        Ok(Output::new(json!({
            "sculpt": e.name, "removed": gone.name, "strokes": gone.strokes().len(),
            "layers": store::layer_names(&e.sculpt),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerRenameInput {
    doc: Option<String>,
    sculpt: Option<String>,
    layer: String,
    /// The new name (unique in the sculpt).
    new_name: String,
}

pub fn layer_rename(s: &mut Session, i: LayerRenameInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        if i.new_name != i.layer {
            check_new_layer_name(&e.sculpt, &i.new_name)?;
        } else if i.new_name.trim().is_empty() {
            return Err(CommandError::new(
                "invalid_input",
                "The layer name is empty.",
            ));
        }
        e.sculpt.layers[at].name = i.new_name;
        Ok(Output::new(json!({
            "sculpt": e.name, "layer": layer_json(&e.sculpt.layers[at], rig),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerWeightInput {
    doc: Option<String>,
    sculpt: Option<String>,
    layer: String,
    /// How much of the layer is applied, 0 to 1.
    weight: f64,
}

pub fn layer_set_weight(s: &mut Session, i: LayerWeightInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        e.sculpt.layers[at].weight = unit_weight(i.weight)?;
        Ok(Output::new(json!({
            "sculpt": e.name, "layer": layer_json(&e.sculpt.layers[at], rig),
            "volume": mesh_of(&e.sculpt, rig).signed_volume(),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerVisibleInput {
    doc: Option<String>,
    sculpt: Option<String>,
    layer: String,
    /// Shown (true) or hidden (false). A hidden layer keeps its strokes but is not in the shape.
    visible: bool,
}

pub fn layer_set_visible(s: &mut Session, i: LayerVisibleInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        e.sculpt.layers[at].visible = i.visible;
        Ok(Output::new(json!({
            "sculpt": e.name, "layer": layer_json(&e.sculpt.layers[at], rig),
            "volume": mesh_of(&e.sculpt, rig).signed_volume(),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerModeInput {
    doc: Option<String>,
    sculpt: Option<String>,
    layer: String,
    /// `keep_depth`, `keep_proportions` or `free`. The shape does not jump when the mode is
    /// changed: it only decides what happens at the next change of the frame.
    mode: Mode,
}

pub fn layer_set_mode(s: &mut Session, i: LayerModeInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        e.sculpt.layers[at].set_mode(i.mode.stretch(), &rig.skin, &*rig.frame);
        Ok(Output::new(json!({
            "sculpt": e.name, "layer": layer_json(&e.sculpt.layers[at], rig),
        })))
    })
}

// ------------------------------------------------------------------ stroke

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

/// What the brush is. All fields are optional: a plain draw stroke needs none of them.
#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct BrushInput {
    /// `draw` (default), `smooth`, `pinch`, `inflate`, `flatten` or `grab`.
    kind: Option<BrushKind>,
    /// How the effect falls off from the centre to the rim: `smooth` (default), `linear`,
    /// `sharp` or `constant`.
    falloff: Option<Falloff>,
    /// A factor from 0 to 1 on the whole effect (default 1).
    strength: Option<f64>,
    /// Stop at surfaces (default true): the stroke is held back where it would push the skin
    /// through another part of itself (a wing bent into the body, a thin wall dented through),
    /// so no triangles cross and none turns inside out. The reply says how much was kept.
    /// false makes the stroke in full whatever it crosses.
    collide: Option<bool>,
}

/// Repeat the stroke at mirror images and turns of its centre.
#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SymmetryInput {
    /// Mirror planes through the middle of the frame's bounding box, perpendicular to these
    /// axes, e.g. `["x"]`; with two axes the stroke is made four times.
    #[serde(default)]
    mirror: Vec<Axis>,
    /// Turn the stroke N times about `radial_axis` through the middle of the bounding box
    /// (N from 2 to 64; 1 or left out is none).
    radial: Option<u32>,
    /// The axis of the turns (default `z`).
    radial_axis: Option<Axis>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The layer the stroke is made on.
    layer: String,
    /// The centre as a place on the frame in its parameters. Box: the unit-cube position, each
    /// number 0 to 1 and at least one of them 0 or 1 (the top face centre is `[0.5, 0.5, 1]`).
    /// Cylinder: `[turn, height, radius]`. Sphere: `[turn, latitude, 1]`. Body: `[face number,
    /// u, v]`. Give one of `centre`, `point` and `at_point`.
    centre: Option<[f64; 3]>,
    /// The centre as a world point (millimetres); it is moved to the nearest place on the frame.
    point: Option<[f64; 3]>,
    /// The same as `point` (what a pick in the viewport gives).
    at_point: Option<[f64; 3]>,
    /// The radius of the brush in millimetres.
    radius: f64,
    /// The depth at the centre in millimetres along the surface normal; negative cuts in.
    /// Needed by `draw` and `inflate`.
    depth: Option<f64>,
    /// A sideways push in millimetres (a drag), which also moves the area along the surface.
    /// Needed by `grab`.
    drag: Option<[f64; 3]>,
    /// The kind of brush, fall-off and strength.
    brush: Option<BrushInput>,
    /// Mirror and turn the stroke.
    symmetry: Option<SymmetryInput>,
}

fn finite_unit(what: &str, v: f64) -> Result<f64, CommandError> {
    if v.is_finite() && (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(CommandError::new(
            "invalid_input",
            format!("`{what}` must be from 0 to 1, not {v}."),
        ))
    }
}

fn symmetry_of(i: Option<&SymmetryInput>) -> Result<Symmetry, CommandError> {
    let Some(s) = i else {
        return Ok(Symmetry::default());
    };
    let radial = s.radial.unwrap_or(1);
    if !(1..=64).contains(&radial) {
        return Err(CommandError::new(
            "invalid_input",
            format!("`radial` must be from 1 to 64, not {radial}."),
        ));
    }
    Ok(Symmetry {
        mirror: s.mirror.iter().map(|a| a.index()).collect(),
        radial,
        radial_axis: s.radial_axis.map_or(2, Axis::index),
    })
}

/// The fields of one stroke, borrowed from a `sculpt.stroke` or one item of `sculpt.strokes`.
struct StrokeArgs<'a> {
    layer: &'a str,
    centre: Option<[f64; 3]>,
    point: Option<[f64; 3]>,
    at_point: Option<[f64; 3]>,
    radius: f64,
    depth: Option<f64>,
    drag: Option<[f64; 3]>,
    brush: Option<&'a BrushInput>,
    symmetry: Option<&'a SymmetryInput>,
}

/// What one stroke did.
struct StrokeDone {
    layer_at: usize,
    kind: BrushKind,
    centre: [f64; 3],
    applied: crate::brush::Applied,
}

/// Check one stroke and make it on the sculpt.
fn make_stroke(
    e: &mut Entry,
    rig: &Rig,
    reach: &Reach,
    guard: &mut Option<Guard>,
    a: &StrokeArgs<'_>,
) -> Result<StrokeDone, CommandError> {
    let at = layer_index(&e.sculpt, a.layer)?;
    let radius = positive("radius", a.radius)?;
    let default_brush = BrushInput::default();
    let b = a.brush.unwrap_or(&default_brush);
    let kind = b.kind.unwrap_or_default();
    let strength = finite_unit("strength", b.strength.unwrap_or(1.0))?;
    if matches!(kind, BrushKind::Draw | BrushKind::Inflate) && a.depth.is_none() {
        return Err(CommandError::new(
            "invalid_input",
            format!("The `{}` brush needs `depth` in millimetres.", kind.name()),
        ));
    }
    let depth = a.depth.unwrap_or(0.0);
    if !depth.is_finite() {
        return Err(CommandError::new(
            "invalid_input",
            "`depth` must be a finite number.",
        ));
    }
    let drag = a.drag.map(|d| finite3("drag", d)).transpose()?;
    if kind == BrushKind::Grab && drag.is_none() {
        return Err(CommandError::new(
            "invalid_input",
            "The `grab` brush needs a `drag` vector in millimetres.",
        ));
    }
    if drag.is_some() && !matches!(kind, BrushKind::Draw | BrushKind::Grab) {
        return Err(CommandError::new(
            "invalid_input",
            format!("`drag` does not apply to the `{}` brush.", kind.name()),
        ));
    }
    let sym = symmetry_of(a.symmetry)?;
    if a.point.is_some() && a.at_point.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            "Give `point` or `at_point`, not both.",
        ));
    }
    let centre = place(&e.sculpt, rig, a.centre, a.point.or(a.at_point))?;
    let collide = b.collide.unwrap_or(true);
    let spec = BrushSpec {
        kind,
        radius,
        depth,
        strength,
        falloff: b.falloff.unwrap_or_default(),
        drag,
        collide,
    };
    // the skin as it is, made once for a run of strokes and kept up to date by each of them
    if collide && guard.is_none() {
        *guard = Some(Guard::new(&rig.skin, &*rig.frame, &e.sculpt.layers));
    }
    let applied = apply_with(
        &mut e.sculpt.layers,
        at,
        &rig.skin,
        &*rig.frame,
        centre,
        &spec,
        &sym,
        Some(reach),
        guard.as_mut(),
    );
    Ok(StrokeDone {
        layer_at: at,
        kind,
        centre,
        applied,
    })
}

pub fn stroke(s: &mut Session, i: StrokeInput) -> CommandResult {
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    let reach = reach_of(s, &rig);
    live::brush_edit(
        s,
        i.doc.as_deref(),
        i.sculpt.as_deref(),
        &rig,
        true,
        true,
        |e, rig, guard| {
            make_stroke(
                e,
                rig,
                &reach,
                guard,
                &StrokeArgs {
                    layer: &i.layer,
                    centre: i.centre,
                    point: i.point,
                    at_point: i.at_point,
                    radius: i.radius,
                    depth: i.depth,
                    drag: i.drag,
                    brush: i.brush.as_ref(),
                    symmetry: i.symmetry.as_ref(),
                },
            )
        },
        |done, e, rig, v| {
            let v = v.expect("asked for the volumes");
            let mut out = summary_of(&e.name, &e.sculpt, rig, v.triangles, v.after);
            out["stroke"] = json!({
                "layer": i.layer, "kind": done.kind.name(), "centre": done.centre,
                "affected_anchors": done.applied.affected, "instances": done.applied.instances,
                "volume_before": v.before,
                "volume_change": out["volume"].as_f64().unwrap_or(0.0) - v.before,
                "strokes_on_layer": e.sculpt.layers[done.layer_at].strokes().len(),
                "stopped": done.applied.stopped > 0, "kept": done.applied.kept,
            });
            Output::new(out)
        },
    )
}

/// The most strokes one `sculpt.strokes` call takes.
pub const MAX_STROKES: usize = 5000;

/// One stroke of `sculpt.strokes`: the same fields as `sculpt.stroke` without `doc` and `sculpt`.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeItem {
    /// The layer the stroke is made on.
    layer: String,
    /// The centre as a place on the frame in its parameters (see sculpt.stroke).
    centre: Option<[f64; 3]>,
    /// The centre as a world point (millimetres); moved to the nearest place on the frame.
    point: Option<[f64; 3]>,
    /// The same as `point`.
    at_point: Option<[f64; 3]>,
    /// The radius of the brush in millimetres.
    radius: f64,
    /// The depth at the centre in millimetres along the surface normal (needed by `draw` and
    /// `inflate`).
    depth: Option<f64>,
    /// A sideways push in millimetres (needed by `grab`).
    drag: Option<[f64; 3]>,
    /// The kind of brush, fall-off and strength.
    brush: Option<BrushInput>,
    /// Mirror and turn the stroke.
    symmetry: Option<SymmetryInput>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokesInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The strokes, made one after the other (each sees the result of the one before), from 1 to
    /// 5000. Each has the fields of sculpt.stroke without `doc` and `sculpt`. If one of them is
    /// wrong nothing is made and the error names its number (from 0).
    strokes: Vec<StrokeItem>,
}

pub fn strokes(s: &mut Session, i: StrokesInput) -> CommandResult {
    if i.strokes.is_empty() {
        return Err(CommandError::new(
            "invalid_input",
            "`strokes` is empty: give at least one stroke.",
        ));
    }
    if i.strokes.len() > MAX_STROKES {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "`strokes` has {} items; the most one call takes is {MAX_STROKES}.",
                i.strokes.len()
            ),
        )
        .with_hint("Split them over several calls."));
    }
    // the places of the anchors are the same for every stroke: look them up once
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    let reach = reach_of(s, &rig);
    let change = |e: &mut Entry, rig: &Rig, guard: &mut Option<Guard>| {
        let (mut affected, mut instances, mut stopped) = (0usize, 0usize, 0usize);
        let mut kept = 1.0f64;
        for (n, item) in i.strokes.iter().enumerate() {
            let done = make_stroke(
                e,
                rig,
                &reach,
                guard,
                &StrokeArgs {
                    layer: &item.layer,
                    centre: item.centre,
                    point: item.point,
                    at_point: item.at_point,
                    radius: item.radius,
                    depth: item.depth,
                    drag: item.drag,
                    brush: item.brush.as_ref(),
                    symmetry: item.symmetry.as_ref(),
                },
            )
            .map_err(|er| {
                let mut er2 = CommandError::new(&er.code, format!("Stroke {n}: {}", er.message));
                if let Some(h) = &er.hint {
                    er2 = er2.with_hint(h.clone());
                }
                er2
            })?;
            affected += done.applied.affected;
            instances += done.applied.instances;
            if done.applied.stopped > 0 {
                stopped += 1;
                kept = kept.min(done.applied.kept);
            }
        }
        Ok((affected, instances, stopped, kept))
    };
    let count = i.strokes.len();
    live::brush_edit(
        s,
        i.doc.as_deref(),
        i.sculpt.as_deref(),
        &rig,
        true,
        true,
        change,
        |(affected, instances, stopped, kept), e, rig, v| {
            let v = v.expect("asked for the volumes");
            let mut out = summary_of(&e.name, &e.sculpt, rig, v.triangles, v.after);
            out["strokes"] = json!({
                "count": count, "affected_anchors": affected, "instances": instances,
                "stopped": stopped, "kept": kept,
                "volume_before": v.before,
                "volume_change": out["volume"].as_f64().unwrap_or(0.0) - v.before,
            });
            Output::new(out)
        },
    )
}

// ------------------------------------------------------------------ masks

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum MaskAction {
    /// Set the mask inside a ball (`centre` or `point`, and `radius`) or everywhere to `value`.
    Set,
    /// Turn the mask round: every anchor gets 1 minus its mask.
    Invert,
    /// Remove the mask.
    Clear,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaskInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The layer whose mask is changed.
    layer: String,
    /// `set`, `invert` or `clear`.
    action: MaskAction,
    /// For `set`: the mask value from 0 (protected, strokes do nothing) to 1 (free; default 0).
    value: Option<f64>,
    /// For `set` on a ball: the centre as a place on the frame (see sculpt.stroke).
    centre: Option<[f64; 3]>,
    /// For `set` on a ball: the centre as a world point.
    point: Option<[f64; 3]>,
    /// For `set` on a ball: the radius in millimetres. Without a ball the whole skin is set.
    radius: Option<f64>,
    /// For `set` on a ball: the fall-off of the edge (default `constant`, a hard edge).
    falloff: Option<Falloff>,
}

pub fn mask_set(s: &mut Session, i: MaskInput) -> CommandResult {
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    let change = |e: &mut Entry, rig: &Rig| {
        let at = layer_index(&e.sculpt, &i.layer)?;
        let changed = match i.action {
            MaskAction::Set => {
                let value = finite_unit("value", i.value.unwrap_or(0.0))?;
                let region = match (i.centre.is_some() || i.point.is_some(), i.radius) {
                    (false, None) => Region::All,
                    (true, Some(r)) => Region::Ball {
                        centre: place(&e.sculpt, rig, i.centre, i.point)?,
                        radius: positive("radius", r)?,
                    },
                    _ => {
                        return Err(CommandError::new(
                            "invalid_input",
                            "A ball needs both a `centre` (or `point`) and a `radius`; leave both out for the whole skin.",
                        ));
                    }
                };
                e.sculpt.layers[at].mask_set(
                    &rig.skin,
                    &*rig.frame,
                    &region,
                    value,
                    i.falloff.unwrap_or(Falloff::Constant),
                )
            }
            MaskAction::Invert => e.sculpt.layers[at].mask_invert(&rig.skin, &*rig.frame),
            MaskAction::Clear => e.sculpt.layers[at].mask_clear(),
        };
        Ok((at, changed))
    };
    live::brush_edit(
        s,
        i.doc.as_deref(),
        i.sculpt.as_deref(),
        &rig,
        false,
        false,
        |e, rig, _| change(e, rig),
        |(at, changed), e, rig, _| {
            let l = &e.sculpt.layers[at];
            let (lo, hi) = rig
                .skin
                .anchors
                .iter()
                .map(|&a| l.mask_at(a))
                .fold((1.0f64, 0.0f64), |(lo, hi), m| (lo.min(m), hi.max(m)));
            Output::new(json!({
                "sculpt": e.name, "layer": layer_json(l, rig), "changed": changed,
                "masked": l.masked_count(), "anchors": rig.skin.len(),
                "mask_min": lo, "mask_max": hi,
            }))
        },
    )
}

// ------------------------------------------------------------------ the frame

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResizeInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Box: the new size along X in millimetres.
    width: Option<f64>,
    /// Box: the new size along Y.
    depth: Option<f64>,
    /// Box and cylinder: the new size along Z.
    height: Option<f64>,
    /// Cylinder and sphere: the new radius.
    radius: Option<f64>,
    /// The complete set of faces the frame is without. Box: `min_x`, `max_x`, `min_y`, `max_y`,
    /// `min_z`, `max_z`. Cylinder: `side`, `top`, `bottom`. A skin place that is only on removed
    /// faces becomes loose (see sculpt.loose_list). An empty list restores every face. Left out
    /// the faces stay as they are.
    removed_faces: Option<Vec<String>>,
    /// The stretch ratio above which an anchor is counted in `anchors_above` (default 1.5).
    threshold: Option<f64>,
}

fn removed_set(frame: &FrameSpec, names: &[String]) -> Result<Vec<usize>, CommandError> {
    let faces = store::faces_of(frame);
    let mut out = Vec::new();
    for n in names {
        match faces.iter().position(|f| f == n) {
            Some(k) => out.push(k),
            None if faces.is_empty() => {
                return Err(CommandError::new(
                    "invalid_input",
                    "A sphere has no faces that can be removed.",
                ));
            }
            None => {
                return Err(CommandError::new(
                    "invalid_input",
                    format!("`{n}` is not a face of this frame."),
                )
                .with_hint(format!("Faces: {}.", faces.join(", "))));
            }
        }
    }
    Ok(out)
}

fn resized(frame: &FrameSpec, i: &ResizeInput) -> Result<FrameSpec, CommandError> {
    let pos = |what: &str, v: Option<f64>, old: f64| match v {
        Some(v) => positive(what, v),
        None => Ok(old),
    };
    let not_for = |what: &str, v: Option<f64>, shape: &str| {
        if v.is_some() {
            Err(CommandError::new(
                "invalid_input",
                format!("`{what}` does not apply to a {shape}."),
            ))
        } else {
            Ok(())
        }
    };
    let faces = i
        .removed_faces
        .as_ref()
        .map(|n| removed_set(frame, n))
        .transpose()?;
    Ok(match frame {
        FrameSpec::Box(f) => {
            not_for("radius", i.radius, "box")?;
            let mut n = BoxFrame::new(
                pos("width", i.width, f.size[0])?,
                pos("depth", i.depth, f.size[1])?,
                pos("height", i.height, f.size[2])?,
            );
            n.removed = f.removed;
            if let Some(list) = faces {
                n.removed = [false; 6];
                for k in list {
                    n.removed[k] = true;
                }
            }
            FrameSpec::Box(n)
        }
        FrameSpec::Cylinder(f) => {
            not_for("width", i.width, "cylinder")?;
            not_for("depth", i.depth, "cylinder")?;
            let mut n = CylinderFrame::new(
                pos("radius", i.radius, f.radius)?,
                pos("height", i.height, f.height)?,
            );
            n.removed = f.removed;
            if let Some(list) = faces {
                n.removed = [false; 3];
                for k in list {
                    n.removed[k] = true;
                }
            }
            FrameSpec::Cylinder(n)
        }
        FrameSpec::Sphere(f) => {
            not_for("width", i.width, "sphere")?;
            not_for("depth", i.depth, "sphere")?;
            not_for("height", i.height, "sphere")?;
            if faces.is_some_and(|l| !l.is_empty()) {
                return Err(CommandError::new(
                    "invalid_input",
                    "A sphere has no faces that can be removed.",
                ));
            }
            FrameSpec::Sphere(SphereFrame::new(pos("radius", i.radius, f.radius)?))
        }
        FrameSpec::Brep(_) => {
            return Err(CommandError::new(
                "not_for_a_body",
                "A sculpt on a body has no sizes of its own: it follows the body.",
            )
            .with_hint(
                "Change the part instead: `param.set` changes a named dimension and `feature.update` changes a feature; the skin follows when the part is rebuilt, and sculpt.heat shows the stretch.",
            ));
        }
    })
}

pub fn resize_frame(s: &mut Session, i: ResizeInput) -> CommandResult {
    let threshold = match i.threshold {
        Some(t) => positive("threshold", t)?,
        None => 1.5,
    };
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let new = resized(&e.sculpt.frame, &i)?;
        if new == e.sculpt.frame {
            return Err(CommandError::new(
                "invalid_input",
                "Nothing to change: the frame already has these sizes and faces.",
            )
            .with_hint(
                "Give `width`, `depth`, `height`, `radius` or `removed_faces` with a new value.",
            ));
        }
        let before = e.sculpt.evaluate();
        // the frame the layers were made on stays the reference of the heat map
        if e.sculpt.rest.is_none() {
            e.sculpt.rest = Some(e.sculpt.frame);
        }
        e.sculpt
            .set_frame(new)
            .map_err(|er| CommandError::new("invalid_input", er.to_string()))?;
        let new_rig = Rig::analytic(&e.sculpt).expect("an analytic frame has a rig");
        let (skin, frame) = (&new_rig.skin, &*new_rig.frame);
        let loose: Vec<usize> = e
            .sculpt
            .layers
            .iter_mut()
            .map(|l| l.update_loose(skin, frame))
            .collect();
        let after = e.sculpt.evaluate();
        // as sculpt.heat: the triangles on a face that is gone do not count
        let present: Vec<bool> = skin
            .anchors
            .iter()
            .map(|&a| skin.exists(frame, a))
            .collect();
        let heat = crate::layer::stretch_live(skin, &before, &after, Some(&present));
        let mut max_ratio: f64 = 1.0;
        let mut above = 0usize;
        let mut live = 0usize;
        for (k, &a) in skin.anchors.iter().enumerate() {
            if !skin.exists(frame, a) {
                continue;
            }
            live += 1;
            max_ratio = max_ratio.max(heat[k]);
            if heat[k] > threshold {
                above += 1;
            }
        }
        let mut out = summary(&e.name, &e.sculpt, &new_rig);
        out["stretch"] = json!({
            "max_ratio": max_ratio, "threshold": threshold,
            "anchors_above": above, "anchors": live,
        });
        out["loose"] = json!({
            "total": loose.iter().sum::<usize>(),
            "per_layer": e.sculpt.layers.iter().zip(&loose)
                .map(|(l, n)| json!({"layer": l.name, "loose": n})).collect::<Vec<Value>>(),
        });
        let _ = rig;
        Ok(Output::new(out))
    })
}

// ------------------------------------------------------------------ loose offsets

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LooseListInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Only this layer; all layers when left out.
    layer: Option<String>,
}

pub fn loose_list(s: &mut Session, i: LooseListInput) -> CommandResult {
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    store::look(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let mut total = 0;
        let mut layers = Vec::new();
        for k in layer_targets(&e.sculpt, i.layer.as_deref())? {
            let l = &e.sculpt.layers[k];
            let loose = l.loose_on(&rig.skin, &*rig.frame);
            total += loose.len();
            layers.push(json!({"layer": l.name, "count": loose.len(), "anchors": loose}));
        }
        Ok(Output::new(
            json!({"sculpt": e.name, "total": total, "layers": layers}),
        ))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReattachInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Only this layer; all layers when left out.
    layer: Option<String>,
    /// One loose anchor, as listed by sculpt.loose_list (needs `layer`). Every loose offset of
    /// the layers when left out.
    anchor: Option<[u32; 3]>,
}

pub fn loose_reattach(s: &mut Session, i: ReattachInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        if i.anchor.is_some() && i.layer.is_none() {
            return Err(CommandError::new(
                "invalid_input",
                "`anchor` needs `layer` to say which layer it is in.",
            ));
        }
        let (skin, frame) = (&rig.skin, &*rig.frame);
        let mut moved = 0;
        let mut target = None;
        for k in layer_targets(&e.sculpt, i.layer.as_deref())? {
            let l = &mut e.sculpt.layers[k];
            match i.anchor {
                Some(a) => {
                    if !l.is_loose(a) {
                        return Err(CommandError::new(
                            "not_loose",
                            format!("The offset at {a:?} of layer `{}` is not loose.", l.name),
                        )
                        .with_hint("List the loose anchors with sculpt.loose_list."));
                    }
                    target = l.reattach(a, skin, frame);
                    moved += usize::from(target.is_some());
                }
                None => moved += l.reattach_all(skin, frame),
            }
        }
        let still: usize = e
            .sculpt
            .layers
            .iter()
            .map(|l| l.loose_anchors().len())
            .sum();
        let mut out = summary(&e.name, &e.sculpt, rig);
        out["reattached"] = json!({"moved": moved, "target": target, "still_loose": still});
        Ok(Output::new(out))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LooseDeleteInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Only this layer; all layers when left out.
    layer: Option<String>,
}

pub fn loose_delete(s: &mut Session, i: LooseDeleteInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let mut deleted = 0;
        for k in layer_targets(&e.sculpt, i.layer.as_deref())? {
            deleted += e.sculpt.layers[k].delete_loose();
        }
        let mut out = summary(&e.name, &e.sculpt, rig);
        out["deleted"] = json!(deleted);
        Ok(Output::new(out))
    })
}

// ------------------------------------------------------------------ rebake, retarget

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegionInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Only this layer; all layers when left out.
    layer: Option<String>,
    /// The centre of a ball region as a place on the frame (see sculpt.stroke). Without a
    /// centre or point the region is the whole sculpt.
    centre: Option<[f64; 3]>,
    /// The centre of a ball region as a world point (moved to the nearest place on the frame).
    point: Option<[f64; 3]>,
    /// The radius of the ball in millimetres, on the frame as it is now (needs a centre or a
    /// point).
    radius: Option<f64>,
}

fn region_of(e: &Entry, rig: &Rig, i: &RegionInput) -> Result<Region, CommandError> {
    match (i.centre.is_some() || i.point.is_some(), i.radius) {
        (false, None) => Ok(Region::All),
        (true, Some(r)) => Ok(Region::Ball {
            centre: place(&e.sculpt, rig, i.centre, i.point)?,
            radius: positive("radius", r)?,
        }),
        _ => Err(CommandError::new(
            "invalid_input",
            "A ball region needs both a `centre` (or `point`) and a `radius`; leave both out for the whole sculpt.",
        )),
    }
}

/// The frame as it is now becomes the reference of the heat map (everything was re-baked or
/// replayed on it).
fn declare_rest(e: &mut Entry, rig: &Rig) {
    e.sculpt.rest = None;
    if let Some(b) = &mut e.sculpt.brep {
        b.make_mut().rest = rig.skin.bare(&*rig.frame);
    }
}

pub fn rebake(s: &mut Session, i: RegionInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let region = region_of(e, rig, &i)?;
        let mut baked = 0;
        for k in layer_targets(&e.sculpt, i.layer.as_deref())? {
            baked += e.sculpt.layers[k].rebake(&rig.skin, &*rig.frame, &region);
        }
        if region == Region::All && i.layer.is_none() {
            declare_rest(e, rig);
        }
        let mut out = summary(&e.name, &e.sculpt, rig);
        out["rebaked_anchors"] = json!(baked);
        Ok(Output::new(out))
    })
}

pub fn retarget(s: &mut Session, i: RegionInput) -> CommandResult {
    edit_rig(s, i.doc.as_deref(), i.sculpt.as_deref(), |e, rig| {
        let region = region_of(e, rig, &i)?;
        let mut with_offset = 0;
        for k in layer_targets(&e.sculpt, i.layer.as_deref())? {
            with_offset += e.sculpt.layers[k].retarget(&rig.skin, &*rig.frame, &region);
        }
        if region == Region::All && i.layer.is_none() {
            declare_rest(e, rig);
        }
        let mut out = summary(&e.name, &e.sculpt, rig);
        out["retargeted_anchors"] = json!(with_offset);
        Ok(Output::new(out))
    })
}

// ------------------------------------------------------------------ voxel remesh

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VoxelRemeshInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// Voxels along the longest side of the shape (4 to 192). Default: the cells of the skin now.
    resolution: Option<u32>,
}

/// A number for a new skin that no skin made before it in this run has (the caches are keyed
/// by it).
fn fresh_uid(old: u64) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let mut last = LAST.load(Ordering::Relaxed);
    loop {
        let next = now.max(last + 1).max(old + 1);
        match LAST.compare_exchange(last, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(seen) => last = seen,
        }
    }
}

/// Voxel remesh: a new, even skin over the volume the sculpt encloses now (the frame plus the
/// visible layers), made from a grid of voxels, so that parts that overlap or were pushed into
/// each other become one volume with no walls inside. The new skin is anchored to the body where
/// the old one was (each new point at the place of the old shape nearest to it), and every
/// layer is carried over by that place. Only for a sculpt on a body.
pub fn voxel_remesh(s: &mut Session, i: VoxelRemeshInput) -> CommandResult {
    let old = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    if !old.is_body() {
        return Err(
            CommandError::new("not_on_body", "Voxel remesh works on a sculpt on a body.")
                .with_hint("For a sculpt on a box, cylinder or sphere use sculpt.remesh."),
        );
    }
    let id = s.resolve(i.doc.as_deref())?;
    let (name, binding, layers, n_now) = {
        let (_, entry) = s.entry(Some(&id))?;
        let st = Store::read(&entry.doc)?;
        let e = &st.sculpts[st.find(i.sculpt.as_deref())?];
        let b = e.sculpt.brep.clone().ok_or_else(|| {
            CommandError::new("bad_sculpt_data", "The sculpt has no binding to its body.")
        })?;
        (e.name.clone(), b, e.sculpt.layers.clone(), e.sculpt.n)
    };
    let cells = i.resolution.unwrap_or(n_now.max(4));
    if !(4..=crate::remesh::voxel::MAX_CELLS).contains(&cells) {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "`resolution` must be from 4 to {}, not {cells}.",
                crate::remesh::voxel::MAX_CELLS
            ),
        ));
    }
    let shape = crate::layer::evaluate(&old.skin, &*old.frame, &layers);
    let surface = crate::remesh::voxel::voxel_surface(&shape, &old.skin.triangles, cells)
        .ok_or_else(|| {
            CommandError::new(
                "nothing_inside",
                format!("The sculpt `{name}` encloses no volume to remesh."),
            )
        })?;
    let carry = crate::remesh::VoxelCarry::new(&old.skin, &*old.frame, &layers, &surface.points)
        .ok_or_else(|| {
            CommandError::new(
                "nothing_inside",
                format!("The skin of the sculpt `{name}` has no place left on its body."),
            )
        })?;
    let new_binding = crate::rig::BrepBinding {
        body: binding.body.clone(),
        uid: fresh_uid(binding.uid),
        edge_mm: surface.voxel,
        faces: binding.faces.clone(),
        places: carry.params.iter().map(|p| vec![*p]).collect(),
        triangles: surface.triangles.clone(),
        rest: carry.params.iter().map(|&p| old.frame.at(p)).collect(),
    };
    let frame = (brep_hooks()?.frame)(s, &id, &name, &new_binding)?;
    let skin = std::rc::Rc::new(new_binding.skin(cells));
    let carried = carry.layers(&old.skin, &*old.frame, &layers, &skin, &*frame);
    let (was_points, was_triangles) = (old.skin.len(), old.skin.triangles.len());
    edit(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        e.sculpt.layers = carried;
        e.sculpt.frame = FrameSpec::Brep(BodyFrame {
            edge_mm: new_binding.edge_mm,
        });
        e.sculpt.brep = Some(new_binding.into());
        e.sculpt.n = cells;
        let rig = Rig { frame, skin };
        let mut out = summary(&e.name, &e.sculpt, &rig);
        out["voxel_mm"] = json!(surface.voxel);
        out["previous_points"] = json!(was_points);
        out["previous_triangles"] = json!(was_triangles);
        Ok(Output::new(out))
    })
}

// ------------------------------------------------------------------ remesh

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemeshInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The new number of cells along an edge (1 to 96). The layers are carried over by position;
    /// loose offsets are dropped.
    resolution: u32,
}

pub fn remesh(s: &mut Session, i: RemeshInput) -> CommandResult {
    let n = resolution(i.resolution)?;
    let old = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    // a skin on a body is made anew from the body
    let fresh = if old.is_body() {
        let id = s.resolve(i.doc.as_deref())?;
        let body = {
            let (_, entry) = s.entry(Some(&id))?;
            let st = Store::read(&entry.doc)?;
            let at = st.find(i.sculpt.as_deref())?;
            st.sculpts[at].sculpt.brep.as_ref().map(|b| b.body.clone())
        };
        let body = body.ok_or_else(|| {
            CommandError::new("bad_sculpt_data", "The sculpt has no binding to its body.")
        })?;
        let name = {
            let (_, entry) = s.entry(Some(&id))?;
            let st = Store::read(&entry.doc)?;
            st.sculpts[st.find(i.sculpt.as_deref())?].name.clone()
        };
        Some((brep_hooks()?.rebind)(s, &id, &body, n).map_err(|er| {
            er.with_hint(format!(
                "The body of sculpt `{name}` could not be skinned again."
            ))
        })?)
    } else {
        None
    };
    edit(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let was = e.sculpt.n;
        if fresh.is_some() {
            for l in &mut e.sculpt.layers {
                l.update_loose(&old.skin, &*old.frame);
            }
        }
        let rig = match fresh {
            None => {
                e.sculpt
                    .remesh(n)
                    .map_err(|er| CommandError::new("invalid_input", er.to_string()))?;
                Rig::analytic(&e.sculpt).expect("an analytic frame has a rig")
            }
            Some((binding, frame)) => {
                let skin = std::rc::Rc::new(binding.skin(n));
                e.sculpt.layers = crate::remesh::remesh_between(
                    &old.skin,
                    &*old.frame,
                    &e.sculpt.layers,
                    &skin,
                    &*frame,
                );
                e.sculpt.frame = FrameSpec::Brep(BodyFrame {
                    edge_mm: binding.edge_mm,
                });
                e.sculpt.brep = Some(binding.into());
                e.sculpt.n = n;
                Rig { frame, skin }
            }
        };
        let mut out = summary(&e.name, &e.sculpt, &rig);
        out["previous_resolution"] = json!(was);
        Ok(Output::new(out))
    })
}

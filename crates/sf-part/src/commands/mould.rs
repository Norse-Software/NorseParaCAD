//! `feature.add_mould_split`: the core and cavity of a mould for a body, and `mould.report`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::FeatureFields;
use super::model::{FaceFilter, Pick};
use super::state::{feature_error, feature_id, feature_name, feature_type, features, rebuilt};
use super::types::Expr;

/// A mould split: a block `margin` bigger than the body on every side is cut by the parting plane
/// (`plane` XY, XZ, YZ or a work plane, moved `offset` along its normal) into the cavity half (on
/// the side the plane's normal points to, pulled along it) and the core half (pulled against it),
/// each with the body's impression cut out. `shrink` (0.005 is half a percent) makes the impression
/// larger by the factor the plastic shrinks. A sprue (`sprue_diameter`, at `sprue_at`, by default
/// above the middle of the body) is cut from the cavity half down to the parting plane. The body is
/// kept unless `keep_part` is false. The faces of the body are checked for draft against their pull:
/// draft = 90 degrees - angle(outward normal, pull); less than `min_draft` is low draft, below zero
/// an undercut (see mould.report).
///
/// Instead of the plane the mould can be parted at a surface (`parting` surface: the faces of the
/// surface body `surface_body`, or the face `parting_face`, grown past its edges) or at a stepped
/// or curved line (`parting` sketch: the open chain of `parting_sketch`, drawn in a plane that holds
/// the pull, carried straight on past its ends and across the block); the pull is still the
/// normal of `plane`, and the surface must cover the block and be crossed once by every line
/// along the pull. A runner (`runner_sketch`, a path drawn on the parting face from the sprue to
/// the gate) is cut from both halves: round (`runner_size` across, centred on the path) or
/// trapezoid (`runner_size` wide at the path, `runner_depth` deep, walls leaning `runner_angle`
/// degrees from the pull, in the `runner_side` half).
///
/// The runner can branch: each sketch of `runner_branches` is a path that starts on the main runner
/// (or on an earlier branch) and gets its own channel of width `branch_size` (the main width when
/// left out). A gate (`gate_style` edge, pin or submarine, with `gate_width`, `gate_depth`,
/// `gate_length`, `gate_angle`, `gate_side`) is cut at the end of each branch, or at the end of the
/// runner when there are no branches; a `gate_length` of 0 (the default) runs it to the part.
/// Cooling channels (`cooling_diameter` above 0) are drilled straight through the block along
/// `cooling_axis`, `cooling_count` in each half of `cooling_sides`, their walls `cooling_offset`
/// from the cavity; `cooling_link` joins them in a serpentine. A channel that would come within
/// one diameter of the sprue, the runner or a gate is moved sideways clear of it (or refused with
/// how far it would have to move).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MouldSplitFields {
    /// The parting plane: XY, XZ, YZ or the name of a work plane.
    #[serde(default = "xy")]
    pub plane: String,
    /// How far the parting plane is moved along its normal, in millimetres.
    #[serde(default = "zero")]
    pub offset: Expr,
    /// The body to make the mould for. The first body when left out.
    #[serde(default)]
    pub body_name: String,
    /// How much bigger than the body the mould block is on every side.
    #[serde(default = "ten")]
    pub margin: Expr,
    /// The shrink of the plastic as a fraction (0.005 is half a percent): the impression is made
    /// this much larger, about the middle of the body.
    #[serde(default = "zero")]
    pub shrink: Expr,
    /// The least draft, in degrees, a face needs for the draft check.
    #[serde(default = "one")]
    pub min_draft: Expr,
    /// The diameter of a sprue cut from the cavity half; 0 makes none.
    #[serde(default = "zero")]
    pub sprue_diameter: Expr,
    /// Where the sprue stands, as [x, y, z] (moved onto the parting plane). Above the middle of the
    /// body when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprue_at: Option<[Expr; 3]>,
    /// Keep the body beside the two halves.
    #[serde(default = "yes")]
    pub keep_part: bool,
    /// What the mould is parted at: the plane (default), a surface, or a line drawn in a sketch.
    #[serde(default)]
    pub parting: PartingKind,
    /// For `parting` surface: the surface body whose faces part the mould.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub surface_body: String,
    /// For `parting` surface: one face of the model that parts the mould (grown past its edges).
    #[serde(default, skip_serializing)]
    pub parting_face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub parting_face_ref: Option<Value>,
    /// For `parting` sketch: the sketch with the parting line, an open chain of lines and arcs in
    /// a plane that holds the pull direction.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parting_sketch: i64,
    /// Cut a runner (the window's tick box). A `runner_sketch` alone is enough; with this set, the
    /// sketch must be given.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runner: bool,
    /// The sketch with the runner's path (from the sprue to the gate); 0 makes no runner.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub runner_sketch: i64,
    /// The runner's section.
    #[serde(default)]
    pub runner_shape: RunnerShape,
    /// The runner's diameter (round) or its width at the path (trapezoid), in millimetres.
    #[serde(default = "six")]
    pub runner_size: Expr,
    /// Trapezoid runner: its depth, in millimetres.
    #[serde(default = "four")]
    pub runner_depth: Expr,
    /// Trapezoid runner: how far its walls lean in from the pull, in degrees.
    #[serde(default = "ten")]
    pub runner_angle: Expr,
    /// Trapezoid runner: the half it is cut in.
    #[serde(default)]
    pub runner_side: RunnerSide,
    /// Branches of the runner: sketches with a path each, starting on the main runner (or on an
    /// earlier branch) and ending at a gate. The main runner then splits into them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runner_branches: Vec<i64>,
    /// The width of the branches (diameter or width at the path); the main runner's size when
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_size: Option<Expr>,
    /// The kind of gate cut at the end of each branch (or of the runner when it has none): edge (a
    /// flat slot), pin (a round hole along the pull) or submarine (a leaning round tunnel).
    #[serde(default, skip_serializing_if = "is_default")]
    pub gate_style: GateStyle,
    /// Gate width across, or diameter for pin and submarine gates, in millimetres.
    #[serde(default = "two", skip_serializing_if = "is_two")]
    pub gate_width: Expr,
    /// Edge gate: its thickness, in millimetres.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub gate_depth: Expr,
    /// The gate's length from the end of the runner, in millimetres (the axis length of a pin or
    /// submarine gate). 0 (the default) or empty runs each gate from the end of its runner along
    /// its axis until the whole end of the gate has reached the part, so it just breaks through
    /// into the cavity; mould.report gives the length used. A number above 0 is used as given.
    #[serde(default = "zero", skip_serializing_if = "is_auto_length")]
    pub gate_length: Expr,
    /// Submarine gate: how far it leans from the parting face, in degrees (0 to 90, exclusive).
    #[serde(default = "thirty", skip_serializing_if = "is_thirty")]
    pub gate_angle: Expr,
    /// The half the gate is cut on from the parting face.
    #[serde(default, skip_serializing_if = "is_default")]
    pub gate_side: GateSide,
    /// Cooling channels: the diameter of the drilled channels; 0 makes none.
    #[serde(default = "zero", skip_serializing_if = "is_zero_expr")]
    pub cooling_diameter: Expr,
    /// Cooling channels in each half, spread over the width of the part.
    #[serde(default = "two", skip_serializing_if = "is_two")]
    pub cooling_count: Expr,
    /// How far the wall of a cooling channel is from the cavity (the highest and lowest point of
    /// the impression along the pull), in millimetres.
    #[serde(default = "eight", skip_serializing_if = "is_eight")]
    pub cooling_offset: Expr,
    /// The world axis the channels are drilled along; one of the two across the pull.
    #[serde(default, skip_serializing_if = "is_default")]
    pub cooling_axis: CoolingAxis,
    /// Which halves get cooling channels.
    #[serde(default, skip_serializing_if = "is_default")]
    pub cooling_sides: CoolingSides,
    /// Join the channels of each half in a serpentine with cross drills.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cooling_link: bool,
}

/// The kind of gate where a runner meets the cavity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum GateStyle {
    /// No gate.
    #[default]
    None,
    /// A flat slot along the parting face.
    Edge,
    /// A round hole along the pull.
    Pin,
    /// A round tunnel leaning from the parting face.
    Submarine,
}

/// The half a gate is cut on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum GateSide {
    #[default]
    Cavity,
    Core,
}

/// The axis cooling channels are drilled along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoolingAxis {
    /// The first world axis across the pull (X for a pull along Z).
    #[default]
    Auto,
    X,
    Y,
    Z,
}

/// The halves that get cooling channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoolingSides {
    #[default]
    Both,
    Cavity,
    Core,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
fn two() -> Expr {
    Expr::of("2")
}
fn thirty() -> Expr {
    Expr::of("30")
}
fn eight() -> Expr {
    Expr::of("8")
}
fn is_two(v: &Expr) -> bool {
    v.0 == "2"
}
fn is_one(v: &Expr) -> bool {
    v.0 == "1"
}
/// A gate length of 0, empty or `auto`: found to the part.
fn is_auto_length(v: &Expr) -> bool {
    let t = v.0.trim();
    t.is_empty() || t.eq_ignore_ascii_case("auto") || t.parse::<f64>().is_ok_and(|x| x == 0.0)
}
fn is_thirty(v: &Expr) -> bool {
    v.0 == "30"
}
fn is_eight(v: &Expr) -> bool {
    v.0 == "8"
}
fn is_zero_expr(v: &Expr) -> bool {
    v.0 == "0"
}

/// What a mould is parted at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum PartingKind {
    /// The plane `plane`, moved by `offset`.
    #[default]
    Plane,
    /// A surface body or a face.
    Surface,
    /// A stepped or curved line drawn in a sketch.
    Sketch,
}

/// The section of a runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum RunnerShape {
    /// A full round channel centred on the path.
    #[default]
    Round,
    /// A trapezoid, wide at the path, cut into one half.
    Trapezoid,
}

/// The half of a mould a trapezoid runner is cut in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum RunnerSide {
    #[default]
    Core,
    Cavity,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}
fn six() -> Expr {
    Expr::of("6")
}
fn four() -> Expr {
    Expr::of("4")
}

fn xy() -> String {
    "XY".to_owned()
}
fn zero() -> Expr {
    Expr::of("0")
}
fn one() -> Expr {
    Expr::of("1")
}
fn ten() -> Expr {
    Expr::of("10")
}
fn yes() -> bool {
    true
}

impl FeatureFields for MouldSplitFields {
    const TYPE: &'static str = "mould_split";
    const NAME: &'static str = "Mould";

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.parting_face
            .as_ref()
            .map(|p| vec![("parting_face_ref", p)])
            .unwrap_or_default()
    }

    fn check(&self) -> Result<(), CommandError> {
        match self.parting {
            PartingKind::Surface if self.surface_body.is_empty() && self.parting_face.is_none() => {
                return Err(CommandError::new(
                    "invalid_input",
                    "A mould parted at a surface needs the surface: `surface_body` or `parting_face`.",
                )
                .with_hint("Make a surface body (Surface tab) or pick a face of the model."));
            }
            PartingKind::Sketch if self.parting_sketch == 0 => {
                return Err(CommandError::new(
                    "invalid_input",
                    "A mould parted at a sketched line needs the sketch: `parting_sketch`.",
                )
                .with_hint(
                    "Draw an open line across the part in a plane that holds the pull direction.",
                ));
            }
            _ => {}
        }
        if self.runner && self.runner_sketch == 0 {
            return Err(CommandError::new(
                "invalid_input",
                "A runner needs the sketch with its path: `runner_sketch`.",
            )
            .with_hint(
                "Draw the path on the parting face, from the sprue to the gate at the part.",
            ));
        }
        if self.gate_style != GateStyle::None && self.runner_sketch == 0 {
            return Err(CommandError::new(
                "invalid_input",
                "Gates sit at the end of a runner: pick the runner path with `runner_sketch`.",
            )
            .with_hint("Draw the runner (and its branches) first, then choose the gate style."));
        }
        if !self.runner_branches.is_empty() && self.runner_sketch == 0 {
            return Err(CommandError::new(
                "invalid_input",
                "Branches leave the main runner: pick the main runner path with `runner_sketch`.",
            )
            .with_hint("The first branch must start on the main runner."));
        }
        if let Ok(n) = self.cooling_count.0.trim().parse::<f64>()
            && !(1.0..=24.0).contains(&n)
        {
            return Err(CommandError::new(
                "invalid_input",
                "The number of cooling channels per half is 1 to 24 (`cooling_count`).",
            ));
        }
        if self.plane.trim().is_empty() {
            return Err(CommandError::new(
                "invalid_input",
                "Say which plane the mould is parted at, with `plane`.",
            )
            .with_hint("Use XY, XZ, YZ or the name of a work plane."));
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

/// The mould splits of the part: volumes of the block, the part and the two halves, and the draft
/// check of the faces of the part against the pull of their half.
fn report(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let mut out = Vec::new();
    for f in features(&entry.doc.model) {
        if feature_type(f) != "mould_split"
            || f.get("suppressed").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let fid = feature_id(f);
        let mut v = json!({"feature": fid, "name": feature_name(f)});
        match r.reports.iter().find(|(i, _)| *i == fid) {
            Some((_, rep)) => {
                if let (Some(dst), Some(src)) = (v.as_object_mut(), rep.as_object()) {
                    dst.extend(src.clone());
                }
            }
            None => {
                v["error"] = json!(
                    feature_error(&r, fid)
                        .unwrap_or_else(|| "This mould has not been built.".to_owned())
                );
            }
        }
        out.push(v);
    }
    Ok(Output::new(json!({"doc": id, "moulds": out})))
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<MouldSplitFields>(
        r,
        "feature.add_mould_split",
        "Make the core and cavity of a mould for a body: a block `margin` bigger than the body on every side is cut by the parting plane, or by a parting surface (`parting` surface with `surface_body` or `parting_face`; `parting` sketch with `parting_sketch`, an open stepped or curved line drawn in a plane that holds the pull), the pull being the normal of `plane` (`plane` XY, XZ, YZ or a work plane, moved `offset` along its normal) into the cavity half (the side the plane's normal points to, pulled along it) and the core half (pulled against it), each with the body's impression cut out as two bodies called `<name> Cavity` and `<name> Core`. `shrink` (0.005 is half a percent) enlarges the impression. `sprue_diameter` cuts a sprue at `sprue_at` (above the middle of the body by default) from the cavity half down to the plane. `keep_part` (default true) keeps the body. `min_draft` sets the draft check: see mould.report for faces with low draft or undercuts. `runner_sketch` cuts a runner along that sketch's path (drawn on the parting face from the sprue to the gate) from both halves: `runner_shape` round (`runner_size` across) or trapezoid (`runner_size` wide, `runner_depth` deep, walls `runner_angle` degrees from the pull, in `runner_side` core or cavity); `runner_branches` (sketches whose paths start on the runner) split it into branches of `branch_size`; `gate_style` edge, pin or submarine cuts a gate at the end of each branch (or of the runner) with `gate_width`, `gate_depth` (edge), `gate_length` (0, the default, runs each gate from the end of its runner to the part so it just breaks into the cavity; a number above 0 is used as given), `gate_angle` (submarine) and `gate_side`; `cooling_diameter` above 0 drills `cooling_count` straight cooling channels in each half (`cooling_sides`) along `cooling_axis`, their walls `cooling_offset` from the cavity, joined in a serpentine by `cooling_link`; a channel that would come within one channel diameter of the sprue, the runner or a gate is moved sideways clear of it (mould.report lists it under `cooling.moved`), or refused with how far it would have to move. Example: {\"plane\": \"XY\", \"offset\": 10, \"margin\": 15, \"shrink\": 0.005, \"sprue_diameter\": 6, \"runner_sketch\": 4}",
    );
    r.add(
        "mould",
        "mould.report",
        CommandKind::Read,
        "Report on the mould splits of the part: the volumes of the block, the part, the impression and the two halves, the draft check of the part's faces against their pull (draft = 90 degrees - angle between the outward normal and the pull; less than the minimum is low draft, below zero an undercut) with the faces that have a problem, their side (cavity, core or crossing the parting plane or surface), draft angle and area, what the mould is parted at, and the runner (section area, path length, branches, nominal volume and the volume cut from each half), the gates (style, count, the length each was cut with and whether it was found to the part, nominal and cut volume, whether each reaches the part) and the cooling channels (nominal and cut volume, where each channel is, which were moved clear of the sprue, the runner or a gate, how far each is from the cavity and whether it reaches the part, the wall-thickness rule and warnings where a channel comes closer to the cavity than one channel diameter).",
        report,
    );
}

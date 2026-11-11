//! Colour regions (F16.7, F16.10g) and the zero-gap interface option (F16.10h): the data kept in
//! the print recipe. Pure data and checks; the geometry that cuts a body along them is in
//! [`crate::split`].
//!
//! A **region** says that a part of one body is printed in another filament slot. The slicer is
//! given that part as a separate object (not as paint on triangles), so the body is split into
//! solids: the region's own solid and what is left of the body. Three ways to say which part:
//!
//! * [`Mode::Body`]: the whole body (what `print.set_colour` does for a body, as a region);
//! * [`Mode::Faces`]: the skin under chosen faces of the body, `depth` mm thick. The faces are
//!   kept as sf-naming references (they look for the face again when the part changes), plus an
//!   optional angle: faces next to them whose direction differs by at most that many degrees are
//!   taken too;
//! * [`Mode::Height`]: a band `from` to `to` mm above the plate, measured on the body as it
//!   stands (turned and dropped), so it follows the body's turn on the plate;
//! * [`Mode::Brush`]: the skin `depth` mm thick under a patch painted with a round brush. The
//!   strokes are kept as parameters (surface points and a radius, in the body's own modelled
//!   coordinates, so a turn or a move on the plate keeps them); [`crate::brush`] works out the
//!   patch again whenever the part changes.
//!
//! Regions are tried in the order they were made and a later one takes from the earlier ones.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::MAX_SLOTS;

/// How deep the skin under a face is by default, mm (about three perimeters of a 0.4 mm nozzle).
pub const DEFAULT_DEPTH: f64 = 1.2;

/// The default number of contact layers that get their own filament in an interface.
pub const DEFAULT_INTERFACE_LAYERS: u32 = 2;

/// The default layer height the interface layers are counted in, mm.
pub const DEFAULT_LAYER_HEIGHT: f64 = 0.2;

/// The most regions a recipe holds.
pub const MAX_REGIONS: usize = 200;

/// Which part of the body a region covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Mode {
    /// The whole body.
    Body,
    /// The skin under faces of the body.
    Faces {
        /// sf-naming references (`ShapeRef::to_json`) to faces of the body.
        faces: Vec<Value>,
        /// Take faces next to these too when their direction differs by at most this many
        /// degrees (compared at the middle of each face); `None`: only the faces given.
        #[serde(default)]
        angle_deg: Option<f64>,
        /// How thick the skin is, mm.
        #[serde(default = "default_depth")]
        depth: f64,
    },
    /// A band of heights above the plate, mm.
    Height { from: f64, to: f64 },
    /// The skin under a patch painted with a round brush, `depth` mm thick.
    Brush {
        /// The strokes, in the order they were made (an erasing stroke takes from what the
        /// strokes before it painted).
        strokes: Vec<Stroke>,
        /// How thick the skin is, mm.
        #[serde(default = "default_depth")]
        depth: f64,
    },
}

/// The most strokes a brush region holds, and the most points in one.
pub const MAX_STROKES: usize = 400;
pub const MAX_STROKE_POINTS: usize = 2000;
/// The brush radius limits, mm.
pub const MAX_BRUSH_RADIUS: f64 = 200.0;

/// One drag of the brush: points on the surface of the body, joined by straight steps, and the
/// radius of the brush. The points are in the body's own coordinates as modelled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Stroke {
    /// The brush radius, mm.
    pub radius: f64,
    /// Points on the surface of the body (x, y, z), at least one. One point is a round dab.
    pub points: Vec<[f64; 3]>,
    /// An erasing stroke: it takes its patch away from what the strokes before it painted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub erase: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn default_depth() -> f64 {
    DEFAULT_DEPTH
}

impl Mode {
    pub fn word(&self) -> &'static str {
        match self {
            Mode::Body => "body",
            Mode::Faces { .. } => "faces",
            Mode::Height { .. } => "height",
            Mode::Brush { .. } => "brush",
        }
    }
}

/// One colour region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// A number that identifies the region (the highest one plus one when it is made).
    pub id: u32,
    /// The body of the part it cuts.
    pub body: String,
    pub name: String,
    /// The filament slot, from 1.
    pub slot: u32,
    #[serde(flatten)]
    pub mode: Mode,
}

/// What an interface is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// The body itself (its role must be `support`): its top layers.
    #[default]
    Body,
    /// The supports the support engine makes under the body (`print.support_*`): the top layers
    /// of every piece that holds the model up (tines, tips), and they meet the model.
    Supports,
    /// The raft under the body (`print.raft`): its top layers under the model, and it meets
    /// the model.
    Raft,
}

impl Target {
    pub fn as_str(self) -> &'static str {
        match self {
            Target::Body => "body",
            Target::Supports => "supports",
            Target::Raft => "raft",
        }
    }

    fn is_body(&self) -> bool {
        *self == Target::Body
    }
}

/// The zero-gap interface of a support body: its top contact layers get their own filament.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Interface {
    /// The support body, or the body whose supports or raft it is on.
    pub body: String,
    /// What it is on: the body itself (the default), its supports or its raft.
    #[serde(default, skip_serializing_if = "Target::is_body")]
    pub target: Target,
    pub enabled: bool,
    /// The filament slot of the contact layers.
    pub slot: u32,
    /// How many layers (from the top of the body) it covers.
    #[serde(default = "default_layers")]
    pub layers: u32,
    /// The layer height they are counted in, mm.
    #[serde(default = "default_layer_height")]
    pub layer_height: f64,
    /// The clearance between the contact layers and the model, mm. 0.0 is zero gap (the layers
    /// meet the model); the support generator reads this when it builds the body.
    #[serde(default)]
    pub gap_mm: f64,
}

fn default_layers() -> u32 {
    DEFAULT_INTERFACE_LAYERS
}
fn default_layer_height() -> f64 {
    DEFAULT_LAYER_HEIGHT
}

impl Interface {
    /// A new, switched-off option for `body` (whose own filament slot is `own_slot`): two
    /// layers of 0.2 mm, zero gap, in the first slot that is not the body's.
    pub fn new(body: &str, target: Target, own_slot: u32) -> Interface {
        Interface {
            body: body.to_owned(),
            target,
            enabled: false,
            slot: if own_slot == 1 { 2 } else { 1 },
            layers: DEFAULT_INTERFACE_LAYERS,
            layer_height: DEFAULT_LAYER_HEIGHT,
            gap_mm: 0.0,
        }
    }

    /// How thick the band of contact layers is, mm.
    pub fn thickness(&self) -> f64 {
        f64::from(self.layers) * self.layer_height
    }
}

/// What is wrong with the regions and interfaces, if anything.
pub fn validate(regions: &[Region], interfaces: &[Interface]) -> Result<(), String> {
    if regions.len() > MAX_REGIONS {
        return Err(format!("more than {MAX_REGIONS} colour regions"));
    }
    for (i, r) in regions.iter().enumerate() {
        if regions[..i].iter().any(|o| o.id == r.id) {
            return Err(format!("the colour region number {} is listed twice", r.id));
        }
        if r.body.trim().is_empty() {
            return Err(format!("the colour region {} names no body", r.id));
        }
        if r.slot == 0 || r.slot > MAX_SLOTS {
            return Err(format!(
                "the colour region {} has slot {}: slots are 1 to {MAX_SLOTS}",
                r.id, r.slot
            ));
        }
        match &r.mode {
            Mode::Body => {}
            Mode::Faces {
                faces,
                angle_deg,
                depth,
            } => {
                if faces.is_empty() {
                    return Err(format!("the colour region {} has no faces", r.id));
                }
                if !(depth.is_finite() && *depth > 0.0) {
                    return Err(format!(
                        "the colour region {} has depth {depth}: it must be above 0 mm",
                        r.id
                    ));
                }
                if let Some(a) = angle_deg
                    && !(0.0..=180.0).contains(a)
                {
                    return Err(format!(
                        "the colour region {} has angle {a}: 0 to 180 degrees",
                        r.id
                    ));
                }
            }
            Mode::Brush { strokes, depth } => {
                if strokes.is_empty() {
                    return Err(format!("the colour region {} has no strokes", r.id));
                }
                if strokes.len() > MAX_STROKES {
                    return Err(format!(
                        "the colour region {} has more than {MAX_STROKES} strokes",
                        r.id
                    ));
                }
                if !(depth.is_finite() && *depth > 0.0) {
                    return Err(format!(
                        "the colour region {} has depth {depth}: it must be above 0 mm",
                        r.id
                    ));
                }
                for st in strokes {
                    check_stroke(st).map_err(|m| format!("the colour region {}: {m}", r.id))?;
                }
            }
            Mode::Height { from, to } => {
                if !(from.is_finite() && to.is_finite() && from < to) {
                    return Err(format!(
                        "the colour region {} has the heights {from} to {to}: `from` must be below `to`",
                        r.id
                    ));
                }
            }
        }
    }
    for (i, f) in interfaces.iter().enumerate() {
        if interfaces[..i]
            .iter()
            .any(|o| o.body == f.body && o.target == f.target)
        {
            return Err(format!(
                "the body `{}` has two interface options on its {}",
                f.body,
                f.target.as_str()
            ));
        }
        if f.slot == 0 || f.slot > MAX_SLOTS {
            return Err(format!(
                "the interface of `{}` has slot {}: slots are 1 to {MAX_SLOTS}",
                f.body, f.slot
            ));
        }
        if f.layers == 0 || f.layers > 50 {
            return Err(format!(
                "the interface of `{}` has {} layers: 1 to 50",
                f.body, f.layers
            ));
        }
        if !(f.layer_height.is_finite() && f.layer_height > 0.0 && f.layer_height <= 5.0) {
            return Err(format!(
                "the interface of `{}` has layer height {}: above 0 and at most 5 mm",
                f.body, f.layer_height
            ));
        }
        if !(f.gap_mm.is_finite() && (0.0..=5.0).contains(&f.gap_mm)) {
            return Err(format!(
                "the interface of `{}` has gap {}: 0 to 5 mm",
                f.body, f.gap_mm
            ));
        }
    }
    Ok(())
}

/// What is wrong with one stroke, if anything.
pub fn check_stroke(st: &Stroke) -> Result<(), String> {
    if !(st.radius.is_finite() && st.radius > 0.0 && st.radius <= MAX_BRUSH_RADIUS) {
        return Err(format!(
            "the brush radius {} is not allowed: above 0 and at most {MAX_BRUSH_RADIUS} mm",
            st.radius
        ));
    }
    if st.points.is_empty() {
        return Err("a stroke needs at least one point".to_owned());
    }
    if st.points.len() > MAX_STROKE_POINTS {
        return Err(format!(
            "a stroke has {} points: at most {MAX_STROKE_POINTS}",
            st.points.len()
        ));
    }
    if st.points.iter().any(|p| p.iter().any(|x| !x.is_finite())) {
        return Err("a stroke point is not a number".to_owned());
    }
    Ok(())
}

/// The enabled interface of a body on `target`, if any.
pub fn interface_on<'a>(
    interfaces: &'a [Interface],
    body: &str,
    target: Target,
) -> Option<&'a Interface> {
    interfaces
        .iter()
        .find(|i| i.enabled && i.body == body && i.target == target)
}

/// The next free region number.
pub fn next_id(regions: &[Region]) -> u32 {
    regions.iter().map(|r| r.id).max().unwrap_or(0) + 1
}

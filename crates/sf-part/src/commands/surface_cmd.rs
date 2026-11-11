//! `feature.add_surface`: surface modelling (F13.6), one feature type with a `kind`; what each
//! does is in `features/surface.rs`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::{FeatureFields, Picks};
use super::model::{EdgeFilter, FaceFilter, Pick};
use super::types::Expr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceKind {
    /// A new surface filling a closed loop of `edges`.
    #[default]
    Patch,
    /// A new surface: copies of `faces` of a body.
    Copy,
    /// The surface `body` grown `length` past its edges.
    Extend,
    /// The surface `body` cut by the body `tool`, keeping what is `outside` (or `inside`) it.
    Trim,
    /// The surfaces `bodies` sewn along their shared edges; a solid when they close (`solid`).
    Stitch,
    /// The surface `body` made a solid `thickness` thick.
    Thicken,
    /// A new surface: the rim of the profile sketch `sketch_id` dragged along the path `path_id`.
    Sweep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    #[default]
    Outside,
    Inside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceSide {
    /// Along the surface's normal.
    #[default]
    Outward,
    /// Against it.
    Inward,
}

fn d_five() -> Expr {
    Expr::of("5")
}
fn d_two() -> Expr {
    Expr::of("2")
}
fn d_tol() -> Expr {
    Expr::of("0.01")
}
fn yes() -> bool {
    true
}

/// A surface feature: bodies that are surfaces, made, changed, stitched into a solid or
/// thickened. Body names are those of part.measure.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceFields {
    #[serde(default)]
    pub kind: SurfaceKind,
    /// Patch: the edges of a closed loop, picked as in feature.add_fillet.
    #[serde(default, skip_serializing)]
    pub edges: Vec<Pick<EdgeFilter>>,
    /// Copy: the faces to copy, picked as in feature.add_thicken.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    /// Extend, trim, thicken: the surface body.
    #[serde(default)]
    pub body: String,
    /// Stitch: the surface bodies (one body of loose faces will do).
    #[serde(default)]
    pub bodies: Vec<String>,
    /// Trim: the body that cuts it (a solid or another surface).
    #[serde(default)]
    pub tool: String,
    /// Trim: what is kept.
    #[serde(default)]
    pub keep: Keep,
    /// Extend: how far past the edges (mm).
    #[serde(default = "d_five")]
    pub length: Expr,
    /// Thicken: how thick (mm).
    #[serde(default = "d_two")]
    pub thickness: Expr,
    /// Thicken: which side.
    #[serde(default)]
    pub direction: SurfaceSide,
    /// Stitch: make a solid of it (refused, saying how many edges are open, when it does not close).
    #[serde(default = "yes")]
    pub solid: bool,
    /// Stitch: how far apart edges may be and still be sewn (mm).
    #[serde(default = "d_tol")]
    pub tolerance: Expr,
    /// Sweep: the sketch whose profile's rim is dragged.
    #[serde(default)]
    pub sketch_id: i64,
    /// Sweep: the sketch with the path.
    #[serde(default)]
    pub path_id: i64,
    /// Patch, copy, sweep: the name of the new surface body.
    #[serde(default)]
    pub body_name: String,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}

impl FeatureFields for SurfaceFields {
    const TYPE: &'static str = "surface";
    const NAME: &'static str = "Surface";

    fn base_name(&self) -> String {
        match self.kind {
            SurfaceKind::Patch => "Patch",
            SurfaceKind::Copy => "Copy Surface",
            SurfaceKind::Extend => "Extend",
            SurfaceKind::Trim => "Trim",
            SurfaceKind::Stitch => "Stitch",
            SurfaceKind::Thicken => "Thicken Surface",
            SurfaceKind::Sweep => "Surface Sweep",
        }
        .to_owned()
    }

    fn picks(&self) -> Option<Picks<'_>> {
        match self.kind {
            SurfaceKind::Patch => Some(Picks::Edges {
                picks: &self.edges,
                all: false,
            }),
            SurfaceKind::Copy => Some(Picks::Faces(&self.faces)),
            _ => None,
        }
    }

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        match self.kind {
            SurfaceKind::Patch if self.edges.is_empty() => Err(bad(
                "A patch needs `edges`: the edges of a closed loop around the hole.",
            )
            .with_hint("Pick them as for a fillet, by index, near or where (see model.edges).")),
            SurfaceKind::Copy if self.faces.is_empty() => {
                Err(bad("Copy needs `faces`: the faces to copy as a surface."))
            }
            SurfaceKind::Extend | SurfaceKind::Trim | SurfaceKind::Thicken
                if self.body.is_empty() =>
            {
                Err(bad("Say which surface body with `body`.")
                    .with_hint("The names of the bodies are in the answer of part.measure."))
            }
            SurfaceKind::Trim if self.tool.is_empty() => {
                Err(bad("Trim needs `tool`: the body that cuts the surface."))
            }
            SurfaceKind::Stitch if self.bodies.is_empty() => {
                Err(bad("Stitch needs `bodies`: the surfaces to sew together."))
            }
            SurfaceKind::Sweep if self.sketch_id == 0 || self.path_id == 0 => Err(bad(
                "A surface sweep needs `sketch_id` (the profile) and `path_id` (the path).",
            )),
            _ => Ok(()),
        }
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<SurfaceFields>(
        r,
        "feature.add_surface",
        "Surface modelling: bodies that are surfaces, not solids. `kind` patch fills a closed loop of `edges` with a new surface; copy makes a surface of copies of `faces`; extend grows the surface `body` by `length` past its edges; trim cuts the surface `body` with the body `tool`, keeping `outside` or `inside`; stitch sews the surfaces `bodies` along shared edges and, with `solid` (the default), makes a solid when they close, or says how many edges are left open; thicken makes the surface `body` a solid `thickness` thick; sweep drags the rim of the profile sketch `sketch_id` along the path sketch `path_id` (a lofted surface is feature.add_loft with closed: false). Example: {\"kind\": \"stitch\", \"bodies\": [\"Copy Surface1\"], \"solid\": true}",
    );
}

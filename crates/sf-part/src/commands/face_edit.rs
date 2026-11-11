//! `feature.add_face_edit`: delete, move, replace or split faces of a body.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::{FeatureFields, Picks};
use super::model::{EdgeFilter, FaceFilter, Pick};
use super::types::Expr;

/// Which face function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum FaceFunction {
    /// Take the faces away and close the gap by growing the faces around them.
    #[default]
    Delete,
    /// Move faces along their normal by `distance`; the faces around them are extended or trimmed
    /// to meet them, and a round face gets a new radius.
    Move,
    /// Put flat faces onto another face (`target_face`): flat, round or free-form.
    Replace,
    /// Cut a face (flat or curved) in two or more along the curves of a sketch or along a plane.
    Split,
    /// Turn a flat face by `angle` degrees about a straight edge in its plane (`axis_edge`).
    Rotate,
}

/// What splits the face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum SplitBy {
    /// The longest chain of curves of the sketch `sketch_id`, carried onto the face along the sketch's normal.
    #[default]
    Sketch,
    /// Where the plane `plane` (moved `offset` along its normal) cuts the face.
    Plane,
}

/// A face function on the faces of a body: `kind` delete (heal the gap), move (by a `distance`
/// along the outward normal; sloping neighbours run on, a round face gets a new radius), rotate (a
/// flat face turned `angle` degrees about a straight edge in its plane), replace (flat faces onto
/// the surface of `target_face`, flat, round or free-form) or split (faces, flat or curved, along
/// a sketch or a plane; the solid stays the same, the face becomes several). Delete needs the
/// neighbouring faces to be able to close the gap.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceEditFields {
    #[serde(default)]
    pub kind: FaceFunction,
    /// The faces to work on: by number (`{"index": 3}`), by a point near the face
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.faces), all as
    /// the part is just before this feature. They are found again after a rebuild.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    /// For `move`: how far, in millimetres; positive goes out of the part, negative into it.
    #[serde(default = "one")]
    pub distance: Expr,
    /// For `rotate`: degrees; positive lifts the far side of the face out of the part.
    #[serde(default = "five")]
    pub angle: Expr,
    /// For `rotate`: the straight edge to turn about; it must lie in the plane of the face.
    #[serde(default, skip_serializing)]
    pub axis_edge: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub axis_ref: Option<Value>,
    /// For `replace`: the face (flat, round or free-form; of any body) the faces are put onto.
    /// Seen along each face's normal it must lie over the whole face.
    #[serde(default, skip_serializing)]
    pub target_face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub target_ref: Option<Value>,
    /// For `split`: `sketch` or `plane`.
    #[serde(default)]
    pub by: SplitBy,
    /// For `split` by sketch: the sketch whose curves cut the face. They must cross it from edge to edge.
    #[serde(default)]
    pub sketch_id: i64,
    /// For `split` by plane: XY, XZ, YZ or the name of a work plane.
    #[serde(default = "xy")]
    pub plane: String,
    /// For `split` by plane: how far the plane is moved along its normal.
    #[serde(default = "zero")]
    pub offset: Expr,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}

fn one() -> Expr {
    Expr::of("1")
}

fn five() -> Expr {
    Expr::of("5")
}

fn zero() -> Expr {
    Expr::of("0")
}

fn xy() -> String {
    "XY".to_owned()
}

impl FeatureFields for FaceEditFields {
    const TYPE: &'static str = "face_edit";
    const NAME: &'static str = "Face";

    fn base_name(&self) -> String {
        match self.kind {
            FaceFunction::Delete => "Delete Face",
            FaceFunction::Move => "Move Face",
            FaceFunction::Replace => "Replace Face",
            FaceFunction::Split => "Split Face",
            FaceFunction::Rotate => "Rotate Face",
        }
        .to_owned()
    }

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Faces(&self.faces))
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.target_face.iter().map(|p| ("target_ref", p)).collect()
    }

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.axis_edge.iter().map(|p| ("axis_ref", p)).collect()
    }

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        if self.faces.is_empty() {
            return Err(bad("Say which faces to work on, with `faces`.").with_hint(
                "Find the numbers with model.faces, or describe them: {\"where\": {...}}.",
            ));
        }
        match self.kind {
            FaceFunction::Replace if self.target_face.is_none() => Err(bad(
                "`replace` needs `target_face`: the face (flat, round or free-form) the faces are put onto.",
            )),
            FaceFunction::Rotate if self.axis_edge.is_none() => Err(bad(
                "`rotate` needs `axis_edge`: a straight edge in the plane of the face to turn it about.",
            )),
            FaceFunction::Split if self.by == SplitBy::Sketch && self.sketch_id == 0 => Err(bad(
                "Splitting by a sketch needs `sketch_id`; or give `by`: plane with a `plane`.",
            )),
            _ => Ok(()),
        }
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<FaceEditFields>(
        r,
        "feature.add_face_edit",
        "Face functions on the faces in `faces` (see model.faces): `kind` delete takes the faces away and heals the gap by growing the neighbouring faces until they meet (a fillet face back to the sharp corner; refused if nothing can close the gap, such as the top of a box); move pushes faces `distance` along their outward normal (negative goes into the part): neighbours at right angles grow or shrink, sloping ones run on, and a round face (a hole, a boss) gets a radius `distance` larger or smaller; rotate turns a flat face `angle` degrees about a straight edge in its plane, `axis_edge` (positive lifts the far side out of the part); replace puts flat faces onto the surface of `target_face` (flat, round or free-form, of any body), which seen along the face's normal must lie over the whole face; split cuts faces, flat or curved, along the curves of the sketch `sketch_id` (carried along the sketch's normal) or along a `plane` (moved by `offset`), leaving the solid unchanged but with more faces. Copying a face is `feature.add_surface` with kind copy. Example: {\"kind\": \"rotate\", \"faces\": [{\"near\": [20, 15, 20]}], \"axis_edge\": {\"near\": [0, 15, 20]}, \"angle\": 10}",
    );
}

//! `feature.add_plastic`: the features of plastic parts, and `plastic.report`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::FeatureFields;
use super::model::{FaceFilter, Pick};
use super::state::{feature_error, feature_id, feature_name, feature_type, features, rebuilt};
use super::types::Expr;

/// Which plastic-part feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlasticKind {
    /// A screw boss at each mark of the sketch: a cylinder (cone, with draft) with a hole and
    /// optional gussets.
    #[default]
    Boss,
    /// A rest (a small standoff) at each mark: round or square, with draft.
    Rest,
    /// A cantilever snap hook at each mark.
    SnapHook,
    /// A lip along the loop of a face, set in from its edge.
    Lip,
    /// The matching groove along the loop of a face: wider and deeper than the lip by the clearance.
    Groove,
    /// An array of slots through the wall, centred on each mark.
    Vent,
}

/// A plastic-part feature. The marks are the circles and points of the sketch `sketch_id` (the
/// feature stands on the sketch plane and grows along its normal; `flip` goes the other way; a vent
/// cuts into the material). `boss`: `outer_diameter`, `hole_diameter` (0: solid), `height`,
/// `hole_depth` (0: the height of the boss; more goes on down into the part), `draft` in degrees
/// (the walls lean in going up), `gussets` (0 to 12) with `gusset_thickness`, `gusset_height`
/// and `gusset_length`. `rest`: `shape` round or square, `size`, `height`, `draft`.
/// `snap_hook`: `length` of the beam, `thickness`, `width`, `hook_height` and the lead-in angle
/// `hook_angle` (from the beam's axis); the strain at the root is reported. `lip` and `groove`: the
/// flat `face` whose outer loop they follow, `inset` (from the edge of the face to the outside of
/// the lip), `width`, `height` and, for the groove, the `clearance`. `vent`: `slot_length`,
/// `slot_width`, `count` slots side by side at `pitch`, `rows` at `row_pitch` (along their length), `round_ends`, `depth` (0:
/// through). `angle` turns the feature about the sketch normal.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlasticFields {
    #[serde(default)]
    pub kind: PlasticKind,
    /// The sketch whose circles and points mark the places (not for lip and groove).
    #[serde(default)]
    pub sketch_id: i64,
    /// The flat face a lip or groove follows: by number, by a point near it or by a description.
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// Grow against the sketch normal (cut the other way for a vent).
    #[serde(default)]
    pub flip: bool,
    /// Boss: the outside diameter at the foot.
    #[serde(default = "d8")]
    pub outer_diameter: Expr,
    /// Boss: the diameter of the hole at the top; 0 makes a solid boss.
    #[serde(default = "d3")]
    pub hole_diameter: Expr,
    /// Boss, rest and lip: the height.
    #[serde(default = "d10")]
    pub height: Expr,
    /// Boss: how deep the hole goes from the top; 0 is the height of the boss.
    #[serde(default = "d0")]
    pub hole_depth: Expr,
    /// Boss and rest: the draft angle, in degrees.
    #[serde(default = "d0")]
    pub draft: Expr,
    /// Boss: the number of gussets (ribs) round it, 0 to 12.
    #[serde(default = "d0")]
    pub gussets: Expr,
    /// Boss: the thickness of a gusset.
    #[serde(default = "d1_5")]
    pub gusset_thickness: Expr,
    /// Boss: the height of a gusset at the wall; 0 is the height of the boss.
    #[serde(default = "d0")]
    pub gusset_height: Expr,
    /// Boss: how far a gusset reaches out from the wall at the foot; 0 is its height.
    #[serde(default = "d0")]
    pub gusset_length: Expr,
    /// Rest: round or square.
    #[serde(default = "round")]
    pub shape: String,
    /// Rest: the diameter, or the side of the square.
    #[serde(default = "d6")]
    pub size: Expr,
    /// Snap hook: the length of the beam.
    #[serde(default = "d12")]
    pub length: Expr,
    /// Snap hook: the thickness of the beam (the way it bends).
    #[serde(default = "d1_5")]
    pub thickness: Expr,
    /// Snap hook and lip: the width of the beam, or of the lip.
    #[serde(default = "d6")]
    pub width: Expr,
    /// Snap hook: how far the hook stands out from the beam.
    #[serde(default = "d1")]
    pub hook_height: Expr,
    /// Snap hook: the lead-in angle of the ramp, from the beam's axis, in degrees.
    #[serde(default = "d30")]
    pub hook_angle: Expr,
    /// Lip and groove: the distance from the edge of the face to the outside of the lip.
    #[serde(default = "d1")]
    pub inset: Expr,
    /// Groove: the clearance round the lip, on each side and at the bottom.
    #[serde(default = "d0_1")]
    pub clearance: Expr,
    /// Vent: the length of a slot, overall.
    #[serde(default = "d12")]
    pub slot_length: Expr,
    /// Vent: the width of a slot.
    #[serde(default = "d2")]
    pub slot_width: Expr,
    /// Vent: the number of slots in a row.
    #[serde(default = "d5")]
    pub count: Expr,
    /// Vent: the number of rows.
    #[serde(default = "d1")]
    pub rows: Expr,
    /// Vent: the distance between neighbouring slots in a row (side by side, across their width),
    /// centre to centre.
    #[serde(default = "d4")]
    pub pitch: Expr,
    /// Vent: the distance between rows (along the length of the slots), centre to centre.
    #[serde(default = "d16")]
    pub row_pitch: Expr,
    /// Vent: slots with round ends (otherwise square).
    #[serde(default = "yes")]
    pub round_ends: bool,
    /// Vent: how deep the slots cut; 0 goes through.
    #[serde(default = "d0")]
    pub depth: Expr,
    /// Turn the feature about the sketch normal, in degrees.
    #[serde(default = "d0")]
    pub angle: Expr,
}

fn e(t: &str) -> Expr {
    Expr::of(t)
}
fn d0() -> Expr {
    e("0")
}
fn d0_1() -> Expr {
    e("0.1")
}
fn d1() -> Expr {
    e("1")
}
fn d1_5() -> Expr {
    e("1.5")
}
fn d2() -> Expr {
    e("2")
}
fn d3() -> Expr {
    e("3")
}
fn d4() -> Expr {
    e("4")
}
fn d5() -> Expr {
    e("5")
}
fn d6() -> Expr {
    e("6")
}
fn d8() -> Expr {
    e("8")
}
fn d10() -> Expr {
    e("10")
}
fn d12() -> Expr {
    e("12")
}
fn d16() -> Expr {
    e("16")
}
fn d30() -> Expr {
    e("30")
}
fn round() -> String {
    "round".to_owned()
}
fn yes() -> bool {
    true
}

impl FeatureFields for PlasticFields {
    const TYPE: &'static str = "plastic";
    const NAME: &'static str = "Boss";

    fn base_name(&self) -> String {
        match self.kind {
            PlasticKind::Boss => "Boss",
            PlasticKind::Rest => "Rest",
            PlasticKind::SnapHook => "Snap Hook",
            PlasticKind::Lip => "Lip",
            PlasticKind::Groove => "Groove",
            PlasticKind::Vent => "Vent",
        }
        .to_owned()
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face.iter().map(|p| ("face_ref", p)).collect()
    }

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        match self.kind {
            PlasticKind::Lip | PlasticKind::Groove => {
                if self.face.is_none() {
                    return Err(bad("A lip or groove follows a face: say which with `face`.")
                        .with_hint("Pick the flat face that meets the other half of the housing; find it with model.faces."));
                }
            }
            _ => {
                if self.sketch_id == 0 {
                    return Err(bad("Say where the feature goes: a sketch with points or circles (`sketch_id`).")
                        .with_hint("Draw a point or a circle for each place on the face, in a sketch on that face."));
                }
                if self.face.is_some() {
                    return Err(bad(
                        "`face` is only for a lip or a groove; the other features are placed with the points of a sketch.",
                    ));
                }
            }
        }
        if self.kind == PlasticKind::Rest && !["round", "square"].contains(&self.shape.as_str()) {
            return Err(bad("A rest is `round` or `square`."));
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

/// The plastic features of the part with what each worked out: volumes, counts, the strain of snap hooks.
fn report(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let mut out = Vec::new();
    for f in features(&entry.doc.model) {
        if feature_type(f) != "plastic"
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
                        .unwrap_or_else(|| "This feature has not been built.".to_owned())
                );
            }
        }
        out.push(v);
    }
    Ok(Output::new(json!({"doc": id, "features": out})))
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<PlasticFields>(
        r,
        "feature.add_plastic",
        "Add a feature of a plastic part. `kind` boss (a screw boss: `outer_diameter`, `hole_diameter`, `height`, `hole_depth`, `draft` and `gussets` with `gusset_thickness`, `gusset_height`, `gusset_length`), rest (a standoff: `shape` round or square, `size`, `height`, `draft`), snap_hook (a cantilever: `length`, `thickness`, `width`, `hook_height`, `hook_angle`; the strain at the root is reported), lip and groove (along the outer loop of the flat `face`: `inset`, `width`, `height`, and for the groove the `clearance`, so the groove is wider by twice it and deeper by it), vent (`slot_length`, `slot_width`, `count` side by side at `pitch`, `rows` at `row_pitch` along their length, `round_ends`, `depth`, 0 is through). All but lip and groove are placed at the circles and points of the sketch `sketch_id`, grow along its normal (`flip` reverses) and turn by `angle`. See plastic.report. Example: {\"kind\": \"boss\", \"sketch_id\": 3, \"outer_diameter\": 8, \"hole_diameter\": 3, \"height\": 12, \"draft\": 0.5, \"gussets\": 3}",
    );
    r.add(
        "plastic",
        "plastic.report",
        CommandKind::Read,
        "List the plastic-part features of the part with what each worked out: volumes, how many bosses, rests, hooks or slots, the wall of a boss, the strain at the root of a snap hook (percent, 1.5 t y / L squared) and the open area of a vent.",
        report,
    );
}

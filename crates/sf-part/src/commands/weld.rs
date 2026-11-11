//! `feature.add_weld`: fillet welds (straight edges between flat faces, round and curved edges
//! between any faces) and groove preparations, and the
//! `weld.report` that lists them with their volumes, masses and symbol data.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::{FeatureFields, Picks};
use super::model::{EdgeFilter, FaceFilter, Pick};
use super::state::{feature_id, feature_name, feature_type, features, rebuilt};
use super::types::Expr;

/// What the weld does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum WeldKind {
    /// A fillet weld: a bead of triangular section in the corner between `face1` and `face2`
    /// along the joint `edges`.
    #[default]
    Fillet,
    /// A weld preparation: the joint `edges` of a plate are cut back with a bevel (V or single
    /// bevel groove) and a root gap.
    Groove,
}

/// Whether the bead is a body of its own or joined to the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum WeldOperation {
    /// A body of its own, called after the feature.
    #[default]
    New,
    /// Joined to the body it touches.
    Join,
}

/// Which side of the joint the weld symbol is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum SymbolSide {
    /// The arrow side of the joint.
    #[default]
    Arrow,
    /// The other side.
    Other,
    /// Both sides.
    Both,
}

/// A weld. `kind` fillet lays a bead of triangular section, with legs `leg` long on both faces,
/// along the joint `edges` between `face1` and `face2`: straight edges between flat faces, or
/// round and curved edges (a tube or boss on a plate, pipe to pipe) between faces that may be
/// curved, where the section follows the edge (an arc on round faces is turned exactly, Pappus:
/// leg^2 / 2 * angle * radius of the centroid; any other curve is lofted); `length` 0 welds
/// the whole edge, `length` with `pitch` makes pieces `length` long that start `pitch` apart
/// (intermittent), and a corner of two continuous edges is mitred. The nominal volume is
/// leg^2 / 2 * sin(angle between the legs) * length (leg^2 / 2 * L at a right angle). `kind`
/// groove cuts a preparation on the joint `edges` of a plate whose `face` is the one the groove
/// opens in: a bevel of `bevel_angle` (measured from the end face), a root face (land) of
/// `root_face` and the end set back by half the `root_gap`; with `bead` the cut-away wedge is
/// kept as a body (the weld that fills the groove). The symbol fields are kept for the drawing.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeldFields {
    #[serde(default)]
    pub kind: WeldKind,
    /// The joint edges (straight, round or curved): by number (`{"index": 3}`), by a point near (`{"near": [x, y, z]}`)
    /// or by a description (`{"where": {...}}`), as the part is just before this feature.
    #[serde(default, skip_serializing)]
    pub edges: Vec<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
    /// For a fillet weld: the first face of the joint (a face of one plate; flat for a straight
    /// edge, any face for a curved one).
    #[serde(default, skip_serializing)]
    pub face1: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face1_ref: Option<Value>,
    /// For a fillet weld that runs round a plate: the faces of the other edges on the first side
    /// (each edge must lie on one of `face1` and these).
    #[serde(default, skip_serializing)]
    pub more_faces: Vec<Pick<FaceFilter>>,
    /// For a fillet weld: the second face (of the other plate or tube, or the other face at the
    /// corner); flat for a straight edge, any face for a curved one.
    #[serde(default, skip_serializing)]
    pub face2: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face2_ref: Option<Value>,
    /// For a groove: the flat face the groove opens in (the edges lie on it and on the plate's end).
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// Fillet: the leg size a, in millimetres.
    #[serde(default = "three")]
    pub leg: Expr,
    /// Fillet: the length of each piece; 0 welds the whole edge.
    #[serde(default = "zero")]
    pub length: Expr,
    /// Fillet: the distance from the start of one piece to the start of the next (intermittent
    /// weld); 0 is continuous. Needs `length`, and is not less than it.
    #[serde(default = "zero")]
    pub pitch: Expr,
    /// Groove: the bevel angle in degrees, from the end face of the plate (30 on both plates makes
    /// a 60 degree V).
    #[serde(default = "thirty")]
    pub bevel_angle: Expr,
    /// Groove: the height of the root face (land) left square at the bottom, in millimetres.
    #[serde(default = "root_face")]
    pub root_face: Expr,
    /// Groove: the gap between the two plates at the root; each prepared edge is set back by half.
    #[serde(default = "two")]
    pub root_gap: Expr,
    /// Groove: keep the removed wedge as a body (the weld metal that fills the groove).
    #[serde(default)]
    pub bead: bool,
    /// Fillet: the bead is a new body, or joined to the part.
    #[serde(default)]
    pub operation: WeldOperation,
    /// Symbol data: the side of the joint the symbol sits on.
    #[serde(default)]
    pub symbol_side: SymbolSide,
    /// Symbol data: weld all round.
    #[serde(default)]
    pub all_around: bool,
    /// Symbol data: weld in the field.
    #[serde(default)]
    pub field_weld: bool,
    /// Symbol data: the text in the tail of the symbol (process, specification).
    #[serde(default)]
    pub tail: String,
}

fn three() -> Expr {
    Expr::of("3")
}
fn two() -> Expr {
    Expr::of("2")
}
fn zero() -> Expr {
    Expr::of("0")
}
fn thirty() -> Expr {
    Expr::of("30")
}
fn root_face() -> Expr {
    Expr::of("1.5")
}

impl FeatureFields for WeldFields {
    const TYPE: &'static str = "weld";
    const NAME: &'static str = "Weld";

    fn base_name(&self) -> String {
        match self.kind {
            WeldKind::Fillet => "Weld".to_owned(),
            WeldKind::Groove => "Weld Prep".to_owned(),
        }
    }

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Edges {
            picks: &self.edges,
            all: false,
        })
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        let all = [
            ("face1_ref", &self.face1),
            ("face2_ref", &self.face2),
            ("face_ref", &self.face),
        ];
        all.into_iter()
            .filter_map(|(k, p)| p.as_ref().map(|p| (k, p)))
            .collect()
    }

    fn extra_face_lists(&self) -> Vec<(&'static str, &[Pick<FaceFilter>])> {
        vec![("more_faces_refs", self.more_faces.as_slice())]
    }

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        if self.edges.is_empty() {
            return Err(bad("Say which joint edges to weld, with `edges`.")
                .with_hint("Find them with model.edges; they are the edges (straight, round or curved) where the two faces meet."));
        }
        match self.kind {
            WeldKind::Fillet => {
                if self.face1.is_none() || self.face2.is_none() {
                    return Err(bad("A fillet weld needs the two faces it joins: `face1` and `face2`.")
                        .with_hint("Find the faces with model.faces; the weld lies in the corner between them."));
                }
            }
            WeldKind::Groove => {
                if self.face.is_none() {
                    return Err(bad("A weld preparation needs the face the groove opens in: `face`.")
                        .with_hint("It is the flat face of the plate that meets the end face at the picked edge."));
                }
            }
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

/// The welds of the part with what each worked out: sizes, lengths, volumes (nominal by the formula
/// and as modelled), masses of steel and the symbol data.
fn report(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let mut welds = Vec::new();
    let (mut volume, mut mass) = (0.0, 0.0);
    for f in features(&entry.doc.model) {
        if feature_type(f) != "weld" || f.get("suppressed").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let fid = feature_id(f);
        let mut v = json!({"feature": fid, "name": feature_name(f)});
        match r.reports.iter().find(|(i, _)| *i == fid) {
            Some((_, rep)) => {
                if let (Some(vo), Some(ma)) = (
                    rep.get("volume").and_then(Value::as_f64),
                    rep.get("mass").and_then(Value::as_f64),
                ) {
                    volume += vo;
                    mass += ma;
                }
                if let (Some(dst), Some(src)) = (v.as_object_mut(), rep.as_object()) {
                    dst.extend(src.clone());
                }
            }
            None => {
                v["error"] = json!(
                    super::state::feature_error(&r, fid)
                        .unwrap_or_else(|| "This weld has not been built.".to_owned())
                );
            }
        }
        welds.push(v);
    }
    Ok(Output::new(json!({
        "doc": id,
        "welds": welds,
        "total_volume": volume,
        "total_mass_kg": mass,
        "density_kg_per_mm3": 7.85e-6,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<WeldFields>(
        r,
        "feature.add_weld",
        "Add a weld. `kind` fillet (the default) lays a bead of triangular section, with legs `leg` long, in the corner between the faces `face1` and `face2` along the joint `edges`: straight edges between flat faces, or round and curved edges (a tube or boss on a plate, pipe to pipe) between flat or curved faces, where the section follows the edge (an arc on faces round about its axis is turned exactly: volume leg^2 / 2 * angle * radius of the section's centroid, Pappus; other curves are lofted through sections and checked against the section integral); `length` 0 welds the whole edge, `length` and `pitch` make an intermittent weld (pieces `length` long, starting `pitch` apart); corners of continuous edges are mitred; `operation` new (a body of its own, the default) or join. Nominal volume = leg^2 / 2 * sin(angle) * length. `kind` groove cuts a weld preparation on the joint `edges` of a plate: `face` is the flat face the groove opens in, `bevel_angle` is from the plate's end face, `root_face` the square land left at the bottom, `root_gap` the gap between plates (each edge is set back by half); `bead` keeps the cut-away wedge as the weld body. `symbol_side`, `all_around`, `field_weld` and `tail` are kept for the drawing symbol. Example: {\"face1\": {\"near\": [10, 0, 5]}, \"face2\": {\"near\": [5, 5, 0]}, \"edges\": [{\"near\": [10, 5, 0]}], \"leg\": 4}",
    );
    r.add(
        "weld",
        "weld.report",
        CommandKind::Read,
        "List the welds of the part: kind, leg size and throat, length, number of edges and of curved edges, pieces, nominal volume (by the formula) and the volume as modelled, the mass in steel (7850 kg per cubic metre), and the symbol data kept for the drawing. Gives the totals too.",
        report,
    );
}

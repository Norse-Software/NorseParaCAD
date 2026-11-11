//! `feature.add_frame`: structural members along sketch lines or edges, `frame.profiles` and the
//! `frame.cut_list`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::{FeatureFields, Picks};
use super::model::{EdgeFilter, Pick};
use super::state::{feature_id, feature_name, feature_type, features, rebuilt};
use super::types::Expr;
use crate::features::frame;

/// How the ends of the members are treated where they meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum FrameEnds {
    /// Two members at a corner are mitred; an end that meets a member's side or several members is
    /// coped against the member that runs through (the one drawn first); a free end is square.
    #[default]
    Auto,
    /// Every end is cut square, whatever it meets.
    Square,
    /// Only corners of two members are mitred; the rest stay square.
    Mitre,
    /// Ends that meet another member are coped (cut to its outside); no mitres.
    Cope,
}

/// A frame: a structural member on every straight line of the sketch `sketch_id` (a 2D or a 3D
/// sketch) and on every picked straight edge. `profile` and `size` pick the section from the
/// tables; the member stands with the section's height towards `up` (the Z axis by default, the X
/// axis for a vertical member) and is turned by `roll` degrees about its own axis. Each member is
/// a body of its own.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameFields {
    /// Id of the sketch (2D or 3D) whose straight lines get a member each. Construction lines are
    /// left out.
    #[serde(default)]
    pub sketch_id: i64,
    /// Straight edges of the model that also get a member: by number (`{"index": 3}`), by a point
    /// near (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`).
    #[serde(default, skip_serializing)]
    pub edges: Vec<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
    /// The kind of profile: `rhs` (square or rectangular hollow section), `chs` (round tube),
    /// `en10056` (equal angle), `en10058` (flat bar), `ipe` (I-beam) or `upn` (channel). The names
    /// angle, flat, channel, i_beam, round_tube, square_tube also work. See frame.profiles.
    #[serde(default = "rhs")]
    pub profile: String,
    /// The size as the table writes it: `40x40x4`, `60x40x3`, `33.7x3.2`, `100`. See frame.profiles.
    #[serde(default = "size")]
    pub size: String,
    #[serde(default)]
    pub ends: FrameEnds,
    /// Turn every member about its own axis by this many degrees.
    #[serde(default = "zero")]
    pub roll: Expr,
    /// The direction the section's height points to, as [x, y, z]; left out it is Z (X for a
    /// vertical member). A member along `up` itself uses the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<[Expr; 3]>,
    /// The members are called this, with their number: `Member 1`.
    #[serde(default = "member")]
    pub member_name: String,
}

fn rhs() -> String {
    "rhs".to_owned()
}
fn size() -> String {
    "40x40x4".to_owned()
}
fn zero() -> Expr {
    Expr::of("0")
}
fn member() -> String {
    "Member".to_owned()
}

impl FeatureFields for FrameFields {
    const TYPE: &'static str = "frame";
    const NAME: &'static str = "Frame";

    fn picks(&self) -> Option<Picks<'_>> {
        (!self.edges.is_empty()).then_some(Picks::Edges {
            picks: &self.edges,
            all: false,
        })
    }

    fn check(&self) -> Result<(), CommandError> {
        if self.sketch_id == 0 && self.edges.is_empty() {
            return Err(CommandError::new(
                "invalid_input",
                "Say where the members go: a sketch with lines (`sketch_id`) or straight edges (`edges`).",
            )
            .with_hint("Draw the frame as lines in a 2D or 3D sketch, then give its id."));
        }
        frame::section(&self.profile, &self.size).map_err(|e| {
            CommandError::new("unknown_profile", format!("A frame member: {e}."))
                .with_hint("List the profiles and their sizes with frame.profiles.")
        })?;
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProfilesInput {
    /// Only this kind of profile (`rhs`, `chs`, `en10056`, `en10058`, `ipe`, `upn`, or a name such
    /// as angle or channel). All kinds when left out.
    profile: Option<String>,
}

fn profiles(_: &mut Session, i: ProfilesInput) -> CommandResult {
    let want = match &i.profile {
        Some(p) => Some(frame::profile_id(p).ok_or_else(|| {
            CommandError::new(
                "unknown_profile",
                format!("There is no profile called `{p}`."),
            )
            .with_hint("Use rhs, chs, en10056, en10058, ipe or upn.")
        })?),
        None => None,
    };
    let mut out = Vec::new();
    for (id, label, aliases) in frame::PROFILES {
        if want.is_some_and(|w| w != *id) {
            continue;
        }
        let standard = sf_standards::parts::kind(id).map_or("", |k| k.standard);
        let sizes: Vec<Value> = sf_standards::parts::sizes(id)
            .into_iter()
            .map(|s| {
                let area = frame::section(id, &s).map_or(0.0, |sec| sec.area);
                json!({
                    "size": s,
                    "area": area,
                    "mass_per_metre": area * 1000.0 * 7.85e-6,
                })
            })
            .collect();
        out.push(json!({
            "profile": id, "name": label, "standard": standard, "aliases": aliases, "sizes": sizes,
        }));
    }
    Ok(Output::new(json!({
        "profiles": out,
        "note": "Areas are of the modelled section (corner and root radii are not modelled); mass in kg per metre of steel (7850 kg per cubic metre).",
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

/// The cut list of the part's frames: members of the same profile, cut length and end treatments
/// are counted together.
fn cut_list(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let mut rows: Vec<Value> = Vec::new();
    let (mut pieces, mut length, mut volume, mut mass) = (0usize, 0.0, 0.0, 0.0);
    let mut frames = Vec::new();
    for f in features(&entry.doc.model) {
        if feature_type(f) != "frame" || f.get("suppressed").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let fid = feature_id(f);
        frames.push(json!({"feature": fid, "name": feature_name(f)}));
        let Some((_, rep)) = r.reports.iter().find(|(i, _)| *i == fid) else {
            continue;
        };
        let designation = rep["designation"].as_str().unwrap_or("").to_owned();
        let profile = rep["profile"].as_str().unwrap_or("").to_owned();
        let size = rep["size"].as_str().unwrap_or("").to_owned();
        for m in rep["members"].as_array().into_iter().flatten() {
            let l = m["length"].as_f64().unwrap_or(0.0);
            let (start, end) = (
                m["start"].as_str().unwrap_or(""),
                m["end"].as_str().unwrap_or(""),
            );
            // the same piece cut from either end is the same piece
            let ends = if start <= end {
                [start, end]
            } else {
                [end, start]
            };
            let same = |row: &Value| {
                row["designation"] == designation.as_str()
                    && (row["length"].as_f64().unwrap_or(-1.0) - l).abs() < 0.005
                    && row["ends"] == json!(ends)
            };
            let v = m["volume"].as_f64().unwrap_or(0.0);
            let ma = m["mass"].as_f64().unwrap_or(0.0);
            pieces += 1;
            length += l;
            volume += v;
            mass += ma;
            match rows.iter_mut().find(|row| same(row)) {
                Some(row) => {
                    row["count"] = json!(row["count"].as_u64().unwrap_or(0) + 1);
                    row["total_mass"] = json!(row["total_mass"].as_f64().unwrap_or(0.0) + ma);
                    row["total_volume"] = json!(row["total_volume"].as_f64().unwrap_or(0.0) + v);
                    if let Some(list) = row["members"].as_array_mut() {
                        list.push(m["member"].clone());
                    }
                }
                None => rows.push(json!({
                    "profile": profile,
                    "size": size,
                    "designation": designation,
                    "length": l,
                    "ends": ends,
                    "count": 1,
                    "members": [m["member"].clone()],
                    "unit_volume": v,
                    "unit_mass": ma,
                    "total_volume": v,
                    "total_mass": ma,
                })),
            }
        }
    }
    Ok(Output::new(json!({
        "doc": id,
        "frames": frames,
        "rows": rows,
        "pieces": pieces,
        "total_length": length,
        "total_volume": volume,
        "total_mass_kg": mass,
        "density_kg_per_mm3": 7.85e-6,
        "note": "Length is the cut length, long point to long point (a mitred end counts to its longest point).",
    })))
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<FrameFields>(
        r,
        "feature.add_frame",
        "Add a frame: a structural member on every straight line of the sketch `sketch_id` (2D or 3D; construction lines are left out) and on every picked straight edge in `edges`. `profile` and `size` choose the section from the tables (frame.profiles): rhs square or rectangular hollow section, chs round tube, en10056 angle, en10058 flat bar, ipe I-beam, upn channel. `ends` auto (the default) mitres two members at a corner, copes an end against the member that runs through, leaves free ends square; or square, mitre, cope. The section's height stands towards `up` (Z by default) and `roll` turns it about the member's axis. Every member is a body of its own, called `member_name` and its number. See frame.cut_list for the cut lengths. Example: {\"sketch_id\": 3, \"profile\": \"rhs\", \"size\": \"40x40x4\"}",
    );
    r.add(
        "frame",
        "frame.profiles",
        CommandKind::Read,
        "List the structural profiles a frame can use: hollow sections, round tubes, angles, flat bars, I-beams and channels, with the sizes of their tables (from the standards: EN 10219-2, EN 10056-1, EN 10058, DIN 1025-5, DIN 1026-1), the area of the modelled section and the mass per metre of steel.",
        profiles,
    );
    r.add(
        "frame",
        "frame.cut_list",
        CommandKind::Read,
        "The cut list of the part's frames: for each profile, cut length (long point to long point, a mitred end counts to its longest point) and pair of end treatments, the number of pieces and the members they are, with volume and mass of steel (7850 kg per cubic metre), and the totals.",
        cut_list,
    );
}

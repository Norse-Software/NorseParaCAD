//! A support as it is kept in the print recipe: parameters, not geometry. The geometry is made
//! again from these every time it is needed ([`super::build`]), so a support follows the model
//! when the model's parameters change, and when the body is moved or turned on the plate.
//!
//! Where a support stands is kept as a point of the body **as modelled** (`anchor`): the
//! support goes where that point is on the plate, so it moves and turns with the body. Its
//! height and the contour of its top are not kept: they are found against the model each time,
//! with the gap.
//!
//! The kinds and their numbers follow the pre-slicer specification (sections 3.1, 3.2,
//! 3.5) and the roadmap (F16.4, F16.5):
//!
//! * **shark fin**: a thin upright wall (0.8 to 1.2 mm) on an elliptical foot (0.4 to 0.6 mm
//!   high) with level tines along its top (0.5 mm high, 0.5 to 1.0 mm wide, air between);
//! * **thumbtack**: a foot (diameter 8 to 15 mm, 0.4 to 0.6 mm high), a stem (2 to 3 mm) and a
//!   cone to a tip (0.5 to 0.8 mm) that stops 0.15 to 0.20 mm under the model; one, or a cluster;
//! * **mouse ear**: a round disc (10 to 15 mm, 0.20 to 0.32 mm high) round a corner that rests on
//!   the plate;
//! * **pillar**: a plain round post from the plate (or from the model below) up to the model;
//! * **brim**: a flat ring round what rests on the plate.

use serde::{Deserialize, Serialize};

pub use super::comb::Comb;
pub use super::sprue::Sprue;
pub use super::tree::Tree;
pub use super::tunnel::{Removal, Tunnel};
use crate::model::{MAX_SLOTS, V3};

/// The most supports one recipe holds.
pub const MAX_SUPPORTS: usize = 500;

/// One support.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Support {
    /// Its number in the recipe (from 1; not reused while the recipe has it).
    pub id: u32,
    /// The body it holds up (its name in the part).
    pub body: String,
    #[serde(flatten)]
    pub kind: Kind,
    /// A point of the body as modelled: the middle of a fin's top, the point over a
    /// thumbtack's or pillar's tip, the corner of a mouse ear. Not used by a brim.
    #[serde(default)]
    pub anchor: V3,
    /// The air between the support and the model, mm (recommended: 0.2 by default).
    pub gap: f64,
    /// The filament slot; the body's own slot when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u32>,
    /// Printed and exported (true), or kept but left out (false).
    #[serde(default = "yes")]
    pub include: bool,
    /// Made by `print.support_suggest` and not changed since (a new suggestion replaces it).
    #[serde(default)]
    pub suggested: bool,
    /// The zero-gap interface for this support alone: `Some(true)` gives it the 0.0 gap and
    /// contact layers in the interface slot, `Some(false)` does not, and `None` (an older
    /// recipe, or never set) follows the body's own setting (`print.region_interface`, target
    /// `supports`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<bool>,
}

fn yes() -> bool {
    true
}

/// The kind of a support and its sizes, mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    SharkFin(Fin),
    Thumbtack(Tack),
    MouseEar(Ear),
    Pillar(Pillar),
    Brim(Brim),
    Comb(Comb),
    Tunnel(Tunnel),
    SprueEar(Sprue),
    Tree(Tree),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fin {
    /// Along the fin.
    pub length: f64,
    /// Of the upright wall.
    pub thickness: f64,
    /// The fin's direction, as a direction of the body as modelled (it turns with the body).
    pub along: V3,
    pub foot_height: f64,
    /// Across the fin (the short axis of the ellipse).
    pub foot_width: f64,
    /// How far the foot reaches past each end of the fin.
    pub foot_margin: f64,
    pub tine_height: f64,
    pub tine_width: f64,
    /// The air between two tines.
    pub tine_gap: f64,
}

impl Default for Fin {
    fn default() -> Self {
        Fin {
            length: 20.0,
            thickness: 1.0,
            along: [1.0, 0.0, 0.0],
            foot_height: 0.5,
            foot_width: 6.0,
            foot_margin: 1.5,
            tine_height: 0.5,
            tine_width: 0.8,
            tine_gap: 0.6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tack {
    pub foot_diameter: f64,
    pub foot_height: f64,
    pub stem_diameter: f64,
    pub tip_diameter: f64,
    /// The cone from the stem to the tip.
    pub tip_length: f64,
    /// 1: a single thumbtack; more: a cluster on one foot.
    pub count: u32,
    /// Between the thumbtacks of a cluster (a square grid round the anchor).
    pub spacing: f64,
}

impl Default for Tack {
    fn default() -> Self {
        Tack {
            foot_diameter: 10.0,
            foot_height: 0.5,
            stem_diameter: 2.5,
            tip_diameter: 0.6,
            tip_length: 2.0,
            count: 1,
            spacing: 4.0,
        }
    }
}

/// The chamfer of a mouse ear with chamfer: 0.5 mm x 45 degrees (the pre-slicer specification, section 3.5.1),
/// cut along the two bottom edges of the corner the ear sits on.
pub const EAR_CHAMFER: f64 = 0.5;

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ear {
    pub diameter: f64,
    pub height: f64,
    /// The model's corner edges under the ear are chamfered [`EAR_CHAMFER`] and the ear fills the
    /// chamfer, so it breaks off inside the model's outline (the "Mouse ear + chamfer" option).
    #[serde(skip_serializing_if = "is_false")]
    pub chamfer: bool,
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            diameter: 12.0,
            height: 0.24,
            chamfer: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pillar {
    pub diameter: f64,
    pub tip_diameter: f64,
    pub tip_length: f64,
}

impl Default for Pillar {
    fn default() -> Self {
        Pillar {
            diameter: 3.0,
            tip_diameter: 1.0,
            tip_length: 1.5,
        }
    }
}

/// How the brim switch is made: a ring round the footprint, mouse ears on its sharp corners,
/// or one flat pad with the word "Remove" pressed into it (toggle 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrimMode {
    /// A flat ring round the whole footprint (the original brim).
    #[default]
    Ring,
    /// A round mouse ear on every sharp corner resting on the plate.
    MouseEars,
    /// One flat pad round the footprint, with "Remove" pressed into it.
    SinglePad,
}

impl BrimMode {
    pub const NAMES: [&'static str; 3] = ["ring", "mouse_ears", "single_pad"];

    pub fn name(self) -> &'static str {
        match self {
            BrimMode::Ring => "ring",
            BrimMode::MouseEars => "mouse_ears",
            BrimMode::SinglePad => "single_pad",
        }
    }

    pub fn from_name(n: &str) -> Option<BrimMode> {
        Some(match n {
            "ring" => BrimMode::Ring,
            "mouse_ears" => BrimMode::MouseEars,
            "single_pad" => BrimMode::SinglePad,
            _ => return None,
        })
    }

    fn is_ring(&self) -> bool {
        *self == BrimMode::Ring
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brim {
    /// How far the ring or the pad reaches out from the footprint (unused for mouse ears).
    pub width: f64,
    pub height: f64,
    /// Ring (the default, and left out of the recipe), mouse ears or one pad.
    #[serde(skip_serializing_if = "BrimMode::is_ring")]
    pub mode: BrimMode,
}

impl Default for Brim {
    fn default() -> Self {
        Brim {
            width: 5.0,
            height: 0.2,
            mode: BrimMode::Ring,
        }
    }
}

/// The names of the kinds as the commands take them.
pub const KINDS: [&str; 9] = [
    "shark_fin",
    "thumbtack",
    "mouse_ear",
    "pillar",
    "brim",
    "comb",
    "tunnel",
    "sprue_ear",
    "tree",
];

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::SharkFin(_) => "shark_fin",
            Kind::Thumbtack(_) => "thumbtack",
            Kind::MouseEar(_) => "mouse_ear",
            Kind::Pillar(_) => "pillar",
            Kind::Brim(_) => "brim",
            Kind::Comb(_) => "comb",
            Kind::Tunnel(_) => "tunnel",
            Kind::SprueEar(_) => "sprue_ear",
            Kind::Tree(_) => "tree",
        }
    }

    /// The kind with its default sizes.
    pub fn new(name: &str) -> Option<Kind> {
        Some(match name {
            "shark_fin" => Kind::SharkFin(Fin::default()),
            "thumbtack" => Kind::Thumbtack(Tack::default()),
            "mouse_ear" => Kind::MouseEar(Ear::default()),
            "pillar" => Kind::Pillar(Pillar::default()),
            "brim" => Kind::Brim(Brim::default()),
            "comb" => Kind::Comb(Comb::default()),
            "tunnel" => Kind::Tunnel(Tunnel::default()),
            "sprue_ear" => Kind::SprueEar(Sprue::default()),
            "tree" => Kind::Tree(Tree::default()),
            _ => return None,
        })
    }

    /// It lies on the plate only (mouse ear, brim): its gap is to the side, and may be 0
    /// (touching the model's wall, so the first layer holds on to it, as a brim does).
    pub fn flat(&self) -> bool {
        matches!(self, Kind::MouseEar(_) | Kind::Brim(_) | Kind::SprueEar(_))
    }

    /// The gap a new support of this kind gets: 0.2 mm under the model (the standard
    /// clearance, and 0.15 to 0.20 mm for the thumbtack's tip), 0 beside it for the
    /// flat kinds.
    pub fn default_gap(&self) -> f64 {
        if self.flat() { 0.0 } else { 0.2 }
    }

    /// Every size by name with its value, the least and most it may be, and the recommended range
    /// (when there is one).
    pub fn sizes(&self) -> Vec<Size> {
        let s = |name: &'static str,
                 value: f64,
                 min: f64,
                 max: f64,
                 recommended: Option<(f64, f64)>| Size {
            name,
            value,
            min,
            max,
            recommended,
        };
        match self {
            Kind::SharkFin(f) => vec![
                s("length", f.length, 2.0, 300.0, None),
                s("thickness", f.thickness, 0.4, 5.0, Some((0.8, 1.2))),
                s("foot_height", f.foot_height, 0.2, 3.0, Some((0.4, 0.6))),
                s("foot_width", f.foot_width, 1.0, 100.0, None),
                s("foot_margin", f.foot_margin, 0.5, 20.0, None),
                s("tine_height", f.tine_height, 0.1, 3.0, Some((0.5, 0.5))),
                s("tine_width", f.tine_width, 0.2, 5.0, Some((0.5, 1.0))),
                s("tine_gap", f.tine_gap, 0.1, 5.0, None),
            ],
            Kind::Thumbtack(t) => vec![
                s(
                    "foot_diameter",
                    t.foot_diameter,
                    2.0,
                    40.0,
                    Some((8.0, 15.0)),
                ),
                s("foot_height", t.foot_height, 0.2, 3.0, Some((0.4, 0.6))),
                s(
                    "stem_diameter",
                    t.stem_diameter,
                    0.5,
                    10.0,
                    Some((2.0, 3.0)),
                ),
                s("tip_diameter", t.tip_diameter, 0.1, 10.0, Some((0.5, 0.8))),
                s("tip_length", t.tip_length, 0.2, 20.0, None),
                s("count", t.count as f64, 1.0, 64.0, None),
                s("spacing", t.spacing, 0.5, 50.0, None),
            ],
            Kind::MouseEar(e) => vec![
                s("diameter", e.diameter, 2.0, 50.0, Some((10.0, 15.0))),
                s("height", e.height, 0.1, 2.0, Some((0.20, 0.32))),
            ],
            Kind::Pillar(p) => vec![
                s("diameter", p.diameter, 0.5, 20.0, None),
                s("tip_diameter", p.tip_diameter, 0.1, 20.0, None),
                s("tip_length", p.tip_length, 0.0, 20.0, None),
            ],
            Kind::Brim(b) if b.mode == BrimMode::MouseEars => {
                vec![s("height", b.height, 0.1, 2.0, Some((0.20, 0.32)))]
            }
            Kind::Brim(b) => vec![
                s("width", b.width, 0.5, 50.0, None),
                s("height", b.height, 0.1, 2.0, None),
            ],
            Kind::Comb(c) => c.sizes(),
            Kind::Tunnel(t) => t.sizes(),
            Kind::SprueEar(e) => e.sizes(),
            Kind::Tree(t) => t.sizes(),
        }
    }

    /// Set one size by name. False when this kind has no such size.
    pub fn set(&mut self, name: &str, v: f64) -> bool {
        let slot: &mut f64 = match (self, name) {
            (Kind::SharkFin(f), "length") => &mut f.length,
            (Kind::SharkFin(f), "thickness") => &mut f.thickness,
            (Kind::SharkFin(f), "foot_height") => &mut f.foot_height,
            (Kind::SharkFin(f), "foot_width") => &mut f.foot_width,
            (Kind::SharkFin(f), "foot_margin") => &mut f.foot_margin,
            (Kind::SharkFin(f), "tine_height") => &mut f.tine_height,
            (Kind::SharkFin(f), "tine_width") => &mut f.tine_width,
            (Kind::SharkFin(f), "tine_gap") => &mut f.tine_gap,
            (Kind::Thumbtack(t), "foot_diameter") => &mut t.foot_diameter,
            (Kind::Thumbtack(t), "foot_height") => &mut t.foot_height,
            (Kind::Thumbtack(t), "stem_diameter") => &mut t.stem_diameter,
            (Kind::Thumbtack(t), "tip_diameter") => &mut t.tip_diameter,
            (Kind::Thumbtack(t), "tip_length") => &mut t.tip_length,
            (Kind::Thumbtack(t), "spacing") => &mut t.spacing,
            (Kind::Thumbtack(t), "count") => {
                t.count = if (0.0..=1e6).contains(&v) {
                    v.round() as u32
                } else {
                    0
                };
                return true;
            }
            (Kind::MouseEar(e), "diameter") => &mut e.diameter,
            (Kind::MouseEar(e), "height") => &mut e.height,
            (Kind::Pillar(p), "diameter") => &mut p.diameter,
            (Kind::Pillar(p), "tip_diameter") => &mut p.tip_diameter,
            (Kind::Pillar(p), "tip_length") => &mut p.tip_length,
            (Kind::Brim(b), "width") => &mut b.width,
            (Kind::Brim(b), "height") => &mut b.height,
            (Kind::Comb(c), n) => match c.set(n) {
                Some(x) => x,
                None => return false,
            },
            (Kind::Tunnel(t), n) => match t.set(n) {
                Some(x) => x,
                None => return false,
            },
            (Kind::SprueEar(e), n) => match e.set(n) {
                Some(x) => x,
                None => return false,
            },
            (Kind::Tree(t), n) => match t.set(n) {
                Some(x) => x,
                None => return false,
            },
            _ => return false,
        };
        *slot = v;
        true
    }
}

/// One size of a support kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    pub name: &'static str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// The recommended range, when there is one.
    pub recommended: Option<(f64, f64)>,
}

/// The least and most gap, mm.
pub const GAP_RANGE: (f64, f64) = (0.0, 2.0);
/// A support under the model keeps at least this much air.
pub const MIN_RAISED_GAP: f64 = 0.05;

impl Support {
    /// What is wrong with it, if anything.
    pub fn validate(&self) -> Result<(), String> {
        let who = format!("support {}", self.id);
        for z in self.kind.sizes() {
            if !(z.value.is_finite() && z.value >= z.min && z.value <= z.max) {
                return Err(format!(
                    "{who}: `{}` must be from {} to {}, not {}",
                    z.name, z.min, z.max, z.value
                ));
            }
        }
        let lo = if self.kind.flat() {
            GAP_RANGE.0
        } else {
            MIN_RAISED_GAP
        };
        if !(self.gap.is_finite() && self.gap >= lo && self.gap <= GAP_RANGE.1) {
            return Err(format!(
                "{who}: `gap` must be from {lo} to {} mm, not {}",
                GAP_RANGE.1, self.gap
            ));
        }
        if self.anchor.iter().any(|v| !v.is_finite()) {
            return Err(format!("{who}: its place is not a number"));
        }
        if let Some(k) = self.slot
            && (k == 0 || k > MAX_SLOTS)
        {
            return Err(format!("{who}: slot {k}: slots are 1 to {MAX_SLOTS}"));
        }
        match &self.kind {
            Kind::SharkFin(f) => {
                if f.along.iter().any(|v| !v.is_finite()) || crate::model::norm(f.along) < 1e-9 {
                    return Err(format!("{who}: `along` must be a direction"));
                }
                if f.foot_width < f.thickness + 1.0 {
                    return Err(format!(
                        "{who}: the foot ({} mm) must be at least 1 mm wider than the fin ({} mm)",
                        f.foot_width, f.thickness
                    ));
                }
                if f.length < f.tine_width {
                    return Err(format!(
                        "{who}: the fin ({} mm) is shorter than one tine ({} mm)",
                        f.length, f.tine_width
                    ));
                }
            }
            Kind::Thumbtack(t) => {
                if t.tip_diameter > t.stem_diameter {
                    return Err(format!(
                        "{who}: the tip ({} mm) must not be wider than the stem ({} mm)",
                        t.tip_diameter, t.stem_diameter
                    ));
                }
                if t.foot_diameter < t.stem_diameter + 1.0 {
                    return Err(format!(
                        "{who}: the foot ({} mm) must be at least 1 mm wider than the stem ({} mm)",
                        t.foot_diameter, t.stem_diameter
                    ));
                }
                if t.count > 1 && t.spacing < t.stem_diameter + 0.4 {
                    return Err(format!(
                        "{who}: the thumbtacks of a cluster must stand at least 0.4 mm apart: `spacing` {} is less than the stem {} + 0.4",
                        t.spacing, t.stem_diameter
                    ));
                }
            }
            Kind::Pillar(p) => {
                if p.tip_diameter > p.diameter {
                    return Err(format!(
                        "{who}: the tip ({} mm) must not be wider than the pillar ({} mm)",
                        p.tip_diameter, p.diameter
                    ));
                }
            }
            Kind::MouseEar(e) => {
                if e.chamfer && self.gap > 1e-9 {
                    return Err(format!(
                        "{who}: an ear with a chamfer meets the chamfer, so its `gap` must be 0, not {}",
                        self.gap
                    ));
                }
                if e.chamfer && e.height > EAR_CHAMFER - 0.1 + 1e-9 {
                    return Err(format!(
                        "{who}: with the chamfer ({EAR_CHAMFER} mm) the ear must be at most {} mm high, not {}",
                        EAR_CHAMFER - 0.1,
                        e.height
                    ));
                }
            }
            Kind::Brim(_) => {}
            Kind::Comb(c) => c.validate(&who)?,
            Kind::Tunnel(t) => t.validate(&who)?,
            Kind::SprueEar(e) => e.validate(&who)?,
            Kind::Tree(t) => t.validate(&who)?,
        }
        Ok(())
    }

    /// Sizes outside the recommended ranges (allowed, but said).
    pub fn notes(&self) -> Vec<String> {
        self.kind
            .sizes()
            .into_iter()
            .filter_map(|z| {
                let (lo, hi) = z.recommended?;
                (z.value < lo - 1e-9 || z.value > hi + 1e-9).then(|| {
                    format!(
                        "`{}` {} is outside the recommended range {} to {} mm.",
                        z.name, z.value, lo, hi
                    )
                })
            })
            .collect()
    }
}

/// What is wrong with a recipe's supports, if anything (ids unique, at most [`MAX_SUPPORTS`]).
pub fn validate_all(list: &[Support]) -> Result<(), String> {
    if list.len() > MAX_SUPPORTS {
        return Err(format!("more than {MAX_SUPPORTS} supports"));
    }
    for (i, s) in list.iter().enumerate() {
        if s.id == 0 || list[..i].iter().any(|o| o.id == s.id) {
            return Err(format!("support id {} is 0 or used twice", s.id));
        }
        s.validate()?;
    }
    Ok(())
}

/// The next free id.
pub fn next_id(list: &[Support]) -> u32 {
    list.iter().map(|s| s.id).max().unwrap_or(0) + 1
}

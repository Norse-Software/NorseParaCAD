//! The print recipe of a part: the build plate, and for each body whether it is on the plate,
//! how it is turned, where it stands, which filament slot it is printed in and whether it is a
//! model or a support. Pure data and the rotation arithmetic; no geometry kernel.
//!
//! Coordinates on the plate: millimetres, the origin at the front left corner of the plate, X to
//! the right, Y to the back, Z up. A body is turned first (`rotation`, about the model origin)
//! and then moved so that its lowest point is at Z = 0 (it always rests on the plate) and the
//! middle of its footprint is at `at` (or where the automatic layout puts it).

use serde::{Deserialize, Serialize};

pub type V3 = [f64; 3];
/// A rotation as a 3 x 3 matrix, rows first: `p' = M p`.
pub type M3 = [[f64; 3]; 3];

pub const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The plate a recipe starts with: 256 x 256 mm, 256 mm high.
pub const DEFAULT_PLATE: Plate = Plate {
    width: 256.0,
    depth: 256.0,
    height: 256.0,
    shape: BedShape::Rectangle,
    front: FrontEdge::South,
};

/// The most filament slots.
pub const MAX_SLOTS: u32 = 16;

/// The gap between bodies the automatic layout leaves, mm.
pub const LAYOUT_GAP: f64 = 10.0;

/// The display colours of the first slots (more slots repeat them).
pub const DEFAULT_COLOURS: [&str; 8] = [
    "#D9D9D9", "#D62828", "#1D70B8", "#2A9D3F", "#F2C230", "#7B3FA0", "#F07F2E", "#303030",
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plate {
    /// Along X, mm.
    pub width: f64,
    /// Along Y, mm.
    pub depth: f64,
    /// The tallest print, along Z, mm.
    pub height: f64,
    /// Rectangular, or round (a disc of diameter `min(width, depth)` in the middle of the
    /// rectangle). A recipe from before reads as a rectangle.
    #[serde(default)]
    pub shape: BedShape,
    /// The edge that faces the person at the printer. A recipe from before reads as south.
    #[serde(default)]
    pub front: FrontEdge,
}

/// The shape of the bed.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BedShape {
    #[default]
    Rectangle,
    Round,
}

impl BedShape {
    pub fn as_str(self) -> &'static str {
        match self {
            BedShape::Rectangle => "rectangle",
            BedShape::Round => "round",
        }
    }
}

/// Which edge of the plate is the front. South is the edge at y = 0 (the default), north the
/// edge at y = depth, east the edge at x = width, west the edge at x = 0.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FrontEdge {
    #[default]
    South,
    North,
    East,
    West,
}

impl FrontEdge {
    pub const ALL: [FrontEdge; 4] = [
        FrontEdge::South,
        FrontEdge::North,
        FrontEdge::East,
        FrontEdge::West,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FrontEdge::South => "south",
            FrontEdge::North => "north",
            FrontEdge::East => "east",
            FrontEdge::West => "west",
        }
    }
}

impl Plate {
    /// Whether the point (x, y) is on the bed (the edge counts as on it).
    pub fn contains_xy(&self, x: f64, y: f64) -> bool {
        let eps = 1e-6;
        match self.shape {
            BedShape::Rectangle => {
                x >= -eps && y >= -eps && x <= self.width + eps && y <= self.depth + eps
            }
            BedShape::Round => {
                let r = 0.5 * self.width.min(self.depth);
                let (dx, dy) = (x - 0.5 * self.width, y - 0.5 * self.depth);
                dx.hypot(dy) <= r + eps
            }
        }
    }
}

/// What a body is on the plate.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Part of what is made.
    #[default]
    Model,
    /// Support that is printed with it and broken off afterwards.
    Support,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Model => "model",
            Role::Support => "support",
        }
    }
}

/// One filament slot: a number (1, 2, ...) and the colour it is shown in. What plastic is in it
/// is the slicer's business.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filament {
    pub slot: u32,
    pub name: String,
    /// `#RRGGBB`.
    pub colour: String,
}

/// One body of the part on the plate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyPlan {
    /// The body's name in the part.
    pub body: String,
    /// On the plate (and in the exported file).
    #[serde(default = "yes")]
    pub include: bool,
    #[serde(default)]
    pub role: Role,
    /// The filament slot, from 1.
    #[serde(default = "one")]
    pub slot: u32,
    /// How the body is turned, about the model origin.
    #[serde(default = "identity")]
    pub rotation: M3,
    /// Where the middle of its footprint stands on the plate; `None`: the automatic layout.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// Print the sculpted shape of the body instead of the CAD body (F16, "Use sculpt shape").
    /// Counts only for a body that has a sculpt skin in the document; a recipe from before
    /// reads as `true`.
    #[serde(default = "yes")]
    pub use_sculpt: bool,
    /// The plate (number, from 1) the body stands on; its supports, brim and raft and its colour
    /// regions go with it. A recipe from before reads as plate 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub plate: u32,
    /// How large the body is printed: one factor all round, about the model origin, applied
    /// before the turn and the place (so the footprint, the height, the layers, the supports
    /// and the exported mesh are of the scaled body). 1 is the size as modelled.
    #[serde(default = "unit_scale", skip_serializing_if = "is_unit")]
    pub scale: f64,
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

fn unit_scale() -> f64 {
    1.0
}

fn is_unit(x: &f64) -> bool {
    (*x - 1.0).abs() < 1e-12
}

/// The smallest and the largest scale of a body on the plate.
pub const SCALE_RANGE: (f64, f64) = (0.1, 10.0);

/// The most plates a document has (the plate number is drawn with two digits).
pub const MAX_PLATES: u32 = 99;

/// One plate beyond the first, or plate 1 when it is listed: its number and its bed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlateSpec {
    /// From 1, unique.
    pub number: u32,
    /// The bed of this plate; `None`: the same as plate 1 (the recipe's `plate`). Ignored for
    /// plate 1, whose bed is always the recipe's `plate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed: Option<Plate>,
}

fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn identity() -> M3 {
    IDENTITY
}

impl BodyPlan {
    pub fn new(body: &str) -> Self {
        BodyPlan {
            body: body.to_owned(),
            include: true,
            role: Role::Model,
            slot: 1,
            rotation: IDENTITY,
            at: None,
            use_sculpt: true,
            plate: 1,
            scale: 1.0,
        }
    }
}

/// The whole recipe, as it is kept in the document (`extra/print.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub version: u32,
    pub plate: Plate,
    pub filaments: Vec<Filament>,
    /// The plates besides plate 1 (and plate 1 when it is listed). Empty: one plate. Each body
    /// stands on the plate its plan names; a plate has its own bed or shares plate 1's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plates: Vec<PlateSpec>,
    /// Bodies that have been told something; a body of the part that is not listed is on the
    /// plate as a model in slot 1, unturned, placed by the layout.
    pub bodies: Vec<BodyPlan>,
    /// Supports, as parameters (made against the model whenever they are used; F16.4-F16.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supports: Vec<crate::support::model::Support>,
    /// Who the exported 3MF says wrote it (a recipe from before this choice: the default).
    #[serde(default)]
    pub writer: Writer,
    /// Colour regions: parts of a body printed in another filament slot (F16.7).
    #[serde(default)]
    pub regions: Vec<crate::regions::Region>,
    /// Zero-gap interface options of support bodies (F16.10h).
    #[serde(default)]
    pub interfaces: Vec<crate::regions::Interface>,
    /// The bottom chamfer with a brim, per body (F16.10i).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chamfer_brims: Vec<crate::bottom::ChamferBrim>,
    /// A raft under a body (F16.10j): anti-warp or velcro.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rafts: Vec<crate::bottom::Raft>,
    /// Cavities cut into the printed body (F16.10k, experimental): checkerboard relief, stress
    /// breakers and corrugated sidewalls. A recipe from before reads as none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cavities: Vec<crate::cavity::Cavity>,
    /// The layer preview's settings (layer height, first layer height).
    #[serde(
        default,
        skip_serializing_if = "crate::layers::LayerSettings::is_default"
    )]
    pub layers: crate::layers::LayerSettings,
    /// Which sculpt skins hang on which bodies of the document: `(body, sculpt)`. Not stored
    /// (the sculpts live in `extra/sculpt.json`); filled in whenever the recipe is read.
    #[serde(skip)]
    pub skins: Vec<(String, String)>,
}

/// Who the exported 3MF names as its writer, and with that, what goes in it besides the core.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Writer {
    /// The file names the slicer it is meant for as its writer and carries that slicer's project
    /// files, so the slicer reads the filament slots and colours without a warning. Norse ParaCAD's
    /// own name is kept in `paracad:writer`.
    #[default]
    BambuStudio,
    /// A plain core 3MF that names Norse ParaCAD as its writer; the slicer loads the shapes only.
    /// Written `norse_paracad`.
    NorseParacad,
}

impl Writer {
    pub fn as_str(self) -> &'static str {
        match self {
            Writer::BambuStudio => "bambu_studio",
            Writer::NorseParacad => sf_core::names::PRINT_WRITER,
        }
    }
}

impl Default for Recipe {
    fn default() -> Self {
        Recipe {
            version: crate::store::STORE_VERSION,
            plate: DEFAULT_PLATE,
            filaments: (1..=4).map(default_filament).collect(),
            plates: Vec::new(),
            bodies: Vec::new(),
            supports: Vec::new(),
            writer: Writer::default(),
            regions: Vec::new(),
            interfaces: Vec::new(),
            chamfer_brims: Vec::new(),
            rafts: Vec::new(),
            cavities: Vec::new(),
            layers: Default::default(),
            skins: Vec::new(),
        }
    }
}

/// Slot `slot` as it is before anyone sets it.
pub fn default_filament(slot: u32) -> Filament {
    let i = (slot.max(1) as usize - 1) % DEFAULT_COLOURS.len();
    Filament {
        slot,
        name: format!("Filament {slot}"),
        colour: DEFAULT_COLOURS[i].to_owned(),
    }
}

impl Recipe {
    /// What is wrong with it, if anything.
    pub fn validate(&self) -> Result<(), String> {
        let p = self.plate;
        for (what, v) in [("width", p.width), ("depth", p.depth), ("height", p.height)] {
            if !(v.is_finite() && v > 0.0) {
                return Err(format!("the plate {what} must be above 0 mm, not {v}"));
            }
        }
        for (i, f) in self.filaments.iter().enumerate() {
            if f.slot != i as u32 + 1 {
                return Err(format!("filament {} has slot {}", i + 1, f.slot));
            }
            parse_colour(&f.colour)?;
        }
        if self.filaments.len() > MAX_SLOTS as usize {
            return Err(format!("more than {MAX_SLOTS} filament slots"));
        }
        crate::regions::validate(&self.regions, &self.interfaces)?;
        self.layers.validate()?;
        for (i, sp) in self.plates.iter().enumerate() {
            if sp.number == 0 || sp.number > MAX_PLATES {
                return Err(format!(
                    "plate number {} is not valid: plates are 1 to {MAX_PLATES}",
                    sp.number
                ));
            }
            if self.plates[..i].iter().any(|o| o.number == sp.number) {
                return Err(format!("plate {} is listed twice", sp.number));
            }
            if let Some(b) = &sp.bed {
                for (what, v) in [("width", b.width), ("depth", b.depth), ("height", b.height)] {
                    if !(v.is_finite() && v > 0.0) {
                        return Err(format!(
                            "the bed of plate {} has {what} {v}: it must be above 0 mm",
                            sp.number
                        ));
                    }
                }
            }
        }
        for b in &self.bodies {
            if !self.has_plate(b.plate) {
                return Err(format!(
                    "the body `{}` is on plate {}, which does not exist",
                    b.body, b.plate
                ));
            }
        }
        for (i, b) in self.bodies.iter().enumerate() {
            if self.bodies[..i].iter().any(|o| o.body == b.body) {
                return Err(format!("the body `{}` is listed twice", b.body));
            }
            if b.slot == 0 || b.slot > MAX_SLOTS {
                return Err(format!(
                    "the body `{}` has slot {}: slots are 1 to {MAX_SLOTS}",
                    b.body, b.slot
                ));
            }
            if !(b.scale.is_finite() && (SCALE_RANGE.0..=SCALE_RANGE.1).contains(&b.scale)) {
                return Err(format!(
                    "the scale of the body `{}` is {}: it must be from {} to {}",
                    b.body, b.scale, SCALE_RANGE.0, SCALE_RANGE.1
                ));
            }
            if !is_rotation(&b.rotation) {
                return Err(format!(
                    "the turn of the body `{}` is not a rotation",
                    b.body
                ));
            }
            if let Some(at) = b.at
                && !(at[0].is_finite() && at[1].is_finite())
            {
                return Err(format!(
                    "the place of the body `{}` is not a number",
                    b.body
                ));
            }
        }
        crate::support::model::validate_all(&self.supports)?;
        crate::bottom::validate(&self.chamfer_brims, &self.rafts)?;
        crate::cavity::validate(&self.cavities)?;
        Ok(())
    }

    /// The plate numbers, ascending; plate 1 is always there.
    pub fn plate_numbers(&self) -> Vec<u32> {
        let mut n: Vec<u32> = std::iter::once(1)
            .chain(self.plates.iter().map(|p| p.number))
            .collect();
        n.sort_unstable();
        n.dedup();
        n
    }

    pub fn has_plate(&self, number: u32) -> bool {
        number == 1 || self.plates.iter().any(|p| p.number == number)
    }

    /// The bed of a plate: its own when it has one, else plate 1's (the recipe's `plate`).
    pub fn bed_of(&self, number: u32) -> Plate {
        if number == 1 {
            return self.plate;
        }
        self.plates
            .iter()
            .find(|p| p.number == number)
            .and_then(|p| p.bed)
            .unwrap_or(self.plate)
    }

    /// Whether the plate has a bed of its own (plate 1 always counts as the reference).
    pub fn has_own_bed(&self, number: u32) -> bool {
        number != 1
            && self
                .plates
                .iter()
                .any(|p| p.number == number && p.bed.is_some())
    }

    /// The plate a body stands on.
    pub fn plate_of(&self, body: &str) -> u32 {
        self.bodies
            .iter()
            .find(|b| b.body == body)
            .map_or(1, |b| b.plate)
    }

    /// The plan of a body (as it is when nothing has been said about it, when not listed).
    pub fn plan(&self, body: &str) -> BodyPlan {
        self.bodies
            .iter()
            .find(|b| b.body == body)
            .cloned()
            .unwrap_or_else(|| BodyPlan::new(body))
    }

    /// The sculpt skin that hangs on this body in the document, if any (the first one).
    pub fn skin_of(&self, body: &str) -> Option<&str> {
        self.skins
            .iter()
            .find(|(b, _)| b == body)
            .map(|(_, s)| s.as_str())
    }

    /// The sculpt whose shape is printed for this body: it has a skin and `use_sculpt` is on.
    pub fn sculpt_printed(&self, body: &str) -> Option<&str> {
        self.skin_of(body).filter(|_| self.plan(body).use_sculpt)
    }

    /// The plan of a body to change; it is listed from now on.
    pub fn plan_mut(&mut self, body: &str) -> &mut BodyPlan {
        let at = match self.bodies.iter().position(|b| b.body == body) {
            Some(i) => i,
            None => {
                self.bodies.push(BodyPlan::new(body));
                self.bodies.len() - 1
            }
        };
        &mut self.bodies[at]
    }

    /// Make sure slots 1 ..= `slot` exist.
    pub fn ensure_slot(&mut self, slot: u32) {
        while (self.filaments.len() as u32) < slot {
            let next = self.filaments.len() as u32 + 1;
            self.filaments.push(default_filament(next));
        }
    }

    /// The display colour of a slot (the default one when the slot is not listed).
    pub fn colour_of(&self, slot: u32) -> String {
        self.filaments
            .get(slot.max(1) as usize - 1)
            .map_or_else(|| default_filament(slot).colour, |f| f.colour.clone())
    }
}

/// `#RRGGBB` (or `RRGGBB`) as red, green, blue.
pub fn parse_colour(text: &str) -> Result<[u8; 3], String> {
    let t = text.trim();
    let hex = t.strip_prefix('#').unwrap_or(t);
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "`{text}` is not a colour: write it as #RRGGBB, for example #D62828"
        ));
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|e| e.to_string());
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// The colour as `#RRGGBB` in capitals.
pub fn colour_text(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

// ---------------------------------------------------------------------------------------
// Rotations
// ---------------------------------------------------------------------------------------

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: V3) -> Option<V3> {
    let l = norm(a);
    (l.is_finite() && l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

pub fn mul(a: &M3, b: &M3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

pub fn apply(m: &M3, p: V3) -> V3 {
    [dot(m[0], p), dot(m[1], p), dot(m[2], p)]
}

pub fn transpose(m: &M3) -> M3 {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

fn det(m: &M3) -> f64 {
    dot(m[0], cross(m[1], m[2]))
}

/// Orthonormal with determinant +1, within round-off.
pub fn is_rotation(m: &M3) -> bool {
    if m.iter().flatten().any(|v| !v.is_finite()) {
        return false;
    }
    let p = mul(m, &transpose(m));
    let off = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| (p[i][j] - if i == j { 1.0 } else { 0.0 }).abs())
        .fold(0.0, f64::max);
    off < 1e-6 && (det(m) - 1.0).abs() < 1e-6
}

/// The turn by `deg` degrees about the unit axis `a` (right hand), by Rodrigues' formula.
pub fn axis_angle(a: V3, deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    let t = 1.0 - c;
    let [x, y, z] = a;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

/// The turn about X by `rx`, then about Y by `ry`, then about Z by `rz` (degrees, axes of the
/// plate): `Rz Ry Rx`.
pub fn from_angles(r: V3) -> M3 {
    let rx = axis_angle([1.0, 0.0, 0.0], r[0]);
    let ry = axis_angle([0.0, 1.0, 0.0], r[1]);
    let rz = axis_angle([0.0, 0.0, 1.0], r[2]);
    mul(&rz, &mul(&ry, &rx))
}

/// The smallest turn that takes the unit direction `from` to the unit direction `to`. Opposite
/// directions are turned half round an axis square to them.
pub fn turn_onto(from: V3, to: V3) -> M3 {
    let c = dot(from, to).clamp(-1.0, 1.0);
    let axis = cross(from, to);
    match unit(axis) {
        Some(a) if norm(axis) > 1e-9 => axis_angle(a, c.acos().to_degrees()),
        _ if c > 0.0 => IDENTITY,
        _ => {
            // half a turn about any axis square to `from`: X unless `from` is close to X
            let helper = if from[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let a = unit(cross(from, helper)).unwrap_or([0.0, 0.0, 1.0]);
            axis_angle(a, 180.0)
        }
    }
}

/// The rotation after laying a body flat on a face: `rotation` turned further so that the face's
/// outward normal `normal` (in the body's own coordinates) points straight down.
pub fn lay_flat(rotation: &M3, normal: V3) -> Option<M3> {
    let n = unit(apply(rotation, unit(normal)?))?;
    Some(mul(&turn_onto(n, [0.0, 0.0, -1.0]), rotation))
}

/// The rotation made exact again (Gram-Schmidt on the rows), so round-off does not build up
/// over many turns.
pub fn orthonormal(m: &M3) -> M3 {
    let r0 = unit(m[0]).unwrap_or([1.0, 0.0, 0.0]);
    let r1 = unit({
        let d = dot(m[1], r0);
        [
            m[1][0] - d * r0[0],
            m[1][1] - d * r0[1],
            m[1][2] - d * r0[2],
        ]
    })
    .unwrap_or([0.0, 1.0, 0.0]);
    let r2 = cross(r0, r1);
    [r0, r1, r2]
}

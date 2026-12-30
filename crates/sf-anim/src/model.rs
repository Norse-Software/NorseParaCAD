//! The animation model: a timeline with tracks, and keyframes on the tracks. Pure data and
//! arithmetic, no document and no commands, so every rule can be tested with numbers.
//!
//! Decisions (also in the descriptions of the commands):
//!
//! - Time is in seconds, from 0 to `duration`. A key outside that range is refused (make the
//!   animation longer with `anim.set_timing` first); shortening the animation below its last
//!   key is refused too.
//! - Before the first key of a track the value holds the first key's value, and after the last
//!   key it holds the last key's value.
//! - The easing of a key shapes the stretch from that key to the next one.
//! - Frames: frame `k` (counting from 1) is at time `(k - 1) / fps`, and the last frame is at
//!   the end, so a 2 second animation at 30 fps has 61 frames.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Two keys closer in time than this (seconds) are the same key.
pub const TIME_EPS: f64 = 1e-6;

const PROJECTION_MIX: &str = "All keys of the camera track must be perspective (`fov_deg`) or all parallel (`ortho_height`).";

/// The longest animation.
pub const MAX_DURATION: f64 = 3600.0;

/// How the value moves between two keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    /// A constant speed.
    #[default]
    Linear,
    /// Slow start, fast end: `u^2`.
    EaseIn,
    /// Fast start, slow end: `1 - (1 - u)^2`.
    EaseOut,
    /// Slow at both ends: `2u^2` for the first half, `1 - 2(1 - u)^2` for the second.
    EaseInOut,
    /// The value jumps to the next key's value when the next key is reached.
    Step,
}

impl Easing {
    /// The shaped fraction for a fraction `u` of the way from 0 to 1.
    pub fn apply(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Easing::Linear => u,
            Easing::EaseIn => u * u,
            Easing::EaseOut => 1.0 - (1.0 - u) * (1.0 - u),
            Easing::EaseInOut => {
                if u < 0.5 {
                    2.0 * u * u
                } else {
                    1.0 - 2.0 * (1.0 - u) * (1.0 - u)
                }
            }
            Easing::Step => {
                if u >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// What a track animates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// The camera of the pictures: eye, target, up and fov or ortho_height.
    Camera,
    /// A parameter of the document, by name (a number).
    Parameter { name: String },
    /// A joint of an assembly, by name: degrees for a turning joint, millimetres for a slider.
    Joint { name: String },
    /// An exploded view of an assembly, by name: how far it has played, 0 to 1.
    Explode { name: String },
    /// The weight of a sculpt layer, 0 to 1. `sculpt` may be left out when the document has one.
    SculptLayerWeight {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sculpt: Option<String>,
        layer: String,
    },
    /// The sun of the lighting: azimuth, elevation and strength together (one track).
    LightSun,
    /// One of the lamps of the lighting (0 to 3): its position and strength together.
    LightPoint { index: u32 },
    /// The exposure of the pictures in stops, -4 to 4.
    Exposure,
    /// A camera with a name, besides the main one (`camera`): the same value as the main camera.
    /// Cuts (`Animation::cuts`) say which camera the pictures are taken from at a time.
    NamedCamera { name: String },
    /// Whether a component of an assembly is shown: 1 shown, 0 hidden. It always jumps at the
    /// next key (whatever the easing says).
    ComponentVisible { name: String },
    /// How solid a component of an assembly is drawn, 0.05 (faint) to 1 (solid).
    ComponentOpacity { name: String },
    /// Where a component of an assembly stands: its origin and its turn from the drawn
    /// orientation (as `assembly.move`).
    ComponentPlace { name: String },
}

/// The faintest a component can be drawn (as `assembly.transparency`).
pub const MIN_OPACITY: f64 = 0.05;

/// The most lamps a picture has (the same limit as `lighting.lights` of the renderer).
pub const MAX_LAMPS: u32 = 4;

impl Target {
    pub fn describe(&self) -> String {
        match self {
            Target::Camera => "camera".to_owned(),
            Target::Parameter { name } => format!("parameter `{name}`"),
            Target::Joint { name } => format!("joint `{name}`"),
            Target::Explode { name } => format!("exploded view `{name}`"),
            Target::SculptLayerWeight {
                sculpt: None,
                layer,
            } => {
                format!("sculpt layer `{layer}`")
            }
            Target::SculptLayerWeight {
                sculpt: Some(s),
                layer,
            } => format!("layer `{layer}` of sculpt `{s}`"),
            Target::LightSun => "sun".to_owned(),
            Target::LightPoint { index } => format!("lamp {index}"),
            Target::Exposure => "exposure".to_owned(),
            Target::NamedCamera { name } => format!("camera `{name}`"),
            Target::ComponentVisible { name } => format!("visibility of component `{name}`"),
            Target::ComponentOpacity { name } => format!("opacity of component `{name}`"),
            Target::ComponentPlace { name } => format!("place of component `{name}`"),
        }
    }

    /// True for the main camera and the named ones.
    pub fn is_camera(&self) -> bool {
        matches!(self, Target::Camera | Target::NamedCamera { .. })
    }

    /// True for what travels through space, so that `constant_speed` means something: cameras
    /// (their eye), lamps and component places (their position).
    pub fn travels(&self) -> bool {
        matches!(
            self,
            Target::Camera
                | Target::NamedCamera { .. }
                | Target::LightPoint { .. }
                | Target::ComponentPlace { .. }
        )
    }

    /// The range a number for this target must be in.
    pub fn range(&self) -> Option<(f64, f64)> {
        match self {
            Target::Explode { .. } | Target::SculptLayerWeight { .. } => Some((0.0, 1.0)),
            Target::Exposure => Some((-4.0, 4.0)),
            Target::ComponentVisible { .. } => Some((0.0, 1.0)),
            Target::ComponentOpacity { .. } => Some((MIN_OPACITY, 1.0)),
            _ => None,
        }
    }
}

/// How the eye travels from a camera key to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CameraPath {
    /// The eye goes in a straight line (it can cut through the model on the way).
    #[default]
    Straight,
    /// The eye keeps swinging round the target: the direction from the target turns along the
    /// great circle between the two directions and the distance changes steadily.
    Orbit,
}

impl CameraPath {
    pub fn is_straight(&self) -> bool {
        *self == CameraPath::Straight
    }
}

/// A camera as a key holds it. Exactly one of `fov_deg` (perspective) and `ortho_height`
/// (parallel view) is set; `up` is a unit vector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraValue {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub up: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ortho_height: Option<f64>,
    /// How the eye goes from this key to the next (the path of the key it leaves).
    #[serde(default, skip_serializing_if = "CameraPath::is_straight")]
    pub path: CameraPath,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The eye of a camera that swings round its target: `from` and `to` are the eye relative to the
/// target, `e` the shaped fraction. Directions turn along the great circle, distances mix
/// steadily. Opposite or equal directions have no one great circle: a straight line then.
pub fn orbit_offset(from: [f64; 3], to: [f64; 3], e: f64) -> [f64; 3] {
    let (la, lb) = (length(from), length(to));
    if la < 1e-12 || lb < 1e-12 {
        return lerp3(from, to, e);
    }
    let ua = [from[0] / la, from[1] / la, from[2] / la];
    let ub = [to[0] / lb, to[1] / lb, to[2] / lb];
    let theta = dot(ua, ub).clamp(-1.0, 1.0).acos();
    if theta < 1e-9 || std::f64::consts::PI - theta < 1e-6 {
        return lerp3(from, to, e);
    }
    let s = theta.sin();
    let (wa, wb) = (((1.0 - e) * theta).sin() / s, (e * theta).sin() / s);
    let d = lerp(la, lb, e);
    [
        (ua[0] * wa + ub[0] * wb) * d,
        (ua[1] * wa + ub[1] * wb) * d,
        (ua[2] * wa + ub[2] * wb) * d,
    ]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn lerp(a: f64, b: f64, e: f64) -> f64 {
    a + (b - a) * e
}

fn lerp3(a: [f64; 3], b: [f64; 3], e: f64) -> [f64; 3] {
    [
        lerp(a[0], b[0], e),
        lerp(a[1], b[1], e),
        lerp(a[2], b[2], e),
    ]
}

impl CameraValue {
    /// A camera with `up` made a unit vector; refuses what a picture cannot be made from.
    pub fn new(
        eye: [f64; 3],
        target: [f64; 3],
        up: Option<[f64; 3]>,
        fov_deg: Option<f64>,
        ortho_height: Option<f64>,
    ) -> Result<CameraValue, String> {
        let up = up.unwrap_or([0.0, 0.0, 1.0]);
        for (what, v) in [("eye", eye), ("target", target), ("up", up)] {
            if !v.iter().all(|x| x.is_finite()) {
                return Err(format!("The camera's `{what}` must be three numbers."));
            }
        }
        let dir = sub(target, eye);
        if length(dir) < 1e-9 {
            return Err("The camera's eye and target are the same point.".to_owned());
        }
        let n = length(up);
        if n < 1e-9 {
            return Err("The camera's `up` is the zero vector.".to_owned());
        }
        let up = [up[0] / n, up[1] / n, up[2] / n];
        if length(cross(dir, up)) < 1e-9 * length(dir) {
            return Err(
                "The camera's `up` points along the line of sight, so the picture has no sides."
                    .to_owned(),
            );
        }
        let (fov_deg, ortho_height) = match (fov_deg, ortho_height) {
            (Some(_), Some(_)) => {
                return Err(
                    "Give `fov_deg` (perspective) or `ortho_height` (parallel), not both."
                        .to_owned(),
                );
            }
            (None, None) => (Some(35.0), None),
            other => other,
        };
        if let Some(f) = fov_deg
            && !(f.is_finite() && f > 1.0 && f < 170.0)
        {
            return Err(format!(
                "`fov_deg` must be between 1 and 170 degrees, not {f}."
            ));
        }
        if let Some(h) = ortho_height
            && !(h.is_finite() && h > 0.0)
        {
            return Err(format!("`ortho_height` must be above zero, not {h}."));
        }
        Ok(CameraValue {
            eye,
            target,
            up,
            fov_deg,
            ortho_height,
            path: CameraPath::Straight,
        })
    }

    pub fn is_perspective(&self) -> bool {
        self.fov_deg.is_some()
    }

    /// The camera `e` of the way to `other` (eye and target in a straight line, `up` mixed and
    /// made a unit vector again, field of view or height mixed).
    pub fn mix(&self, other: &CameraValue, e: f64) -> CameraValue {
        let up = lerp3(self.up, other.up, e);
        let n = length(up);
        // two opposite ups mix to nothing at the half way: keep the first then
        let up = if n < 1e-9 {
            self.up
        } else {
            [up[0] / n, up[1] / n, up[2] / n]
        };
        let target = lerp3(self.target, other.target, e);
        let eye = match self.path {
            CameraPath::Straight => lerp3(self.eye, other.eye, e),
            CameraPath::Orbit => {
                let o = orbit_offset(sub(self.eye, self.target), sub(other.eye, other.target), e);
                [target[0] + o[0], target[1] + o[1], target[2] + o[2]]
            }
        };
        CameraValue {
            eye,
            target,
            up,
            path: self.path,
            fov_deg: match (self.fov_deg, other.fov_deg) {
                (Some(a), Some(b)) => Some(lerp(a, b, e)),
                _ => None,
            },
            ortho_height: match (self.ortho_height, other.ortho_height) {
                (Some(a), Some(b)) => Some(lerp(a, b, e)),
                _ => None,
            },
        }
    }
}

/// The sun as a key holds it (all three together, ranges as for `lighting.sun`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SunValue {
    /// Compass direction seen from above, 0 to 360: 0 towards +Y, 90 towards +X.
    pub azimuth_deg: f64,
    /// Height above the horizon, 0 to 90.
    pub elevation_deg: f64,
    /// Strength, 0 to 10.
    pub intensity: f64,
}

impl SunValue {
    /// Each number moves in a straight line (the azimuth too: 350 to 10 goes the long way
    /// round, through 180; key 350, 360 and 370 is not allowed, so use two keys for a turn).
    pub fn mix(&self, o: &SunValue, e: f64) -> SunValue {
        SunValue {
            azimuth_deg: lerp(self.azimuth_deg, o.azimuth_deg, e),
            elevation_deg: lerp(self.elevation_deg, o.elevation_deg, e),
            intensity: lerp(self.intensity, o.intensity, e),
        }
    }
}

/// A lamp as a key holds it: where it is and how strong.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PointValue {
    /// Millimetres.
    pub position: [f64; 3],
    /// 0 to 100 (the lamp `intensity` of `lighting.lights`).
    pub strength: f64,
}

impl PointValue {
    pub fn mix(&self, o: &PointValue, e: f64) -> PointValue {
        PointValue {
            position: lerp3(self.position, o.position, e),
            strength: lerp(self.strength, o.strength, e),
        }
    }
}

fn z_axis() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Where a component stands, as a key holds it: its origin in millimetres and its turn from the
/// drawn orientation, `angle_deg` counter-clockwise about `axis` (as `assembly.move`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceValue {
    pub position: [f64; 3],
    /// The axis of the turn (+Z when left out); need not be a unit vector.
    #[serde(default = "z_axis")]
    pub axis: [f64; 3],
    /// Degrees (0 when left out).
    #[serde(default)]
    pub angle_deg: f64,
}

/// A unit quaternion (w, x, y, z) for a turn of `angle_deg` about `axis`.
pub fn quaternion(axis: [f64; 3], angle_deg: f64) -> [f64; 4] {
    let n = length(axis);
    if n < 1e-12 || angle_deg == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let h = angle_deg.to_radians() / 2.0;
    let s = h.sin() / n;
    [h.cos(), axis[0] * s, axis[1] * s, axis[2] * s]
}

/// The turn `e` of the way from `a` to `b` along the shortest arc (spherical interpolation).
pub fn slerp(a: [f64; 4], b: [f64; 4], e: f64) -> [f64; 4] {
    let mut b = b;
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    let (wa, wb) = if d > 1.0 - 1e-12 {
        (1.0 - e, e)
    } else {
        let th = d.min(1.0).acos();
        let s = th.sin();
        (((1.0 - e) * th).sin() / s, (e * th).sin() / s)
    };
    let q = [
        a[0] * wa + b[0] * wb,
        a[1] * wa + b[1] * wb,
        a[2] * wa + b[2] * wb,
        a[3] * wa + b[3] * wb,
    ];
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}

/// The axis (a unit vector) and angle in degrees (0 to 180) of a unit quaternion; no turn is
/// 0 degrees about +Z.
pub fn axis_angle(q: [f64; 4]) -> ([f64; 3], f64) {
    let q = if q[0] < 0.0 {
        [-q[0], -q[1], -q[2], -q[3]]
    } else {
        q
    };
    let v = [q[1], q[2], q[3]];
    let s = length(v);
    if s < 1e-12 {
        return ([0.0, 0.0, 1.0], 0.0);
    }
    let angle = 2.0 * s.atan2(q[0]);
    ([v[0] / s, v[1] / s, v[2] / s], angle.to_degrees())
}

impl PlaceValue {
    /// The position in a straight line, the turn along the shortest arc between the two.
    pub fn mix(&self, o: &PlaceValue, e: f64) -> PlaceValue {
        if e <= 0.0 {
            return *self;
        }
        if e >= 1.0 {
            return *o;
        }
        let q = slerp(
            quaternion(self.axis, self.angle_deg),
            quaternion(o.axis, o.angle_deg),
            e,
        );
        let (axis, angle_deg) = axis_angle(q);
        PlaceValue {
            position: lerp3(self.position, o.position, e),
            axis,
            angle_deg,
        }
    }
}

/// The value of a key: a number, a camera for the camera track, a sun or a lamp.
///
/// Read by hand (a number, or an object for a camera): the workspace's JSON library keeps
/// numbers in a form that untagged enums cannot read.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[serde(try_from = "serde_json::Value")]
pub enum KeyValue {
    Number(f64),
    Camera(CameraValue),
    Sun(SunValue),
    Point(PointValue),
    Place(PlaceValue),
}

impl TryFrom<serde_json::Value> for KeyValue {
    type Error = String;

    fn try_from(v: serde_json::Value) -> Result<Self, String> {
        if let Some(x) = v.as_f64() {
            return Ok(KeyValue::Number(x));
        }
        let bad = |e: serde_json::Error| {
            format!("a key value is a number, a camera, a sun or a lamp: {e}")
        };
        if v.get("azimuth_deg").is_some() {
            return serde_json::from_value::<SunValue>(v)
                .map(KeyValue::Sun)
                .map_err(bad);
        }
        if v.get("strength").is_some() {
            return serde_json::from_value::<PointValue>(v)
                .map(KeyValue::Point)
                .map_err(bad);
        }
        if v.get("position").is_some() {
            return serde_json::from_value::<PlaceValue>(v)
                .map(KeyValue::Place)
                .map_err(bad);
        }
        serde_json::from_value::<CameraValue>(v)
            .map(KeyValue::Camera)
            .map_err(bad)
    }
}

impl KeyValue {
    fn mix(&self, other: &KeyValue, e: f64) -> KeyValue {
        match (self, other) {
            (KeyValue::Number(a), KeyValue::Number(b)) => KeyValue::Number(lerp(*a, *b, e)),
            (KeyValue::Camera(a), KeyValue::Camera(b)) => KeyValue::Camera(a.mix(b, e)),
            (KeyValue::Sun(a), KeyValue::Sun(b)) => KeyValue::Sun(a.mix(b, e)),
            (KeyValue::Point(a), KeyValue::Point(b)) => KeyValue::Point(a.mix(b, e)),
            (KeyValue::Place(a), KeyValue::Place(b)) => KeyValue::Place(a.mix(b, e)),
            // a track holds one kind of value (checked when a key is set); keep the first
            _ => *self,
        }
    }

    /// The numbers a smooth curve runs through: a number; a camera's eye, target and fov (or
    /// height); a sun's three numbers; a lamp's position and strength; a component's position.
    /// The `up` of a camera and the turn of a component are not on the curve (they keep the
    /// eased mix).
    pub fn coords(&self) -> Vec<f64> {
        match self {
            KeyValue::Number(x) => vec![*x],
            KeyValue::Camera(c) => {
                let mut v = Vec::with_capacity(7);
                v.extend_from_slice(&c.eye);
                v.extend_from_slice(&c.target);
                v.push(c.fov_deg.or(c.ortho_height).unwrap_or(0.0));
                v
            }
            KeyValue::Sun(s) => vec![s.azimuth_deg, s.elevation_deg, s.intensity],
            KeyValue::Point(p) => vec![p.position[0], p.position[1], p.position[2], p.strength],
            KeyValue::Place(p) => p.position.to_vec(),
        }
    }

    /// Put back numbers from [`KeyValue::coords`]; `keep_eye` leaves a camera's eye as it is
    /// (an orbiting eye has its own path).
    fn set_coords(&mut self, c: &[f64], keep_eye: bool) {
        match self {
            KeyValue::Number(x) => *x = c[0],
            KeyValue::Camera(cam) => {
                if !keep_eye {
                    cam.eye = [c[0], c[1], c[2]];
                }
                cam.target = [c[3], c[4], c[5]];
                if cam.fov_deg.is_some() {
                    cam.fov_deg = Some(c[6]);
                } else if cam.ortho_height.is_some() {
                    cam.ortho_height = Some(c[6]);
                }
            }
            KeyValue::Sun(s) => {
                s.azimuth_deg = c[0];
                s.elevation_deg = c[1];
                s.intensity = c[2];
            }
            KeyValue::Point(p) => {
                p.position = [c[0], c[1], c[2]];
                p.strength = c[3];
            }
            KeyValue::Place(p) => p.position = [c[0], c[1], c[2]],
        }
    }

    /// The point that travels (for `constant_speed`): a camera's eye, a lamp's or component's
    /// position.
    pub fn travelling_point(&self) -> Option<[f64; 3]> {
        match self {
            KeyValue::Camera(c) => Some(c.eye),
            KeyValue::Point(p) => Some(p.position),
            KeyValue::Place(p) => Some(p.position),
            _ => None,
        }
    }

    /// Keep a value a smooth curve has carried past a limit inside what its target allows.
    fn clamp_for(&mut self, target: &Target) {
        match self {
            KeyValue::Number(x) => {
                if let Some((lo, hi)) = target.range() {
                    *x = x.clamp(lo, hi);
                }
            }
            KeyValue::Camera(c) => {
                if let Some(f) = c.fov_deg.as_mut() {
                    *f = f.clamp(1.0 + 1e-6, 170.0 - 1e-6);
                }
                if let Some(h) = c.ortho_height.as_mut() {
                    *h = h.max(1e-6);
                }
            }
            KeyValue::Sun(s) => {
                s.azimuth_deg = s.azimuth_deg.clamp(0.0, 360.0);
                s.elevation_deg = s.elevation_deg.clamp(0.0, 90.0);
                s.intensity = s.intensity.clamp(0.0, 10.0);
            }
            KeyValue::Point(p) => p.strength = p.strength.clamp(0.0, 100.0),
            KeyValue::Place(_) => {}
        }
    }
}

/// The cubic Hermite curve between `p0` (tangent `m0`) and `p1` (tangent `m1`) over a stretch
/// of `h` seconds, at the fraction `s` (0 to 1):
/// `(2s^3 - 3s^2 + 1) p0 + (s^3 - 2s^2 + s) h m0 + (-2s^3 + 3s^2) p1 + (s^3 - s^2) h m1`.
pub fn hermite(p0: f64, m0: f64, p1: f64, m1: f64, h: f64, s: f64) -> f64 {
    let (s2, s3) = (s * s, s * s * s);
    (2.0 * s3 - 3.0 * s2 + 1.0) * p0
        + (s3 - 2.0 * s2 + s) * h * m0
        + (-2.0 * s3 + 3.0 * s2) * p1
        + (s3 - s2) * h * m1
}

/// How a track runs between its keys, besides the easing of each key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct TrackOptions {
    /// A smooth curve through the keys (Catmull-Rom: the slope at a key is the line from the
    /// key before to the key after, divided by their time apart; at the first and last key the
    /// line to the one neighbour) instead of straight lines from key to key. The camera's `up`
    /// and a component's turn keep the eased mix; an orbiting eye keeps its orbit.
    #[serde(default, skip_serializing_if = "is_false")]
    pub smooth: bool,
    /// Only for what travels (cameras, lamps, component places): from the first key to the
    /// last the point moves at one speed along its whole path, whatever the times of the keys
    /// between; the easing of the first key shapes the whole run, the other easings are not
    /// used. A path of no length keeps the times of the keys.
    #[serde(default, skip_serializing_if = "is_false")]
    pub constant_speed: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl TrackOptions {
    pub fn is_default(&self) -> bool {
        *self == TrackOptions::default()
    }
}

/// How many straight pieces each stretch of a path is measured in for `constant_speed`.
pub const ARC_STEPS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Seconds from the start.
    pub time: f64,
    pub value: KeyValue,
    #[serde(default)]
    pub easing: Easing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub target: Target,
    /// Sorted by time, no two at the same time.
    pub keys: Vec<Key>,
    /// Smooth curve and constant speed (both off by default).
    #[serde(default, skip_serializing_if = "TrackOptions::is_default")]
    pub options: TrackOptions,
}

impl Track {
    /// An empty track for `target` with the default options.
    pub fn new(target: Target) -> Track {
        Track {
            target,
            keys: Vec::new(),
            options: TrackOptions::default(),
        }
    }

    /// The slope of the smooth curve at key `k`, per second, for each of the numbers of
    /// [`KeyValue::coords`].
    fn tangent(&self, k: usize) -> Vec<f64> {
        let n = self.keys.len();
        let (lo, hi) = (k.saturating_sub(1), (k + 1).min(n - 1));
        let (a, b) = (self.keys[lo].value.coords(), self.keys[hi].value.coords());
        let dt = self.keys[hi].time - self.keys[lo].time;
        a.iter()
            .zip(&b)
            .map(|(x, y)| if dt > 0.0 { (y - x) / dt } else { 0.0 })
            .collect()
    }

    /// The value on the stretch from key `i` to key `i + 1` at the shaped fraction `s`.
    pub fn value_at(&self, i: usize, s: f64) -> KeyValue {
        let (a, b) = (&self.keys[i], &self.keys[i + 1]);
        if s <= 0.0 {
            return a.value;
        }
        if s >= 1.0 {
            return b.value;
        }
        let mut v = a.value.mix(&b.value, s);
        if self.options.smooth {
            let (pa, pb) = (a.value.coords(), b.value.coords());
            let (ma, mb) = (self.tangent(i), self.tangent(i + 1));
            let h = b.time - a.time;
            let c: Vec<f64> = (0..pa.len())
                .map(|j| hermite(pa[j], ma[j], pb[j], mb[j], h, s))
                .collect();
            let keep_eye =
                matches!(&a.value, KeyValue::Camera(cam) if cam.path == CameraPath::Orbit);
            v.set_coords(&c, keep_eye);
            v.clamp_for(&self.target);
        }
        v
    }

    /// The stretch and plain fraction of time `t` (strictly between the first and last key).
    fn stretch(&self, t: f64) -> Option<(usize, f64)> {
        let at = self.keys.iter().rposition(|k| k.time <= t)?;
        if at + 1 >= self.keys.len() {
            return None;
        }
        let (a, b) = (&self.keys[at], &self.keys[at + 1]);
        Some((at, (t - a.time) / (b.time - a.time)))
    }

    /// The length of the path the travelling point takes, measured along every stretch in
    /// [`ARC_STEPS`] straight pieces: (stretch, fraction, length so far) at each piece's end,
    /// starting with (0, 0, 0).
    pub fn arc_table(&self) -> Vec<(usize, f64, f64)> {
        let mut table = vec![(0, 0.0, 0.0)];
        let Some(mut prev) = self.keys.first().and_then(|k| k.value.travelling_point()) else {
            return table;
        };
        let mut total = 0.0;
        for i in 0..self.keys.len().saturating_sub(1) {
            for j in 1..=ARC_STEPS {
                let s = j as f64 / ARC_STEPS as f64;
                let Some(p) = self.value_at(i, s).travelling_point() else {
                    continue;
                };
                total += length(sub(p, prev));
                prev = p;
                table.push((i, s, total));
            }
        }
        table
    }

    fn sample_constant_speed(&self, t: f64) -> Option<KeyValue> {
        let (first, last) = (self.keys.first()?, self.keys.last()?);
        let table = self.arc_table();
        let total = table.last()?.2;
        if total < 1e-12 {
            return None;
        }
        let f = first
            .easing
            .apply((t - first.time) / (last.time - first.time));
        let want = f * total;
        let j = table.iter().position(|e| e.2 >= want)?.max(1);
        let (p, q) = (table[j - 1], table[j]);
        // the piece starts at the end of the previous one: at fraction 0 of a new stretch
        let s0 = if p.0 == q.0 { p.1 } else { 0.0 };
        let r = if q.2 - p.2 > 0.0 {
            (want - p.2) / (q.2 - p.2)
        } else {
            0.0
        };
        Some(self.value_at(q.0, s0 + (q.1 - s0) * r))
    }

    /// The value at time `t`: the first key's value before it, the last key's after it.
    pub fn sample(&self, t: f64) -> Option<KeyValue> {
        let first = self.keys.first()?;
        let last = self.keys.last()?;
        if t <= first.time {
            return Some(first.value);
        }
        if t >= last.time {
            return Some(last.value);
        }
        if self.options.constant_speed
            && self.target.travels()
            && let Some(v) = self.sample_constant_speed(t)
        {
            return Some(v);
        }
        let (at, u) = self.stretch(t)?;
        let easing = if matches!(self.target, Target::ComponentVisible { .. }) {
            Easing::Step
        } else {
            self.keys[at].easing
        };
        Some(self.value_at(at, easing.apply(u)))
    }
}

/// A cut: from `time` on, the pictures are taken from `camera` (a named camera) or, when it is
/// left out, the main camera.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub time: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
}

impl Cut {
    /// The track of the camera this cut names.
    pub fn target(&self) -> Target {
        match &self.camera {
            Some(n) => Target::NamedCamera { name: n.clone() },
            None => Target::Camera,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub name: String,
    /// Frames per second, 1 to 120.
    pub fps: u32,
    /// Seconds, above 0 and at most 3600.
    pub duration: f64,
    pub tracks: Vec<Track>,
    /// Which camera the pictures are taken from, from which time on (sorted by time, one per
    /// time). Without cuts it is the main camera or, without one, the first named camera.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<Cut>,
}

pub fn check_fps(fps: u32) -> Result<u32, String> {
    if (1..=120).contains(&fps) {
        Ok(fps)
    } else {
        Err(format!("`fps` must be from 1 to 120, not {fps}."))
    }
}

pub fn check_duration(d: f64) -> Result<f64, String> {
    if d.is_finite() && d > 0.0 && d <= MAX_DURATION {
        Ok(d)
    } else {
        Err(format!(
            "`duration` must be above 0 and at most {MAX_DURATION} seconds, not {d}."
        ))
    }
}

fn in_range(what: &str, name: &str, x: f64, lo: f64, hi: f64) -> Result<(), String> {
    if x.is_finite() && (lo..=hi).contains(&x) {
        Ok(())
    } else {
        Err(format!(
            "The {what}'s `{name}` must be between {lo} and {hi}, not {x}."
        ))
    }
}

/// Check that a value suits a target (a camera for the camera, a sun for the sun, a lamp for a
/// lamp, a number in range for the rest).
pub fn check_value(target: &Target, v: &KeyValue) -> Result<(), String> {
    match (target, v) {
        (Target::Camera | Target::NamedCamera { .. }, KeyValue::Camera(c)) => {
            if let Target::NamedCamera { name } = target
                && name.trim().is_empty()
            {
                return Err("A named camera needs a name.".to_owned());
            }
            CameraValue::new(c.eye, c.target, Some(c.up), c.fov_deg, c.ortho_height).map(|_| ())
        }
        (Target::Camera | Target::NamedCamera { .. }, _) => Err(
            "The camera needs a value like {\"eye\": [..], \"target\": [..]}.".to_owned(),
        ),
        (Target::ComponentPlace { .. }, KeyValue::Place(p)) => {
            if !p.position.iter().chain(&p.axis).all(|x| x.is_finite()) || !p.angle_deg.is_finite() {
                return Err("A component place needs three numbers for `position` and `axis`, and an `angle_deg`.".to_owned());
            }
            if length(p.axis) < 1e-12 && p.angle_deg != 0.0 {
                return Err("The `axis` of a component's turn is the zero vector.".to_owned());
            }
            Ok(())
        }
        (Target::ComponentPlace { .. }, _) => Err(
            "A component place needs a value like {\"position\": [x, y, z], \"axis\": [0, 0, 1], \"angle_deg\": 0}.".to_owned(),
        ),
        (Target::LightSun, KeyValue::Sun(s)) => {
            in_range("sun", "azimuth_deg", s.azimuth_deg, 0.0, 360.0)?;
            in_range("sun", "elevation_deg", s.elevation_deg, 0.0, 90.0)?;
            in_range("sun", "intensity", s.intensity, 0.0, 10.0)
        }
        (Target::LightSun, _) => Err(
            "The sun needs a value like {\"azimuth_deg\": 90, \"elevation_deg\": 45, \"intensity\": 1}."
                .to_owned(),
        ),
        (Target::LightPoint { index }, KeyValue::Point(p)) => {
            if *index >= MAX_LAMPS {
                return Err(format!(
                    "A lamp `index` is from 0 to {}, not {index}.",
                    MAX_LAMPS - 1
                ));
            }
            if !p.position.iter().all(|x| x.is_finite()) {
                return Err("The lamp's `position` must be three numbers.".to_owned());
            }
            in_range("lamp", "strength", p.strength, 0.0, 100.0)
        }
        (Target::LightPoint { .. }, _) => Err(
            "A lamp needs a value like {\"position\": [x, y, z], \"strength\": 1}.".to_owned(),
        ),
        (t, KeyValue::Camera(_) | KeyValue::Sun(_) | KeyValue::Point(_) | KeyValue::Place(_)) => Err(format!(
            "The {} needs a number as its value.",
            t.describe()
        )),
        (t, KeyValue::Number(x)) => {
            if !x.is_finite() {
                return Err(format!(
                    "The value for the {} must be a number.",
                    t.describe()
                ));
            }
            if let Some((lo, hi)) = t.range()
                && !(lo..=hi).contains(x)
            {
                return Err(format!(
                    "The value for the {} must be between {lo} and {hi}, not {x}.",
                    t.describe()
                ));
            }
            if matches!(t, Target::ComponentVisible { .. }) && *x != 0.0 && *x != 1.0 {
                return Err(format!(
                    "The value for the {} is 1 (shown) or 0 (hidden), not {x}.",
                    t.describe()
                ));
            }
            Ok(())
        }
    }
}

impl Animation {
    pub fn new(name: &str, fps: u32, duration: f64) -> Result<Animation, String> {
        if name.trim().is_empty() {
            return Err("The animation name is empty.".to_owned());
        }
        Ok(Animation {
            name: name.to_owned(),
            fps: check_fps(fps)?,
            duration: check_duration(duration)?,
            tracks: Vec::new(),
            cuts: Vec::new(),
        })
    }

    /// The number of frames, counting the first (time 0) and the last (at the end, even when
    /// the length is not a whole number of frames).
    pub fn frame_count(&self) -> u32 {
        (self.duration * f64::from(self.fps) - 1e-9).ceil() as u32 + 1
    }

    /// The time of frame `n`, counting from 1.
    pub fn frame_time(&self, n: u32) -> f64 {
        (f64::from(n.saturating_sub(1)) / f64::from(self.fps)).min(self.duration)
    }

    pub fn track(&self, target: &Target) -> Option<&Track> {
        self.tracks.iter().find(|t| &t.target == target)
    }

    pub fn key_count(&self) -> usize {
        self.tracks.iter().map(|t| t.keys.len()).sum()
    }

    /// Put a key on the track of `target` (made when it is not there yet), replacing the key
    /// at the same time.
    pub fn set_key(&mut self, target: &Target, key: Key) -> Result<bool, String> {
        if !key.time.is_finite() || key.time < 0.0 || key.time > self.duration + TIME_EPS {
            return Err(format!(
                "The key time {} is outside the animation, which runs from 0 to {} seconds.",
                key.time, self.duration
            ));
        }
        check_value(target, &key.value)?;
        let at = match self.tracks.iter().position(|t| &t.target == target) {
            Some(at) => at,
            None => {
                self.tracks.push(Track::new(target.clone()));
                self.tracks.len() - 1
            }
        };
        let track = &mut self.tracks[at];
        if let KeyValue::Camera(new) = &key.value
            && track.keys.iter().any(|k| {
                (k.time - key.time).abs() >= TIME_EPS
                    && matches!(&k.value, KeyValue::Camera(c) if c.is_perspective() != new.is_perspective())
            })
        {
            return Err(PROJECTION_MIX.to_owned());
        }
        let replaced = match track
            .keys
            .iter()
            .position(|k| (k.time - key.time).abs() < TIME_EPS)
        {
            Some(i) => {
                track.keys[i] = key;
                true
            }
            None => {
                track.keys.push(key);
                false
            }
        };
        track.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Ok(replaced)
    }

    /// Move the key at `from` to the time `to` on the same track; value and easing stay. Refused
    /// when `to` is outside the animation or another key already sits there. The key may pass
    /// its neighbours (the keys are sorted again).
    pub fn move_key(&mut self, target: &Target, from: f64, to: f64) -> Result<(), String> {
        let duration = self.duration;
        let Some(track) = self.tracks.iter_mut().find(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        let Some(i) = track
            .keys
            .iter()
            .position(|k| (k.time - from).abs() < TIME_EPS)
        else {
            let times: Vec<String> = track.keys.iter().map(|k| k.time.to_string()).collect();
            return Err(format!(
                "The {} has no key at {from} seconds (keys at: {}).",
                target.describe(),
                times.join(", ")
            ));
        };
        if !to.is_finite() || to < 0.0 || to > duration + TIME_EPS {
            return Err(format!(
                "The time {to} is outside the animation, which runs from 0 to {duration} seconds."
            ));
        }
        if (track.keys[i].time - to).abs() < TIME_EPS {
            return Ok(());
        }
        if track
            .keys
            .iter()
            .enumerate()
            .any(|(j, k)| j != i && (k.time - to).abs() < TIME_EPS)
        {
            return Err(format!(
                "The {} already has a key at {to} seconds.",
                target.describe()
            ));
        }
        track.keys[i].time = to.min(duration);
        track.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Ok(())
    }

    /// Take the key at `time` away; the track goes with its last key.
    pub fn remove_key(&mut self, target: &Target, time: f64) -> Result<(), String> {
        let Some(at) = self.tracks.iter().position(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        let track = &mut self.tracks[at];
        let Some(k) = track
            .keys
            .iter()
            .position(|k| (k.time - time).abs() < TIME_EPS)
        else {
            let times: Vec<String> = track.keys.iter().map(|k| k.time.to_string()).collect();
            return Err(format!(
                "The {} has no key at {time} seconds (keys at: {}).",
                target.describe(),
                times.join(", ")
            ));
        };
        track.keys.remove(k);
        if track.keys.is_empty() {
            self.tracks.remove(at);
            self.drop_cuts_of(target);
        }
        Ok(())
    }

    /// Take a whole track away. The cuts to a camera whose track goes go with it; the number of
    /// those is returned.
    pub fn remove_track(&mut self, target: &Target) -> Result<usize, String> {
        let Some(at) = self.tracks.iter().position(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        self.tracks.remove(at);
        Ok(self.drop_cuts_of(target))
    }

    /// Forget the cuts to the camera of `target` (when its track is gone).
    fn drop_cuts_of(&mut self, target: &Target) -> usize {
        if !target.is_camera() {
            return 0;
        }
        let before = self.cuts.len();
        self.cuts.retain(|c| &c.target() != target);
        before - self.cuts.len()
    }

    /// The time of the last key of any track or the last cut (0 without either).
    pub fn last_key_time(&self) -> f64 {
        self.tracks
            .iter()
            .filter_map(|t| t.keys.last())
            .map(|k| k.time)
            .chain(self.cuts.iter().map(|c| c.time))
            .fold(0.0, f64::max)
    }

    /// Change the frame rate and length. The length may not go below the last key.
    pub fn set_timing(&mut self, fps: Option<u32>, duration: Option<f64>) -> Result<(), String> {
        let fps = fps.map(check_fps).transpose()?;
        let duration = duration.map(check_duration).transpose()?;
        if let Some(d) = duration
            && d + TIME_EPS < self.last_key_time()
        {
            return Err(format!(
                "A key sits at {} seconds, after the new end at {d}. Remove or move that key first.",
                self.last_key_time()
            ));
        }
        if let Some(f) = fps {
            self.fps = f;
        }
        if let Some(d) = duration {
            self.duration = d;
        }
        Ok(())
    }

    /// The camera the pictures are taken from at `t` seconds: the last cut at or before `t`; before
    /// the first cut (or without cuts) the main camera or, without one, the first named camera.
    /// None when the animation has no camera.
    pub fn active_camera(&self, t: f64) -> Option<Target> {
        if let Some(c) = self.cuts.iter().rev().find(|c| c.time <= t + TIME_EPS) {
            return Some(c.target());
        }
        self.track(&Target::Camera)
            .or_else(|| {
                self.tracks
                    .iter()
                    .find(|t| matches!(t.target, Target::NamedCamera { .. }))
            })
            .map(|t| t.target.clone())
    }

    /// The camera of the pictures at `t` seconds (see [`Animation::active_camera`]).
    pub fn camera_at(&self, t: f64) -> Option<(Target, CameraValue)> {
        let target = self.active_camera(t)?;
        match self.track(&target)?.sample(t)? {
            KeyValue::Camera(c) => Some((target, c)),
            _ => None,
        }
    }

    /// The names of the named cameras, in track order.
    pub fn camera_names(&self) -> Vec<String> {
        self.tracks
            .iter()
            .filter_map(|t| match &t.target {
                Target::NamedCamera { name } => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    fn check_time(&self, t: f64) -> Result<(), String> {
        if t.is_finite() && t >= 0.0 && t <= self.duration + TIME_EPS {
            Ok(())
        } else {
            Err(format!(
                "The time {t} is outside the animation, which runs from 0 to {} seconds.",
                self.duration
            ))
        }
    }

    fn key_index(&self, target: &Target, time: f64) -> Result<(usize, usize), String> {
        let Some(at) = self.tracks.iter().position(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        let track = &self.tracks[at];
        match track
            .keys
            .iter()
            .position(|k| (k.time - time).abs() < TIME_EPS)
        {
            Some(k) => Ok((at, k)),
            None => {
                let times: Vec<String> = track.keys.iter().map(|k| k.time.to_string()).collect();
                Err(format!(
                    "The {} has no key at {time} seconds (keys at: {}).",
                    target.describe(),
                    times.join(", ")
                ))
            }
        }
    }

    /// Copy the key at `from` on `target` to the time `to` on `to_target` (the same track when
    /// None), with its value and easing. A key already at `to` is replaced only with `replace`.
    /// Returns whether a key was replaced.
    pub fn copy_key(
        &mut self,
        target: &Target,
        from: f64,
        to_target: Option<&Target>,
        to: f64,
        replace: bool,
    ) -> Result<bool, String> {
        let (at, k) = self.key_index(target, from)?;
        let key = self.tracks[at].keys[k];
        let dest = to_target.unwrap_or(target);
        if dest == target && (to - from).abs() < TIME_EPS {
            return Err("A key cannot be copied onto itself: give another time.".to_owned());
        }
        self.check_time(to)?;
        if !replace
            && self
                .track(dest)
                .is_some_and(|t| t.keys.iter().any(|k| (k.time - to).abs() < TIME_EPS))
        {
            return Err(format!(
                "The {} already has a key at {to} seconds (set `replace` to put the copy there).",
                dest.describe()
            ));
        }
        self.set_key(
            dest,
            Key {
                time: to.min(self.duration),
                ..key
            },
        )
    }

    /// Change how the stretch from the key at `time` to the next one is shaped.
    pub fn set_easing(&mut self, target: &Target, time: f64, easing: Easing) -> Result<(), String> {
        let (at, k) = self.key_index(target, time)?;
        self.tracks[at].keys[k].easing = easing;
        Ok(())
    }

    /// Move several keys (each on its own track) by `by` seconds together. All or nothing: every
    /// key must be there, stay inside the animation and not land on a key that is not moved.
    pub fn shift_keys(&mut self, keys: &[(Target, f64)], by: f64) -> Result<(), String> {
        if !by.is_finite() {
            return Err("`by` must be a number of seconds.".to_owned());
        }
        let mut found = Vec::with_capacity(keys.len());
        for (t, time) in keys {
            let (at, k) = self.key_index(t, *time)?;
            if found.contains(&(at, k)) {
                return Err(format!(
                    "The key at {time} s on the {} is given twice.",
                    t.describe()
                ));
            }
            found.push((at, k));
        }
        for &(at, k) in &found {
            let tr = &self.tracks[at];
            let to = tr.keys[k].time + by;
            self.check_time(to).map_err(|e| {
                format!(
                    "The key at {} s on the {} would leave the animation: {e}",
                    tr.keys[k].time,
                    tr.target.describe()
                )
            })?;
            if tr
                .keys
                .iter()
                .enumerate()
                .any(|(j, o)| !found.contains(&(at, j)) && (o.time - to).abs() < TIME_EPS)
            {
                return Err(format!(
                    "The key at {} s on the {} would land on the key at {to} s, which is not moved.",
                    tr.keys[k].time,
                    tr.target.describe()
                ));
            }
        }
        let duration = self.duration;
        for &(at, k) in &found {
            let key = &mut self.tracks[at].keys[k];
            key.time = (key.time + by).clamp(0.0, duration);
        }
        for tr in &mut self.tracks {
            tr.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
        Ok(())
    }

    /// Take several keys away together. All or nothing: every key must be there. Tracks left
    /// without keys go (and the cuts to a camera that goes); the number of tracks gone is
    /// returned.
    pub fn remove_keys(&mut self, keys: &[(Target, f64)]) -> Result<usize, String> {
        for (t, time) in keys {
            self.key_index(t, *time)?;
        }
        let tracks_before = self.tracks.len();
        for (t, time) in keys {
            // a key given twice is gone after the first time
            if self.key_index(t, *time).is_ok() {
                self.remove_key(t, *time)?;
            }
        }
        Ok(tracks_before - self.tracks.len())
    }

    /// Change the options of a track (only what is given).
    pub fn set_track_options(
        &mut self,
        target: &Target,
        smooth: Option<bool>,
        constant_speed: Option<bool>,
    ) -> Result<TrackOptions, String> {
        if constant_speed == Some(true) && !target.travels() {
            return Err(format!(
                "Constant speed is for cameras, lamps and component places, not the {}.",
                target.describe()
            ));
        }
        if smooth == Some(true) && matches!(target, Target::ComponentVisible { .. }) {
            return Err(
                "Whether a component is shown cannot change smoothly: it is shown or not."
                    .to_owned(),
            );
        }
        let Some(tr) = self.tracks.iter_mut().find(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        if let Some(v) = smooth {
            tr.options.smooth = v;
        }
        if let Some(v) = constant_speed {
            tr.options.constant_speed = v;
        }
        Ok(tr.options)
    }

    /// Put a cut at `time` to `camera` (a named camera, or the main one when None), replacing a
    /// cut at the same time. Returns whether one was replaced.
    pub fn set_cut(&mut self, time: f64, camera: Option<&str>) -> Result<bool, String> {
        self.check_time(time)?;
        let cut = Cut {
            time: time.min(self.duration),
            camera: camera.map(str::to_owned),
        };
        if self.track(&cut.target()).is_none() {
            let names = self.camera_names();
            return Err(match camera {
                Some(n) => format!(
                    "There is no camera called `{n}` in this animation (named cameras: {}).",
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ),
                None => "This animation has no main camera track to cut to.".to_owned(),
            });
        }
        let replaced = match self
            .cuts
            .iter()
            .position(|c| (c.time - time).abs() < TIME_EPS)
        {
            Some(i) => {
                self.cuts[i] = cut;
                true
            }
            None => {
                self.cuts.push(cut);
                false
            }
        };
        self.cuts.sort_by(|a, b| a.time.total_cmp(&b.time));
        Ok(replaced)
    }

    pub fn remove_cut(&mut self, time: f64) -> Result<(), String> {
        match self
            .cuts
            .iter()
            .position(|c| (c.time - time).abs() < TIME_EPS)
        {
            Some(i) => {
                self.cuts.remove(i);
                Ok(())
            }
            None => {
                let times: Vec<String> = self.cuts.iter().map(|c| c.time.to_string()).collect();
                Err(format!(
                    "There is no cut at {time} seconds (cuts at: {}).",
                    if times.is_empty() {
                        "none".to_owned()
                    } else {
                        times.join(", ")
                    }
                ))
            }
        }
    }

    /// Give a named camera another name; its cuts follow.
    pub fn rename_camera(&mut self, from: &str, to: &str) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() {
            return Err("The new camera name is empty.".to_owned());
        }
        let old = Target::NamedCamera {
            name: from.to_owned(),
        };
        let new = Target::NamedCamera {
            name: to.to_owned(),
        };
        if from != to && self.track(&new).is_some() {
            return Err(format!("A camera called `{to}` already exists."));
        }
        let Some(tr) = self.tracks.iter_mut().find(|t| t.target == old) else {
            return Err(format!("There is no camera called `{from}`."));
        };
        tr.target = new;
        for c in &mut self.cuts {
            if c.camera.as_deref() == Some(from) {
                c.camera = Some(to.to_owned());
            }
        }
        Ok(())
    }

    /// The value of every track at `t` seconds.
    pub fn evaluate(&self, t: f64) -> Vec<(Target, KeyValue)> {
        self.tracks
            .iter()
            .filter_map(|tr| tr.sample(t).map(|v| (tr.target.clone(), v)))
            .collect()
    }

    /// What must hold for an animation read from a file.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("an animation has no name".to_owned());
        }
        check_fps(self.fps).map_err(|e| format!("animation `{}`: {e}", self.name))?;
        check_duration(self.duration).map_err(|e| format!("animation `{}`: {e}", self.name))?;
        for (i, tr) in self.tracks.iter().enumerate() {
            let what = format!("animation `{}`, {}", self.name, tr.target.describe());
            if self.tracks[..i].iter().any(|o| o.target == tr.target) {
                return Err(format!("{what}: two tracks for one target"));
            }
            if tr.keys.is_empty() {
                return Err(format!("{what}: a track without keys"));
            }
            for (j, k) in tr.keys.iter().enumerate() {
                if !k.time.is_finite() || k.time < 0.0 || k.time > self.duration + TIME_EPS {
                    return Err(format!(
                        "{what}: a key at {} is outside the animation",
                        k.time
                    ));
                }
                if j > 0 && k.time - tr.keys[j - 1].time < TIME_EPS {
                    return Err(format!(
                        "{what}: keys not in order, or two at the same time ({})",
                        k.time
                    ));
                }
                check_value(&tr.target, &k.value).map_err(|e| format!("{what}: {e}"))?;
                if let (KeyValue::Camera(a), KeyValue::Camera(b)) = (&k.value, &tr.keys[0].value)
                    && a.is_perspective() != b.is_perspective()
                {
                    return Err(format!("{what}: {PROJECTION_MIX}"));
                }
            }
            if tr.options.constant_speed && !tr.target.travels() {
                return Err(format!(
                    "{what}: constant speed on a track that does not travel"
                ));
            }
            if tr.options.smooth && matches!(tr.target, Target::ComponentVisible { .. }) {
                return Err(format!("{what}: a smooth visibility track"));
            }
        }
        for (j, c) in self.cuts.iter().enumerate() {
            let what = format!("animation `{}`, the cut at {}", self.name, c.time);
            if !c.time.is_finite() || c.time < 0.0 || c.time > self.duration + TIME_EPS {
                return Err(format!("{what}: outside the animation"));
            }
            if j > 0 && c.time - self.cuts[j - 1].time < TIME_EPS {
                return Err(format!(
                    "{what}: cuts not in order, or two at the same time"
                ));
            }
            if self.track(&c.target()).is_none() {
                return Err(format!("{what}: no track for its camera"));
            }
        }
        Ok(())
    }
}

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
}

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
        }
    }

    /// The range a number for this target must be in.
    pub fn range(&self) -> Option<(f64, f64)> {
        match self {
            Target::Explode { .. } | Target::SculptLayerWeight { .. } => Some((0.0, 1.0)),
            Target::Exposure => Some((-4.0, 4.0)),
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
        if v.get("position").is_some() {
            return serde_json::from_value::<PointValue>(v)
                .map(KeyValue::Point)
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
            // a track holds one kind of value (checked when a key is set); keep the first
            _ => *self,
        }
    }
}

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
}

impl Track {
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
        let at = self.keys.iter().rposition(|k| k.time <= t)?;
        let (a, b) = (&self.keys[at], &self.keys[at + 1]);
        let u = (t - a.time) / (b.time - a.time);
        Some(a.value.mix(&b.value, a.easing.apply(u)))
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
        (Target::Camera, KeyValue::Camera(c)) => {
            CameraValue::new(c.eye, c.target, Some(c.up), c.fov_deg, c.ortho_height).map(|_| ())
        }
        (Target::Camera, _) => Err(
            "The camera needs a value like {\"eye\": [..], \"target\": [..]}.".to_owned(),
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
        (t, KeyValue::Camera(_) | KeyValue::Sun(_) | KeyValue::Point(_)) => Err(format!(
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
                self.tracks.push(Track {
                    target: target.clone(),
                    keys: Vec::new(),
                });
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
        }
        Ok(())
    }

    pub fn remove_track(&mut self, target: &Target) -> Result<(), String> {
        let Some(at) = self.tracks.iter().position(|t| &t.target == target) else {
            return Err(format!("There is no track for the {}.", target.describe()));
        };
        self.tracks.remove(at);
        Ok(())
    }

    /// The time of the last key of any track (0 without keys).
    pub fn last_key_time(&self) -> f64 {
        self.tracks
            .iter()
            .filter_map(|t| t.keys.last())
            .map(|k| k.time)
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
        }
        Ok(())
    }
}

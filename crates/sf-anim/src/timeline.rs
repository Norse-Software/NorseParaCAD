//! What a timeline window shows of an animation: one row per track, grouped (cameras, lights,
//! parts, parameters, sculpt), each key with its time, frame and easing, the camera cuts and the
//! stretches of time each camera is seen from. Pure data, built from an [`Animation`] by
//! [`Timeline::of`]; `anim.timeline` returns it as JSON.

use crate::model::{Animation, Cut, Easing, KeyValue, Target, TrackOptions};
use serde::Serialize;

/// The groups of rows, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// The main camera and the named cameras.
    Camera,
    /// The sun, the lamps and the exposure.
    Light,
    /// Components (shown, opacity, place), joints and exploded views.
    Part,
    /// Document parameters.
    Parameter,
    /// Sculpt layer weights.
    Sculpt,
}

impl Group {
    pub fn of(t: &Target) -> Group {
        match t {
            Target::Camera | Target::NamedCamera { .. } => Group::Camera,
            Target::LightSun | Target::LightPoint { .. } | Target::Exposure => Group::Light,
            Target::ComponentVisible { .. }
            | Target::ComponentOpacity { .. }
            | Target::ComponentPlace { .. }
            | Target::Joint { .. }
            | Target::Explode { .. } => Group::Part,
            Target::Parameter { .. } => Group::Parameter,
            Target::SculptLayerWeight { .. } => Group::Sculpt,
        }
    }

    /// The heading of the group in a window.
    pub fn title(self) -> &'static str {
        match self {
            Group::Camera => "Cameras",
            Group::Light => "Lights",
            Group::Part => "Parts",
            Group::Parameter => "Parameters",
            Group::Sculpt => "Sculpt",
        }
    }
}

/// The short label of a row.
pub fn label(t: &Target) -> String {
    match t {
        Target::Camera => "Camera".to_owned(),
        Target::NamedCamera { name } => format!("Camera: {name}"),
        Target::LightSun => "Sun".to_owned(),
        Target::LightPoint { index } => format!("Lamp {index}"),
        Target::Exposure => "Exposure".to_owned(),
        Target::ComponentVisible { name } => format!("Shown: {name}"),
        Target::ComponentOpacity { name } => format!("Opacity: {name}"),
        Target::ComponentPlace { name } => format!("Place: {name}"),
        Target::Joint { name } => format!("Joint: {name}"),
        Target::Explode { name } => format!("Exploded view: {name}"),
        Target::Parameter { name } => format!("Parameter: {name}"),
        Target::SculptLayerWeight {
            sculpt: Some(s),
            layer,
        } => format!("Layer: {s} / {layer}"),
        Target::SculptLayerWeight {
            sculpt: None,
            layer,
        } => format!("Layer: {layer}"),
    }
}

/// A short text for a key's value (for a tip or a cell).
pub fn summary(v: &KeyValue) -> String {
    let p3 = |p: [f64; 3]| format!("({}, {}, {})", round(p[0]), round(p[1]), round(p[2]));
    match v {
        KeyValue::Number(x) => round(*x).to_string(),
        KeyValue::Camera(c) => format!("eye {} target {}", p3(c.eye), p3(c.target)),
        KeyValue::Sun(s) => format!(
            "azimuth {} elevation {} strength {}",
            round(s.azimuth_deg),
            round(s.elevation_deg),
            round(s.intensity)
        ),
        KeyValue::Point(p) => format!("at {} strength {}", p3(p.position), round(p.strength)),
        KeyValue::Place(p) => {
            if p.angle_deg == 0.0 {
                format!("at {}", p3(p.position))
            } else {
                format!(
                    "at {} turned {} deg about {}",
                    p3(p.position),
                    round(p.angle_deg),
                    p3(p.axis)
                )
            }
        }
    }
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimelineKey {
    /// Seconds.
    pub time: f64,
    /// The frame nearest to the key, counting from 1.
    pub frame: u32,
    pub easing: Easing,
    /// The value as a short text.
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimelineRow {
    /// The track's target, as `anim.key_set` takes it.
    pub target: Target,
    pub group: Group,
    pub label: String,
    pub options: TrackOptions,
    pub keys: Vec<TimelineKey>,
}

/// A stretch of time the pictures are taken from one camera.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CameraSpan {
    pub from: f64,
    pub to: f64,
    /// The named camera, or None for the main camera.
    pub camera: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Timeline {
    pub animation: String,
    pub fps: u32,
    pub duration: f64,
    pub frames: u32,
    /// The group titles in the order the rows use them (only groups that have rows).
    pub groups: Vec<(Group, &'static str)>,
    /// Sorted by group, then in track order.
    pub rows: Vec<TimelineRow>,
    pub cuts: Vec<Cut>,
    /// From 0 to the end, which camera is seen; empty when the animation has no camera.
    pub camera_spans: Vec<CameraSpan>,
}

/// The frame nearest to `t` seconds, counting from 1.
pub fn nearest_frame(a: &Animation, t: f64) -> u32 {
    let f = (t * f64::from(a.fps)).round().max(0.0) as u32 + 1;
    f.min(a.frame_count())
}

impl Timeline {
    pub fn of(a: &Animation) -> Timeline {
        let mut rows: Vec<TimelineRow> = a
            .tracks
            .iter()
            .map(|t| TimelineRow {
                target: t.target.clone(),
                group: Group::of(&t.target),
                label: label(&t.target),
                options: t.options,
                keys: t
                    .keys
                    .iter()
                    .map(|k| TimelineKey {
                        time: k.time,
                        frame: nearest_frame(a, k.time),
                        easing: k.easing,
                        summary: summary(&k.value),
                    })
                    .collect(),
            })
            .collect();
        // a stable sort keeps the track order inside a group
        rows.sort_by_key(|r| r.group);
        let mut groups: Vec<(Group, &'static str)> = Vec::new();
        for r in &rows {
            if groups.last().is_none_or(|g| g.0 != r.group) {
                groups.push((r.group, r.group.title()));
            }
        }
        Timeline {
            animation: a.name.clone(),
            fps: a.fps,
            duration: a.duration,
            frames: a.frame_count(),
            groups,
            rows,
            cuts: a.cuts.clone(),
            camera_spans: spans(a),
        }
    }
}

fn span_of(from: f64, to: f64, t: &Target) -> CameraSpan {
    let camera = match t {
        Target::NamedCamera { name } => Some(name.clone()),
        _ => None,
    };
    CameraSpan {
        from,
        to,
        camera,
        label: label(t),
    }
}

/// The stretches of time each camera is seen from (next to each other from 0 to the end;
/// neighbours on the same camera are joined).
fn spans(a: &Animation) -> Vec<CameraSpan> {
    let Some(first) = a.active_camera(0.0) else {
        return Vec::new();
    };
    let mut out = vec![span_of(0.0, a.duration, &first)];
    for c in &a.cuts {
        let t = c.target();
        let Some(last) = out.last_mut() else { break };
        if last.label == label(&t) {
            continue;
        }
        if c.time <= last.from {
            *last = span_of(last.from, a.duration, &t);
            continue;
        }
        last.to = c.time;
        out.push(span_of(c.time, a.duration, &t));
    }
    out
}

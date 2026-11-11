//! The commands of the animation (F14.4): everything a timeline window will do is one of
//! these, so an agent can do the same. Call [`register`] beside the other modules.
//!
//! `anim.create`, `anim.delete`, `anim.list`, `anim.get`, `anim.set_timing`, `anim.key_set`,
//! `anim.key_remove`, `anim.key_move`, `anim.track_remove`, `anim.evaluate`, `anim.apply`, `anim.render`.
//!
//! The animations live in the document (see `store`), so a command changes them as part of its
//! own undo step and a save writes them. Playing an animation does not touch the model itself:
//! `anim.apply` calls `param.set`, `assembly.drive_joint` and `sculpt.layer_set_weight`, and
//! `anim.render` calls `view.render_realistic`, through the registry the session runs on.

use crate::model::{
    Animation, CameraPath, CameraValue, Easing, Key, KeyValue, PointValue, SunValue, Target,
};
use crate::store::{self, Store, invalid, load};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use std::collections::HashMap;
use std::rc::Rc;

const MODULE: &str = "anim";

/// The most frames one `anim.render` makes (use a frame range or `preview` for more).
pub const MAX_RENDER_FRAMES: usize = 2000;

/// `preview: true` draws every this many frames.
pub const PREVIEW_STEP: u32 = 5;

fn model_error(e: String) -> CommandError {
    invalid(e)
}

fn registry(s: &Session) -> Result<Rc<CommandRegistry>, CommandError> {
    s.registry().ok_or_else(|| {
        CommandError::new(
            "no_registry",
            "This session cannot run other commands, so the animation cannot be played.",
        )
    })
}

fn call(
    s: &mut Session,
    reg: &CommandRegistry,
    name: &str,
    args: Value,
) -> Result<Value, CommandError> {
    reg.run(s, name, args).map(|o| o.value)
}

// ------------------------------------------------------------------ values in and out

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraInput {
    /// Where the eye is, in millimetres.
    eye: [f64; 3],
    /// The point looked at.
    target: [f64; 3],
    /// Which way is up on the picture (Z when left out; made a unit vector).
    up: Option<[f64; 3]>,
    /// Vertical field of view in degrees (a perspective camera; 35 when neither this nor
    /// `ortho_height` is given).
    fov_deg: Option<f64>,
    /// How much of the world the picture shows top to bottom, in mm (a parallel camera).
    ortho_height: Option<f64>,
    /// How the eye goes from this key to the next: `straight` (a straight line, the default) or
    /// `orbit` (swinging round the target, so it does not cut through the model).
    path: Option<CameraPath>,
}

fn key_value(target: &Target, v: &Value) -> Result<KeyValue, CommandError> {
    let value = match target {
        Target::Camera => {
            let c: CameraInput = serde_json::from_value(v.clone()).map_err(|e| {
                invalid(format!(
                    "The value of a camera key must be {{\"eye\": [x, y, z], \"target\": [x, y, z], \"up\": [..], \"fov_deg\": 35}}: {e}"
                ))
            })?;
            let mut cam = CameraValue::new(c.eye, c.target, c.up, c.fov_deg, c.ortho_height)
                .map_err(model_error)?;
            cam.path = c.path.unwrap_or_default();
            KeyValue::Camera(cam)
        }
        Target::LightSun => KeyValue::Sun(serde_json::from_value::<SunValue>(v.clone()).map_err(
            |e| {
                invalid(format!(
                    "The value of a sun key must be {{\"azimuth_deg\": 90, \"elevation_deg\": 45, \"intensity\": 1}}: {e}"
                ))
            },
        )?),
        Target::LightPoint { .. } => KeyValue::Point(
            serde_json::from_value::<PointValue>(v.clone()).map_err(|e| {
                invalid(format!(
                    "The value of a lamp key must be {{\"position\": [x, y, z], \"strength\": 1}}: {e}"
                ))
            })?,
        ),
        t => match v.as_f64() {
            Some(x) => KeyValue::Number(x),
            None => {
                return Err(invalid(format!(
                    "The value for the {} must be a number, not {v}.",
                    t.describe()
                )));
            }
        },
    };
    crate::model::check_value(target, &value).map_err(model_error)?;
    Ok(value)
}

fn camera_json(c: &CameraValue) -> Value {
    let mut v = json!({"eye": c.eye, "target": c.target, "up": c.up});
    if let Some(f) = c.fov_deg {
        v["fov_deg"] = json!(f);
    }
    if let Some(h) = c.ortho_height {
        v["ortho_height"] = json!(h);
    }
    if !c.path.is_straight() {
        v["path"] = json!("orbit");
    }
    v
}

fn value_json(v: &KeyValue) -> Value {
    match v {
        KeyValue::Number(x) => json!(x),
        KeyValue::Camera(c) => camera_json(c),
        KeyValue::Sun(s) => json!({
            "azimuth_deg": s.azimuth_deg, "elevation_deg": s.elevation_deg,
            "intensity": s.intensity,
        }),
        KeyValue::Point(p) => json!({"position": p.position, "strength": p.strength}),
    }
}

/// The `lighting` for `view.render_realistic` that the light tracks give at one time, or None
/// when no track is a light (then the picture is lit as the caller asked, untouched). `base`
/// is the `lighting` the caller gave: the tracks change its sun, exposure and lamps, and the
/// rest stays. Without a base it is `custom` (daylight to start from). Lamp `n` of a track
/// replaces lamp `n` of the base or, when the base has `n` lamps, adds a point lamp; a track
/// that would leave a gap in the list is an error.
fn lighting_of(
    values: &[(Target, KeyValue)],
    base: Option<&Value>,
) -> Result<Option<Value>, CommandError> {
    let animated = values.iter().any(|(t, _)| {
        matches!(
            t,
            Target::LightSun | Target::LightPoint { .. } | Target::Exposure
        )
    });
    if !animated {
        return Ok(None);
    }
    let mut l = match base {
        Some(Value::Object(o)) => Value::Object(o.clone()),
        Some(Value::Null) | None => json!({}),
        Some(other) => {
            return Err(invalid(format!(
                "`lighting` must be an object like {{\"preset\": \"studio\"}}, not {other}."
            )));
        }
    };
    if l.get("preset").is_none_or(Value::is_null) {
        l["preset"] = json!("custom");
    }
    let mut lamps: Vec<(u32, PointValue)> = Vec::new();
    for (t, v) in values {
        match (t, v) {
            (Target::LightSun, KeyValue::Sun(s)) => {
                if !l["sun"].is_object() {
                    l["sun"] = json!({});
                }
                l["sun"]["azimuth_deg"] = json!(s.azimuth_deg);
                l["sun"]["elevation_deg"] = json!(s.elevation_deg);
                l["sun"]["intensity"] = json!(s.intensity);
            }
            (Target::Exposure, KeyValue::Number(x)) => l["exposure"] = json!(x),
            (Target::LightPoint { index }, KeyValue::Point(p)) => lamps.push((*index, *p)),
            _ => {}
        }
    }
    lamps.sort_by_key(|(i, _)| *i);
    if !lamps.is_empty() {
        let mut list = l["lights"].as_array().cloned().unwrap_or_default();
        for (index, p) in lamps {
            let at = index as usize;
            if at > list.len() {
                return Err(invalid(format!(
                    "Lamp {index} is animated but lamp {} does not exist: the lighting has {} lamps.",
                    list.len(),
                    list.len()
                ))
                .with_hint("Animate lamps 0, 1, 2 ... without gaps, or give `lighting.lights`."));
            }
            if at == list.len() {
                list.push(json!({"kind": "point"}));
            }
            list[at]["position"] = json!(p.position);
            list[at]["intensity"] = json!(p.strength);
        }
        l["lights"] = Value::Array(list);
    }
    Ok(Some(l))
}

fn target_json(t: &Target) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

fn values_json(values: &[(Target, KeyValue)]) -> Vec<Value> {
    values
        .iter()
        .map(|(t, v)| json!({"target": target_json(t), "value": value_json(v)}))
        .collect()
}

fn camera_of(values: &[(Target, KeyValue)]) -> Option<CameraValue> {
    values.iter().find_map(|(t, v)| match (t, v) {
        (Target::Camera, KeyValue::Camera(c)) => Some(*c),
        _ => None,
    })
}

fn animation_json(a: &Animation) -> Value {
    json!({
        "name": a.name, "fps": a.fps, "duration": a.duration, "frames": a.frame_count(),
        "tracks": serde_json::to_value(&a.tracks).unwrap_or(Value::Null),
    })
}

fn names_of(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["name"].as_str().map(str::to_owned))
        .collect()
}

fn unknown_target(what: &str, name: &str, known: &[String]) -> CommandError {
    CommandError::new(
        "unknown_target",
        format!("There is no {what} called `{name}` in this document."),
    )
    .with_hint(if known.is_empty() {
        format!("The document has no {what}s.")
    } else {
        format!("Available: {}.", known.join(", "))
    })
}

/// Say that what a track points at is there.
fn check_target(
    s: &mut Session,
    reg: &CommandRegistry,
    doc: &str,
    target: &Target,
) -> Result<(), CommandError> {
    match target {
        Target::Camera | Target::LightSun | Target::Exposure | Target::LightPoint { .. } => Ok(()),
        Target::Parameter { name } => {
            let v = call(s, reg, "param.list", json!({"doc": doc}))?;
            let known = names_of(&v, "parameters");
            if known.contains(name) {
                Ok(())
            } else {
                Err(unknown_target("parameter", name, &known))
            }
        }
        Target::Joint { name } => {
            let v = call(s, reg, "assembly.joints", json!({"doc": doc}))?;
            let known = names_of(&v, "joints");
            if known.contains(name) {
                Ok(())
            } else {
                Err(unknown_target("joint", name, &known))
            }
        }
        Target::Explode { name } => {
            let v = call(s, reg, "explode.list", json!({"doc": doc}))?;
            let known = names_of(&v, "explosions");
            if known.contains(name) {
                Ok(())
            } else {
                Err(unknown_target("exploded view", name, &known))
            }
        }
        Target::SculptLayerWeight { sculpt, layer } => {
            let v = call(s, reg, "sculpt.list", json!({"doc": doc}))?;
            let sculpts = v["sculpts"].as_array().cloned().unwrap_or_default();
            let chosen: Vec<&Value> = match sculpt {
                Some(n) => sculpts.iter().filter(|x| x["sculpt"] == json!(n)).collect(),
                None => sculpts.iter().collect(),
            };
            if let Some(n) = sculpt
                && chosen.is_empty()
            {
                let known: Vec<String> = sculpts
                    .iter()
                    .filter_map(|x| x["sculpt"].as_str().map(str::to_owned))
                    .collect();
                return Err(unknown_target("sculpt", n, &known));
            }
            if sculpt.is_none() && chosen.len() > 1 {
                return Err(invalid(
                    "The document has more than one sculpt, so the target must name the `sculpt`.",
                ));
            }
            let layers: Vec<String> = chosen.iter().flat_map(|x| names_of(x, "layers")).collect();
            if layers.contains(layer) {
                Ok(())
            } else {
                Err(unknown_target("sculpt layer", layer, &layers))
            }
        }
    }
}

// ------------------------------------------------------------------ applying a state

/// Put the document into the state `values` describe. Parameters first (the model rebuilds),
/// then joints, then sculpt weights. `last` remembers the numbers set already, so a value that
/// did not change since the previous frame is not set again.
fn apply_values(
    s: &mut Session,
    reg: &CommandRegistry,
    doc: &str,
    values: &[(Target, KeyValue)],
    last: &mut HashMap<String, f64>,
) -> Result<Vec<Value>, CommandError> {
    let number = |t: &Target, v: &KeyValue| match (t, v) {
        (_, KeyValue::Number(x)) => Some(*x),
        _ => None,
    };
    let mut explode = Vec::new();
    if values
        .iter()
        .any(|(t, _)| matches!(t, Target::Parameter { .. }))
    {
        // `param.set` would make a parameter that is not there: look first
        for (t, _) in values {
            if matches!(t, Target::Parameter { .. }) {
                check_target(s, reg, doc, t)?;
            }
        }
    }
    for stage in 0..4 {
        for (t, v) in values {
            let Some(x) = number(t, v) else { continue };
            let key = serde_json::to_string(t).unwrap_or_default();
            let wanted = matches!(
                (stage, t),
                (0, Target::Parameter { .. })
                    | (1, Target::Joint { .. })
                    | (2, Target::SculptLayerWeight { .. })
                    | (3, Target::Explode { .. })
            );
            if !wanted {
                continue;
            }
            if stage < 3 && last.get(&key) == Some(&x) {
                continue;
            }
            match t {
                Target::Parameter { name } => {
                    call(
                        s,
                        reg,
                        "param.set",
                        json!({"doc": doc, "name": name, "expression": x}),
                    )?;
                }
                Target::Joint { name } => {
                    call(
                        s,
                        reg,
                        "assembly.drive_joint",
                        json!({"doc": doc, "joint": name, "value": x}),
                    )?;
                }
                Target::SculptLayerWeight { sculpt, layer } => {
                    let mut args = json!({"doc": doc, "layer": layer, "weight": x});
                    if let Some(sc) = sculpt {
                        args["sculpt"] = json!(sc);
                    }
                    call(s, reg, "sculpt.layer_set_weight", args)?;
                }
                Target::Explode { name } => {
                    // an exploded view is a way of showing the assembly, not a state of it:
                    // the positions are returned for whoever draws the picture
                    let p = call(
                        s,
                        reg,
                        "explode.positions",
                        json!({"doc": doc, "explosion": name, "t": x}),
                    )?;
                    explode.push(json!({"explosion": name, "t": x, "positions": p}));
                }
                Target::Camera
                | Target::LightSun
                | Target::LightPoint { .. }
                | Target::Exposure => {}
            }
            last.insert(key, x);
        }
    }
    Ok(explode)
}

// ------------------------------------------------------------------ create, delete, list, get

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The name of the animation (unique in the document).
    name: String,
    /// Frames per second, 1 to 120 (30 when left out).
    fps: Option<u32>,
    /// Length in seconds, above 0 and at most 3600 (5 when left out).
    duration: Option<f64>,
}

fn create(s: &mut Session, i: CreateInput) -> CommandResult {
    let a = Animation::new(&i.name, i.fps.unwrap_or(30), i.duration.unwrap_or(5.0))
        .map_err(model_error)?;
    let d = s.document_mut(i.doc.as_deref())?;
    let mut st = Store::read(d)?;
    if st.animations.iter().any(|x| x.name == i.name) {
        return Err(CommandError::new(
            "animation_exists",
            format!("An animation called `{}` already exists.", i.name),
        )
        .with_hint(format!("Animations: {}.", st.names().join(", "))));
    }
    let out = animation_json(&a);
    st.animations.push(a);
    st.write(d)?;
    Ok(Output::new(out))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedInput {
    doc: Option<String>,
    /// The animation. The only one of the document when left out.
    animation: Option<String>,
}

fn delete(s: &mut Session, i: NamedInput) -> CommandResult {
    let d = s.document_mut(i.doc.as_deref())?;
    let mut st = Store::read(d)?;
    let at = st.find(i.animation.as_deref())?;
    let gone = st.animations.remove(at);
    st.write(d)?;
    Ok(Output::new(json!({"deleted": gone.name})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocInput {
    doc: Option<String>,
}

fn list(s: &mut Session, i: DocInput) -> CommandResult {
    let (_, entry) = s.entry(i.doc.as_deref())?;
    let st = Store::read(&entry.doc)?;
    let list: Vec<Value> = st
        .animations
        .iter()
        .map(|a| {
            json!({"name": a.name, "fps": a.fps, "duration": a.duration, "frames": a.frame_count(),
                   "tracks": a.tracks.len(), "keys": a.key_count()})
        })
        .collect();
    Ok(Output::new(
        json!({"count": list.len(), "animations": list}),
    ))
}

fn get(s: &mut Session, i: NamedInput) -> CommandResult {
    let (_, a) = load(s, i.doc.as_deref(), i.animation.as_deref())?;
    Ok(Output::new(animation_json(&a)))
}

// ------------------------------------------------------------------ timing and keys

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimingInput {
    doc: Option<String>,
    animation: Option<String>,
    /// Frames per second, 1 to 120.
    fps: Option<u32>,
    /// Length in seconds. It cannot be shorter than the last key.
    duration: Option<f64>,
}

fn set_timing(s: &mut Session, i: TimingInput) -> CommandResult {
    if i.fps.is_none() && i.duration.is_none() {
        return Err(invalid("Give `fps` or `duration` (or both)."));
    }
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.set_timing(i.fps, i.duration).map_err(model_error)?;
        Ok(Output::new(animation_json(a)))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeySetInput {
    doc: Option<String>,
    animation: Option<String>,
    /// What the track animates: `{"kind": "camera"}`, `{"kind": "parameter", "name": "width"}`,
    /// `{"kind": "joint", "name": "Hinge"}`, `{"kind": "explode", "name": "View1"}` or
    /// `{"kind": "sculpt_layer_weight", "sculpt": "vase", "layer": "dents"}`,
    /// `{"kind": "light_sun"}`, `{"kind": "light_point", "index": 0}` or `{"kind": "exposure"}`.
    target: Target,
    /// Seconds from the start, from 0 to the animation's duration.
    time: f64,
    /// A number (the camera: `{"eye": [..], "target": [..], "up": [..], "fov_deg": 35}`; the
    /// sun: `{"azimuth_deg", "elevation_deg", "intensity"}`; a lamp: `{"position": [x, y, z],
    /// "strength"}`).
    value: Value,
    /// How the value moves from this key to the next: `linear` (default), `ease_in`,
    /// `ease_out`, `ease_in_out` or `step`.
    easing: Option<Easing>,
}

fn key_set(s: &mut Session, i: KeySetInput) -> CommandResult {
    let value = key_value(&i.target, &i.value)?;
    let reg = registry(s)?;
    let id = s.resolve(i.doc.as_deref())?;
    check_target(s, &reg, &id, &i.target)?;
    let key = Key {
        time: i.time,
        value,
        easing: i.easing.unwrap_or_default(),
    };
    store::edit(s, Some(&id), i.animation.as_deref(), |a| {
        let replaced = a.set_key(&i.target, key).map_err(|e| {
            let c = invalid(e);
            if i.time > a.duration {
                c.with_hint("Make the animation longer first with anim.set_timing.")
            } else {
                c
            }
        })?;
        let keys = a.track(&i.target).map_or(0, |t| t.keys.len());
        Ok(Output::new(json!({
            "animation": a.name, "target": target_json(&i.target), "time": i.time,
            "replaced": replaced, "keys_on_track": keys,
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyRemoveInput {
    doc: Option<String>,
    animation: Option<String>,
    target: Target,
    /// The time of the key, in seconds.
    time: f64,
}

fn key_remove(s: &mut Session, i: KeyRemoveInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.remove_key(&i.target, i.time).map_err(model_error)?;
        let left = a.track(&i.target).map_or(0, |t| t.keys.len());
        Ok(Output::new(
            json!({"animation": a.name, "target": target_json(&i.target), "keys_on_track": left}),
        ))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyMoveInput {
    doc: Option<String>,
    animation: Option<String>,
    target: Target,
    /// The time of the key now, in seconds.
    from: f64,
    /// The new time, from 0 to the duration. No other key of the track may sit there.
    to: f64,
}

fn key_move(s: &mut Session, i: KeyMoveInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.move_key(&i.target, i.from, i.to).map_err(|e| {
            let c = model_error(e);
            if i.to > a.duration {
                c.with_hint("Make the animation longer first with anim.set_timing.")
            } else {
                c
            }
        })?;
        Ok(Output::new(json!({
            "animation": a.name, "target": target_json(&i.target),
            "from": i.from, "to": i.to,
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackRemoveInput {
    doc: Option<String>,
    animation: Option<String>,
    target: Target,
}

fn track_remove(s: &mut Session, i: TrackRemoveInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.remove_track(&i.target).map_err(model_error)?;
        Ok(Output::new(
            json!({"animation": a.name, "removed": target_json(&i.target), "tracks": a.tracks.len()}),
        ))
    })
}

// ------------------------------------------------------------------ evaluate, apply

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimeInput {
    doc: Option<String>,
    animation: Option<String>,
    /// Seconds from the start, from 0 to the animation's duration.
    time: f64,
}

fn check_time(a: &Animation, t: f64) -> Result<(), CommandError> {
    if t.is_finite() && t >= 0.0 && t <= a.duration + crate::model::TIME_EPS {
        Ok(())
    } else {
        Err(invalid(format!(
            "The time {t} is outside the animation, which runs from 0 to {} seconds.",
            a.duration
        )))
    }
}

fn evaluate(s: &mut Session, i: TimeInput) -> CommandResult {
    let (_, a) = load(s, i.doc.as_deref(), i.animation.as_deref())?;
    check_time(&a, i.time)?;
    let values = a.evaluate(i.time);
    let mut v = json!({"animation": a.name, "time": i.time, "values": values_json(&values)});
    if let Some(c) = camera_of(&values) {
        v["camera"] = camera_json(&c);
    }
    if let Some(l) = lighting_of(&values, None)? {
        v["lighting"] = l;
    }
    Ok(Output::new(v))
}

fn apply(s: &mut Session, i: TimeInput) -> CommandResult {
    let (id, a) = load(s, i.doc.as_deref(), i.animation.as_deref())?;
    check_time(&a, i.time)?;
    let reg = registry(s)?;
    let values = a.evaluate(i.time);
    s.set_quiet(true);
    let done = apply_values(s, &reg, &id, &values, &mut HashMap::new());
    s.set_quiet(false);
    let explode = done?;
    let mut v = json!({
        "animation": a.name, "time": i.time, "values": values_json(&values),
        "explode": explode,
    });
    if let Some(c) = camera_of(&values) {
        v["camera"] = camera_json(&c);
    }
    if let Some(l) = lighting_of(&values, None)? {
        v["lighting"] = l;
    }
    Ok(Output::new(v))
}

// ------------------------------------------------------------------ render

fn yes() -> bool {
    true
}
fn d_width() -> u32 {
    480
}
fn d_height() -> u32 {
    270
}
fn d_samples() -> u32 {
    1
}
fn d_seed() -> u64 {
    1
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The folder for the pictures, inside the project: frame_0001.png, frame_0002.png ...
    directory: String,
    /// First frame to draw, counting from 1 (the first when left out).
    from_frame: Option<u32>,
    /// Last frame to draw (the last when left out).
    to_frame: Option<u32>,
    /// Draw every 5th frame only (frames 1, 6, 11 ...), for a quick look.
    #[serde(default)]
    preview: bool,
    /// Width in pixels (480 when left out).
    #[serde(default = "d_width")]
    width: u32,
    /// Height in pixels (270 when left out).
    #[serde(default = "d_height")]
    height: u32,
    /// Rays per pixel (1 when left out).
    #[serde(default = "d_samples")]
    samples: u32,
    /// The camera when the animation has no camera track: a standard view or a full camera as
    /// for view.render_realistic (iso when left out).
    view: Option<Value>,
    #[serde(default = "yes")]
    perspective: bool,
    /// `sky`, `white`, `transparent`, `#rrggbb` or [r, g, b].
    background: Option<Value>,
    #[serde(default = "yes")]
    ground: bool,
    #[serde(default = "yes")]
    shadows: bool,
    #[serde(default)]
    reflections: bool,
    #[serde(default)]
    ambient_occlusion: bool,
    #[serde(default = "d_seed")]
    seed: u64,
    /// Replace pictures that are there already.
    #[serde(default)]
    overwrite: bool,
    /// How the frames are lit, as for view.render_realistic (`{"preset": "studio"}` and so on):
    /// handed on as it is. Daylight when left out. When the animation has light tracks
    /// (`light_sun`, `light_point`, `exposure`) they change this lighting frame by frame (a
    /// `custom` preset when none is given).
    lighting: Option<Value>,
}

fn render(s: &mut Session, i: RenderInput) -> CommandResult {
    let (id, a) = load(s, i.doc.as_deref(), i.animation.as_deref())?;
    let reg = registry(s)?;
    let total = a.frame_count();
    let (from, to) = (i.from_frame.unwrap_or(1), i.to_frame.unwrap_or(total));
    if from < 1 || to > total || from > to {
        return Err(invalid(format!(
            "The frames must be from 1 to {total} with `from_frame` not after `to_frame`, not {from} to {to}."
        )));
    }
    let frames: Vec<u32> = (from..=to)
        .filter(|n| !i.preview || (n - 1) % PREVIEW_STEP == 0)
        .collect();
    if frames.is_empty() {
        return Err(invalid("No frame is left to draw."));
    }
    if frames.len() > MAX_RENDER_FRAMES {
        return Err(invalid(format!(
            "{} frames is more than one call draws ({MAX_RENDER_FRAMES}).",
            frames.len()
        ))
        .with_hint("Draw a range with `from_frame` and `to_frame`, or set `preview`."));
    }
    let dir = s.resolve_path(&i.directory, true)?;
    let paths: Vec<std::path::PathBuf> = frames
        .iter()
        .map(|n| dir.join(format!("frame_{n:04}.png")))
        .collect();
    if !i.overwrite
        && let Some(there) = paths.iter().find(|p| p.exists())
    {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", there.display()),
        )
        .with_hint("Choose another folder, or set overwrite: true."));
    }
    std::fs::create_dir_all(&dir).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not make the folder {}: {e}", dir.display()),
        )
    })?;
    let started = std::time::Instant::now();
    // The model is put back afterwards: drawing an animation leaves the document as it was.
    let drawn = s.preview(|s| -> Result<Vec<Value>, CommandError> {
        let mut last = HashMap::new();
        let mut shots = Vec::new();
        for (n, path) in frames.iter().zip(&paths) {
            let t = a.frame_time(*n);
            let values = a.evaluate(t);
            let exploded = apply_values(s, &reg, &id, &values, &mut last)?;
            let view = match camera_of(&values) {
                Some(c) => {
                    // the renderer takes a camera, not the way the eye got there: the orbit
                    // has already been worked out in the sampled eye
                    let mut v = camera_json(&c);
                    if let Some(o) = v.as_object_mut() {
                        o.remove("path");
                    }
                    v
                }
                None => i.view.clone().unwrap_or_else(|| json!("iso")),
            };
            let mut args = json!({
                "doc": id, "width": i.width, "height": i.height, "samples": i.samples,
                "view": view, "perspective": i.perspective, "ground": i.ground,
                "shadows": i.shadows, "reflections": i.reflections,
                "ambient_occlusion": i.ambient_occlusion, "seed": i.seed,
                "path": path.display().to_string(), "overwrite": i.overwrite,
            });
            if let Some(b) = &i.background {
                args["background"] = b.clone();
            }
            if let Some(l) = lighting_of(&values, i.lighting.as_ref())? {
                args["lighting"] = l;
            } else if let Some(l) = &i.lighting {
                args["lighting"] = l.clone();
            }
            // an exploded view is drawn as it stands at this time (the first one when the
            // animation has more than one track of the kind)
            if let Some(e) = exploded.first() {
                args["explode"] = json!({"view": e["explosion"], "t": e["t"]});
            }
            let r = call(s, &reg, "view.render_realistic", args)?;
            shots.push(json!({
                "frame": n, "time": t, "file": r["path"],
                "camera": r["camera"], "seconds": r["stats"]["seconds"],
            }));
        }
        Ok(shots)
    })?;
    let seconds = started.elapsed().as_secs_f64();
    let files: Vec<Value> = drawn.iter().map(|d| d["file"].clone()).collect();
    let mut out = Output::new(json!({
        "animation": a.name, "directory": dir.display().to_string(),
        "files": files, "frames": drawn, "frame_count": total,
        "fps": a.fps, "duration": a.duration, "preview": i.preview,
        "width": i.width, "height": i.height, "seconds": seconds,
    }));
    if a.tracks
        .iter()
        .filter(|t| matches!(t.target, Target::Explode { .. }))
        .count()
        > 1
    {
        out = out.with_warning(
            "The animation has more than one exploded-view track: only the first is drawn.",
        );
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "anim.create",
        CommandKind::Write,
        "Make an animation in a document: a timeline of `duration` seconds at `fps` frames a second, with no tracks yet. A document can hold several, each with a name. Add keyframes with anim.key_set. Time runs from 0 to the duration; frame 1 is at time 0 and the last frame at the end (2 seconds at 30 fps is 61 frames). Example: {\"name\": \"intro\", \"fps\": 30, \"duration\": 4}.",
        create,
    );
    r.add(
        MODULE,
        "anim.delete",
        CommandKind::Write,
        "Delete an animation with all its tracks and keys. It can be undone. Example: {\"animation\": \"intro\"}.",
        delete,
    );
    r.mark_destructive("anim.delete");
    r.add(
        MODULE,
        "anim.list",
        CommandKind::Read,
        "List the animations of a document with their frame rate, length, number of frames, tracks and keys. Example: {}.",
        list,
    );
    r.add(
        MODULE,
        "anim.get",
        CommandKind::Read,
        "One animation in full: timing and every track with its keys (time, value, easing). Example: {\"animation\": \"intro\"}.",
        get,
    );
    r.add(
        MODULE,
        "anim.set_timing",
        CommandKind::Write,
        "Change the frame rate (1 to 120) or the length in seconds. The length cannot go below the last key: remove or move that key first. Example: {\"animation\": \"intro\", \"fps\": 24, \"duration\": 6}.",
        set_timing,
    );
    r.add(
        MODULE,
        "anim.key_set",
        CommandKind::Write,
        "Put a keyframe on a track (the track is made when it is not there). The target says what moves: the `camera` (value {eye, target, up, fov_deg or ortho_height}; the eye goes in a straight line to the next key or, with \"path\": \"orbit\", swings round the target; `up` is kept a unit vector), a document `parameter` by name (a number; the part or assembly rebuilds), an assembly `joint` by name (degrees or millimetres), an `explode` view by name (0 to 1) or a `sculpt_layer_weight` (0 to 1). The target must exist. A key at the same time replaces the old one. `time` must be from 0 to the duration (lengthen it with anim.set_timing first). `easing` shapes the stretch to the next key: linear, ease_in, ease_out, ease_in_out or step. Before the first key and after the last the value holds. Example: {\"target\": {\"kind\": \"parameter\", \"name\": \"width\"}, \"time\": 2, \"value\": 80, \"easing\": \"ease_in_out\"}.",
        key_set,
    );
    r.add(
        MODULE,
        "anim.key_remove",
        CommandKind::Write,
        "Take the key at a time off a track; the track goes with its last key. Example: {\"target\": {\"kind\": \"camera\"}, \"time\": 2}.",
        key_remove,
    );
    r.add(
        MODULE,
        "anim.key_move",
        CommandKind::Write,
        "Move a key to another time on its track; its value and easing stay. `to` must be from 0 to the duration and no other key of the track may sit at that time (it is refused, nothing changes). One undo step. Example: {\"target\": {\"kind\": \"parameter\", \"name\": \"width\"}, \"from\": 0.5, \"to\": 1.2}.",
        key_move,
    );
    r.add(
        MODULE,
        "anim.track_remove",
        CommandKind::Write,
        "Take a whole track away with its keys. It can be undone. Example: {\"target\": {\"kind\": \"joint\", \"name\": \"Hinge\"}}.",
        track_remove,
    );
    r.mark_destructive("anim.track_remove");
    r.add(
        MODULE,
        "anim.evaluate",
        CommandKind::Read,
        "The value of every track at a time, with no change to the document (the camera is also given on its own as `camera`, and the light tracks as `lighting`, both ready for view.render_realistic). Example: {\"time\": 1.5}.",
        evaluate,
    );
    r.add(
        MODULE,
        "anim.apply",
        CommandKind::Write,
        "Put the document into the state it has at a time: parameters (param.set), joints (assembly.drive_joint) and sculpt layer weights (sculpt.layer_set_weight) are set through those commands, in one undo step, and the model rebuilds. The camera and the light belong to the picture, so they are returned (`camera`, `lighting`), not applied; exploded views are not a state of the assembly, so their positions are returned (`explode`). Example: {\"time\": 1.5}.",
        apply,
    );
    r.add(
        MODULE,
        "anim.render",
        CommandKind::Session,
        "Draw the frames of an animation into a folder inside the project as frame_0001.png, frame_0002.png ...: for each frame the state at that time is applied and the picture is traced with view.render_realistic from the camera track (or `view` when there is none). Small and quick by default (480 x 270, one ray per pixel); `preview` draws every 5th frame; `from_frame` and `to_frame` choose a range. Files are not replaced unless `overwrite`. The document is put back as it was afterwards. Returns the files and the time taken. Example: {\"directory\": \"frames\", \"preview\": true}.",
        render,
    );
    r.mark_writes_files("anim.render");
}

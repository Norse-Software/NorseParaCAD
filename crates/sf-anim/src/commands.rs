//! The commands of the animation (F14.4): everything a timeline window will do is one of
//! these, so an agent can do the same. Call [`register`] beside the other modules.
//!
//! `anim.create`, `anim.delete`, `anim.list`, `anim.get`, `anim.set_timing`, `anim.key_set`,
//! `anim.key_remove`, `anim.key_move`, `anim.track_remove`, `anim.evaluate`, `anim.apply`, `anim.render`,
//! `anim.key_copy`, `anim.key_easing`, `anim.keys_shift`, `anim.keys_remove`, `anim.track_set`,
//! `anim.cut_set`, `anim.cut_remove`, `anim.camera_rename`, `anim.timeline`.
//!
//! The animations live in the document (see `store`), so a command changes them as part of its
//! own undo step and a save writes them. Playing an animation does not touch the model itself:
//! `anim.apply` calls `param.set`, `assembly.drive_joint` and `sculpt.layer_set_weight`, and
//! `anim.render` calls `view.render_realistic`, through the registry the session runs on.

use crate::model::{
    Animation, CameraPath, CameraValue, Easing, Key, KeyValue, PlaceValue, PointValue, SunValue,
    Target,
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
        Target::Camera | Target::NamedCamera { .. } => {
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
        Target::ComponentPlace { .. } => KeyValue::Place(
            serde_json::from_value::<PlaceValue>(v.clone()).map_err(|e| {
                invalid(format!(
                    "The value of a component place key must be {{\"position\": [x, y, z], \"axis\": [0, 0, 1], \"angle_deg\": 0}}: {e}"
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
        KeyValue::Place(p) => {
            json!({"position": p.position, "axis": p.axis, "angle_deg": p.angle_deg})
        }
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

/// The camera of the pictures at `t` (the cuts choose among the cameras) and which one it is.
fn camera_fields(a: &Animation, t: f64, v: &mut Value) {
    if let Some((target, c)) = a.camera_at(t) {
        v["camera"] = camera_json(&c);
        v["active_camera"] = match target {
            Target::NamedCamera { name } => json!(name),
            _ => Value::Null,
        };
    }
}

fn animation_json(a: &Animation) -> Value {
    json!({
        "name": a.name, "fps": a.fps, "duration": a.duration, "frames": a.frame_count(),
        "tracks": serde_json::to_value(&a.tracks).unwrap_or(Value::Null),
        "cuts": serde_json::to_value(&a.cuts).unwrap_or(Value::Null),
        "cameras": a.camera_names(),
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
        Target::Camera
        | Target::NamedCamera { .. }
        | Target::LightSun
        | Target::Exposure
        | Target::LightPoint { .. } => Ok(()),
        Target::ComponentVisible { name }
        | Target::ComponentOpacity { name }
        | Target::ComponentPlace { name } => {
            let v = call(s, reg, "assembly.visibility", json!({"doc": doc})).map_err(|e| {
                if e.code == "not_an_assembly" {
                    invalid(format!(
                        "Only a component of an assembly can be animated, and this document is not an assembly: {}",
                        e.message
                    ))
                } else {
                    e
                }
            })?;
            let comps = v["components"].as_array().cloned().unwrap_or_default();
            let hit = comps.iter().any(|c| {
                c["name"].as_str() == Some(name.as_str())
                    || c["id"].as_u64().map(|i| i.to_string()).as_deref() == Some(name.as_str())
            });
            if hit {
                Ok(())
            } else {
                let known: Vec<String> = comps
                    .iter()
                    .filter_map(|c| c["name"].as_str().map(str::to_owned))
                    .collect();
                Err(unknown_target("component", name, &known))
            }
        }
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
/// then joints, component places, component visibility and opacity, sculpt weights and last the
/// exploded views. `last` remembers the values set already, so a value that did not change since
/// the previous frame is not set again.
fn apply_values(
    s: &mut Session,
    reg: &CommandRegistry,
    doc: &str,
    values: &[(Target, KeyValue)],
    last: &mut HashMap<String, String>,
) -> Result<Vec<Value>, CommandError> {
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
    let stage_of = |t: &Target| match t {
        Target::Parameter { .. } => Some(0),
        Target::Joint { .. } => Some(1),
        Target::ComponentPlace { .. } => Some(2),
        Target::ComponentVisible { .. } | Target::ComponentOpacity { .. } => Some(3),
        Target::SculptLayerWeight { .. } => Some(4),
        Target::Explode { .. } => Some(5),
        Target::Camera
        | Target::NamedCamera { .. }
        | Target::LightSun
        | Target::LightPoint { .. }
        | Target::Exposure => None,
    };
    for stage in 0..6 {
        for (t, v) in values {
            if stage_of(t) != Some(stage) {
                continue;
            }
            let key = serde_json::to_string(t).unwrap_or_default();
            let said = value_json(v).to_string();
            // an exploded view is drawn from what is returned, so it is always returned
            if stage < 5 && last.get(&key) == Some(&said) {
                continue;
            }
            let number = match v {
                KeyValue::Number(x) => *x,
                _ => 0.0,
            };
            match (t, v) {
                (Target::Parameter { name }, _) => {
                    call(
                        s,
                        reg,
                        "param.set",
                        json!({"doc": doc, "name": name, "expression": number}),
                    )?;
                }
                (Target::Joint { name }, _) => {
                    call(
                        s,
                        reg,
                        "assembly.drive_joint",
                        json!({"doc": doc, "joint": name, "value": number}),
                    )?;
                }
                (Target::ComponentPlace { name }, KeyValue::Place(p)) => {
                    let mut args = json!({"doc": doc, "occurrence": name, "position": p.position});
                    if crate::model::length(p.axis) > 1e-12 {
                        args["rotate"] = json!({"axis": p.axis, "angle_deg": p.angle_deg});
                    }
                    call(s, reg, "assembly.move", args)?;
                }
                (Target::ComponentVisible { name }, _) => {
                    call(
                        s,
                        reg,
                        "assembly.hide",
                        json!({"doc": doc, "components": [name], "hidden": number < 0.5}),
                    )?;
                }
                (Target::ComponentOpacity { name }, _) => {
                    call(
                        s,
                        reg,
                        "assembly.transparency",
                        json!({"doc": doc, "components": [name], "opacity": number}),
                    )?;
                }
                (Target::SculptLayerWeight { sculpt, layer }, _) => {
                    let mut args = json!({"doc": doc, "layer": layer, "weight": number});
                    if let Some(sc) = sculpt {
                        args["sculpt"] = json!(sc);
                    }
                    call(s, reg, "sculpt.layer_set_weight", args)?;
                }
                (Target::Explode { name }, _) => {
                    // an exploded view is a way of showing the assembly, not a state of it:
                    // the positions are returned for whoever draws the picture
                    let p = call(
                        s,
                        reg,
                        "explode.positions",
                        json!({"doc": doc, "explosion": name, "t": number}),
                    )?;
                    explode.push(json!({"explosion": name, "t": number, "positions": p}));
                }
                _ => {}
            }
            last.insert(key, said);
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
    /// `{"kind": "light_sun"}`, `{"kind": "light_point", "index": 0}`, `{"kind": "exposure"}`,
    /// `{"kind": "named_camera", "name": "Crane"}`, or for a component of an assembly
    /// `{"kind": "component_visible", "name": "b:1"}`, `{"kind": "component_opacity", ...}`,
    /// `{"kind": "component_place", ...}`.
    target: Target,
    /// Seconds from the start, from 0 to the animation's duration.
    time: f64,
    /// A number (the camera: `{"eye": [..], "target": [..], "up": [..], "fov_deg": 35}`; the
    /// sun: `{"azimuth_deg", "elevation_deg", "intensity"}`; a lamp: `{"position": [x, y, z],
    /// "strength"}`; a component place: `{"position": [x, y, z], "axis": [0, 0, 1],
    /// "angle_deg": 0}`; shown: 1 or 0; opacity: 0.05 to 1).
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
        let cuts = a.remove_track(&i.target).map_err(model_error)?;
        Ok(Output::new(
            json!({"animation": a.name, "removed": target_json(&i.target), "tracks": a.tracks.len(),
                   "cuts_removed": cuts}),
        ))
    })
}

// ------------------------------------------------------------------ editing keys, tracks, cuts

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyCopyInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The track the key is on.
    target: Target,
    /// The time of the key, in seconds.
    from: f64,
    /// The time of the copy, from 0 to the duration.
    to: f64,
    /// Another track to put the copy on (it must take the same kind of value, e.g. one camera to
    /// another); the same track when left out.
    to_target: Option<Target>,
    /// Replace a key that already sits at `to` (refused otherwise).
    #[serde(default)]
    replace: bool,
}

fn key_copy(s: &mut Session, i: KeyCopyInput) -> CommandResult {
    let reg = registry(s)?;
    let id = s.resolve(i.doc.as_deref())?;
    if let Some(t) = &i.to_target {
        check_target(s, &reg, &id, t)?;
    }
    store::edit(s, Some(&id), i.animation.as_deref(), |a| {
        let replaced = a
            .copy_key(&i.target, i.from, i.to_target.as_ref(), i.to, i.replace)
            .map_err(model_error)?;
        let dest = i.to_target.as_ref().unwrap_or(&i.target);
        Ok(Output::new(json!({
            "animation": a.name, "target": target_json(dest), "time": i.to,
            "replaced": replaced, "keys_on_track": a.track(dest).map_or(0, |t| t.keys.len()),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyEasingInput {
    doc: Option<String>,
    animation: Option<String>,
    target: Target,
    /// The time of the key, in seconds.
    time: f64,
    /// `linear`, `ease_in`, `ease_out`, `ease_in_out` or `step`: the shape of the stretch from
    /// this key to the next.
    easing: Easing,
}

fn key_easing(s: &mut Session, i: KeyEasingInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.set_easing(&i.target, i.time, i.easing)
            .map_err(model_error)?;
        Ok(Output::new(json!({
            "animation": a.name, "target": target_json(&i.target), "time": i.time,
            "easing": i.easing,
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyRef {
    /// The track.
    target: Target,
    /// The time of the key, in seconds.
    time: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeysShiftInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The keys, each by track and time.
    keys: Vec<KeyRef>,
    /// Seconds to move them by (negative is earlier).
    by: f64,
}

fn keys_of(keys: Vec<KeyRef>) -> Result<Vec<(Target, f64)>, CommandError> {
    if keys.is_empty() {
        return Err(invalid(
            "`keys` is empty: give at least one {target, time}.",
        ));
    }
    Ok(keys.into_iter().map(|k| (k.target, k.time)).collect())
}

fn keys_shift(s: &mut Session, i: KeysShiftInput) -> CommandResult {
    let keys = keys_of(i.keys)?;
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.shift_keys(&keys, i.by).map_err(|e| {
            let c = model_error(e);
            if keys.iter().any(|(_, t)| t + i.by > a.duration) {
                c.with_hint("Make the animation longer first with anim.set_timing.")
            } else {
                c
            }
        })?;
        Ok(Output::new(json!({
            "animation": a.name, "moved": keys.len(), "by": i.by,
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeysRemoveInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The keys, each by track and time.
    keys: Vec<KeyRef>,
}

fn keys_remove(s: &mut Session, i: KeysRemoveInput) -> CommandResult {
    let keys = keys_of(i.keys)?;
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        let cuts_before = a.cuts.len();
        let gone = a.remove_keys(&keys).map_err(model_error)?;
        Ok(Output::new(json!({
            "animation": a.name, "removed": keys.len(), "tracks_removed": gone,
            "cuts_removed": cuts_before - a.cuts.len(), "tracks": a.tracks.len(),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackSetInput {
    doc: Option<String>,
    animation: Option<String>,
    target: Target,
    /// A smooth curve through the keys (true) or straight lines from key to key (false).
    smooth: Option<bool>,
    /// One speed along the whole path from the first key to the last (cameras, lamps and
    /// component places only).
    constant_speed: Option<bool>,
}

fn track_set(s: &mut Session, i: TrackSetInput) -> CommandResult {
    if i.smooth.is_none() && i.constant_speed.is_none() {
        return Err(invalid("Give `smooth` or `constant_speed` (or both)."));
    }
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        let o = a
            .set_track_options(&i.target, i.smooth, i.constant_speed)
            .map_err(model_error)?;
        Ok(Output::new(json!({
            "animation": a.name, "target": target_json(&i.target),
            "smooth": o.smooth, "constant_speed": o.constant_speed,
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutSetInput {
    doc: Option<String>,
    animation: Option<String>,
    /// From this time on (seconds) the pictures are taken from `camera`.
    time: f64,
    /// A named camera (one with a `named_camera` track); the main camera when left out.
    camera: Option<String>,
}

fn cut_set(s: &mut Session, i: CutSetInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        let replaced = a
            .set_cut(i.time, i.camera.as_deref())
            .map_err(|e| {
                let c = model_error(e);
                if i.camera.is_some() {
                    c.with_hint("Make the camera first: anim.key_set with {\"kind\": \"named_camera\", \"name\": ...}.")
                } else {
                    c
                }
            })?;
        Ok(Output::new(json!({
            "animation": a.name, "time": i.time, "camera": i.camera, "replaced": replaced,
            "cuts": serde_json::to_value(&a.cuts).unwrap_or(Value::Null),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutRemoveInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The time of the cut, in seconds.
    time: f64,
}

fn cut_remove(s: &mut Session, i: CutRemoveInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.remove_cut(i.time).map_err(model_error)?;
        Ok(Output::new(json!({
            "animation": a.name, "cuts": serde_json::to_value(&a.cuts).unwrap_or(Value::Null),
        })))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraRenameInput {
    doc: Option<String>,
    animation: Option<String>,
    /// The name now.
    from: String,
    /// The new name (not one another camera has).
    to: String,
}

fn camera_rename(s: &mut Session, i: CameraRenameInput) -> CommandResult {
    store::edit(s, i.doc.as_deref(), i.animation.as_deref(), |a| {
        a.rename_camera(&i.from, &i.to).map_err(model_error)?;
        Ok(Output::new(json!({
            "animation": a.name, "from": i.from, "to": i.to.trim(), "cameras": a.camera_names(),
        })))
    })
}

fn timeline(s: &mut Session, i: NamedInput) -> CommandResult {
    let (_, a) = load(s, i.doc.as_deref(), i.animation.as_deref())?;
    let t = crate::timeline::Timeline::of(&a);
    Ok(Output::new(serde_json::to_value(&t).map_err(|e| {
        CommandError::new(
            "internal_error",
            format!("The timeline cannot be written: {e}"),
        )
    })?))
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
    camera_fields(&a, i.time, &mut v);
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
    camera_fields(&a, i.time, &mut v);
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
            let view = match a.camera_at(t) {
                Some((_, c)) => {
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
            let active = match a.active_camera(t) {
                Some(Target::NamedCamera { name }) => json!(name),
                _ => Value::Null,
            };
            shots.push(json!({
                "frame": n, "time": t, "file": r["path"], "active_camera": active,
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
        "Put a keyframe on a track (the track is made when it is not there). The target says what moves: the `camera` (value {eye, target, up, fov_deg or ortho_height}; the eye goes in a straight line to the next key or, with \"path\": \"orbit\", swings round the target; `up` is kept a unit vector), a document `parameter` by name (a number; the part or assembly rebuilds), an assembly `joint` by name (degrees or millimetres), an `explode` view by name (0 to 1), a `sculpt_layer_weight` (0 to 1), the `light_sun`, a `light_point` lamp or the `exposure`, a `named_camera` (a further camera with a name, the same value as the camera; anim.cut_set chooses which camera the pictures use), or a component of an assembly by name: `component_visible` (1 shown, 0 hidden; it always jumps at the next key), `component_opacity` (0.05 to 1) or `component_place` ({position, axis, angle_deg} as assembly.move; the turn goes the shortest way). The target must exist (a named camera is made by its first key). A key at the same time replaces the old one. `time` must be from 0 to the duration (lengthen it with anim.set_timing first). `easing` shapes the stretch to the next key: linear, ease_in, ease_out, ease_in_out or step. Before the first key and after the last the value holds. Example: {\"target\": {\"kind\": \"parameter\", \"name\": \"width\"}, \"time\": 2, \"value\": 80, \"easing\": \"ease_in_out\"}.",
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
        "anim.key_copy",
        CommandKind::Write,
        "Copy a key (value and easing) to another time, on the same track or with `to_target` on another track that takes the same kind of value (one camera to another, one parameter to another). A key already at `to` is replaced only with `replace`. One undo step. Example: {\"target\": {\"kind\": \"camera\"}, \"from\": 0, \"to\": 4, \"to_target\": {\"kind\": \"named_camera\", \"name\": \"Crane\"}}.",
        key_copy,
    );
    r.add(
        MODULE,
        "anim.key_easing",
        CommandKind::Write,
        "Change the easing of a key: the shape of the stretch from it to the next key (linear, ease_in u^2, ease_out 1-(1-u)^2, ease_in_out, step). Example: {\"target\": {\"kind\": \"camera\"}, \"time\": 0, \"easing\": \"ease_in_out\"}.",
        key_easing,
    );
    r.add(
        MODULE,
        "anim.keys_shift",
        CommandKind::Write,
        "Move several keys (on any tracks) by the same number of seconds, as when a selection is dragged on the timeline. All or nothing: every key must exist, stay from 0 to the duration and not land on a key that is not moved. One undo step. Example: {\"keys\": [{\"target\": {\"kind\": \"camera\"}, \"time\": 1}, {\"target\": {\"kind\": \"light_sun\"}, \"time\": 1}], \"by\": 0.5}.",
        keys_shift,
    );
    r.add(
        MODULE,
        "anim.keys_remove",
        CommandKind::Write,
        "Delete several keys at once (all must exist, or nothing changes). A track left without keys goes, and cuts to a camera whose track goes go with it. One undo step. Example: {\"keys\": [{\"target\": {\"kind\": \"parameter\", \"name\": \"w\"}, \"time\": 2}]}.",
        keys_remove,
    );
    r.mark_destructive("anim.keys_remove");
    r.add(
        MODULE,
        "anim.track_set",
        CommandKind::Write,
        "Change how a track runs between its keys. `smooth`: a Catmull-Rom curve through the keys (cubic Hermite with the slope at a key = (next - previous) / their time apart; at the ends the line to the one neighbour) instead of straight lines; it applies to the eye, target and field of view of a camera, a lamp's position and strength, a component's position, a sun and numbers; the camera's up and a component's turn keep the eased mix, an orbiting eye keeps its orbit; a value a curve carries past its limit is held at the limit. `constant_speed` (cameras, lamps, component places): from the first key to the last the eye or position moves at one speed along the whole path, the first key's easing shapes the whole run. Example: {\"target\": {\"kind\": \"camera\"}, \"smooth\": true, \"constant_speed\": true}.",
        track_set,
    );
    r.add(
        MODULE,
        "anim.cut_set",
        CommandKind::Write,
        "Cut to a camera: from `time` on the pictures are taken from the named camera `camera` (made with anim.key_set and {\"kind\": \"named_camera\", \"name\": ...}) or, without `camera`, from the main camera. Before the first cut it is the main camera or, without one, the first named camera. A cut at the same time is replaced. Example: {\"time\": 2.5, \"camera\": \"Crane\"}.",
        cut_set,
    );
    r.add(
        MODULE,
        "anim.cut_remove",
        CommandKind::Write,
        "Take away the cut at a time. Example: {\"time\": 2.5}.",
        cut_remove,
    );
    r.add(
        MODULE,
        "anim.camera_rename",
        CommandKind::Write,
        "Give a named camera another name; its cuts follow. Example: {\"from\": \"Camera 2\", \"to\": \"Crane\"}.",
        camera_rename,
    );
    r.add(
        MODULE,
        "anim.timeline",
        CommandKind::Read,
        "What a timeline shows: `rows` (one per track, sorted by `group`: camera, light, part, parameter, sculpt; each with `target`, `label`, `options` {smooth, constant_speed} and `keys` [{time, frame, easing, summary}]), `groups` ([group, title]), `cuts` [{time, camera}] and `camera_spans` [{from, to, camera, label}] (which camera is seen when), with fps, duration and frames. Example: {\"animation\": \"intro\"}.",
        timeline,
    );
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

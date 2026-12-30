//! The Look of a document (F14.3): how its realistic pictures are lit, what surrounds the model
//! and where the camera stands. It is kept in the document's model under `look`, so undo, redo
//! and the project file carry it, and `view.render_realistic`, `view.render_animation` and
//! `anim.render` take from it what a call does not give itself.
//!
//! The parts of a Look:
//! - `lighting`: the same as `lighting` on `view.render_realistic` (a preset, changes to its
//!   sun, sky strength, exposure and up to four lamps), without `environment`.
//! - `environment`: a sky made in code (`generated`: studio, day or dusk) or a Radiance `.hdr`
//!   picture (`path`), with `intensity` and `rotation_deg`.
//! - `background` (`sky`, `white`, `transparent` or `#rrggbb`) and `ground` (a floor that
//!   catches the shadow).
//! - `camera`: an eye, a target, up and a field of view (or `ortho_height` for a parallel
//!   view), with `camera_name` when it was copied from a saved view.
//!
//! The materials are not kept here: a body's material (`part.set_material`) and appearance are
//! already in the document and are what the picture shows.
//!
//! A saved view (see the `views` member) is a target, a distance, a direction towards the eye
//! and a field of view. Its eye is `target + distance * towards / |towards|`; a parallel saved
//! view becomes a camera whose `ortho_height` is the height a perspective view of the same field
//! of view shows at the target: `2 * distance * tan(fov / 2)`.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

/// The key of the Look in the document's model.
pub const KEY: &str = "look";
/// The key of the saved views in the document's model (written by the `view.*` commands).
pub const VIEWS_KEY: &str = "views";
/// The lighting presets, as the render commands take them.
pub const PRESETS: [&str; 5] = ["daylight", "studio", "overcast", "night", "custom"];
/// The skies made in code.
pub const SKIES: [&str; 3] = ["studio", "day", "dusk"];
/// The most lamps a Look holds.
pub const MAX_LAMPS: usize = 4;
/// The parts of a Look, in the order `look.get` lists them.
pub const PARTS: [&str; 5] = ["lighting", "environment", "background", "ground", "camera"];

type V3 = [f64; 3];

fn bad(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn within(what: &str, v: f64, lo: f64, hi: f64) -> Result<f64, CommandError> {
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(bad(format!("{what} must be from {lo} to {hi}, not {v}.")))
    }
}

fn finite3(what: &str, v: &V3) -> Result<(), CommandError> {
    if v.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(bad(format!("{what} must be three numbers.")))
    }
}

fn colour(what: &str, c: &Option<V3>) -> Result<(), CommandError> {
    if let Some(c) = c {
        for v in c {
            within(what, *v, 0.0, 255.0)?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the parts

/// The sun of a preset.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SunIn {
    /// Compass direction of the sun seen from above, 0 to 360: 0 towards +Y, 90 towards +X.
    pub azimuth_deg: Option<f64>,
    /// Height above the horizon, 0 to 90.
    pub elevation_deg: Option<f64>,
    /// Strength, 0 to 10 (1 is the preset's own).
    pub intensity: Option<f64>,
    /// Colour as [r, g, b], each 0 to 255.
    pub colour: Option<V3>,
    /// The size of the sun in the sky, 0 (hard shadows) to 1 (very soft).
    pub softness: Option<f64>,
}

/// A lamp.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LampIn {
    /// `point` or `spot`.
    pub kind: String,
    /// Where the lamp is, in millimetres.
    pub position: V3,
    /// The point a spot shines at (a spot needs it).
    pub target: Option<V3>,
    /// Strength, 0 to 100.
    pub intensity: Option<f64>,
    /// Colour as [r, g, b], each 0 to 255.
    pub colour: Option<V3>,
    /// Radius of the lamp in millimetres (above 0).
    pub radius: Option<f64>,
    /// Width of a spot's cone in degrees, 1 to 179.
    pub cone_deg: Option<f64>,
}

/// How the pictures are lit.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightingIn {
    /// `daylight`, `studio`, `overcast`, `night` or `custom`.
    pub preset: Option<String>,
    /// Changes to the sun (the key light) of the preset.
    pub sun: Option<SunIn>,
    /// How bright the sky and the ambient light are, 0 to 4.
    pub sky_intensity: Option<f64>,
    /// Stops of exposure, -4 to 4.
    pub exposure: Option<f64>,
    /// Up to 4 lamps.
    pub lights: Option<Vec<LampIn>>,
}

impl LightingIn {
    pub fn check(&self) -> Result<(), CommandError> {
        if let Some(p) = &self.preset
            && !PRESETS.contains(&p.trim().to_ascii_lowercase().as_str())
        {
            return Err(bad(format!(
                "lighting.preset must be daylight, studio, overcast, night or custom, not `{p}`."
            )));
        }
        if let Some(s) = &self.sun {
            if let Some(a) = s.azimuth_deg {
                within("lighting.sun.azimuth_deg", a, 0.0, 360.0)?;
            }
            if let Some(e) = s.elevation_deg {
                within("lighting.sun.elevation_deg", e, 0.0, 90.0)?;
            }
            if let Some(i) = s.intensity {
                within("lighting.sun.intensity", i, 0.0, 10.0)?;
            }
            if let Some(v) = s.softness {
                within("lighting.sun.softness", v, 0.0, 1.0)?;
            }
            colour("lighting.sun.colour", &s.colour)?;
        }
        if let Some(v) = self.sky_intensity {
            within("lighting.sky_intensity", v, 0.0, 4.0)?;
        }
        if let Some(v) = self.exposure {
            within("lighting.exposure", v, -4.0, 4.0)?;
        }
        let lamps = self.lights.as_deref().unwrap_or_default();
        if lamps.len() > MAX_LAMPS {
            return Err(bad(format!(
                "A Look holds at most {MAX_LAMPS} lights, not {}.",
                lamps.len()
            )));
        }
        for (n, l) in lamps.iter().enumerate() {
            let n = n + 1;
            let spot = match l.kind.trim().to_ascii_lowercase().as_str() {
                "point" => false,
                "spot" => true,
                k => {
                    return Err(bad(format!(
                        "Light {n}: the kind must be point or spot, not `{k}`."
                    )));
                }
            };
            finite3(&format!("Light {n}'s position"), &l.position)?;
            match (&l.target, spot) {
                (Some(t), _) => finite3(&format!("Light {n}'s target"), t)?,
                (None, true) => {
                    return Err(bad(format!("Light {n} is a spot: it needs a target.")));
                }
                (None, false) => {}
            }
            if let Some(i) = l.intensity {
                within(&format!("Light {n}'s intensity"), i, 0.0, 100.0)?;
            }
            if let Some(r) = l.radius
                && !(r.is_finite() && r > 0.0)
            {
                return Err(bad(format!("Light {n}'s radius must be above 0, not {r}.")));
            }
            if let Some(c) = l.cone_deg {
                within(&format!("Light {n}'s cone_deg"), c, 1.0, 179.0)?;
            }
            colour(&format!("Light {n}'s colour"), &l.colour)?;
        }
        Ok(())
    }
}

/// What surrounds the model.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentIn {
    /// A Radiance `.hdr` file, inside the project folder or an absolute path. Left out when
    /// `generated` is given.
    #[serde(default)]
    pub path: String,
    /// A sky made in code: `studio`, `day` or `dusk`.
    pub generated: Option<String>,
    /// How bright the sky is, 0 to 100 (1 is its own).
    pub intensity: Option<f64>,
    /// Turns the sky about the vertical axis, degrees, -3600 to 3600.
    pub rotation_deg: Option<f64>,
}

impl EnvironmentIn {
    pub fn check(&self) -> Result<(), CommandError> {
        match (&self.generated, self.path.trim().is_empty()) {
            (Some(g), true) => {
                if !SKIES.contains(&g.trim().to_ascii_lowercase().as_str()) {
                    return Err(bad(format!(
                        "environment.generated must be studio, day or dusk, not `{g}`."
                    )));
                }
            }
            (Some(_), false) => {
                return Err(bad(
                    "Give the environment a sky made in code (generated) or a file (path), not both.",
                ));
            }
            (None, true) => {
                return Err(bad(
                    "The environment needs a sky: generated (studio, day or dusk) or path (a .hdr file).",
                ));
            }
            (None, false) => {
                let hdr = std::path::Path::new(self.path.trim())
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("hdr"));
                if !hdr {
                    return Err(bad(format!(
                        "environment.path `{}` must be a Radiance .hdr file.",
                        self.path
                    )));
                }
            }
        }
        if let Some(i) = self.intensity {
            within("environment.intensity", i, 0.0, 100.0)?;
        }
        if let Some(r) = self.rotation_deg {
            within("environment.rotation_deg", r, -3600.0, 3600.0)?;
        }
        Ok(())
    }

    fn to_json(&self) -> Value {
        let mut v = Map::new();
        if let Some(g) = &self.generated {
            v.insert("generated".into(), json!(g.trim().to_ascii_lowercase()));
        } else {
            v.insert("path".into(), json!(self.path.trim()));
        }
        if let Some(i) = self.intensity {
            v.insert("intensity".into(), json!(i));
        }
        if let Some(r) = self.rotation_deg {
            v.insert("rotation_deg".into(), json!(r));
        }
        Value::Object(v)
    }
}

/// A camera given in full.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraIn {
    /// Where the eye is, in millimetres.
    pub eye: V3,
    /// The point looked at.
    pub target: V3,
    /// Which way is up on the picture. Z when left out.
    pub up: Option<V3>,
    /// Vertical field of view in degrees, 5 to 120. 35 when left out.
    pub fov_deg: Option<f64>,
    /// Give this (how much of the world the picture shows top to bottom, in mm) for a
    /// parallel view instead of a perspective one.
    pub ortho_height: Option<f64>,
}

impl CameraIn {
    pub fn check(&self) -> Result<(), CommandError> {
        finite3("camera.eye", &self.eye)?;
        finite3("camera.target", &self.target)?;
        if let Some(u) = &self.up {
            finite3("camera.up", u)?;
        }
        let d: f64 = (0..3)
            .map(|k| (self.eye[k] - self.target[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        if d < 1e-9 {
            return Err(bad(
                "The camera's eye is at its target: move one of them so there is a line of sight.",
            ));
        }
        if let Some(f) = self.fov_deg {
            within("camera.fov_deg", f, 5.0, 120.0)?;
        }
        if let Some(h) = self.ortho_height
            && !(h.is_finite() && h > 0.0)
        {
            return Err(bad(format!(
                "camera.ortho_height must be above 0, not {h}."
            )));
        }
        Ok(())
    }

    fn to_json(&self) -> Value {
        let mut v = json!({
            "eye": self.eye, "target": self.target, "up": self.up.unwrap_or([0.0, 0.0, 1.0]),
            "fov_deg": self.fov_deg.unwrap_or(35.0),
        });
        if let Some(h) = self.ortho_height {
            v["ortho_height"] = json!(h);
        }
        v
    }
}

/// A background word or colour, checked: `sky`, `white`, `transparent` or `#rrggbb`.
pub fn check_background(b: &str) -> Result<String, CommandError> {
    let t = b.trim().to_ascii_lowercase();
    let ok = matches!(t.as_str(), "sky" | "white" | "transparent")
        || t.strip_prefix('#')
            .is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
    if ok {
        Ok(t)
    } else {
        Err(bad(format!(
            "The background `{b}` is not sky, white, transparent or a colour like #ffeedd."
        )))
    }
}

/// The camera of a saved view (the `views` member of the model) by name: eye from target,
/// distance and direction; a parallel view gets the height its field of view shows at the
/// target.
pub fn camera_of_saved_view(model: &Map<String, Value>, name: &str) -> Option<CameraIn> {
    let items = model.get(VIEWS_KEY)?.get("items")?.as_array()?;
    let v = items
        .iter()
        .find(|v| v.get("name").and_then(Value::as_str) == Some(name))?;
    let v3 = |k: &str| -> Option<V3> {
        let a = v.get(k)?.as_array()?;
        Some([
            a.first()?.as_f64()?,
            a.get(1)?.as_f64()?,
            a.get(2)?.as_f64()?,
        ])
    };
    let target = v3("target")?;
    let towards = v3("towards")?;
    let distance = v.get("distance")?.as_f64()?;
    let len = (towards[0].powi(2) + towards[1].powi(2) + towards[2].powi(2)).sqrt();
    if len < 1e-12 || !(distance.is_finite() && distance > 0.0) {
        return None;
    }
    let eye = [0, 1, 2].map(|k| target[k] + distance * towards[k] / len);
    let fov = v.get("fov_deg").and_then(Value::as_f64).unwrap_or(35.0);
    let perspective = v
        .get("perspective")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Some(CameraIn {
        eye,
        target,
        up: v3("up"),
        fov_deg: Some(fov),
        ortho_height: (!perspective).then(|| 2.0 * distance * (fov.to_radians() / 2.0).tan()),
    })
}

/// The names of the saved views of a model.
pub fn saved_view_names(model: &Map<String, Value>) -> Vec<String> {
    model
        .get(VIEWS_KEY)
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The Look kept in a model (an empty object when it has none).
pub fn read(model: &Map<String, Value>) -> Map<String, Value> {
    model
        .get(KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// Keep a Look in a model; the key goes away when nothing is set.
pub fn write(model: &mut Map<String, Value>, look: Map<String, Value>) {
    if look.is_empty() {
        model.remove(KEY);
    } else {
        model.insert(KEY.into(), Value::Object(look));
    }
}

// ------------------------------------------------------------------ commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
}

fn get(session: &mut Session, i: GetInput) -> CommandResult {
    let (id, entry) = session.entry(i.doc.as_deref())?;
    let look = read(&entry.doc.model);
    let set: Vec<&str> = PARTS
        .iter()
        .copied()
        .filter(|p| look.contains_key(*p))
        .collect();
    Ok(Output::new(json!({
        "doc": id,
        "look": Value::Object(look.clone()),
        "set": set,
        "saved_views": saved_view_names(&entry.doc.model),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
    /// How the pictures are lit (as `lighting` on view.render_realistic, without environment).
    lighting: Option<LightingIn>,
    /// What surrounds the model: a sky made in code or a .hdr picture.
    environment: Option<EnvironmentIn>,
    /// `sky`, `white`, `transparent` or `#rrggbb`.
    background: Option<String>,
    /// A floor under the model that catches its shadow.
    ground: Option<bool>,
    /// The camera in full.
    camera: Option<CameraIn>,
    /// Or the name of a saved view (view.list) to copy the camera from.
    camera_view: Option<String>,
    /// Parts to take away: lighting, environment, background, ground, camera.
    #[serde(default)]
    clear: Vec<String>,
}

fn set(session: &mut Session, i: SetInput) -> CommandResult {
    for c in &i.clear {
        if !PARTS.contains(&c.as_str()) {
            return Err(bad(format!(
                "clear takes lighting, environment, background, ground or camera, not `{c}`."
            )));
        }
    }
    if i.camera.is_some() && i.camera_view.is_some() {
        return Err(bad("Give camera or camera_view, not both."));
    }
    let (id, entry) = session.entry(i.doc.as_deref())?;
    let id = id.to_owned();
    let mut look = read(&entry.doc.model);
    let mut changed: Vec<&str> = Vec::new();
    for c in &i.clear {
        look.remove(c.as_str());
        if c == "camera" {
            look.remove("camera_name");
        }
    }
    if let Some(l) = &i.lighting {
        l.check()?;
        let mut v = serde_json::to_value(LightingOut::from(l)).map_err(|e| bad(e.to_string()))?;
        if let Some(o) = v.as_object_mut() {
            o.retain(|_, x| !x.is_null());
        }
        look.insert("lighting".into(), v);
        changed.push("lighting");
    }
    if let Some(e) = &i.environment {
        e.check()?;
        look.insert("environment".into(), e.to_json());
        changed.push("environment");
    }
    if let Some(b) = &i.background {
        look.insert("background".into(), json!(check_background(b)?));
        changed.push("background");
    }
    if let Some(g) = i.ground {
        look.insert("ground".into(), json!(g));
        changed.push("ground");
    }
    if let Some(c) = &i.camera {
        c.check()?;
        look.insert("camera".into(), c.to_json());
        look.remove("camera_name");
        changed.push("camera");
    }
    if let Some(name) = &i.camera_view {
        let c = camera_of_saved_view(&entry.doc.model, name.trim()).ok_or_else(|| {
            let names = saved_view_names(&entry.doc.model);
            CommandError::new("unknown_view", format!("There is no saved view `{name}`."))
                .with_hint(if names.is_empty() {
                    "No views are saved. Make one with view.save or view.camera_create.".to_owned()
                } else {
                    format!("Saved views: {}.", names.join(", "))
                })
        })?;
        look.insert("camera".into(), c.to_json());
        look.insert("camera_name".into(), json!(name.trim()));
        changed.push("camera");
    }
    if changed.is_empty() && i.clear.is_empty() {
        return Err(bad(
            "Nothing to set: give lighting, environment, background, ground, camera, camera_view or clear.",
        ));
    }
    write(&mut session.document_mut(Some(&id))?.model, look.clone());
    Ok(Output::new(json!({
        "doc": id, "look": Value::Object(look), "changed": changed, "cleared": i.clear,
    })))
}

/// The lighting as it is kept: the same words, the preset in lower case.
#[derive(serde::Serialize)]
struct LightingOut {
    preset: Option<String>,
    sun: Option<Value>,
    sky_intensity: Option<f64>,
    exposure: Option<f64>,
    lights: Option<Vec<Value>>,
}

impl From<&LightingIn> for LightingOut {
    fn from(l: &LightingIn) -> Self {
        let strip = |v: Value| -> Value {
            match v {
                Value::Object(mut o) => {
                    o.retain(|_, x| !x.is_null());
                    Value::Object(o)
                }
                v => v,
            }
        };
        LightingOut {
            preset: l.preset.as_ref().map(|p| p.trim().to_ascii_lowercase()),
            sun: l.sun.as_ref().map(|s| {
                strip(json!({
                    "azimuth_deg": s.azimuth_deg, "elevation_deg": s.elevation_deg,
                    "intensity": s.intensity, "colour": s.colour, "softness": s.softness,
                }))
            }),
            sky_intensity: l.sky_intensity,
            exposure: l.exposure,
            lights: l.lights.as_ref().map(|ls| {
                ls.iter()
                    .map(|x| {
                        strip(json!({
                            "kind": x.kind.trim().to_ascii_lowercase(), "position": x.position,
                            "target": x.target, "intensity": x.intensity, "colour": x.colour,
                            "radius": x.radius, "cone_deg": x.cone_deg,
                        }))
                    })
                    .collect()
            }),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClearInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
}

fn clear(session: &mut Session, i: ClearInput) -> CommandResult {
    let (id, entry) = session.entry(i.doc.as_deref())?;
    let id = id.to_owned();
    let had = entry.doc.model.contains_key(KEY);
    session.document_mut(Some(&id))?.model.remove(KEY);
    Ok(Output::new(json!({"doc": id, "removed": had})))
}

/// Add the `look.*` commands.
pub fn register(r: &mut CommandRegistry) {
    const MODULE: &str = "look";
    r.add(
        MODULE,
        "look.get",
        CommandKind::Read,
        "The Look of a part or assembly: the lighting, environment, background, ground and camera its realistic pictures use when a render call does not say otherwise (`set` lists the parts that are set), and the names of its saved views. Example: {}.",
        get,
    );
    r.add(
        MODULE,
        "look.set",
        CommandKind::Write,
        "Set parts of the Look kept in the document; parts not given stay as they are. view.render_realistic, view.render_animation and anim.render use them for what the call does not give (`look: false` there leaves the Look out). `lighting` is as on view.render_realistic (preset daylight, studio, overcast, night or custom; sun, sky_intensity, exposure, up to 4 lights). `environment` is {\"generated\": \"studio\"} (studio, day, dusk) or {\"path\": \"sky.hdr\"}, with intensity and rotation_deg. `background` is sky, white, transparent or #rrggbb; `ground` true or false. `camera` is {eye, target, up, fov_deg} (or ortho_height for a parallel view); `camera_view` copies the camera of a saved view. `clear` takes parts away. Example: {\"lighting\": {\"preset\": \"studio\"}, \"environment\": {\"generated\": \"dusk\"}, \"camera_view\": \"Front left\"}.",
        set,
    );
    r.add(
        MODULE,
        "look.clear",
        CommandKind::Write,
        "Take the whole Look away from a document, so its pictures have the standard daylight look, sky and iso view again. It can be undone. Example: {}.",
        clear,
    );
    r.mark_destructive("look.clear");
}

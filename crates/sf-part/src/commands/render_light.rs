//! The light of a realistic picture (F15.1a): `lighting` for `view.render_realistic`,
//! `view.render_animation` and `anim.render`. A preset (daylight, studio, overcast, night or
//! custom) gives a set of lights and a sky, and overrides change the sun, the sky, the
//! exposure and add up to four lamps.
//!
//! Daylight is the look the picture has always had (the key light that turns with the camera, a
//! fill light, the pale sky and a light floor): asking for it, or for no `lighting` at all,
//! gives the same bytes as before. `custom` starts from the same set as daylight.
//!
//! What the numbers mean:
//! - The sun's `azimuth_deg` is the compass direction the sun stands in, seen from above: 0 is
//!   towards +Y, 90 towards +X. `elevation_deg` is its height above the horizon (90: straight
//!   up). Shadows fall the other way.
//! - `intensity` multiplies the strength of the preset's sun and of its fill and rim lights
//!   (1 is the preset's own); `colour` replaces the sun's colour (0 to 255 per channel);
//!   `softness` 0 to 1 is the sun's size in the sky, 20 degrees across the radius at 1.
//! - `sky_intensity` multiplies the sky and the ambient light it gives; `exposure` multiplies
//!   the whole picture's light by 2^exposure at the end.
//! - Studio: the key light of daylight (0.8 strong, a sun of radius 12 degrees), a fill light
//!   of 0.3 and the ambient 0.3, all grey, and a rim light of 0.55 that shines from behind the
//!   model (level direction away from the viewer, a little to the right, and high up:
//!   unit(-0.8 back + 0.35 right + 0.7 up)) without shadows; a pale grey sky and a grey floor.
//!   Overcast: a weak key of 0.3 from straight above that is a sun of radius 60 degrees,
//!   a strong ambient light of 0.6 and a pale sky. Night: moonlight and ambient light that are
//!   barely there, a dark blue sky and one warm lamp (intensity 0.7) above and in front.
//! - A lamp's `intensity` is relative to the size of the model: with the reference distance
//!   D (the diagonal of the model's bounding box, given in the answer), a lamp of intensity 1
//!   and colour 255 lights a surface facing it, D away, as much as a white light of strength 1.
//!   It falls off with the square of the distance. `radius` (mm) makes its shadows soft; a spot
//!   shines towards `target` inside `cone_deg` degrees across (80 % of the cone full, then a
//!   soft edge).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_render::{Camera, Environment, Light, Lights, PointLight};

use super::render_real::GROUND_COLOUR;

/// The most lamps a request can add.
pub const MAX_LAMPS: usize = 4;
/// The degrees across the radius of a sun at softness 1.
const SOFT_DEG: f64 = 20.0;

/// How a picture is lit.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightingSpec {
    /// `daylight` (the default look), `studio` (soft key light, fill light and rim light on a
    /// neutral grey floor), `overcast` (a bright even sky, no hard shadows), `night` (dim blue
    /// sky and one warm lamp) or `custom` (daylight to start from). Daylight when left out.
    pub preset: Option<String>,
    /// Changes to the sun (the key light) of the preset.
    pub sun: Option<SunSpec>,
    /// How bright the sky and the ambient light are, 0 to 4 (1 is the preset's own).
    pub sky_intensity: Option<f64>,
    /// Stops of exposure, -4 to 4: the light is multiplied by 2^exposure at the end.
    pub exposure: Option<f64>,
    /// Up to 4 lamps in addition to the preset's lights.
    pub lights: Option<Vec<LampSpec>>,
    /// A Radiance .hdr picture of the sky that lights the model and fills the background
    /// (see `render_env`).
    pub environment: Option<super::render_env::EnvironmentSpec>,
}

/// The sun of a preset.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SunSpec {
    /// Compass direction of the sun seen from above, 0 to 360: 0 towards +Y, 90 towards +X.
    pub azimuth_deg: Option<f64>,
    /// Height above the horizon, 0 to 90.
    pub elevation_deg: Option<f64>,
    /// Strength, 0 to 10 (1 is the preset's own).
    pub intensity: Option<f64>,
    /// Colour as [r, g, b], each 0 to 255.
    pub colour: Option<[f64; 3]>,
    /// The size of the sun in the sky, 0 (hard shadows) to 1 (very soft).
    pub softness: Option<f64>,
}

/// A lamp.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LampSpec {
    /// `point` (shines all round) or `spot` (shines towards `target`).
    pub kind: String,
    /// Where the lamp is, in millimetres.
    pub position: [f64; 3],
    /// The point a spot shines at (a spot needs it).
    pub target: Option<[f64; 3]>,
    /// Strength, 0 to 100 (see the module text). 1 when left out.
    pub intensity: Option<f64>,
    /// Colour as [r, g, b], each 0 to 255. White when left out.
    pub colour: Option<[f64; 3]>,
    /// Radius of the lamp in millimetres: bigger gives softer shadows. A few percent of the
    /// model's size when left out.
    pub radius: Option<f64>,
    /// Width of a spot's cone in degrees, 1 to 179. 45 when left out.
    pub cone_deg: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    Daylight,
    Studio,
    Overcast,
    Night,
    Custom,
}

impl Preset {
    fn name(self) -> &'static str {
        match self {
            Preset::Daylight => "daylight",
            Preset::Studio => "studio",
            Preset::Overcast => "overcast",
            Preset::Night => "night",
            Preset::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Lamp {
    spot: bool,
    position: [f64; 3],
    target: [f64; 3],
    intensity: f64,
    colour: [f64; 3],
    radius: Option<f64>,
    cone_deg: f64,
}

/// A request that has been checked.
#[derive(Debug, Clone)]
pub struct Lighting {
    preset: Preset,
    azimuth: Option<f64>,
    elevation: Option<f64>,
    sun_intensity: Option<f64>,
    sun_colour: Option<[f64; 3]>,
    softness: Option<f64>,
    sky: Option<f64>,
    exposure: f64,
    lamps: Vec<Lamp>,
    /// The sky picture, loaded by the caller (`render_env::load`); None for the plain sky.
    pub environment: Option<std::sync::Arc<sf_render::Hdri>>,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            preset: Preset::Daylight,
            azimuth: None,
            elevation: None,
            sun_intensity: None,
            sun_colour: None,
            softness: None,
            sky: None,
            exposure: 0.0,
            lamps: Vec::new(),
            environment: None,
        }
    }
}

/// What the tracer is given, and what the answer says.
pub struct Rig {
    pub lights: Lights,
    pub suns: Vec<Light>,
    pub environment: Environment,
    pub floor: [u8; 3],
    pub points: Vec<PointLight>,
    pub exposure: f64,
    pub report: Value,
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn within(name: &str, v: f64, lo: f64, hi: f64) -> Result<f64, CommandError> {
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(invalid(format!(
            "{name} must be from {lo} to {hi}, not {v}."
        )))
    }
}

fn colour_in(name: &str, c: [f64; 3]) -> Result<[f64; 3], CommandError> {
    for v in c {
        within(
            &format!("{name} (each of red, green and blue)"),
            v,
            0.0,
            255.0,
        )?;
    }
    Ok(c)
}

fn point_in(name: &str, p: [f64; 3]) -> Result<[f64; 3], CommandError> {
    for v in p {
        within(name, v, -1e9, 1e9)?;
    }
    Ok(p)
}

impl Lighting {
    /// Check a request in plain words.
    pub fn new(spec: Option<&LightingSpec>) -> Result<Lighting, CommandError> {
        let Some(s) = spec else {
            return Ok(Lighting::default());
        };
        let preset = match s.preset.as_deref().map(|p| p.trim().to_ascii_lowercase()) {
            None => Preset::Daylight,
            Some(p) => match p.as_str() {
                "daylight" => Preset::Daylight,
                "studio" => Preset::Studio,
                "overcast" => Preset::Overcast,
                "night" => Preset::Night,
                "custom" => Preset::Custom,
                _ => {
                    return Err(invalid(format!(
                        "lighting.preset must be daylight, studio, overcast, night or custom, not `{p}`."
                    )));
                }
            },
        };
        let mut l = Lighting {
            preset,
            ..Lighting::default()
        };
        if let Some(sun) = &s.sun {
            let some = |name: &str, v: Option<f64>, lo, hi| {
                v.map(|v| within(&format!("lighting.sun.{name}"), v, lo, hi))
                    .transpose()
            };
            l.azimuth = some("azimuth_deg", sun.azimuth_deg, 0.0, 360.0)?;
            l.elevation = some("elevation_deg", sun.elevation_deg, 0.0, 90.0)?;
            l.sun_intensity = some("intensity", sun.intensity, 0.0, 10.0)?;
            l.softness = some("softness", sun.softness, 0.0, 1.0)?;
            l.sun_colour = sun
                .colour
                .map(|c| colour_in("lighting.sun.colour", c))
                .transpose()?;
        }
        if let Some(v) = s.sky_intensity {
            l.sky = Some(within("lighting.sky_intensity", v, 0.0, 4.0)?);
        }
        if let Some(v) = s.exposure {
            l.exposure = within("lighting.exposure", v, -4.0, 4.0)?;
        }
        let lamps = s.lights.as_deref().unwrap_or(&[]);
        if lamps.len() > MAX_LAMPS {
            return Err(invalid(format!(
                "lighting.lights can hold at most {MAX_LAMPS} lights, not {}.",
                lamps.len()
            )));
        }
        for (i, a) in lamps.iter().enumerate() {
            let at = format!("lighting.lights[{i}]");
            let spot = match a.kind.trim().to_ascii_lowercase().as_str() {
                "point" => false,
                "spot" => true,
                other => {
                    return Err(invalid(format!(
                        "{at}.kind must be point or spot, not `{other}`."
                    )));
                }
            };
            let position = point_in(&format!("{at}.position"), a.position)?;
            let target = match (spot, a.target) {
                (true, Some(t)) => point_in(&format!("{at}.target"), t)?,
                (true, None) => {
                    return Err(invalid(format!(
                        "{at} is a spot, so it needs a `target` to shine at."
                    )));
                }
                (false, Some(_)) => {
                    return Err(invalid(format!(
                        "{at} is a point light and has no `target`: only a spot has one."
                    )));
                }
                (false, None) => position,
            };
            if spot && target == position {
                return Err(invalid(format!(
                    "{at}.target must not be the same point as its position."
                )));
            }
            if !spot && a.cone_deg.is_some() {
                return Err(invalid(format!(
                    "{at} is a point light and has no `cone_deg`: only a spot has one."
                )));
            }
            l.lamps.push(Lamp {
                spot,
                position,
                target,
                intensity: within(
                    &format!("{at}.intensity"),
                    a.intensity.unwrap_or(1.0),
                    0.0,
                    100.0,
                )?,
                colour: colour_in(&format!("{at}.colour"), a.colour.unwrap_or([255.0; 3]))?,
                radius: a
                    .radius
                    .map(|r| within(&format!("{at}.radius"), r, 0.0, 1e9))
                    .transpose()?,
                cone_deg: within(
                    &format!("{at}.cone_deg"),
                    a.cone_deg.unwrap_or(45.0),
                    1.0,
                    179.0,
                )?,
            });
        }
        Ok(l)
    }

    /// The lights for a camera and the box round the model.
    pub fn rig(&self, cam: &Camera, bounds: ([f64; 3], [f64; 3])) -> Rig {
        let (lo, hi) = bounds;
        let d = [0, 1, 2].map(|k| hi[k] - lo[k]);
        let reference = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
        let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let mut lights = Lights::studio(cam);
        let mut environment = Environment::default();
        let mut floor = GROUND_COLOUR;
        let mut suns = Vec::new();
        let mut points = Vec::new();
        let mut preset_lamps = Vec::new();
        match self.preset {
            Preset::Daylight | Preset::Custom => {}
            Preset::Studio => {
                let back = back_of(cam);
                let up = [0.0, 0.0, 1.0];
                let right = unit(cross(back, up));
                let right = if dot(right, cam.basis().0) < 0.0 {
                    scale(right, -1.0)
                } else {
                    right
                };
                lights.key.colour = [0.80; 3];
                lights.key.radius_deg = 12.0;
                lights.fill.colour = [0.30; 3];
                lights.ambient = [0.30; 3];
                // behind the model, a little to the right and high up, lighting its edges
                let rim = unit(add(
                    add(scale(back, -0.8), scale(right, 0.35)),
                    scale(up, 0.7),
                ));
                suns.push(Light {
                    direction: rim,
                    colour: [0.55; 3],
                    radius_deg: 4.0,
                    shadows: false,
                });
                environment = Environment {
                    sky_top: [0.50; 3],
                    horizon: [0.60; 3],
                };
                floor = [140; 3];
            }
            Preset::Overcast => {
                lights.key.direction = unit([-0.2, -0.3, 1.0]);
                lights.key.colour = [0.30, 0.30, 0.31];
                lights.key.radius_deg = 60.0;
                lights.fill.colour = [0.0; 3];
                lights.ambient = [0.60, 0.62, 0.65];
                environment = Environment {
                    sky_top: [0.78, 0.80, 0.84],
                    horizon: [0.88, 0.89, 0.91],
                };
            }
            Preset::Night => {
                lights.key.direction = unit([-0.3, -0.4, 1.0]);
                lights.key.colour = [0.05, 0.07, 0.14];
                lights.key.radius_deg = 2.0;
                lights.fill.colour = [0.02, 0.03, 0.06];
                lights.ambient = [0.04, 0.05, 0.09];
                environment = Environment {
                    sky_top: [0.02, 0.03, 0.08],
                    horizon: [0.05, 0.07, 0.14],
                };
                floor = [210, 210, 220];
                preset_lamps.push(Lamp {
                    spot: false,
                    position: [
                        centre[0] - 0.5 * reference,
                        centre[1] - 0.7 * reference,
                        centre[2] + 0.9 * reference,
                    ],
                    target: centre,
                    intensity: 0.7,
                    colour: [255.0, 190.0, 120.0],
                    radius: None,
                    cone_deg: 45.0,
                });
            }
        }
        // the sun: only the key light takes a direction, a colour and a size; all directional
        // lights of the preset share the strength
        let k = lights.key.direction;
        let az0 = k[0].atan2(k[1]).to_degrees();
        let el0 = k[2].clamp(-1.0, 1.0).asin().to_degrees();
        if self.azimuth.is_some() || self.elevation.is_some() {
            let az = self.azimuth.unwrap_or(az0).to_radians();
            let el = self.elevation.unwrap_or(el0).to_radians();
            lights.key.direction = [el.cos() * az.sin(), el.cos() * az.cos(), el.sin()];
        }
        if let Some(c) = self.sun_colour {
            lights.key.colour = c.map(|v| v / 255.0);
        }
        if let Some(s) = self.softness {
            lights.key.radius_deg = s * SOFT_DEG;
        }
        if let Some(i) = self.sun_intensity {
            lights.key.colour = lights.key.colour.map(|v| v * i);
            lights.fill.colour = lights.fill.colour.map(|v| v * i);
            for s in &mut suns {
                s.colour = s.colour.map(|v| v * i);
            }
        }
        if let Some(s) = self.sky {
            environment.sky_top = environment.sky_top.map(|v| v * s);
            environment.horizon = environment.horizon.map(|v| v * s);
            lights.ambient = lights.ambient.map(|v| v * s);
        }
        let sun_dir = lights.key.direction;
        let mut lamp_report = Vec::new();
        let all = preset_lamps
            .iter()
            .map(|l| (l, true))
            .chain(self.lamps.iter().map(|l| (l, false)));
        for (a, from_preset) in all {
            let radius = a.radius.unwrap_or(0.03 * reference);
            let scale_to = a.intensity * reference * reference;
            points.push(PointLight {
                position: a.position,
                colour: a.colour.map(|v| v / 255.0 * scale_to),
                radius,
                spot: a.spot.then(|| (sub(a.target, a.position), a.cone_deg)),
                shadows: true,
            });
            let mut r = json!({
                "kind": if a.spot { "spot" } else { "point" },
                "position": a.position, "intensity": a.intensity,
                "colour": a.colour, "radius": radius,
            });
            if a.spot {
                r["target"] = json!(a.target);
                r["cone_deg"] = json!(a.cone_deg);
            }
            if from_preset {
                r["preset"] = json!(true);
            }
            lamp_report.push(r);
        }
        let azimuth = {
            let a = sun_dir[0].atan2(sun_dir[1]).to_degrees();
            if a < 0.0 { a + 360.0 } else { a }
        };
        let key = lights.key;
        let base_colour = self.sun_colour.unwrap_or_else(|| {
            let i = self.sun_intensity.unwrap_or(1.0);
            let c = key.colour.map(|v| v * 255.0);
            if i > 0.0 { c.map(|v| v / i) } else { c }
        });
        let report = json!({
            "preset": self.preset.name(),
            "sun": {
                "azimuth_deg": azimuth,
                "elevation_deg": sun_dir[2].clamp(-1.0, 1.0).asin().to_degrees(),
                "intensity": self.sun_intensity.unwrap_or(1.0),
                "colour": base_colour,
                "softness": key.radius_deg / SOFT_DEG,
            },
            "sky_intensity": self.sky.unwrap_or(1.0),
            "exposure": self.exposure,
            "lights": lamp_report,
            "floor_colour": floor,
            "reference_distance_mm": reference,
        });
        Rig {
            lights,
            suns,
            environment,
            floor,
            points,
            exposure: self.exposure,
            report,
        }
    }
}

type V3 = [f64; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(v: V3) -> V3 {
    let n = dot(v, v).sqrt();
    if n < 1e-300 {
        [0.0, 0.0, 1.0]
    } else {
        scale(v, 1.0 / n)
    }
}

/// Which way is back from the model towards the viewer, level with the ground.
fn back_of(cam: &Camera) -> V3 {
    let (_, u, f) = cam.basis();
    let flat = |v: V3| unit([v[0], v[1], 0.0]);
    if f[2].abs() > 0.95 {
        flat(scale(u, -f[2].signum()))
    } else {
        flat(scale(f, -1.0))
    }
}

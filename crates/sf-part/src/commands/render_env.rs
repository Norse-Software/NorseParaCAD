//! A picture of the sky as the light of a realistic picture (F15.1b): the `environment` option
//! of `lighting` on `view.render_realistic`, `view.render_animation` and `anim.render`.
//!
//! `environment` is `{path, intensity, rotation_deg}`. `path` is a Radiance `.hdr` file (RGBE;
//! OpenEXR is not read), relative to the project folder or absolute. The tracer
//! (`sf_render::Hdri`) then shows the picture as the sky and lights the model with it: the
//! picture's light, taken over the hemisphere above each surface point with rays weighted by
//! the cosine and blocked by the model, replaces the plain ambient light. The sun and the
//! other lights of `lighting` stay (put the sun's `intensity` to 0 to light with the sky
//! alone). `intensity` (0 to 100, 1 is the picture's own) multiplies the light; `rotation_deg`
//! turns the sky about the vertical axis, counter-clockwise seen from above. The picture is
//! read once and kept for the next call while the file is unchanged.

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_render::Hdri;

use super::render_light::LightingSpec;

/// The largest file read, in bytes.
const MAX_FILE: u64 = 512 * 1024 * 1024;

/// A sky picture to light the model with.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentSpec {
    /// A Radiance `.hdr` file (RGBE), inside the project folder or an absolute path. Left out
    /// when `generated` is given.
    #[serde(default)]
    pub path: String,
    /// A sky made in code instead of a file: `studio`, `day` or `dusk` (a soft grey backdrop,
    /// a clear day, or dusk with a warm horizon). The sun of `lighting.sun`, if there is one, is
    /// in it as a bright glow.
    pub generated: Option<String>,
    /// How bright the sky is, 0 to 100 (1 is the file's own). 1 when left out.
    pub intensity: Option<f64>,
    /// Turns the sky about the vertical axis, in degrees, counter-clockwise seen from above.
    /// 0 when left out.
    pub rotation_deg: Option<f64>,
}

type Cached = (std::path::PathBuf, u64, SystemTime, Arc<Hdri>);
static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn bad(message: String) -> CommandError {
    CommandError::new("invalid_input", message)
}

/// The sky picture a `lighting` asks for, with its intensity and rotation (None when it asks
/// for none).
pub fn load(
    session: &Session,
    lighting: Option<&LightingSpec>,
) -> Result<Option<Arc<Hdri>>, CommandError> {
    let Some(spec) = lighting.and_then(|l| l.environment.as_ref()) else {
        return Ok(None);
    };
    let intensity = spec.intensity.unwrap_or(1.0);
    if !(0.0..=100.0).contains(&intensity) {
        return Err(bad(format!(
            "lighting.environment.intensity must be from 0 to 100, not {intensity}."
        )));
    }
    let rotation = spec.rotation_deg.unwrap_or(0.0);
    if !(rotation.is_finite() && rotation.abs() <= 3600.0) {
        return Err(bad(format!(
            "lighting.environment.rotation_deg must be from -3600 to 3600, not {rotation}."
        )));
    }
    if let Some(key) = &spec.generated {
        let sky = sf_render::display::Sky::from_key(key)
            .filter(|s| *s != sf_render::display::Sky::Theme)
            .ok_or_else(|| {
                bad(format!(
                    "lighting.environment.generated must be studio, day or dusk, not `{key}`."
                ))
            })?;
        let sun = lighting.and_then(|l| l.sun.as_ref()).map(|s| {
            (
                s.azimuth_deg.unwrap_or(200.0),
                s.elevation_deg.unwrap_or(50.0),
                s.intensity.unwrap_or(1.0),
            )
        });
        let floor = sf_render::display::DisplaySettings::default().floor_colour;
        let picture =
            sf_render::display::generated_sky(sky, floor, sun, 1.0, 64).map_err(|e| bad(e.0))?;
        return Ok(Some(Arc::new(picture.with_light(intensity, rotation))));
    }
    let path = session.resolve_path(&spec.path, false)?;
    let is_hdr = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("hdr"));
    if !is_hdr {
        return Err(bad(format!(
            "lighting.environment.path `{}` must be a Radiance .hdr file (OpenEXR and other formats are not read).",
            spec.path
        )));
    }
    let meta = std::fs::metadata(&path).map_err(|e| {
        CommandError::new(
            "file_not_found",
            format!("could not open the sky picture {}: {e}", path.display()),
        )
    })?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(bad(format!(
            "the sky picture {} is not a file, or is bigger than {} MB.",
            path.display(),
            MAX_FILE / 1024 / 1024
        )));
    }
    let stamp = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let cached = CACHE
        .lock()
        .ok()
        .and_then(|c| c.as_ref().cloned())
        .filter(|(p, len, t, _)| *p == path && *len == meta.len() && *t == stamp)
        .map(|c| c.3);
    let picture = match cached {
        Some(p) => p,
        None => {
            let bytes = std::fs::read(&path).map_err(|e| {
                CommandError::new(
                    "file_error",
                    format!("could not read the sky picture {}: {e}", path.display()),
                )
            })?;
            let p = Arc::new(Hdri::from_rgbe(&bytes).map_err(|e| {
                CommandError::new("invalid_input", format!("{}: {}", path.display(), e.0))
            })?);
            if let Ok(mut c) = CACHE.lock() {
                *c = Some((path.clone(), meta.len(), stamp, Arc::clone(&p)));
            }
            p
        }
    };
    Ok(Some(Arc::new(
        picture.as_ref().clone().with_light(intensity, rotation),
    )))
}

/// What the answer says about the sky picture.
pub fn report(h: &Hdri) -> Value {
    json!({
        "width": h.width(), "height": h.height(),
        "intensity": h.intensity(), "rotation_deg": h.rotation_deg(),
    })
}

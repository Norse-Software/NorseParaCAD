//! How the view is dressed (wave 5, agent 5.5): `view.display` says and `view.set_display`
//! changes the shadow, the floor, the reflection in it, the sky and the lens of the camera.
//! The settings live in a [`DisplayLink`] the window shares with the session, so what an agent
//! sets is what the 3D view shows, and what a person sets in the Display window is what
//! `view.render` draws. The maths is in `sf_render::display`.

use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{
    CommandError, CommandKind, CommandRegistry, CommandResult, NoInput, Output,
};
use sf_core::session::Session;
use sf_render::display::{DisplaySettings, Sky};

const MODULE: &str = "view";

/// The settings, shared between the session and the window (kept in the session).
#[derive(Debug, Clone, Default)]
pub struct DisplayLink(pub Arc<Mutex<DisplaySettings>>);

impl DisplayLink {
    pub fn get(&self) -> DisplaySettings {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set(&self, s: DisplaySettings) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = s;
    }
}

/// Give the session the window's link (on the session's thread). Settings asked for before
/// the window was there are kept.
pub fn install(session: &mut Session, link: DisplayLink) {
    let before = session.ext::<DisplayLink>().get();
    if before != DisplaySettings::default() {
        link.set(before);
    }
    *session.ext::<DisplayLink>() = link;
}

/// What the answers say about the settings.
pub fn describe(s: &DisplaySettings, note: Option<&str>) -> Value {
    json!({
        "shadows": s.shadows,
        "shadow_strength": s.shadow_strength,
        "light_azimuth_deg": s.light_azimuth_deg,
        "light_elevation_deg": s.light_elevation_deg,
        "floor": s.floor,
        "floor_colour": s.floor_colour,
        "reflection": s.reflection,
        "sky": s.sky.key(),
        "sky_strength": s.sky_strength,
        "perspective": s.perspective,
        "fov_deg": s.fov_deg,
        "note": note,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetDisplayInput {
    /// A shadow of the model on the floor (the floor is drawn with it).
    shadows: Option<bool>,
    /// How dark the shadow is, 0 to 1.
    shadow_strength: Option<f64>,
    /// Compass direction of the light, 0 to 360: 0 towards +Y, 90 towards +X.
    light_azimuth_deg: Option<f64>,
    /// Height of the light above the horizon, 5 to 90.
    light_elevation_deg: Option<f64>,
    /// A floor under the model, at its lowest point.
    floor: Option<bool>,
    /// The floor's colour as [r, g, b], each 0 to 255.
    floor_colour: Option<[u8; 3]>,
    /// How much of the model shows in the floor, 0 (none) to 1 (a mirror). More than 0 draws the floor.
    reflection: Option<f64>,
    /// The sky: `theme` (the window's colours), `studio`, `day` or `dusk`.
    sky: Option<String>,
    /// How strong the light of the generated sky is, 0 to 4.
    sky_strength: Option<f64>,
    /// Perspective (true) or a parallel view (false) for the pictures `view.render` makes.
    perspective: Option<bool>,
    /// The vertical field of view of a perspective view, 10 to 120 degrees.
    fov_deg: Option<f64>,
}

fn set_display(session: &mut Session, i: SetDisplayInput) -> CommandResult {
    let link = session.ext::<DisplayLink>().clone();
    let mut s = link.get();
    if let Some(v) = i.shadows {
        s.shadows = v;
    }
    if let Some(v) = i.shadow_strength {
        s.shadow_strength = v;
    }
    if let Some(v) = i.light_azimuth_deg {
        s.light_azimuth_deg = v;
    }
    if let Some(v) = i.light_elevation_deg {
        s.light_elevation_deg = v;
    }
    if let Some(v) = i.floor {
        s.floor = v;
    }
    if let Some(v) = i.floor_colour {
        s.floor_colour = v;
    }
    if let Some(v) = i.reflection {
        s.reflection = v;
    }
    if let Some(k) = i.sky {
        s.sky = Sky::from_key(&k).ok_or_else(|| {
            CommandError::new("invalid_input", format!("There is no sky called `{k}`."))
                .with_hint("The skies are theme, studio, day and dusk.")
        })?;
    }
    if let Some(v) = i.sky_strength {
        s.sky_strength = v;
    }
    if let Some(v) = i.perspective {
        s.perspective = v;
    }
    if let Some(v) = i.fov_deg {
        s.fov_deg = v;
    }
    s.check()
        .map_err(|m| CommandError::new("invalid_input", m))?;
    link.set(s);
    Ok(Output::new(describe(&s, None)))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "view.display",
        CommandKind::Read,
        "Say how the view is dressed: the shadow of the model on the floor, the floor, the reflection in it, the sky, the light's direction and the camera's lens (perspective or parallel, field of view).",
        |s: &mut Session, _: NoInput| Ok(Output::new(describe(&s.ext::<DisplayLink>().get(), None))),
    );
    r.add(
        MODULE,
        "view.set_display",
        CommandKind::Session,
        "Dress the view: a floor under the model, its shadow (light direction and height), a reflection in the floor, a generated sky (theme, studio, day, dusk) and the camera (perspective with a field of view, or parallel). The window shows it and `view.render` draws it. What is left out is kept.",
        set_display,
    );
}

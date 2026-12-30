//! The Look kept in a document (F14.3, written by the `look.*` commands of `sf-sculpt`): what
//! `view.render_realistic` and `view.render_animation` take from it when the call does not give
//! it. The Look sits in the document's model under `look`: `lighting` (as the `lighting` of the
//! call, without environment), `environment`, `background`, `ground` and `camera` (a camera in
//! full).
//!
//! The rules: a part the call gives wins. A `lighting` given without `environment` still gets
//! the Look's environment (so a window that only chooses the light keeps the document's sky).
//! A call with `look: false` leaves the whole Look out. `view: "look"` asks for the Look's
//! camera by name.

use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;

use super::render_env::EnvironmentSpec;
use super::render_light::LightingSpec;
use super::render_real::{BackgroundSpec, CameraSpec};

/// The key in the document's model.
pub const KEY: &str = "look";

/// The Look as the render commands read it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DocLook {
    pub lighting: Option<LightingSpec>,
    pub environment: Option<EnvironmentSpec>,
    pub background: Option<BackgroundSpec>,
    pub ground: Option<bool>,
    pub camera: Option<CameraSpec>,
    pub camera_name: Option<String>,
}

/// The Look of a document; an empty one with `use_look` false or when the document has none.
pub fn of(session: &Session, doc: Option<&str>, use_look: bool) -> Result<DocLook, CommandError> {
    if !use_look {
        return Ok(DocLook::default());
    }
    let (_, entry) = session.entry(doc)?;
    match entry.doc.model.get(KEY) {
        None | Some(Value::Null) => Ok(DocLook::default()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
            CommandError::new(
                "bad_look",
                format!("The Look kept in this document cannot be read: {e}"),
            )
            .with_hint("Set it again with look.set, or take it away with look.clear.")
        }),
    }
}

impl DocLook {
    /// The lighting to use; the parts the Look gave (`lighting`, `environment`) are added to
    /// `used`.
    pub fn lighting(
        &self,
        given: Option<&LightingSpec>,
        used: &mut Vec<&'static str>,
    ) -> Option<LightingSpec> {
        let mut l = match given {
            Some(g) => Some(g.clone()),
            None => {
                if self.lighting.is_some() {
                    used.push("lighting");
                }
                self.lighting.clone()
            }
        };
        if let Some(e) = &self.environment
            && l.as_ref().is_none_or(|x| x.environment.is_none())
        {
            used.push("environment");
            let mut x = l.unwrap_or_default();
            x.environment = Some(e.clone());
            l = Some(x);
        }
        l
    }

    /// What the answer says the Look gave.
    pub fn report(&self, parts: &[&str]) -> Value {
        json!({"used": parts, "camera_name": self.camera_name})
    }
}

/// The error of `view: "look"` on a document whose Look has no camera.
pub fn no_camera() -> CommandError {
    CommandError::new("no_look_camera", "The document's Look has no camera.")
        .with_hint("Set one with look.set (camera or camera_view), or give another view.")
}

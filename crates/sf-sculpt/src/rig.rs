//! A rig is a frame with its skin, ready to be asked for places: the pair every edit and every
//! look at a sculpt needs. For a box, cylinder or sphere it is made from the document alone.
//! For a sculpt on a real body the geometry lives in the body, which only the part engine can
//! rebuild, so the rig is made by a pair of hooks that `sf-sculpt-brep` installs
//! (`install_brep`). The hooks are process-wide because a registry is built before any
//! session exists and the sculpt crate must not depend on the kernel.

use crate::document::Document;
use crate::frame::{Frame, FrameSpec};
use crate::skin::Skin;
use serde_json::Value;
use sf_core::command::CommandError;
use sf_core::session::Session;
use std::rc::Rc;
use std::sync::OnceLock;

/// A frame and the skin that hangs on it.
#[derive(Clone)]
pub struct Rig {
    pub frame: Rc<dyn Frame>,
    pub skin: Rc<Skin>,
}

impl Rig {
    /// The rig of a sculpt on a box, cylinder or sphere. None for a sculpt on a body.
    pub fn analytic(d: &Document) -> Option<Rig> {
        if matches!(d.frame, FrameSpec::Brep(_)) {
            return None;
        }
        Some(Rig {
            frame: Rc::new(d.frame),
            skin: Rc::new(d.skin()),
        })
    }

    pub fn is_body(&self) -> bool {
        self.frame.kind() == crate::frame::FrameKind::Brep
    }
}

/// Everything that is needed to hang a skin on a body: stored in the sculpt so a saved file
/// opens again and finds the body, whatever its parameters have become.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BrepBinding {
    /// The name of the body in the part.
    pub body: String,
    /// Changes whenever the skin is made anew; keys the caches.
    pub uid: u64,
    /// The longest edge of a skin cell in millimetres.
    pub edge_mm: f64,
    /// A stable reference (`sf-naming`, as JSON) for each face the skin was made on.
    pub faces: Vec<Value>,
    /// For each skin point its places `[face number, u, v]` (u and v 0..1 over the face), the
    /// owning face first.
    pub places: Vec<Vec<[f64; 3]>>,
    /// The triangles over the points, wound outwards.
    pub triangles: Vec<[u32; 3]>,
    /// Where the points lay when the skin was made (or last declared at rest): the reference of
    /// the heat map.
    pub rest: Vec<[f64; 3]>,
}

impl BrepBinding {
    /// The skin this binding describes: points `[k, 0, 0]`, each at its owning place.
    pub fn skin(&self, cells: u32) -> Skin {
        let anchors = (0..self.places.len()).map(|k| [k as u32, 0, 0]).collect();
        let params = self
            .places
            .iter()
            .map(|l| l.first().copied().unwrap_or([0.0; 3]))
            .collect();
        Skin::from_parts(
            crate::frame::FrameKind::Brep,
            cells,
            anchors,
            params,
            self.triangles.clone(),
        )
    }
}

/// Make the binding and the frame of a new sculpt on a body: the session, the document id, the
/// body (a name, or its number in the part, or none for the only body) and the number of
/// cells along the longest edge of the body.
pub type BindFn = fn(
    &mut Session,
    &str,
    Option<&Value>,
    u32,
) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError>;

/// The frame of an existing sculpt on a body, found again in the part as it is now: the
/// session, the document id, the sculpt name and its binding.
pub type FrameFn =
    fn(&mut Session, &str, &str, &BrepBinding) -> Result<Rc<dyn Frame>, CommandError>;

/// Make a new binding and frame for a sculpt whose body is known (a remesh): as `BindFn` with
/// the body name.
pub type RebindFn =
    fn(&mut Session, &str, &str, u32) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError>;

#[derive(Clone, Copy)]
pub struct BrepHooks {
    pub bind: BindFn,
    pub frame: FrameFn,
    pub rebind: RebindFn,
}

static HOOKS: OnceLock<BrepHooks> = OnceLock::new();

/// Install the hooks for sculpts on bodies (once; later calls do nothing).
pub fn install_brep(h: BrepHooks) {
    let _ = HOOKS.set(h);
}

pub fn brep_hooks() -> Result<BrepHooks, CommandError> {
    HOOKS.get().copied().ok_or_else(|| {
        CommandError::new(
            "no_body_frames",
            "This program was started without support for sculpts on bodies.",
        )
        .with_hint("The embedding program must call sf_sculpt_brep::install().")
    })
}

/// The rig of a sculpt of a document in the session.
pub fn rig_of(s: &mut Session, doc: &str, sculpt: &str, d: &Document) -> Result<Rig, CommandError> {
    if let Some(r) = Rig::analytic(d) {
        return Ok(r);
    }
    let Some(binding) = &d.brep else {
        return Err(CommandError::new(
            "bad_sculpt_data",
            format!("The sculpt `{sculpt}` is on a body but has no binding to it."),
        ));
    };
    let hooks = brep_hooks()?;
    let frame = (hooks.frame)(s, doc, sculpt, binding)?;
    Ok(Rig {
        frame,
        skin: Rc::new(binding.skin(d.n)),
    })
}

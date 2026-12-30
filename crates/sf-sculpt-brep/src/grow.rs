//! A body that gains or loses faces under a sculpt: a cylinder joined to a box, a hole cut
//! through it. The skin's triangles and the face numbers in it were made for the faces the body
//! had, so they cannot be carried over (that pulled the skin across the new body like an
//! accordion). Instead a fresh watertight skin is made over the new body at the same detail,
//! and the sculpt is carried over by position: the places that lie on the old surface (the
//! faces that did not change) take their offsets, the faces that are new start at zero, and the
//! offsets fade out over the seam.
//!
//! `register` hangs this on the command registry, so it happens inside the undo step of the
//! command that changed the body (one Undo takes the feature and the new skin back together).

use crate::{BrepError, BrepFrame};
use serde_json::Value;
use sf_core::command::{CommandHooks, CommandRegistry, Output};
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_sculpt::commands::store::{MAX_RESOLUTION, Store};
use sf_sculpt::{CarryReach, Layer, carry_between};
use std::rc::Rc;

/// How far from the old surface a new skin point still takes the old sculpt in full, and how far
/// beyond that it fades out, in skin edges.
pub const NEAR_EDGES: f64 = 0.35;
pub const FEATHER_EDGES: f64 = 2.0;

/// Whether `shape` has a face that none of the faces `old` was made on is (a cylinder joined on,
/// the wall of a hole): the skin cannot cover it, so it has to be made anew. A body that only
/// lost faces (a feature suppressed) is not this: the skin stays and the sculpt on the faces
/// that went is loose (see `sf_sculpt::loose`), and comes back with them.
pub fn topology_changed(old: &BrepFrame, shape: &Shape) -> Result<bool, BrepError> {
    let faces = shape.faces()?;
    let mut claimed = vec![false; faces.len()];
    for i in 0..old.face_count() {
        let Some(mut reference) = old.face_reference(i).cloned() else {
            continue;
        };
        let Some(sub) = reference.rebind(shape)? else {
            continue;
        };
        if !reference.resolved {
            continue;
        }
        if let Some(k) = faces.iter().position(|f| f.same_as(&sub)) {
            claimed[k] = true;
        }
    }
    Ok(claimed.contains(&false))
}

/// Whether `shape` is another shape than the one `old` was made on (another volume or extent). Used
/// with a feature that was added since: a box joined on top of a box with the same footprint has
/// the six faces the box had, each found again on the new body, yet it is not the box stretched;
/// the sides that were sculpted must stay where they are and the old top is inside the body now.
/// A feature that was only edited (a dimension) is not this: the skin follows the faces.
pub fn reshaped(old: &BrepFrame, shape: &Shape) -> Result<bool, BrepError> {
    let (a, b) = (old.shape().properties()?, shape.properties()?);
    let scale = a.volume.abs().max(b.volume.abs()).cbrt().max(1.0);
    let moved = match (a.bbox, b.bbox) {
        (Some(x), Some(y)) => (0..3).any(|k| {
            (x.min[k] - y.min[k]).abs() > 1e-6 * scale || (x.max[k] - y.max[k]).abs() > 1e-6 * scale
        }),
        _ => true,
    };
    Ok(moved || (a.volume - b.volume).abs() > 1e-9 * a.volume.abs().max(b.volume.abs()))
}

/// A new frame on `shape` as detailed as `old`, and the layers carried over onto its skin.
/// `cells` is the number of cells along the longest side the new skin has.
pub fn grow(
    old: &BrepFrame,
    shape: Shape,
    layers: &[Layer],
) -> Result<(BrepFrame, Vec<Layer>, u32), BrepError> {
    let edge = old.resolution();
    let longest = shape
        .bounding_box()?
        .ok_or_else(|| BrepError("the body has no extent".to_owned()))?
        .size()
        .iter()
        .fold(0.0f64, |m, v| m.max(*v));
    // a skin finer than a command may make is made as fine as that
    let cells = ((longest / edge).ceil().max(1.0) as u32).min(MAX_RESOLUTION);
    let edge = edge.max(longest / f64::from(cells));
    let frame = BrepFrame::new(shape, edge)?;
    let reach = CarryReach {
        near: NEAR_EDGES * edge,
        far: (NEAR_EDGES + FEATHER_EDGES) * edge,
    };
    let layers = carry_between(old.skin(), old, layers, frame.skin(), &frame, reach);
    Ok((frame, layers, cells))
}

/// Make the sculpts on bodies follow a body that has new faces. After a command that changed a
/// document, every sculpt on a body whose faces are not the faces its skin was made on gets a
/// new skin (see the module text).
struct Grow;

impl CommandHooks for Grow {
    fn after(
        &self,
        session: &mut Session,
        name: &str,
        _args: &Value,
        _output: &Output,
        changed: &[String],
    ) -> Vec<String> {
        // a sculpt command changes the sculpts of a document, never its part, so no body has
        // other faces than before it (the skin it worked on was found on the body as it is)
        if name.starts_with("sculpt.") {
            return Vec::new();
        }
        let mut notes = Vec::new();
        for doc in changed {
            match crate::install::regrow(session, doc) {
                Ok(n) => notes.extend(n),
                Err(e) => notes.push(format!("A sculpt could not follow the body: {}", e.message)),
            }
        }
        notes
    }
}

/// Have the registry make the skins follow bodies that gain or lose faces. Call it after the
/// sculpt commands are registered, once per registry.
pub fn register(registry: &mut CommandRegistry) {
    registry.add_hooks(Rc::new(Grow));
}

/// The sculpts of a document that are on bodies.
pub(crate) fn on_bodies(store: &Store) -> Vec<usize> {
    store
        .sculpts
        .iter()
        .enumerate()
        .filter(|(_, e)| e.sculpt.brep.is_some())
        .map(|(i, _)| i)
        .collect()
}

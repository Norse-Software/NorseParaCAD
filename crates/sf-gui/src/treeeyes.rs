//! The eyes of the Model tree on rows that are not features: `Origin` and its three planes, and
//! `Sculpts` with each sculpt. An eye shows or hides what the row stands for in the 3D view.
//!
//! The planes keep what the person turned them to (`Sketch3d::origin_toggles`); a plane that was
//! never turned is shown while the part has no body and hidden once it has one, as it always was.
//! A sculpt is hidden by hiding the body of the view that carries its skin (`Doc::hidden`).

use eframe::egui::{self, Ui};

use crate::docs::Doc;

/// Whether origin plane `k` (0 XY, 1 XZ, 2 YZ) is drawn: what its eye says, else when the part has
/// no body yet.
pub fn plane_visible(toggles: &[Option<bool>; 3], k: usize, no_body: bool) -> bool {
    toggles[k].unwrap_or(no_body)
}

/// The eye of one origin plane.
pub fn toggle_plane(toggles: &mut [Option<bool>; 3], k: usize, no_body: bool) {
    let now = plane_visible(toggles, k, no_body);
    toggles[k] = Some(!now);
}

/// The eye of `Origin`: when any plane is drawn all are hidden, else all are shown.
pub fn toggle_origin(toggles: &mut [Option<bool>; 3], no_body: bool) {
    let any = (0..3).any(|k| plane_visible(toggles, k, no_body));
    *toggles = [Some(!any); 3];
}

/// The body of the view that carries the skin of sculpt `name`: the body its skin took the place
/// of, else the skin's own (`sculptview::show_skins_kept` chooses it the same way). None for a
/// sculpt that draws nothing (an error, no vertices).
pub fn sculpt_body_id(doc: &Doc, name: &str) -> Option<u32> {
    let k = doc.sculpts.iter().position(|s| s.name == name)?;
    let v = &doc.sculpts[k];
    if v.error.is_some() || v.positions.is_empty() {
        return None;
    }
    let target = v
        .body
        .as_ref()
        .and_then(|n| doc.bodies.iter().position(|b| &b.name == n))
        .or_else(|| (v.frame == "body" && doc.bodies.len() == 1).then_some(0));
    Some(match target {
        Some(i) => doc.bodies[i].id,
        None => crate::sculptview::SKIN_ID + k as u32,
    })
}

/// Whether the skin of sculpt `name` is drawn.
pub fn sculpt_shown(doc: &Doc, name: &str) -> bool {
    sculpt_body_id(doc, name).is_none_or(|b| !doc.hidden.contains(&b))
}

/// What a click on the eye of `Sculpts` (all of them) or of one sculpt does: hide when it is
/// shown (for the group: when any is shown), else show.
pub fn toggle_sculpts(doc: &mut Doc, only: Option<&str>) {
    let names: Vec<String> = match only {
        Some(n) => vec![n.to_owned()],
        None => doc.sculpts.iter().map(|s| s.name.clone()).collect(),
    };
    let hide = names.iter().any(|n| sculpt_shown(doc, n));
    let ids: Vec<u32> = names
        .iter()
        .filter_map(|n| sculpt_body_id(doc, n))
        .collect();
    for id in ids {
        if hide {
            doc.hidden.insert(id);
        } else {
            doc.hidden.remove(&id);
        }
    }
}

/// An eye with a tip: `key` is the tip's key, `what` and `name` make the name it is found by
/// ("Hide origin plane XY Plane").
pub fn eye(ui: &mut Ui, key: &str, what: &str, name: &str, on: bool) -> egui::Response {
    let (resp, said) = crate::sketch3d::eye_parts(ui, what, name, on);
    crate::tips::on(resp, key, &said, None)
}

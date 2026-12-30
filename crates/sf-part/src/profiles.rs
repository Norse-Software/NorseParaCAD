//! Which closed regions of which sketches a feature consumes.

use serde_json::Value;
use sf_kernel::Shape;
use sf_profile::Region;
use sf_sketch::Plane;

use crate::context::BuildContext;
use crate::error::{Built, fail};

/// The regions a feature uses, each identified by its sketch and by a point on
/// it in that sketch's coordinates, so editing the sketch keeps the selection
/// pointing at the same loop even as entity ids and ordering change. Nothing is
/// selected by default: a feature has to be told which regions it uses.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSelection {
    pub items: Vec<(i64, f64, f64)>,
    pub tolerance: f64,
}

impl Default for ProfileSelection {
    fn default() -> Self {
        ProfileSelection {
            items: Vec::new(),
            tolerance: 2.0,
        }
    }
}

impl ProfileSelection {
    /// From the list a part file keeps: `[[sketch id, u, v], ...]`. Entries with
    /// fewer than three numbers are ignored.
    pub fn from_json(data: Option<&Value>) -> Self {
        let mut out = ProfileSelection::default();
        let Some(list) = data.and_then(Value::as_array) else {
            return out;
        };
        for entry in list {
            let Some(e) = entry.as_array().filter(|e| e.len() >= 3) else {
                continue;
            };
            let num = |v: &Value| v.as_f64().unwrap_or(0.0);
            out.items.push((num(&e[0]) as i64, num(&e[1]), num(&e[2])));
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// The sketches picked from, in order of first use.
    pub fn sketch_ids(&self) -> Vec<i64> {
        let mut seen = Vec::new();
        for &(id, _, _) in &self.items {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen
    }
}

/// The shape a feature works on, plus the plane it was drawn on.
///
/// `sketch_id` is the whole-sketch form: files written before profiles existed
/// fall back to using every region of that sketch, outer loops minus the loops
/// inside them, so a plate drawn with a hole still extrudes with the hole.
pub fn resolve_profile(
    ctx: &BuildContext,
    profiles: &ProfileSelection,
    name: &str,
    sketch_id: i64,
) -> Built<(Shape, Plane)> {
    if profiles.is_empty() {
        if sketch_id != 0
            && let Some(sketch) = ctx.sketches.get(&sketch_id)
        {
            let shape = sf_profile::sketch_profile(sketch, None)
                .map_err(|e| crate::FeatureError(format!("{name}: {e}")))?;
            return Ok((shape, sketch.plane.clone()));
        }
        return fail(format!(
            "{name}: no profile selected - pick one or more closed regions"
        ));
    }

    // the regions of every sketch picked from, kept per sketch
    let mut available: Vec<(i64, Vec<Region>)> = Vec::new();
    for id in profiles.sketch_ids() {
        if let Some(sketch) = ctx.sketches.get(&id) {
            available.push((id, sf_profile::sketch_regions(sketch)));
        }
    }

    let mut chosen: Vec<(i64, &Region)> = Vec::new();
    for &(wanted, u, v) in &profiles.items {
        let candidates: &[Region] = available
            .iter()
            .find(|(id, _)| *id == wanted)
            .map_or(&[], |(_, r)| r.as_slice());
        let dist = |r: &Region| (u - r.centre[0]).hypot(v - r.centre[1]);

        let mut best: Option<&Region> = None;
        let mut best_distance = f64::INFINITY;
        for region in candidates {
            let d = dist(region);
            // a large region's identity point can travel a long way when a
            // parameter changes; a small one must not be mistaken for its
            // neighbour, so the allowance follows the region's own size
            let allowed = profiles.tolerance.max(region.area.max(1.0).sqrt() * 0.5);
            if d < best_distance.min(allowed) {
                best = Some(region);
                best_distance = d;
            }
        }
        // Auto-healing: nothing within reach, but the sketch has regions.
        if best.is_none() && !candidates.is_empty() {
            best = if candidates.len() == 1 {
                Some(&candidates[0])
            } else {
                candidates
                    .iter()
                    .reduce(|a, b| if dist(b) < dist(a) { b } else { a })
            };
        }
        if let Some(r) = best
            && !chosen
                .iter()
                .any(|(id, c)| *id == wanted && c.index == r.index)
        {
            chosen.push((wanted, r));
        }
    }

    let Some(&(first_sketch, _)) = chosen.first() else {
        // the sketch it was drawn from no longer closes: say where it is open
        // (`profile.open`), not only that the regions are gone
        if let Some(sketch) = profiles
            .sketch_ids()
            .into_iter()
            .filter_map(|id| ctx.sketches.get(&id))
            .find(|s| sf_profile::sketch_regions(s).is_empty() && !s.open_ends().is_empty())
        {
            return fail(format!(
                "{name}: sketch '{}' has no closed profile{}",
                sketch.name,
                sf_profile::open_gap_words(sketch)
            ));
        }
        return fail(format!(
            "{name}: the profiles it used no longer exist - reselect them"
        ));
    };
    let plane = ctx.sketches[&first_sketch].plane.clone();
    if chosen.len() == 1 {
        return Ok((chosen[0].1.face.clone(), plane));
    }
    // Regions that share an edge become a single face, so extruding them gives
    // one solid with one top rather than two prisms glued together with a seam.
    // Islands that do not touch stay separate inside the result.
    let faces: Vec<&Shape> = chosen.iter().map(|(_, r)| &r.face).collect();
    let Some(merged) = sf_kernel::fuse_all(&faces) else {
        return fail(format!("{name}: the chosen profiles produced nothing"));
    };
    Ok((sf_kernel::unify(&merged), plane))
}

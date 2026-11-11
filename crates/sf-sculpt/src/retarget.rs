//! Re-bake and retarget. After the frame has changed, the sculpt has followed it by stretching.
//! * `rebake(region)` declares that stretched shape the truth for the area: the offsets are
//!   stored again against the frame as it is now (the shape does not change) and the strokes
//!   made so far no longer count there, so a later retarget leaves the area alone.
//! * `retarget(region)` throws the stretched result away for the area and replays the stored
//!   strokes (brush centre as a place on the frame, radius and depth in millimetres, in order)
//!   on the frame as it is now, so a 10 mm brush is a 10 mm brush again.

use crate::frame::{Frame, Param, add, dist};
use crate::layer::{Layer, stroke_vector, world_of};
use crate::skin::{Anchor, Skin};
use serde::{Deserialize, Serialize};

/// An area of the skin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Region {
    /// Every anchor.
    All,
    /// The anchors within `radius` millimetres (on the frame as it is now) of the surface
    /// place `centre`.
    Ball { centre: Param, radius: f64 },
}

impl Region {
    /// A ball around a world point on the frame surface.
    pub fn around(frame: &(impl Frame + ?Sized), point: [f64; 3], radius: f64) -> Region {
        Region::Ball {
            centre: frame.param_of(point),
            radius,
        }
    }

    pub fn contains(&self, skin: &Skin, frame: &(impl Frame + ?Sized), anchor: Anchor) -> bool {
        match self {
            Region::All => true,
            Region::Ball { centre, radius } => {
                dist(skin.point(frame, anchor), frame.at(*centre)) <= *radius
            }
        }
    }
}

impl Layer {
    /// Make the current shape the truth for the area. Returns the number of anchors baked.
    pub fn rebake(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized), region: &Region) -> usize {
        let mut baked = 0;
        for &a in &skin.anchors {
            if !skin.exists(frame, a) || !region.contains(skin, frame, a) {
                continue;
            }
            if self.offsets.contains_key(&a) {
                let w = self.world_now(a, skin, frame);
                self.put_world(a, w, skin, frame);
            } else if self.strokes.is_empty() && !self.base.contains_key(&a) {
                continue;
            }
            self.bake_anchor(a);
            baked += 1;
        }
        baked
    }

    /// Replay the stored strokes on the frame as it is now, over the area. Anchors outside the
    /// area are not touched. Returns the number of anchors in the area that have an offset
    /// afterwards.
    pub fn retarget(
        &mut self,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
        region: &Region,
    ) -> usize {
        let mut with_offset = 0;
        for &a in &skin.anchors {
            if !skin.exists(frame, a) || !region.contains(skin, frame, a) {
                continue;
            }
            let p = skin.param(a);
            let (mut world, from, mut touched) = match self.base.get(&a) {
                Some(b) => (
                    b.stored.map_or([0.0; 3], |s| world_of(s, frame, p)),
                    b.from,
                    b.stored.is_some(),
                ),
                None => ([0.0; 3], 0, false),
            };
            for s in self.strokes.iter().skip(from) {
                if let Some(v) = stroke_vector(frame, s, p, self.mask_at(a)) {
                    world = add(world, v);
                    touched = true;
                }
            }
            if touched {
                self.put_world(a, world, skin, frame);
                with_offset += 1;
            } else {
                self.offsets.remove(&a);
            }
        }
        with_offset
    }
}

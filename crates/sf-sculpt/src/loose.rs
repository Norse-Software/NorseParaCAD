//! Loose anchors. When a frame change removes the place an anchor was on (a face of the frame
//! has gone, the frame has collapsed), the offsets stored on that anchor have nowhere to go.
//! They are marked loose: evaluation skips them, they can be listed, and each one can be
//! re-attached to the nearest anchor that still exists or deleted.

use crate::frame::{Frame, add, dist};
use crate::layer::Layer;
use crate::skin::{Anchor, Skin};

impl Layer {
    /// Compare the offsets with the frame as it is now: an offset on an anchor whose place has
    /// gone becomes loose, and one that is loose on a place that exists again becomes attached
    /// again. Returns the number of loose offsets afterwards.
    pub fn update_loose(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized)) -> usize {
        for (a, o) in self.offsets.iter_mut() {
            o.loose = !skin.exists(frame, *a);
        }
        self.loose_anchors().len()
    }

    /// The anchors whose offsets are loose, in a fixed order.
    pub fn loose_anchors(&self) -> Vec<Anchor> {
        let mut v: Vec<Anchor> = self
            .offsets
            .iter()
            .filter(|(_, o)| o.loose)
            .map(|(a, _)| *a)
            .collect();
        v.sort_unstable();
        v
    }

    /// The anchors whose offsets are loose now: flagged, or sitting on a place that has gone
    /// (without changing the layer, for a look at a frame that has changed).
    pub fn loose_on(&self, skin: &Skin, frame: &(impl Frame + ?Sized)) -> Vec<Anchor> {
        let mut v: Vec<Anchor> = self
            .offsets
            .iter()
            .filter(|(a, o)| o.loose || !skin.exists(frame, **a))
            .map(|(a, _)| *a)
            .collect();
        v.sort_unstable();
        v
    }

    pub fn is_loose(&self, anchor: Anchor) -> bool {
        self.offsets.get(&anchor).is_some_and(|o| o.loose)
    }

    /// Move the loose offset of `anchor` onto the nearest anchor that still exists (nearest on
    /// the frame as it is now; the offset keeps its world vector there, and is added to what
    /// the target already has). Returns the target, or None if the anchor is not loose or
    /// nothing exists any more.
    pub fn reattach(
        &mut self,
        anchor: Anchor,
        skin: &Skin,
        frame: &(impl Frame + ?Sized),
    ) -> Option<Anchor> {
        if !self.is_loose(anchor) {
            return None;
        }
        let from = skin.point(frame, anchor);
        let mut best: Option<(Anchor, f64)> = None;
        for &b in &skin.anchors {
            if !skin.exists(frame, b) || self.is_loose(b) {
                continue;
            }
            let d = dist(from, skin.point(frame, b));
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((b, d));
            }
        }
        let (target, _) = best?;
        let world = self.world_now(anchor, skin, frame);
        self.offsets.remove(&anchor);
        self.base.remove(&anchor);
        let sum = add(self.world_now(target, skin, frame), world);
        self.put_world(target, sum, skin, frame);
        self.bake_anchor(target);
        Some(target)
    }

    /// Re-attach every loose offset. Returns how many were moved.
    pub fn reattach_all(&mut self, skin: &Skin, frame: &(impl Frame + ?Sized)) -> usize {
        let mut moved = 0;
        for a in self.loose_anchors() {
            if self.reattach(a, skin, frame).is_some() {
                moved += 1;
            }
        }
        moved
    }

    /// Delete every loose offset. Returns how many were deleted.
    pub fn delete_loose(&mut self) -> usize {
        let gone = self.loose_anchors();
        for a in &gone {
            self.offsets.remove(a);
            self.base.remove(a);
        }
        gone.len()
    }
}

//! Overlapping corners: one flange's leg runs on past the corner and covers the end of the other
//! flange, the way a closed box corner is folded. Both flanges are bent 90 degrees on neighbouring
//! edges of a right-angled corner of the base.
//!
//! # The rule
//!
//! Call the flange that overlaps `O` (the corner's `flange1`) and the other one `U`, with inner
//! radii `rO` and `rU`, the sheet thickness `t` and the seam `g` (the corner's gap, 0 or more).
//!
//! * The leg of `O` gets a tab of `rU + t` past the corner: its end is then flush with the outer
//!   face of `U`'s wall. The tab is the leg only (from the end of the bend zone to the free edge):
//!   the bend zone stays where it was, so the two bends do not run into each other.
//! * The leg of `U` gets a tab of `rO - g` towards the corner, so it stops `g` short of the inner
//!   face of `O`'s wall. When `g` is more than `rO` there is no tab: the whole flange of `U` is cut
//!   back by `g - rO` at the corner instead (as an open corner cuts a flange).
//!
//! Below the legs, where the two bends meet, a square hole of `rU + t` by `rO + t` is left: the
//! corner relief that comes with every bent corner. In the flat pattern each tab is a rectangle on
//! the leg part of its flange's blank, `extend` along the edge by the leg's length across; its area
//! is added to the blank. Flanges on the flanges of an overlapping corner, and a corner relief on
//! it, are not made: they are refused.

use crate::extras::{Corner, CornerKind};
use crate::geom::{self, P2};
use crate::layout::{Layout, Placed};
use crate::model::{Flange, SheetError, Tree, fail};

/// A tab that an overlapping corner adds to the leg of one of its flanges.
#[derive(Debug, Clone, PartialEq)]
pub struct CornerTab {
    /// The corner it belongs to.
    pub corner: i64,
    /// The flange whose leg it lengthens.
    pub flange: i64,
    /// True when the tab is at the flange's end side (high distance along its edge), false at its
    /// start side.
    pub at_end: bool,
    /// How far it reaches past the end of the flange along the edge, in mm.
    pub extend: f64,
    /// The distances along the edge it covers (it lies past the flange: below 0 or past the
    /// edge's length).
    pub s_range: [f64; 2],
    /// Across the flat blank, from the start line of the bend: from the end of the bend zone to the
    /// free edge of the leg.
    pub y_range: [f64; 2],
    /// The tab in the flat pattern, counter-clockwise.
    pub polygon: Vec<P2>,
    /// Its area in the flat blank: `extend` times the leg length.
    pub area: f64,
}

impl Corner {
    /// What the corner cuts off flange `f` at the corner side, before any tab: half the seam for an
    /// open corner, nothing for a closed one, and for an overlapping one nothing on the flange that
    /// overlaps and `gap - radius` of the overlapping flange (when above 0) on the other.
    pub(crate) fn cut_back(&self, tree: &Tree, f: &Flange) -> f64 {
        match self.kind {
            CornerKind::Closed => 0.0,
            CornerKind::Open => self.gap / 2.0,
            CornerKind::Overlap => {
                if f.id == self.flange1 {
                    return 0.0;
                }
                let r_over = tree
                    .flanges
                    .iter()
                    .find(|o| o.id == self.flange1)
                    .map(|o| o.radius.unwrap_or(tree.def.radius))
                    .unwrap_or(tree.def.radius);
                (self.gap - r_over).max(0.0)
            }
        }
    }
}

impl Tree {
    /// The checks an overlapping corner needs before it is added: both flanges bent 90 degrees.
    pub(crate) fn check_overlap_corner(&self, c: &Corner) -> Result<(), SheetError> {
        if c.kind != CornerKind::Overlap {
            return Ok(());
        }
        for fid in [c.flange1, c.flange2] {
            if let Some(f) = self.flanges.iter().find(|f| f.id == fid)
                && (f.angle - 90.0).abs() > 1e-9
            {
                return fail(format!(
                    "flange {fid} is bent {} degrees: an overlapping corner is made for two flanges bent 90 degrees (use a closed or an open corner)",
                    f.angle
                ));
            }
        }
        Ok(())
    }

    /// The tabs of the overlapping corners (see [`CornerTab`]), with their checks: no flange on
    /// either flange, no corner relief, and no tab that runs into another piece of the flat blank.
    pub(crate) fn place_corner_tabs(&self, layout: &Layout) -> Result<Vec<CornerTab>, SheetError> {
        let n = self.base.points.len();
        let t = self.def.thickness;
        let mut out: Vec<CornerTab> = Vec::new();
        for c in &self.corners {
            if c.kind != CornerKind::Overlap {
                continue;
            }
            if self.corner_reliefs.iter().any(|(id, _)| *id == c.id) {
                return fail(
                    "an overlapping corner has no corner relief: the bends leave a square hole under the legs already",
                );
            }
            for fid in [c.flange1, c.flange2] {
                if self.flanges.iter().any(|f| f.parent == Some(fid)) {
                    return fail(format!(
                        "flange {fid} has another flange on it: an overlapping corner is made for flanges with nothing on them"
                    ));
                }
            }
            let find = |id: i64| {
                layout
                    .placed
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| SheetError(format!("the flange {id} is not placed")))
            };
            let (over, under) = (find(c.flange1)?, find(c.flange2)?);
            // the overlapping flange is at its end side when the other is on the next edge
            let over_at_end = under.edge == (over.edge + 1) % n;
            let under_at_end = !over_at_end;
            let wanted = [
                (over, over_at_end, under.radius + t),
                (under, under_at_end, over.radius - c.gap),
            ];
            for (p, at_end, extend) in wanted {
                if extend <= 1e-9 {
                    continue;
                }
                out.push(tab(c.id, p, at_end, extend));
            }
        }
        // a tab must not lie on another piece of the blank
        for tab in &out {
            let mut others: Vec<(String, Vec<P2>)> =
                vec![("the plate".to_owned(), self.base.points.clone())];
            for p in &layout.placed {
                others.push((format!("flange {}", p.id), p.flat_rect()));
            }
            for o in &out {
                if !std::ptr::eq(o, tab) {
                    others.push((format!("the tab of flange {}", o.flange), o.polygon.clone()));
                }
            }
            for (what, poly) in others {
                let shared = geom::overlap_area(&geom::ccw(&poly), &tab.polygon);
                if shared > 1e-7 * tab.area.max(1.0) {
                    return fail(format!(
                        "the tab of the overlapping corner on flange {} would lie on {what} in the flat pattern ({shared:.3} mm2): the corner is not made",
                        tab.flange
                    ));
                }
            }
        }
        Ok(out)
    }
}

fn tab(corner: i64, p: &Placed, at_end: bool, extend: f64) -> CornerTab {
    let [s0, s1] = p.s_range;
    let s_range = if at_end {
        [s1, s1 + extend]
    } else {
        [s0 - extend, s0]
    };
    let y_range = [p.allowance, p.allowance + p.length];
    let polygon = geom::ccw(&[
        p.flat_point(s_range[0], y_range[0]),
        p.flat_point(s_range[1], y_range[0]),
        p.flat_point(s_range[1], y_range[1]),
        p.flat_point(s_range[0], y_range[1]),
    ]);
    CornerTab {
        corner,
        flange: p.id,
        at_end,
        extend,
        s_range,
        y_range,
        polygon,
        area: extend * p.length,
    }
}

/// The outline with the tabs of overlapping corners added: the free-end corner of the flange at
/// the corner side is replaced by the way round the tab.
pub(crate) fn with_corner_tabs(path: &[P2], layout: &Layout) -> Result<Vec<P2>, SheetError> {
    if layout.corner_tabs.is_empty() {
        return Ok(path.to_vec());
    }
    let mut out = path.to_vec();
    for tab in &layout.corner_tabs {
        let Some(p) = layout.placed.iter().find(|p| p.id == tab.flange) else {
            return fail(format!(
                "the flange {} of a corner tab is not placed",
                tab.flange
            ));
        };
        let h = p.allowance + p.length;
        let ba = p.allowance;
        let (anchor, way) = if tab.at_end {
            let s1 = p.s_range[1];
            let e = tab.s_range[1];
            (
                p.flat_point(s1, h),
                vec![
                    p.flat_point(e, h),
                    p.flat_point(e, ba),
                    p.flat_point(s1, ba),
                ],
            )
        } else {
            let s0 = p.s_range[0];
            let e = tab.s_range[0];
            (
                p.flat_point(s0, h),
                vec![
                    p.flat_point(s0, ba),
                    p.flat_point(e, ba),
                    p.flat_point(e, h),
                ],
            )
        };
        let near =
            |q: P2| geom::dist(q, anchor) <= 1e-7 * (1.0 + anchor[0].abs() + anchor[1].abs());
        let Some(k) = out.iter().position(|&q| near(q)) else {
            return fail(format!(
                "the outline does not pass the free corner of flange {} where its corner tab goes",
                tab.flange
            ));
        };
        out.splice(k..=k, way);
    }
    Ok(out)
}

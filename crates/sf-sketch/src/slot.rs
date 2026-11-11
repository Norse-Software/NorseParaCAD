//! Slots: a straight slot in three ways of being given (centre to centre, overall, from its
//! middle) and a slot bent round an arc (given by its centre line through three points, or by a
//! centre, a start and an end angle). Each is a closed profile of four curves that is *held*, not
//! just drawn: the straight caps are tangent to both rails and equal, the bent ones are tangent to
//! both arcs, so the slot keeps its shape when a dimension or a point moves.
//!
//! Degrees of freedom, counted from the unknowns and the equations (the tests do the same sum
//! with their own numbers, not by asking the solver):
//!
//! * **Straight** (all three kinds): two arc centres (4), the radius of each cap (2), and the four
//!   tangent points (8) = 14 unknowns. Each cap's two ends on its radius (4), each rail tangent to
//!   each cap (4) and the equal caps (1) take 9, leaving 5: the two centres, and one width.
//!   Dimension the centre distance (or the overall length), the width (a diameter) and an angle or
//!   a position to finish. The construction axis between the centres is there to be dimensioned.
//! * **Bent**: the centre (2), the radii of the outer and inner rail (2), of the two caps (2), the
//!   two cap centres (4) and the four tangent points (8) = 18 unknowns. The ends of the four arcs
//!   on their radii (8) and each cap tangent to both rails (4) take 12, leaving 6: the centre,
//!   the two radii, and where the slot starts and ends round the circle. The construction arc
//!   along the middle of the slot adds a radius and two ends on it, and one of those two
//!   equations repeats what the tangents already say, so it leaves 6 free: dimension its radius
//!   and its length, and the width as the diameter of a cap.

use std::f64::consts::TAU;

use crate::TOL;
use crate::model::{Sketch, SketchError};

/// How a straight slot is given by its two clicked points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// The centres of the two round ends.
    CentreToCentre,
    /// The two outermost points of the slot, end to end.
    Overall,
    /// The middle of the slot, then the centre of one round end.
    CentrePoint,
}

impl SlotKind {
    pub fn parse(s: &str) -> Option<SlotKind> {
        Some(match s {
            "center_to_center" | "centre_to_centre" => SlotKind::CentreToCentre,
            "overall" => SlotKind::Overall,
            "center_point" | "centre_point" => SlotKind::CentrePoint,
            _ => return None,
        })
    }
}

/// What drawing a slot made.
#[derive(Debug, Clone, Default)]
pub struct SlotMade {
    /// The four curves of the outline: for a straight slot the two rails and the caps at the
    /// second and the first end; for a bent one the outer rail, the inner rail and the caps at
    /// the start and at the end.
    pub profile: Vec<u64>,
    /// The construction curves (the axis, or the arc along the middle).
    pub construction: Vec<u64>,
    /// The points a person clicked on or near: the centres, the outermost points, the middle.
    /// These are the ones a drawing welds to points that are already there.
    pub anchors: Vec<u64>,
}

fn unit(a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy);
    (l > TOL).then(|| ([dx / l, dy / l], l))
}

fn invalid(s: &str) -> SketchError {
    SketchError::Invalid(s.to_owned())
}

impl Sketch {
    /// A straight slot between the centres of its two ends: the four curves, as before.
    pub fn add_slot(&mut self, p1: [f64; 2], p2: [f64; 2], width: f64) -> Vec<u64> {
        self.add_slot_of(SlotKind::CentreToCentre, p1, p2, width)
            .map(|m| m.profile)
            .unwrap_or_default()
    }

    /// A straight slot with round ends, `width` across. `p1` and `p2` are what `kind` says (see
    /// [`SlotKind`]). The rails are tangent to both caps and the caps are equal, so the slot
    /// stays a slot; it has five degrees of freedom (module docs).
    ///
    /// The arcs run anti-clockwise, so the far cap goes through the forward direction and the
    /// near one through the backward one (the other way round closes the profile across the
    /// middle).
    pub fn add_slot_of(
        &mut self,
        kind: SlotKind,
        p1: [f64; 2],
        p2: [f64; 2],
        width: f64,
    ) -> Result<SlotMade, SketchError> {
        let r = width.abs() / 2.0;
        if r < TOL {
            return Err(invalid("a slot needs a width"));
        }
        let (dir, length) = unit(p1, p2).ok_or_else(|| invalid("the ends of a slot are apart"))?;
        // the centres of the two round ends
        let (c1, c2) = match kind {
            SlotKind::CentreToCentre => (p1, p2),
            SlotKind::Overall => {
                if length < 2.0 * r + TOL {
                    return Err(invalid(
                        "an overall slot is longer than it is wide: its two round ends must fit",
                    ));
                }
                (
                    [p1[0] + dir[0] * r, p1[1] + dir[1] * r],
                    [p2[0] - dir[0] * r, p2[1] - dir[1] * r],
                )
            }
            SlotKind::CentrePoint => ([2.0 * p1[0] - p2[0], 2.0 * p1[1] - p2[1]], p2),
        };
        let n = [-dir[1] * r, dir[0] * r];
        let pc1 = self.add_point(c1[0], c1[1], false);
        let pc2 = self.add_point(c2[0], c2[1], false);
        let a1 = self.add_point(c1[0] + n[0], c1[1] + n[1], false);
        let a2 = self.add_point(c2[0] + n[0], c2[1] + n[1], false);
        let b1 = self.add_point(c1[0] - n[0], c1[1] - n[1], false);
        let b2 = self.add_point(c2[0] - n[0], c2[1] - n[1], false);
        let rail_a = self.add_line_ids(a1, a2, false);
        let rail_b = self.add_line_ids(b2, b1, false);
        let cap2 = self.add_entity("arc", vec![pc2, b2, a2], r, false);
        let cap1 = self.add_entity("arc", vec![pc1, a1, b1], r, false);
        for rail in [rail_a, rail_b] {
            for cap in [cap1, cap2] {
                self.constrain("tangent", &[], &[rail, cap]);
            }
        }
        self.constrain("equal", &[], &[cap1, cap2]);
        let mut made = SlotMade {
            profile: vec![rail_a, rail_b, cap2, cap1],
            ..SlotMade::default()
        };
        match kind {
            SlotKind::Overall => {
                // the line from tip to tip carries both centres, so its length is the overall
                // length: 4 new unknowns, 4 new equations, nothing gained or lost
                let t1 = self.add_point(c1[0] - dir[0] * r, c1[1] - dir[1] * r, false);
                let t2 = self.add_point(c2[0] + dir[0] * r, c2[1] + dir[1] * r, false);
                let axis = self.add_line_ids(t1, t2, true);
                self.constrain("point_on", &[t1], &[cap1]);
                self.constrain("point_on", &[t2], &[cap2]);
                self.constrain("point_on", &[pc1], &[axis]);
                self.constrain("point_on", &[pc2], &[axis]);
                made.construction.push(axis);
                made.anchors = vec![t1, t2, pc1, pc2];
            }
            SlotKind::CentreToCentre => {
                made.construction.push(self.add_line_ids(pc1, pc2, true));
                made.anchors = vec![pc1, pc2];
            }
            SlotKind::CentrePoint => {
                let axis = self.add_line_ids(pc1, pc2, true);
                // the clicked middle, held at the middle of the axis
                let mid = self.add_point(p1[0], p1[1], false);
                self.constrain("midpoint", &[mid], &[axis]);
                made.construction.push(axis);
                made.anchors = vec![mid, pc2, pc1];
            }
        }
        Ok(made)
    }

    /// A slot bent round an arc: two concentric arcs and two round ends, as before (the
    /// start and end angle are put in order). See [`Sketch::add_arc_slot_of`].
    pub fn add_arc_slot(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
        width: f64,
    ) -> Vec<u64> {
        let (start, end) = if end < start {
            (end, start)
        } else {
            (start, end)
        };
        self.add_arc_slot_of(centre, radius, start, end - start, width)
            .map(|m| m.profile)
            .unwrap_or_default()
    }

    /// A slot bent round an arc about `centre`: its middle line has radius `radius` and runs
    /// anti-clockwise from the angle `start` (radians) for `sweep` radians; `width` is across.
    /// The two round ends are tangent to both rails, so the slot stays a slot while its
    /// dimensions or points change; it has six degrees of freedom (module docs). The arc along
    /// the middle is construction geometry, there to be dimensioned (radius, arc length).
    pub fn add_arc_slot_of(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
        width: f64,
    ) -> Result<SlotMade, SketchError> {
        let r = width.abs() / 2.0;
        if r < TOL {
            return Err(invalid("a slot needs a width"));
        }
        if radius <= r + TOL {
            return Err(invalid(
                "the middle line of a bent slot is bent round a radius larger than half its width",
            ));
        }
        if sweep < 1e-9 || sweep >= TAU - 1e-9 {
            return Err(invalid(
                "a bent slot runs round part of a circle, not nothing and not all of it",
            ));
        }
        let end = start + sweep;
        let at = |rad: f64, a: f64| [centre[0] + rad * a.cos(), centre[1] + rad * a.sin()];
        let c = self.add_point(centre[0], centre[1], false);
        let pt = |s: &mut Sketch, rad: f64, a: f64| {
            let p = at(rad, a);
            s.add_point(p[0], p[1], false)
        };
        let (outer, inner) = (radius + r, radius - r);
        let o_s = pt(self, outer, start);
        let o_e = pt(self, outer, end);
        let i_s = pt(self, inner, start);
        let i_e = pt(self, inner, end);
        let cs = pt(self, radius, start);
        let ce = pt(self, radius, end);
        let rail_o = self.add_entity("arc", vec![c, o_s, o_e], outer, false);
        let rail_i = self.add_entity("arc", vec![c, i_s, i_e], inner, false);
        // each cap bulges away from the slot: the start cap runs from the inner rail round the
        // back to the outer one, the end cap from the outer rail round the front to the inner
        let cap_s = self.add_entity("arc", vec![cs, i_s, o_s], r, false);
        let cap_e = self.add_entity("arc", vec![ce, o_e, i_e], r, false);
        for cap in [cap_s, cap_e] {
            for rail in [rail_o, rail_i] {
                self.constrain("tangent", &[], &[cap, rail]);
            }
        }
        let middle = self.add_entity("arc", vec![c, cs, ce], radius, true);
        Ok(SlotMade {
            profile: vec![rail_o, rail_i, cap_s, cap_e],
            construction: vec![middle],
            anchors: vec![c, cs, ce],
        })
    }

    /// A bent slot whose middle line starts at `start`, passes through `through` and ends at
    /// `end`. The three must not be in a line.
    pub fn add_arc_slot_three_points(
        &mut self,
        start: [f64; 2],
        through: [f64; 2],
        end: [f64; 2],
        width: f64,
    ) -> Result<SlotMade, SketchError> {
        let (c, radius) = Sketch::circumcircle(start, through, end)
            .ok_or_else(|| invalid("the three points are on one line: a bent slot needs a bend"))?;
        let ang = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
        let turn = (through[0] - start[0]) * (end[1] - through[1])
            - (through[1] - start[1]) * (end[0] - through[0]);
        // arcs run anti-clockwise: when the points go clockwise the slot is stored from the end
        let (from, to) = if turn > 0.0 {
            (ang(start), ang(end))
        } else {
            (ang(end), ang(start))
        };
        self.add_arc_slot_of(c, radius, from, (to - from).rem_euclid(TAU), width)
    }
}

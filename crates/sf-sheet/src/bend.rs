//! A bend about a line drawn across the plate: the part of the plate between the line and the
//! edge parallel to it is folded up (or down). The bend zone is centred on the line, so the flat
//! pattern keeps its length: the plate ends half a bend allowance before the line and the leg is
//! what is left of the strip after the other half.

use crate::geom::{self, P2};
use crate::layout::Placed;
use crate::model::{Direction, EdgeSel, Flange, SheetError, Tree, edge_geometry, fail};

/// What a bend took from the plate, for the part that builds the solid.
#[derive(Debug, Clone, PartialEq)]
pub struct BendCut {
    /// The base edge the strip hung on (the edge parallel to the line).
    pub edge: usize,
    /// The strip that left the plate: the new edge's two ends, then the old edge's two ends.
    pub strip: [P2; 4],
    /// The distance from the line to the old edge.
    pub reach: f64,
    /// The straight leg that is left after the bend.
    pub leg: f64,
    /// The bend allowance of the bend.
    pub allowance: f64,
    /// The flanges that sat on the folded edge, and the flanges on them, as they were placed before
    /// the bend: they now ride on the bend's leg, so their old solids are taken away and built
    /// again in their new place.
    pub riding: Vec<Placed>,
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

impl Tree {
    /// Fold the plate about `line`. `id` is the number the bend's flange is known by. The edge
    /// that is bent is the one parallel to the line and nearest to it, or the farthest one when
    /// `far_side` is set. Its two neighbours must be square to it (a strip across the plate), and
    /// no flange may sit on the neighbours. Flanges on the edge itself (without relief or corner)
    /// ride on the bend: they move to its free end. Cuts and forms on what folds are refused.
    pub fn bend_across(
        &mut self,
        id: i64,
        line: [P2; 2],
        angle: f64,
        radius: Option<f64>,
        direction: Direction,
        far_side: bool,
    ) -> Result<BendCut, SheetError> {
        let probe = Flange {
            id,
            parent: None,
            edge: Some(EdgeSel::Index(0)),
            offset: 0.0,
            width: None,
            length: 1.0,
            angle,
            radius,
            direction,
        };
        probe.validate(&self.def)?;
        let r = radius.unwrap_or(self.def.radius);
        let l = [line[1][0] - line[0][0], line[1][1] - line[0][1]];
        let ll = l[0].hypot(l[1]);
        if !ll.is_finite() || ll < 1e-9 || line.iter().flatten().any(|c| !c.is_finite()) {
            return fail("the bend line has no length");
        }
        let l = [l[0] / ll, l[1] / ll];
        let n = self.base.points.len();
        // the edges the line runs parallel to, inside the plate, with square neighbours
        let mut found: Vec<(usize, f64)> = Vec::new();
        for i in 0..n {
            let (a, d, _, nrm) = edge_geometry(&self.base, i)?;
            if cross(d, l).abs() > 1e-6 {
                continue;
            }
            let off = dot(nrm, [line[0][0] - a[0], line[0][1] - a[1]]);
            // the line must lie between this edge and the far end of the plate
            let extent = self
                .base
                .points
                .iter()
                .map(|p| -dot(nrm, [p[0] - a[0], p[1] - a[1]]))
                .fold(0.0, f64::max);
            if off >= -1e-9 || -off >= extent - 1e-9 {
                continue;
            }
            let prev = edge_geometry(&self.base, (i + n - 1) % n)?.1;
            let next = edge_geometry(&self.base, (i + 1) % n)?.1;
            if dot(prev, d).abs() > 1e-6 || dot(next, d).abs() > 1e-6 {
                continue;
            }
            found.push((i, -off));
        }
        if found.is_empty() {
            return fail(
                "the bend line must run parallel to an edge of the plate, inside the plate, with the sides of the plate square to it",
            );
        }
        let pick = if far_side {
            found.iter().max_by(|a, b| a.1.total_cmp(&b.1))
        } else {
            found.iter().min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let Some(&(edge, reach)) = pick else {
            return fail("the bend line does not meet the plate");
        };
        let allowance = self.allowance_of(angle, r);
        let leg = reach - allowance / 2.0;
        if leg <= 1e-9 {
            return fail(format!(
                "the bend is too close to the edge: the line is {reach:.3} mm from it but the bend needs {:.3} mm",
                allowance / 2.0
            ));
        }
        let layout = self.layout()?;
        let beside = [(edge + n - 1) % n, (edge + 1) % n];
        if layout.placed.iter().any(|p| beside.contains(&p.edge)) {
            return fail(
                "a flange is on an edge beside the strip that folds: add the bend before the flanges there",
            );
        }
        if self.flanges.iter().any(|f| f.id == id) {
            return fail(format!("there is already a flange with id {id}"));
        }
        // the flanges on the folded edge (and the flanges on them) ride on the bend's leg
        let riding: Vec<Placed> = layout
            .placed
            .iter()
            .filter(|p| p.edge == edge)
            .cloned()
            .collect();
        let rides = |fid: i64| riding.iter().any(|p| p.id == fid);
        if let Some((fid, _)) = self.reliefs.iter().find(|(fid, _)| rides(*fid)) {
            return fail(format!(
                "flange {fid} on the edge that folds has a bend relief: a flange on a bend's leg has none; add the bend before it"
            ));
        }
        if let Some(c) = self
            .corners
            .iter()
            .find(|c| rides(c.flange1) || rides(c.flange2))
        {
            return fail(format!(
                "flange {} on the edge that folds is in corner {}: add the bend before the corner",
                if rides(c.flange1) {
                    c.flange1
                } else {
                    c.flange2
                },
                c.id
            ));
        }
        let (a, d, len, nrm) = edge_geometry(&self.base, edge)?;
        let b = [a[0] + d[0] * len, a[1] + d[1] * len];
        let shrink = reach + allowance / 2.0;
        let a_new = [a[0] - nrm[0] * shrink, a[1] - nrm[1] * shrink];
        let b_new = [b[0] - nrm[0] * shrink, b[1] - nrm[1] * shrink];
        // the plate that is left must be the plate less the strip: no more
        let before = geom::signed_area(&self.base.points);
        let mut moved = self.base.points.clone();
        moved[edge] = a_new;
        moved[(edge + 1) % n] = b_new;
        let after = geom::signed_area(&moved);
        let strip_area = len * shrink * before.signum();
        if after * before <= 0.0
            || (before - after - strip_area).abs() > 1e-6 * before.abs().max(1.0)
            || geom::self_intersects(&moved)
        {
            return fail(
                "the bend line is too close to the other side of the plate: nothing would be left of it",
            );
        }
        // what was cut or stamped on the part that folds would be lost from the folded solid
        let strip = geom::ccw(&[a_new, b_new, b, a]);
        let tol = 1e-6 * (1.0 + len);
        let mut folding: Vec<Vec<P2>> = vec![strip.clone()];
        folding.extend(riding.iter().map(|p| geom::ccw(&p.flat_rect())));
        let on_fold = |poly: &[P2]| folding.iter().any(|f| geom::overlap_area(poly, f) > tol);
        if let Some(h) = layout.holes.iter().find(|h| on_fold(&h.polygon)) {
            return fail(format!(
                "cut {} lies on the part that folds: add the bend before the cut",
                h.id
            ));
        }
        if let Some(f) = layout.forms.iter().find(|f| on_fold(&f.footprint)) {
            return fail(format!(
                "form {} lies on the strip that folds: add the bend before the form",
                f.id
            ));
        }
        let old = std::mem::replace(&mut self.base.points, moved);
        let flange = Flange {
            id,
            parent: None,
            edge: Some(EdgeSel::Index(edge)),
            offset: 0.0,
            width: None,
            length: leg,
            angle,
            radius: Some(r),
            direction,
        };
        if let Err(e) = flange.validate(&self.def) {
            self.base.points = old;
            return Err(e);
        }
        // the bend comes before the flanges that ride on it; those that sat on the edge now sit
        // on the bend's free end, over the same stretch (the bend covers the whole edge, so the
        // distances along it are kept), and the flat pattern keeps its length
        let old_flanges = self.flanges.clone();
        let mut order: Vec<Flange> = old_flanges
            .iter()
            .filter(|f| !rides(f.id))
            .cloned()
            .collect();
        order.push(flange);
        for f in old_flanges.iter().filter(|f| rides(f.id)) {
            let mut f = f.clone();
            if f.parent.is_none() {
                f.parent = Some(id);
                f.edge = None;
            }
            order.push(f);
        }
        self.flanges = order;
        if let Err(e) = self.layout() {
            self.base.points = old;
            self.flanges = old_flanges;
            return Err(e);
        }
        Ok(BendCut {
            edge,
            strip: [a_new, b_new, b, a],
            reach,
            leg,
            allowance,
            riding,
        })
    }
}

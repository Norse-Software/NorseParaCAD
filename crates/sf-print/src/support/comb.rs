//! The support comb (the pre-slicer specification, section 3.4, roadmap F16.10c): for a wide arch, dome or
//! sphere-shaped underside, where one shark fin holds only one line. A block that follows the
//! contour of the model over it (the gap, default 0.2 mm, over it; `side_gap`, default 0.3 mm,
//! beside it), whose top `depth` (3 to 5 mm) is split into thin parallel lamellae (0.8 to 1.0
//! mm thick with 0.6 to 1.0 mm of air between), like the teeth of a comb, with grip holes
//! running across the lamellae through the block under the comb, so pliers can be put in and
//! pulled along it and the lamellae break off one after the other.
//!
//! Made of upright columns ([`super::columns`]): along the lamellae in steps of `cell`; across,
//! one row per lamella and one per air between. A lamella's column is as high as the model over
//! it allows; the block between two lamellae stops `depth` under the lower of the two (at least
//! 1 mm over the plate, never higher than the lamellae).

use serde::{Deserialize, Serialize};

use super::build::{Built, Status, fin_direction, plate_xy};
use super::clearance::Model;
use super::columns::{self, Columns, NoTop, column_top};
use super::geom::{self, V2};
use super::model::{Size, Support};
use crate::model::V3;
use crate::place::Placed;

/// The lowest a column of a contoured block may be, mm.
pub const MIN_COLUMN: f64 = 0.6;
/// The block between the lamellae is at least this high (where the lamellae are higher).
pub const BLOCK_FLOOR: f64 = 1.0;
/// Over a grip hole the block keeps this much, and under it this much, mm.
pub const GRIP_ROOF: f64 = 0.8;
pub const GRIP_FLOOR: f64 = 0.6;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Comb {
    /// Along the lamellae.
    pub length: f64,
    /// Across the lamellae (the comb's width).
    pub width: f64,
    /// The lamellae's direction, as a direction of the body as modelled.
    pub along: V3,
    /// How far down from the top the block is split into lamellae.
    pub depth: f64,
    /// Each lamella's thickness.
    pub lamella: f64,
    /// The air between two lamellae.
    pub lamella_gap: f64,
    /// The steps along the lamellae in which their tops follow the model.
    pub cell: f64,
    /// The air beside the model (recommended: 0.3), where `gap` is the air over it (0.2).
    pub side_gap: f64,
    /// The grip holes across the lamellae: width along them, height, and the distance between
    /// two (0: none).
    pub grip_width: f64,
    pub grip_height: f64,
    pub grip_spacing: f64,
}

impl Default for Comb {
    fn default() -> Self {
        Comb {
            length: 20.0,
            width: 20.0,
            along: [1.0, 0.0, 0.0],
            depth: 4.0,
            lamella: 0.9,
            lamella_gap: 0.8,
            cell: 1.0,
            side_gap: 0.3,
            grip_width: 3.0,
            grip_height: 2.0,
            grip_spacing: 10.0,
        }
    }
}

fn size(
    name: &'static str,
    value: f64,
    min: f64,
    max: f64,
    recommended: Option<(f64, f64)>,
) -> Size {
    Size {
        name,
        value,
        min,
        max,
        recommended,
    }
}

impl Comb {
    pub fn sizes(&self) -> Vec<Size> {
        vec![
            size("length", self.length, 2.0, 300.0, None),
            size("width", self.width, 2.0, 300.0, None),
            size("depth", self.depth, 0.5, 50.0, Some((3.0, 5.0))),
            size("lamella", self.lamella, 0.3, 5.0, Some((0.8, 1.0))),
            size("lamella_gap", self.lamella_gap, 0.2, 5.0, Some((0.6, 1.0))),
            size("cell", self.cell, 0.3, 10.0, None),
            size("side_gap", self.side_gap, 0.0, 2.0, Some((0.3, 0.3))),
            size("grip_width", self.grip_width, 0.5, 50.0, None),
            size("grip_height", self.grip_height, 0.5, 20.0, None),
            size("grip_spacing", self.grip_spacing, 0.0, 300.0, None),
        ]
    }

    pub fn set(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "length" => &mut self.length,
            "width" => &mut self.width,
            "depth" => &mut self.depth,
            "lamella" => &mut self.lamella,
            "lamella_gap" => &mut self.lamella_gap,
            "cell" => &mut self.cell,
            "side_gap" => &mut self.side_gap,
            "grip_width" => &mut self.grip_width,
            "grip_height" => &mut self.grip_height,
            "grip_spacing" => &mut self.grip_spacing,
            _ => return None,
        })
    }

    pub fn validate(&self, who: &str) -> Result<(), String> {
        if self.along.iter().any(|v| !v.is_finite()) || crate::model::norm(self.along) < 1e-9 {
            return Err(format!("{who}: `along` must be a direction"));
        }
        if self.width < self.lamella {
            return Err(format!(
                "{who}: the comb ({} mm wide) is narrower than one lamella ({} mm)",
                self.width, self.lamella
            ));
        }
        if self.grip_spacing > 0.0 && self.grip_spacing < self.grip_width + 1.0 {
            return Err(format!(
                "{who}: `grip_spacing` {} must be at least the grip hole's width {} + 1 mm (or 0 for none)",
                self.grip_spacing, self.grip_width
            ));
        }
        Ok(())
    }

    /// The rows across the comb from its middle: (from, to, is a lamella), lamella first and
    /// last; `count` lamellae of `lamella` with `lamella_gap` between, as many as fit in `width`.
    pub fn rows(&self) -> Vec<(f64, f64, bool)> {
        let (t, a) = (self.lamella, self.lamella_gap);
        let n = (((self.width + a) / (t + a)).floor().max(1.0)) as usize;
        let span = n as f64 * t + (n - 1) as f64 * a;
        let mut v = -0.5 * span;
        let mut out = Vec::with_capacity(2 * n - 1);
        for k in 0..n {
            out.push((v, v + t, true));
            v += t;
            if k + 1 < n {
                out.push((v, v + a, false));
                v += a;
            }
        }
        out
    }

    /// Where the grip holes are along the comb (their middles), evenly round the middle.
    pub fn grips(&self) -> Vec<f64> {
        if self.grip_spacing <= 0.0 || self.length < self.grip_width + 2.0 {
            return Vec::new();
        }
        let n = ((self.length - self.grip_width - 2.0) / self.grip_spacing).floor() as usize + 1;
        (0..n)
            .map(|k| (k as f64 - 0.5 * (n as f64 - 1.0)) * self.grip_spacing)
            .collect()
    }
}

/// The grid along a contoured block: from `-l/2` to `l/2` in steps of at most `cell`, with
/// lines exactly at `must`.
fn along_lines(l: f64, cell: f64, must: &[f64]) -> Vec<f64> {
    columns::lines(-0.5 * l, 0.5 * l, cell, must, 0.25 * cell.min(1.0))
}

pub fn build(s: &Support, c: &Comb, placed: &Placed, model: &Model) -> Built {
    let at = plate_xy(placed, s.anchor);
    let d = fin_direction(placed, c.along);
    let grips = c.grips();
    let mut must: Vec<f64> = Vec::new();
    for g in &grips {
        must.push(g - 0.5 * c.grip_width);
        must.push(g + 0.5 * c.grip_width);
    }
    let us = along_lines(c.length, c.cell, &must);
    let rows = c.rows();
    let mut vs: Vec<f64> = rows.iter().map(|r| r.0).collect();
    vs.push(rows.last().map_or(0.0, |r| r.1));
    if let Some(b) = columns::too_many(s.id, at, (us.len() - 1) * (vs.len() - 1)) {
        return b;
    }
    let mut cols = Columns::new(at, d, us, vs);
    let (nu, nv) = (cols.nu(), cols.nv());
    let mut h = vec![0.0; nu * nv];
    let mut nothing = 0usize;
    let mut lamella_cells = 0usize;
    // the lamellae: each column as high as the model allows
    for (j, r) in rows.iter().enumerate() {
        if !r.2 {
            continue;
        }
        for i in 0..nu {
            lamella_cells += 1;
            match column_top(model, &cols.rect(i, j, 0.0), s.gap, c.side_gap, MIN_COLUMN) {
                Ok(t) => h[j * nu + i] = t,
                Err(NoTop::Nothing) => nothing += 1,
                Err(NoTop::Blocked) => {}
            }
        }
    }
    if nothing == lamella_cells {
        return Built::empty(
            s.id,
            at,
            Status::NoModelAbove,
            "nothing of the model is over the comb",
        );
    }
    // the block between two lamellae: `depth` under the lower of them
    for (j, r) in rows.iter().enumerate() {
        if r.2 {
            continue;
        }
        for i in 0..nu {
            let lo = h[(j - 1) * nu + i];
            let hi = h[(j + 1) * nu + i];
            let l = if lo > 0.0 && hi > 0.0 {
                lo.min(hi)
            } else {
                lo.max(hi)
            };
            if l <= 0.0 {
                continue;
            }
            let want = (l - c.depth).max(BLOCK_FLOOR).min(l);
            let rect = cols.rect(i, j, 0.0);
            h[j * nu + i] = match column_top(model, &rect, s.gap, c.side_gap, MIN_COLUMN) {
                Ok(t) => want.min(t),
                Err(_) => 0.0,
            };
        }
    }
    cols.set_heights(&h);
    let lowered = cols.fix_diagonals();
    let dropped = cols.keep_largest();
    if cols.filled() == 0 {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the model is too low over the comb, or closer beside it than the gaps",
        );
    }
    // the grip holes, across every row, under the lowest top in their stretch
    let mut notes: Vec<String> = Vec::new();
    let mut holes = 0usize;
    for g in &grips {
        let (g0, g1) = (g - 0.5 * c.grip_width, g + 0.5 * c.grip_width);
        let band: Vec<usize> = (0..nu)
            .filter(|&i| cols.us[i] >= g0 - 1e-9 && cols.us[i + 1] <= g1 + 1e-9)
            .collect();
        let tops: Vec<f64> = band
            .iter()
            .flat_map(|&i| (0..nv).map(move |j| (i, j)))
            .map(|(i, j)| cols.top(i, j))
            .filter(|&t| t > 0.0)
            .collect();
        let Some(low) = tops.iter().copied().reduce(f64::min) else {
            continue;
        };
        let mut zt = low - GRIP_ROOF;
        // never level with a neighbour's top (two faces would meet on one edge)
        let all = cols.heights();
        while all
            .iter()
            .any(|&t| (t - zt).abs() < 1e-6 || (t - (zt - c.grip_height)).abs() < 1e-6)
        {
            zt -= 0.01;
        }
        let zb = zt - c.grip_height;
        if zb < GRIP_FLOOR {
            notes.push(format!(
                "the grip hole at {g:.1} mm is left out: the block is only {low:.2} mm high there"
            ));
            continue;
        }
        for &i in &band {
            for j in 0..nv {
                cols.cut(i, j, zb, zt);
            }
        }
        holes += 1;
    }
    let mesh = cols.mesh();
    // what it holds up: the middle of each lamella cell's top
    let mut contacts: Vec<V3> = Vec::new();
    let mut over: Vec<f64> = Vec::new();
    for (j, r) in rows.iter().enumerate() {
        if !r.2 {
            continue;
        }
        for i in 0..nu {
            let t = cols.top(i, j);
            if t <= 0.0 {
                continue;
            }
            let rect = cols.rect(i, j, 0.0);
            let mid = geom::scale(geom::add(rect[0], rect[2]), 0.5);
            contacts.push([mid[0], mid[1], t]);
            over.push(
                model
                    .underside_over(&rect, columns::BED)
                    .unwrap_or(f64::NAN),
            );
        }
    }
    let lamellae = rows
        .iter()
        .enumerate()
        .filter(|(j, r)| r.2 && (0..nu).any(|i| cols.top(i, *j) > 0.0))
        .count();
    let trimmed = cols.filled() < nu * nv || lowered > 0 || dropped > 0;
    let mut detail: Vec<String> = Vec::new();
    if trimmed {
        detail.push(format!(
            "{} of {} columns made (the rest have nothing over them or no room)",
            cols.filled(),
            nu * nv
        ));
    }
    detail.push(format!("{lamellae} lamellae, {holes} grip hole(s)"));
    detail.extend(notes);
    Built {
        id: s.id,
        status: if trimmed {
            Status::Trimmed
        } else {
            Status::Built
        },
        detail: Some(detail.join("; ")),
        mesh: Some(mesh),
        at,
        top: contacts.iter().map(|p| p[2]).reduce(f64::max),
        contacts,
        over,
        clearance: None,
        pieces: lamellae,
        span: None,
        on_model: false,
    }
}

/// The comb's footprint corners on the plate (for checks and drawing).
pub fn footprint(at: V2, d: V2, c: &Comb) -> Vec<V2> {
    let rows = c.rows();
    let (v0, v1) = (rows[0].0, rows.last().map_or(0.0, |r| r.1));
    let cols = Columns::new(at, d, vec![-0.5 * c.length, 0.5 * c.length], vec![v0, v1]);
    cols.rect(0, 0, 0.0)
}

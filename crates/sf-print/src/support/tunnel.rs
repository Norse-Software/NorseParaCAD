//! The tunnel / bridge block (the pre-slicer specification, section 3.3, roadmap F16.10e): for level bridges,
//! tunnels and cut-outs inside a model. A block that fills the opening: its top follows the
//! model over it with the gap (recommended 0.2 mm, one layer of air), and it keeps `side_gap` (recommended
//! 0.3 mm) from the walls beside it: it is fitted to the walls that stand on the plate (each of
//! its four sides goes out to `side_gap` from the nearest wall, at most to its own `length` and
//! `width`), and every column is checked against the whole model with both gaps.
//!
//! How it comes out (`removal`, chosen in the window):
//!
//! * `plain`: the block;
//! * `labeled`: the word "Support" engraved 0.4 mm deep in its longer side, and a slot for a
//!   small screwdriver (4 mm wide, 1.2 mm high, 2 mm deep) next to it;
//! * `crushable`: thin outer walls (`wall`, default 1.2 mm) round a diamond-shaped channel
//!   through the block along its length (in steps of 0.4 mm), so it can be squeezed flat with
//!   pliers and pulled out;
//! * `twistable`: instead of a block, a hexagonal column (`hex` across the flats, default 8 mm)
//!   whose flats are the grip for pliers: turned a quarter turn, it breaks off.

use serde::{Deserialize, Serialize};

use super::build::{Built, Status, fin_direction, plate_xy, search};
use super::clearance::Model;
use super::columns::{self, BED, Columns, column_top, grow_convex};
use super::comb::MIN_COLUMN;
use super::geom::{self, V2};
use super::mesh;
use super::model::{Size, Support};
use crate::model::V3;
use crate::place::Placed;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    #[default]
    Plain,
    Labeled,
    Crushable,
    Twistable,
}

pub const REMOVALS: [&str; 4] = ["plain", "labeled", "crushable", "twistable"];

impl Removal {
    pub fn name(self) -> &'static str {
        REMOVALS[self as usize]
    }

    pub fn from_name(s: &str) -> Option<Removal> {
        Some(match s {
            "plain" => Removal::Plain,
            "labeled" => Removal::Labeled,
            "crushable" => Removal::Crushable,
            "twistable" => Removal::Twistable,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tunnel {
    /// The most it reaches along `along` and across it (it is fitted to the walls).
    pub length: f64,
    pub width: f64,
    /// A direction of the body as modelled.
    pub along: V3,
    /// The air beside the model (recommended 0.3); `gap` is the air over it (recommended 0.2).
    pub side_gap: f64,
    /// The steps in which its top follows the model.
    pub cell: f64,
    pub removal: Removal,
    /// Crushable: the outer walls round the channel.
    pub wall: f64,
    /// Twistable: the hexagon across its flats.
    pub hex: f64,
}

impl Default for Tunnel {
    fn default() -> Self {
        Tunnel {
            length: 30.0,
            width: 30.0,
            along: [1.0, 0.0, 0.0],
            side_gap: 0.3,
            cell: 1.0,
            removal: Removal::Plain,
            wall: 1.2,
            hex: 8.0,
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

impl Tunnel {
    pub fn sizes(&self) -> Vec<Size> {
        vec![
            size("length", self.length, 1.0, 300.0, None),
            size("width", self.width, 1.0, 300.0, None),
            size("side_gap", self.side_gap, 0.0, 2.0, Some((0.3, 0.3))),
            size("cell", self.cell, 0.3, 10.0, None),
            size("wall", self.wall, 0.4, 5.0, None),
            size("hex", self.hex, 2.0, 50.0, None),
        ]
    }

    pub fn set(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "length" => &mut self.length,
            "width" => &mut self.width,
            "side_gap" => &mut self.side_gap,
            "cell" => &mut self.cell,
            "wall" => &mut self.wall,
            "hex" => &mut self.hex,
            _ => return None,
        })
    }

    pub fn validate(&self, who: &str) -> Result<(), String> {
        if self.along.iter().any(|v| !v.is_finite()) || crate::model::norm(self.along) < 1e-9 {
            return Err(format!("{who}: `along` must be a direction"));
        }
        Ok(())
    }
}

/// The engraved word's letters: 7 rows (top first), 5 columns each, one empty column between
/// two letters. Drawn so that no two set pixels meet only at a corner (and no two empty ones),
/// so the engraved block is a clean closed surface.
pub const GLYPHS: [(char, [&str; 7]); 10] = [
    (
        'S',
        [
            "#####", "#....", "#....", "#####", "....#", "....#", "#####",
        ],
    ),
    (
        'u',
        [
            ".....", ".....", "#...#", "#...#", "#...#", "#...#", "#####",
        ],
    ),
    (
        'p',
        [
            ".....", ".....", "#####", "#...#", "#####", "#....", "#....",
        ],
    ),
    (
        'o',
        [
            ".....", ".....", "#####", "#...#", "#...#", "#...#", "#####",
        ],
    ),
    (
        'r',
        [
            ".....", ".....", "#####", "#....", "#....", "#....", "#....",
        ],
    ),
    (
        't',
        [
            ".#...", ".#...", "####.", ".#...", ".#...", ".#...", ".###.",
        ],
    ),
    // R, e, m and v are for the pad's word (support/pad.rs)
    (
        'R',
        [
            "####.", "#...#", "#...#", "####.", "#..#.", "#...#", "#...#",
        ],
    ),
    (
        'e',
        [
            ".....", ".....", "#####", "#...#", "#####", "#....", "#####",
        ],
    ),
    (
        'm',
        [
            ".....", ".....", "#####", "#.#.#", "#.#.#", "#.#.#", "#.#.#",
        ],
    ),
    (
        'v',
        [
            ".....", ".....", "#...#", "#...#", "#...#", ".#.#.", "..#..",
        ],
    ),
];

/// The engraved word.
pub const LABEL: &str = "Support";

/// The pixels of a word: (column, row from the top), letters six columns apart. Letters the
/// font does not have are left out.
pub fn word_pixels(word: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (k, ch) in word.chars().enumerate() {
        let Some((_, g)) = GLYPHS.iter().find(|(c, _)| *c == ch) else {
            continue;
        };
        for (r, line) in g.iter().enumerate() {
            for (c, x) in line.chars().enumerate() {
                if x == '#' {
                    out.push((6 * k + c, r));
                }
            }
        }
    }
    out
}

/// The label's pixels: (column, row from the top).
pub fn label_pixels() -> Vec<(usize, usize)> {
    word_pixels(LABEL)
}

pub const LABEL_COLUMNS: usize = 41;
/// The label's engraving, the screwdriver slot's size (along the side, high, deep), mm.
pub const ENGRAVE: f64 = 0.4;
pub const SLOT: (f64, f64, f64) = (4.0, 1.2, 2.0);
/// The slot's bottom over the plate, and the label's.
pub const SLOT_Z: f64 = 0.6;
pub const LABEL_Z: f64 = 1.0;
/// The steps of the crush channel across the block.
pub const CRUSH_STEP: f64 = 0.4;

/// How far a block may reach from `c` toward `dir` (at most `most`) keeping `side` from the
/// walls that stand on the plate (a thin probe up to `probe` high). None when not even 0.3.
pub fn reach(model: &Model, c: V2, dir: V2, most: f64, side: f64, probe: f64) -> Option<f64> {
    let left = [-dir[1], dir[0]];
    let rect = |e: f64| {
        vec![
            geom::add(c, geom::scale(left, -0.2)),
            geom::add(geom::add(c, geom::scale(dir, e)), geom::scale(left, -0.2)),
            geom::add(geom::add(c, geom::scale(dir, e)), geom::scale(left, 0.2)),
            geom::add(c, geom::scale(left, 0.2)),
        ]
    };
    search(0.3, most, |e| {
        model.clear(&mesh::prism(&rect(e), 0.0, probe), side)
    })
}

pub fn build(s: &Support, t: &Tunnel, placed: &Placed, model: &Model) -> Built {
    let at = plate_xy(placed, s.anchor);
    let mut d = fin_direction(placed, t.along);
    let Some(under) = model.underside_over(&geom::circle(at, 0.3, 8, 0.0), BED) else {
        return Built::empty(
            s.id,
            at,
            Status::NoModelAbove,
            "nothing of the model is over the block",
        );
    };
    let side = t.side_gap.max(s.gap);
    if t.removal == Removal::Twistable {
        return twistable(s, t, model, at, d, under);
    }
    let probe = (under - s.gap - side - 0.05).min(1.0);
    if probe < 0.3 {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the model is too low over the block",
        );
    }
    let left = [-d[1], d[0]];
    let fit = |dir: V2, most: f64| reach(model, at, dir, most, side, probe);
    let (Some(up), Some(un), Some(vp), Some(vn)) = (
        fit(d, 0.5 * t.length),
        fit(geom::scale(d, -1.0), 0.5 * t.length),
        fit(left, 0.5 * t.width),
        fit(geom::scale(left, -1.0), 0.5 * t.width),
    ) else {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "a wall is closer to the place than the side gap",
        );
    };
    // (u from -un to up, v from -vn to vp)
    let (mut un, mut up, mut vn, mut vp) = (un, up, vn, vp);
    if t.removal == Removal::Labeled && vp + vn > up + un {
        // the label goes on the longer side: turn the frame a quarter turn (new u = old v)
        d = left;
        (un, up, vn, vp) = (vn, vp, up, un);
    }
    let mut notes: Vec<String> = Vec::new();
    // the grid, with lines where the label, the slot and the channel need them
    let (u0, u1, v0, v1) = (-un, up, -vn, vp);
    let mut must_u: Vec<f64> = Vec::new();
    let mut must_v: Vec<f64> = Vec::new();
    let mut label: Option<(f64, f64)> = None; // (where the text starts, pixel size)
    let mut slot = false;
    let mut vstep = t.cell;
    match t.removal {
        Removal::Labeled => {
            let f = u1 - u0;
            if f >= SLOT.0 + 2.0 && v1 - v0 >= SLOT.2 + 1.0 {
                slot = true;
                must_u.extend([u0 + 1.0, u0 + 1.0 + SLOT.0]);
                must_v.extend([v0 + ENGRAVE, v0 + SLOT.2]);
                let p = ((f - SLOT.0 - 3.0) / LABEL_COLUMNS as f64).min(0.8);
                if p >= 0.4 {
                    let start = u0 + SLOT.0 + 2.0;
                    label = Some((start, p));
                    for k in 0..=LABEL_COLUMNS {
                        must_u.push(start + k as f64 * p);
                    }
                } else {
                    notes.push(format!(
                        "the label is left out: the side is {f:.1} mm, the word needs {:.1} mm",
                        SLOT.0 + 3.0 + 0.4 * LABEL_COLUMNS as f64
                    ));
                }
            } else {
                notes.push("the block is too small for the label and the slot".to_owned());
            }
        }
        Removal::Crushable => {
            vstep = CRUSH_STEP;
            must_v.extend([v0 + t.wall, v1 - t.wall]);
        }
        _ => {}
    }
    let us = columns::lines(u0, u1, t.cell, &must_u, 0.2);
    let vs = columns::lines(v0, v1, vstep, &must_v, 0.15);
    if let Some(b) = columns::too_many(s.id, at, (us.len() - 1) * (vs.len() - 1)) {
        return b;
    }
    let mut cols = Columns::new(at, d, us, vs);
    let (nu, nv) = (cols.nu(), cols.nv());
    let mut h = vec![0.0; nu * nv];
    for j in 0..nv {
        for i in 0..nu {
            if let Ok(z) = column_top(model, &cols.rect(i, j, 0.0), s.gap, side, MIN_COLUMN) {
                h[j * nu + i] = z;
            }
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
            "the model is too low over the block, or closer beside it than the gaps",
        );
    }
    let mid_u = |cols: &Columns, i: usize| 0.5 * (cols.us[i] + cols.us[i + 1]);
    match t.removal {
        Removal::Labeled => {
            if slot {
                let (a, b) = (u0 + 1.0, u0 + 1.0 + SLOT.0);
                let ok = (0..nu)
                    .filter(|&i| mid_u(&cols, i) > a && mid_u(&cols, i) < b)
                    .all(|i| {
                        (0..nv)
                            .filter(|&j| 0.5 * (cols.vs[j] + cols.vs[j + 1]) < v0 + SLOT.2)
                            .all(|j| cols.top(i, j) >= SLOT_Z + SLOT.1 + 0.6)
                    });
                if ok {
                    let deep: Vec<usize> = (0..nv)
                        .filter(|&j| 0.5 * (cols.vs[j] + cols.vs[j + 1]) < v0 + SLOT.2)
                        .collect();
                    for i in 0..nu {
                        let m = mid_u(&cols, i);
                        if m > a && m < b {
                            for &j in &deep {
                                cols.cut(i, j, SLOT_Z, SLOT_Z + SLOT.1);
                            }
                        }
                    }
                } else {
                    notes.push(
                        "the screwdriver slot is left out: the block is too low there".to_owned(),
                    );
                    slot = false;
                }
            }
            if let Some((start, p)) = label {
                let in_text: Vec<usize> = (0..nu)
                    .filter(|&i| {
                        mid_u(&cols, i) > start
                            && mid_u(&cols, i) < start + LABEL_COLUMNS as f64 * p
                    })
                    .collect();
                let high = in_text
                    .iter()
                    .all(|&i| cols.top(i, 0) >= LABEL_Z + 7.0 * p + 0.6);
                if high {
                    let px = label_pixels();
                    for &i in &in_text {
                        let col = ((mid_u(&cols, i) - start) / p).floor() as usize;
                        for &(c, r) in &px {
                            if c == col {
                                let z0 = LABEL_Z + (6 - r) as f64 * p;
                                let z1 = LABEL_Z + (7 - r) as f64 * p;
                                cols.cut(i, 0, z0, z1);
                            }
                        }
                    }
                } else {
                    notes.push(format!(
                        "the label is left out: the block is lower than {:.1} mm on that side",
                        LABEL_Z + 7.0 * p + 0.6
                    ));
                    label = None;
                }
            }
        }
        Removal::Crushable => {
            let hmin = cols
                .heights()
                .into_iter()
                .filter(|&z| z > 0.0)
                .fold(f64::INFINITY, f64::min);
            let (vc, bw) = (0.5 * (v0 + v1), 0.5 * (v1 - v0) - t.wall);
            let (zc, bh) = (0.5 * hmin, 0.5 * hmin - t.wall);
            if bw >= 1.0 && bh >= 1.0 {
                for j in 0..nv {
                    let (va, vb) = (cols.vs[j], cols.vs[j + 1]);
                    if va < vc - bw - 1e-9 || vb > vc + bw + 1e-9 {
                        continue;
                    }
                    let m = (va - vc).abs().max((vb - vc).abs());
                    let hh = bh * (1.0 - m / bw);
                    if hh >= 0.2 {
                        for i in 0..nu {
                            cols.cut(i, j, zc - hh, zc + hh);
                        }
                    }
                }
            } else {
                notes.push(format!(
                    "the crush channel is left out: the block ({:.1} mm wide, {hmin:.1} mm high) is too small for walls of {} mm round it",
                    v1 - v0,
                    t.wall
                ));
            }
        }
        _ => {}
    }
    let mesh = cols.mesh();
    let mut contacts: Vec<V3> = Vec::new();
    let mut over: Vec<f64> = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            let z = cols.top(i, j);
            if z <= 0.0 {
                continue;
            }
            let rect = cols.rect(i, j, 0.0);
            let mid = geom::scale(geom::add(rect[0], rect[2]), 0.5);
            contacts.push([mid[0], mid[1], z]);
            over.push(model.underside_over(&rect, BED).unwrap_or(f64::NAN));
        }
    }
    let trimmed = lowered > 0 || dropped > 0 || cols.filled() < nu * nv;
    let mut detail = vec![format!(
        "{:.2} x {:.2} mm ({} of {} columns), {}",
        u1 - u0,
        v1 - v0,
        cols.filled(),
        nu * nv,
        t.removal.name()
    )];
    if t.removal == Removal::Labeled {
        detail.push(format!(
            "label {}, slot {}",
            if label.is_some() {
                "engraved"
            } else {
                "left out"
            },
            if slot { "cut" } else { "left out" }
        ));
    }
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
        pieces: 1,
        span: Some((u0, u1)),
        on_model: false,
    }
}

/// A regular hexagon `across` its flats round `c`, one flat square to `d`.
pub fn hexagon(c: V2, d: V2, across: f64) -> Vec<V2> {
    let r = across / 3f64.sqrt();
    let a0 = d[1].atan2(d[0]);
    (0..6)
        .map(|k| {
            geom::add(
                c,
                geom::scale(geom::dir(a0 + k as f64 * std::f64::consts::FRAC_PI_3), r),
            )
        })
        .collect()
}

fn twistable(s: &Support, t: &Tunnel, model: &Model, at: V2, d: V2, under: f64) -> Built {
    let side = t.side_gap.max(s.gap);
    let hex = hexagon(at, d, t.hex);
    let grown = grow_convex(&hex, side - s.gap);
    let near = columns::local(model, &grown, s.gap + side + 1.0);
    let m = Model::new(&near);
    let Some(top) = search(MIN_COLUMN, under - s.gap, |z| {
        m.clear(&mesh::prism(&grown, 0.0, z), s.gap)
    }) else {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the model is too low over the column, or closer beside it than the gaps: make `hex` smaller",
        );
    };
    Built {
        id: s.id,
        status: Status::Built,
        detail: Some(format!(
            "hexagonal column {:.1} mm across the flats, {top:.2} mm high: turn it a quarter turn with pliers to break it off",
            t.hex
        )),
        mesh: Some(mesh::prism(&hex, 0.0, top)),
        at,
        top: Some(top),
        contacts: vec![[at[0], at[1], top]],
        over: vec![under],
        clearance: None,
        pieces: 1,
        span: None,
        on_model: false,
    }
}

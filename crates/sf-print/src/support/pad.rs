//! The brim switch's other two modes (toggle 1):
//!
//! * **Single pad** ([`pad`]): one flat pad, `height` (0.2 mm) high, round the footprint: the
//!   convex outline grown by `width` (round corners), with the footprint itself cut out where
//!   the body rests flat on the plate (so it fills the notches of an L-shaped or hollowed
//!   footprint that the ring would leave open), or the convex outline cut out when the body
//!   does not rest flat. It never overlaps the model. The word "Remove" is pressed into its top
//!   0.1 mm in the 5 x 7 pixel font of the labeled tunnel block, readable from above, in the
//!   free margin (or a corner of the pad) where there is room; where there is none it is left
//!   out and the notes say so.
//! * **Mouse ears** ([`ears`]): one round ear on every corner resting on the plate that is
//!   sharper than 100 degrees (as `print.support_suggest` does), made like a mouse ear
//!   support: one object with an ear per corner.
//!
//! The pixels of a word are drawn as dots in rows: each set pixel is a pocket `pitch` wide and
//! 0.85 `pitch` high (neighbours in a row run together), with a gap of 0.15 `pitch` between two
//! rows, so two pockets never touch at a corner and the pad stays one closed surface. The
//! engraved volume is therefore `depth x pixels x pitch x 0.85 pitch`. The pad's top over the
//! word is a regular grid (the pitch wide, and the three bands of a row high), so the surface
//! meets the rest of the top point for point.

use super::build::{Built, ROUND_SEGMENTS, Status, bed_corners, bed_loops, ear_outline, flat_ok};
use super::clearance::Model;
use super::geom::{self, V2};
use super::mesh::Builder;
use super::model::{Brim, Ear, Support};
use super::tunnel::word_pixels;

/// The word pressed into the pad.
pub const WORD: &str = "Remove";
/// How deep the word is pressed in, mm (half the pad's 0.2 mm).
pub const ENGRAVE: f64 = 0.1;
/// The pad must be at least this high for the word.
pub const MIN_HEIGHT: f64 = 0.2;
/// A row of dots is this much of the pixel pitch high.
pub const DOT: f64 = 0.85;
/// The pixel pitches tried, mm, the largest first.
pub const PITCHES: [f64; 3] = [0.8, 0.6, 0.5];
/// Air between the word and the pad's edge or the footprint, mm.
pub const MARGIN: f64 = 0.4;
/// The columns and rows of the word.
pub fn word_size() -> (usize, usize) {
    (6 * WORD.chars().count() - 1, 7)
}

/// Corners sharper than this get an ear in the mouse-ear mode, degrees (recommended: 100).
pub const EAR_CORNER_ANGLE: f64 = 100.0;

/// The grid of the word at pitch `p` with the lower left corner of its letters at `at`: the
/// grid lines along x and along y, and per cell whether it is a pocket. The grid reaches one
/// pixel past the letters at the sides and half a pixel above and below, so no pocket touches
/// its edge.
pub fn word_grid(at: V2, p: f64) -> (Vec<f64>, Vec<f64>, Vec<Vec<bool>>) {
    let (cols, rows) = word_size();
    let xs: Vec<f64> = (0..=cols + 2)
        .map(|k| at[0] + (k as f64 - 1.0) * p)
        .collect();
    let mut ys: Vec<f64> = vec![at[1] - 0.5 * p, at[1] + (rows as f64 + 0.5) * p];
    for k in 0..=rows {
        let y = at[1] + k as f64 * p;
        ys.push(y);
        if k < rows {
            ys.push(y + 0.5 * (1.0 - DOT) * p);
            ys.push(y + (1.0 - 0.5 * (1.0 - DOT)) * p);
        }
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let set: std::collections::HashSet<(usize, usize)> = word_pixels(WORD).into_iter().collect();
    let mut pocket = vec![vec![false; xs.len() - 1]; ys.len() - 1];
    for (j, row) in pocket.iter_mut().enumerate() {
        let ym = 0.5 * (ys[j] + ys[j + 1]);
        let k = ((ym - at[1]) / p).floor();
        let frac = ym - (at[1] + k * p);
        let dot = frac > 0.5 * (1.0 - DOT) * p && frac < (1.0 - 0.5 * (1.0 - DOT)) * p;
        if !dot || !(0.0..rows as f64).contains(&k) {
            continue;
        }
        let r = rows - 1 - k as usize;
        for (i, cell) in row.iter_mut().enumerate() {
            let xm = 0.5 * (xs[i] + xs[i + 1]);
            let c = ((xm - at[0]) / p).floor();
            if (0.0..cols as f64).contains(&c) && set.contains(&(c as usize, r)) {
                *cell = true;
            }
        }
    }
    (xs, ys, pocket)
}

/// The area of the pad's triangles that lies over the model's footprint (`slab`), mm2.
pub fn overlap_area(tris: &[Vec<V2>], slab: &[Vec<V2>]) -> f64 {
    let bounds = |p: &[V2]| {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for q in p {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        (lo, hi)
    };
    let mut total = 0.0;
    for t in tris {
        let (tlo, thi) = bounds(t);
        for q in slab {
            if q.len() < 3 {
                continue;
            }
            let (qlo, qhi) = bounds(q);
            if qlo[0] >= thi[0] || qhi[0] <= tlo[0] || qlo[1] >= thi[1] || qhi[1] <= tlo[1] {
                continue;
            }
            let qc = geom::ccw(q.clone());
            if geom::area(&qc).abs() < 1e-12 {
                continue;
            }
            let inter = geom::clip_convex(t, &qc);
            if inter.len() >= 3 {
                total += geom::area(&inter).abs();
            }
        }
    }
    total
}

fn centre_of(hull: &[V2]) -> V2 {
    let n = hull.len().max(1) as f64;
    [
        hull.iter().map(|q| q[0]).sum::<f64>() / n,
        hull.iter().map(|q| q[1]).sum::<f64>() / n,
    ]
}

/// Whether the box `lo..hi` (grown by [`MARGIN`]) lies wholly on the pad: inside its outline
/// and outside every hole, tested on a grid of points and on the box's corners.
fn box_is_free(lo: V2, hi: V2, outer: &[V2], holes: &[Vec<V2>]) -> bool {
    let (x0, y0, x1, y1) = (
        lo[0] - MARGIN,
        lo[1] - MARGIN,
        hi[0] + MARGIN,
        hi[1] + MARGIN,
    );
    let nx = (((x1 - x0) / 0.25).ceil() as usize).max(1);
    let ny = (((y1 - y0) / 0.25).ceil() as usize).max(1);
    for j in 0..=ny {
        for i in 0..=nx {
            let q = [
                x0 + (x1 - x0) * i as f64 / nx as f64,
                y0 + (y1 - y0) * j as f64 / ny as f64,
            ];
            if !geom::in_polygon(q, outer) || holes.iter().any(|h| geom::in_polygon(q, h)) {
                return false;
            }
        }
    }
    // a hole's corner inside the box (a notch of the footprint reaching into it)
    !holes
        .iter()
        .flatten()
        .any(|q| q[0] > x0 && q[0] < x1 && q[1] > y0 && q[1] < y1)
}

/// Where the word goes: the lower left corner of its letters and the pixel pitch, or why it
/// does not.
pub fn place_word(outer: &[V2], holes: &[Vec<V2>], height: f64) -> Result<(V2, f64), String> {
    let (cols, rows) = word_size();
    if height < MIN_HEIGHT - 1e-9 {
        return Err(format!(
            "the pad is lower than {MIN_HEIGHT} mm, too thin to press a word {ENGRAVE} mm into"
        ));
    }
    let (lo, hi) = hull_box(outer);
    let mid = 0.5 * (lo[0] + hi[0]);
    for p in PITCHES {
        // the grid round the letters: a pixel more at each side, half a pixel above and below
        let (w, h) = ((cols + 2) as f64 * p, (rows as f64 + 1.0) * p);
        let edge = MARGIN + 0.05;
        let at_bottom = lo[1] + edge;
        let at_top = hi[1] - edge - h;
        let candidates = [
            [mid - 0.5 * w, at_bottom],
            [mid - 0.5 * w, at_top],
            [lo[0] + edge, at_bottom],
            [hi[0] - edge - w, at_bottom],
            [lo[0] + edge, at_top],
            [hi[0] - edge - w, at_top],
        ];
        for c in candidates {
            if box_is_free(c, [c[0] + w, c[1] + h], outer, holes) {
                return Ok(([c[0] + p, c[1] + 0.5 * p], p));
            }
        }
    }
    let smallest = PITCHES[PITCHES.len() - 1];
    Err(format!(
        "no free place of {:.1} x {:.1} mm for the word {WORD:?} (at the smallest pixel pitch, {smallest} mm)",
        (cols + 2) as f64 * smallest,
        (rows as f64 + 1.0) * smallest
    ))
}

/// The single pad round the footprint, with the word pressed into it.
pub fn pad(s: &Support, b: &Brim, model: &Model) -> Built {
    let pts = model.slab_points(b.height + s.gap);
    let hull = geom::convex_hull(&pts);
    let at = if hull.is_empty() {
        [0.0, 0.0]
    } else {
        centre_of(&hull)
    };
    if hull.len() < 3 {
        return Built::empty(
            s.id,
            at,
            Status::NoModelAbove,
            "nothing of the body rests on the plate",
        );
    }
    let outer = geom::rounded_hull(&pts, s.gap + b.width, ROUND_SEGMENTS);
    let cw = |l: &[Vec<V2>]| -> Vec<Vec<V2>> {
        l.iter()
            .map(|h| h.iter().rev().copied().collect())
            .collect()
    };
    let mut notes: Vec<String> = Vec::new();
    // the footprint where the body rests flat on the plate (no gap to keep), if the pad
    // round it is clear of the model; else the convex outline, like the ring's
    let mut holes: Vec<Vec<V2>> = if s.gap <= 1e-9 {
        bed_loops(model.mesh)
            .into_iter()
            .filter(|l| geom::area(l) > 0.0)
            .collect()
    } else {
        Vec::new()
    };
    let mut used_hull = holes.is_empty();
    if !used_hull {
        let tris: Vec<Vec<V2>> = geom::triangulate(&outer, &cw(&holes))
            .into_iter()
            .map(|t| {
                let all: Vec<V2> = outer
                    .iter()
                    .chain(cw(&holes).iter().flatten())
                    .copied()
                    .collect();
                vec![all[t[0]], all[t[1]], all[t[2]]]
            })
            .collect();
        let (lo, hi) = hull_box(&outer);
        let slab = model.slab(b.height + s.gap, lo, hi, 1.0);
        if tris.is_empty() || overlap_area(&tris, &slab) > 1e-6 {
            used_hull = true;
            notes.push(
                "the pad goes round the convex outline: the body does not rest flat on the plate there"
                    .to_owned(),
            );
        }
    }
    if used_hull {
        holes = vec![if s.gap > 1e-9 {
            geom::rounded_hull_outside(&pts, s.gap, ROUND_SEGMENTS)
        } else {
            hull.clone()
        }];
    }
    // the word
    let mut word: Option<(V2, f64)> = None;
    match place_word(&outer, &holes, b.height) {
        Ok(w) => word = Some(w),
        Err(e) => notes.push(format!("the word {WORD:?} is left out: {e}")),
    }
    let text = word.is_some();
    let mesh = pad_mesh(&outer, &holes, b.height, word);
    if !flat_ok_pad(&mesh, s.gap, b.height, model) {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the pad would overlap the model (the model is over its place on the plate)",
        );
    }
    Built {
        id: s.id,
        status: Status::Built,
        detail: if text {
            Some(format!("the word {WORD:?} pressed in {ENGRAVE} mm"))
                .into_iter()
                .chain(notes)
                .collect::<Vec<_>>()
                .join("; ")
                .into()
        } else if notes.is_empty() {
            None
        } else {
            Some(notes.join("; "))
        },
        mesh: Some(mesh),
        at,
        top: Some(b.height),
        contacts: Vec::new(),
        over: Vec::new(),
        clearance: None,
        pieces: 1,
        span: None,
        on_model: false,
    }
}

fn hull_box(p: &[V2]) -> (V2, V2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in p {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

/// Whether the pad's top faces keep clear of the model's footprint (they may touch it).
fn flat_ok_pad(mesh: &sf_sculpt::export::Mesh, gap: f64, height: f64, model: &Model) -> bool {
    let tris: Vec<Vec<V2>> = (0..mesh.triangles.len())
        .filter(|&t| mesh.raw_normal(t)[2] > 0.0)
        .map(|t| {
            let c = mesh.corners(t);
            geom::ccw(c.iter().map(|p| [p[0], p[1]]).collect())
        })
        .collect();
    let Some((lo, hi)) = mesh.bounding_box() else {
        return false;
    };
    let slab = model.slab(height + gap, [lo[0], lo[1]], [hi[0], hi[1]], 1.0);
    overlap_area(&tris, &slab) <= 1e-6
}

/// Mouse ears on every sharp corner resting on the plate.
pub fn ears(s: &Support, b: &Brim, model: &Model) -> Built {
    let e = Ear::default();
    let r = 0.5 * e.diameter;
    let corners = bed_corners(model.mesh);
    let at = corners.first().map_or([0.0, 0.0], |k| k.at);
    let mut m = Builder::default();
    let mut used: Vec<V2> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut sharp = 0;
    for k in corners {
        if k.angle >= EAR_CORNER_ANGLE {
            continue;
        }
        sharp += 1;
        if used.iter().any(|u| geom::dist(*u, k.at) < 2.0 * r) {
            notes.push(format!(
                "the corner at ({:.1}, {:.1}) is closer than an ear's width to another ear: left without one",
                k.at[0], k.at[1]
            ));
            continue;
        }
        let poly = ear_outline(&k, r, s.gap);
        if !flat_ok(&poly, b.height, s.gap, model) {
            notes.push(format!(
                "the ear at ({:.1}, {:.1}) would overlap the model: left out",
                k.at[0], k.at[1]
            ));
            continue;
        }
        used.push(k.at);
        m.slab(&poly, &[], &[], 0.0, b.height);
    }
    if used.is_empty() {
        let why = if sharp == 0 {
            format!("no corner of the body on the plate is sharper than {EAR_CORNER_ANGLE} degrees")
        } else {
            notes.join("; ")
        };
        return Built::empty(s.id, at, Status::NoCorner, why);
    }
    Built {
        id: s.id,
        status: if notes.is_empty() {
            Status::Built
        } else {
            Status::Trimmed
        },
        detail: Some(format!("{} mouse ears", used.len()))
            .into_iter()
            .chain(notes)
            .collect::<Vec<_>>()
            .join("; ")
            .into(),
        mesh: Some(m.finish()),
        at,
        top: Some(b.height),
        contacts: Vec::new(),
        over: Vec::new(),
        clearance: None,
        pieces: used.len(),
        span: None,
        on_model: false,
    }
}

/// The faces between two rings of points of the same length (bottom `b`, top `t`), facing out of
/// the counter-clockwise rings, or into them with `inward`.
fn side(m: &mut Builder, b: &[u32], t: &[u32], inward: bool) {
    let n = b.len();
    for i in 0..n {
        let j = (i + 1) % n;
        if inward {
            m.quad(b[j], b[i], t[i], t[j]);
        } else {
            m.quad(b[i], b[j], t[j], t[i]);
        }
    }
}

/// The pad as a closed mesh: the outline `outer` (counter-clockwise) less the `holes`
/// (counter-clockwise polygons the model stands in), `h` high, with the word pressed into its
/// top when there is one (its lower left corner and pixel pitch).
pub fn pad_mesh(
    outer: &[V2],
    holes: &[Vec<V2>],
    h: f64,
    word: Option<(V2, f64)>,
) -> sf_sculpt::export::Mesh {
    let mut m = Builder::default();
    let ring = |m: &mut Builder, poly: &[V2], z: f64| -> Vec<u32> {
        poly.iter().map(|q| m.point([q[0], q[1], z])).collect()
    };
    let ob = ring(&mut m, outer, 0.0);
    let ot = ring(&mut m, outer, h);
    let hb: Vec<Vec<u32>> = holes.iter().map(|p| ring(&mut m, p, 0.0)).collect();
    let ht: Vec<Vec<u32>> = holes.iter().map(|p| ring(&mut m, p, h)).collect();
    side(&mut m, &ob, &ot, false);
    for (b, t) in hb.iter().zip(&ht) {
        side(&mut m, b, t, true);
    }
    let holes_cw: Vec<Vec<V2>> = holes
        .iter()
        .map(|p| p.iter().rev().copied().collect())
        .collect();
    // the bottom, seen from below
    let mut index_b: Vec<u32> = ob.clone();
    for r in &hb {
        index_b.extend(r.iter().rev());
    }
    for t in geom::triangulate(outer, &holes_cw) {
        m.tri(index_b[t[0]], index_b[t[2]], index_b[t[1]]);
    }
    // the top
    let mut index_t: Vec<u32> = ot.clone();
    for r in &ht {
        index_t.extend(r.iter().rev());
    }
    let Some((at, p)) = word else {
        for t in geom::triangulate(outer, &holes_cw) {
            m.tri(index_t[t[0]], index_t[t[1]], index_t[t[2]]);
        }
        return m.finish();
    };
    // the word's grid: the points on the top, the floor points of the pocket cells
    let (xs, ys, pocket) = word_grid(at, p);
    let (nx, ny) = (xs.len() - 1, ys.len() - 1);
    let top: Vec<Vec<u32>> = ys
        .iter()
        .map(|&y| xs.iter().map(|&x| m.point([x, y, h])).collect())
        .collect();
    let mut floor: Vec<Vec<Option<u32>>> = vec![vec![None; nx + 1]; ny + 1];
    for j in 0..ny {
        for i in 0..nx {
            if pocket[j][i] {
                for (dj, di) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    if floor[j + dj][i + di].is_none() {
                        floor[j + dj][i + di] =
                            Some(m.point([xs[i + di], ys[j + dj], h - ENGRAVE]));
                    }
                }
            }
        }
    }
    // the pad's top round the grid: its outline less the holes and the grid's rectangle, whose
    // sides are cut at every grid point afterwards
    let corners = [top[ny][0], top[ny][nx], top[0][nx], top[0][0]]; // clockwise
    let mut holes_top = holes_cw.clone();
    holes_top.push(
        corners
            .iter()
            .map(|&i| [m.points[i as usize][0], m.points[i as usize][1]])
            .collect(),
    );
    index_t.extend(corners);
    // the sides in the order the triangles outside the rectangle run along them
    let sides: Vec<Vec<u32>> = vec![
        (0..=nx).map(|i| top[ny][i]).collect(),
        (0..=ny).rev().map(|j| top[j][nx]).collect(),
        (0..=nx).rev().map(|i| top[0][i]).collect(),
        (0..=ny).map(|j| top[j][0]).collect(),
    ];
    for t in geom::triangulate(outer, &holes_top) {
        let tri = [index_t[t[0]], index_t[t[1]], index_t[t[2]]];
        let mut done = false;
        for k in 0..3 {
            let (u, v, w) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
            if let Some(sd) = sides.iter().find(|sd| sd[0] == u && sd[sd.len() - 1] == v) {
                for pair in sd.windows(2) {
                    m.tri(pair[0], pair[1], w);
                }
                done = true;
                break;
            }
        }
        if !done {
            m.tri(tri[0], tri[1], tri[2]);
        }
    }
    // the cells: the top of the others, the floor of the pockets, a wall between the two
    for j in 0..ny {
        for i in 0..nx {
            let (a, b, c, d) = (top[j][i], top[j][i + 1], top[j + 1][i + 1], top[j + 1][i]);
            if !pocket[j][i] {
                m.tri(a, b, c);
                m.tri(a, c, d);
                continue;
            }
            let f = |dj: usize, di: usize| {
                floor[j + dj][i + di].expect("a pocket cell has floor points")
            };
            let (fa, fb, fc, fd) = (f(0, 0), f(0, 1), f(1, 1), f(1, 0));
            m.tri(fa, fb, fc);
            m.tri(fa, fc, fd);
            // the cell's four edges, counter-clockwise: the neighbour across, the ends
            let edges = [
                (j.checked_sub(1).map(|n| (n, i)), (a, b), (fa, fb)),
                ((i + 1 < nx).then_some((j, i + 1)), (b, c), (fb, fc)),
                ((j + 1 < ny).then_some((j + 1, i)), (c, d), (fc, fd)),
                (i.checked_sub(1).map(|n| (j, n)), (d, a), (fd, fa)),
            ];
            for (nb, (u, v), (fu, fv)) in edges {
                let open = nb.is_none_or(|(nj, ni)| !pocket[nj][ni]);
                if open {
                    m.tri(fu, u, v);
                    m.tri(fu, v, fv);
                }
            }
        }
    }
    m.finish()
}

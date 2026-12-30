//! The print bed drawn in the 3D view of the Print tab (F20): the plate rectangle (or disc) with
//! its fill, a grid (10 mm minor lines, 50 mm major lines, fading towards the edge), the axes at
//! the plate's corner (0, 0), the build volume as thin bars, a labelled strip "Front" outside
//! the front edge and the plate number on the bed.
//!
//! Everything is made of ordinary bodies (flat triangles, thin bars) that the viewport draws like
//! any other, so there is no new drawing code. The bed lies a fraction of a millimetre under the
//! plate (z = 0), so bodies stand on it. The bodies have numbers from [`BED_BODY`] up; the view
//! never picks them and the print check never sees them.
//!
//! Plate coordinates: millimetres, the origin at the corner x = 0, y = 0, X to the right, Y to the
//! back, Z up. The front edge is `south` (y = 0), `north`, `east` or `west`.

use serde_json::Value;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::Body;

/// The bodies of the bed have numbers from here up.
pub const BED_BODY: u32 = 0x7C00_0000;

/// Minor and major grid lines, mm.
pub const MINOR: f64 = 10.0;
pub const MAJOR: f64 = 50.0;

/// How far under the plate (z = 0) each layer lies, mm. Bodies stand at z = 0.
pub const FILL_Z: f64 = -0.30;
pub const GRID_Z: f64 = -0.20;
pub const MAJOR_Z: f64 = -0.16;
pub const MARK_Z: f64 = -0.10;
pub const AXES_Z: f64 = -0.05;

/// The colours (the viewport shades them by the view, so they are a little darker or lighter on
/// screen). The plate is a slate a step lighter than the dark grounds of the looks (Frost's is
/// 38, 43, 54 and Navy's 22, 34, 63; the old grey ground was 79, 79, 82, under which the plate was
/// the darker one) and well darker than the light ones, so it stands out from the ground in
/// every look and mode.
pub const FILL: [u8; 3] = [68, 76, 92];
/// (the lines are as far above the plate as they were when it was 52, 58, 70, so the faded outer
/// tiers stay as clear)
pub const MINOR_LINE: [u8; 3] = [128, 140, 162];
pub const MAJOR_LINE: [u8; 3] = [186, 200, 222];
pub const FRONT_STRIP: [u8; 3] = [30, 150, 190];
pub const LABEL: [u8; 3] = [255, 255, 255];
pub const NUMBER: [u8; 3] = [210, 220, 235];
pub const VOLUME: [u8; 3] = [90, 150, 210];
pub const AXIS_X: [u8; 3] = [225, 60, 60];
pub const AXIS_Y: [u8; 3] = [70, 200, 90];
pub const AXIS_Z: [u8; 3] = [70, 120, 235];

/// Which edge of the plate faces the person at the printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Front {
    #[default]
    South,
    North,
    East,
    West,
}

impl Front {
    pub fn from_word(w: &str) -> Front {
        match w {
            "north" => Front::North,
            "east" => Front::East,
            "west" => Front::West,
            _ => Front::South,
        }
    }

    /// The direction from the middle of the plate out through the front edge.
    pub fn out(self) -> [f64; 2] {
        match self {
            Front::South => [0.0, -1.0],
            Front::North => [0.0, 1.0],
            Front::East => [1.0, 0.0],
            Front::West => [-1.0, 0.0],
        }
    }
}

/// The bed as `print.get` gives it, and the number of the plate drawn on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Bed {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub round: bool,
    pub front: Front,
    pub number: u32,
}

impl Bed {
    /// From the `plate` member of a `print.get` answer.
    pub fn from_json(p: &Value) -> Option<Bed> {
        let n = |k: &str| p[k].as_f64().filter(|v| *v > 0.0);
        Some(Bed {
            width: n("width")?,
            depth: n("depth")?,
            height: n("height")?,
            round: p["shape"] == "round",
            front: Front::from_word(p["front"].as_str().unwrap_or("south")),
            number: 1,
        })
    }

    /// The disc's radius for a round bed.
    pub fn radius(&self) -> f64 {
        0.5 * self.width.min(self.depth)
    }

    pub fn centre(&self) -> [f64; 2] {
        [0.5 * self.width, 0.5 * self.depth]
    }

    /// The box round the whole bed: the build volume and the front strip.
    pub fn extents(&self) -> ([f64; 3], [f64; 3]) {
        let s = STRIP_GAP + STRIP_DEPTH;
        let (mut lo, mut hi) = ([0.0, 0.0, FILL_Z], [self.width, self.depth, self.height]);
        match self.front {
            Front::South => lo[1] -= s,
            Front::North => hi[1] += s,
            Front::East => hi[0] += s,
            Front::West => lo[0] -= s,
        }
        (lo, hi)
    }
}

/// The strip: this far from the edge, this deep, mm.
pub const STRIP_GAP: f64 = 2.0;
pub const STRIP_DEPTH: f64 = 10.0;

// ------------------------------------------------------------------------- flat pieces

/// Triangles and their corners, collected for one body.
#[derive(Default)]
struct Mesh {
    positions: Vec<f64>,
    indices: Vec<u32>,
}

impl Mesh {
    fn quad(&mut self, p: [[f64; 3]; 4]) {
        let base = (self.positions.len() / 3) as u32;
        for c in p {
            self.positions.extend(c);
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// A line from `a` to `b` in the plane `z`, `w` wide.
    fn line(&mut self, a: [f64; 2], b: [f64; 2], w: f64, z: f64) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        if l < 1e-9 {
            return;
        }
        let (nx, ny) = (-dy / l * 0.5 * w, dx / l * 0.5 * w);
        self.quad([
            [a[0] + nx, a[1] + ny, z],
            [a[0] - nx, a[1] - ny, z],
            [b[0] - nx, b[1] - ny, z],
            [b[0] + nx, b[1] + ny, z],
        ]);
    }

    /// A thin square bar from `a` to `b` (3D), `w` thick.
    fn bar(&mut self, a: [f64; 3], b: [f64; 3], w: f64) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if l < 1e-9 {
            return;
        }
        let d = d.map(|x| x / l);
        // two directions across the bar
        let seed = if d[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let cross = |u: [f64; 3], v: [f64; 3]| {
            [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
        };
        let u = cross(d, seed);
        let ul = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
        let u = u.map(|x| x / ul * 0.5 * w);
        let v = cross(d, u);
        let vl = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let v = v.map(|x| x / vl * 0.5 * w);
        let at = |p: [f64; 3], su: f64, sv: f64| [0, 1, 2].map(|k| p[k] + su * u[k] + sv * v[k]);
        let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
        for i in 0..4 {
            let (s0, s1) = (corners[i], corners[(i + 1) % 4]);
            self.quad([
                at(a, s0.0, s0.1),
                at(a, s1.0, s1.1),
                at(b, s1.0, s1.1),
                at(b, s0.0, s0.1),
            ]);
        }
    }

    fn disc(&mut self, c: [f64; 2], r: f64, z: f64, n: usize) {
        let base = (self.positions.len() / 3) as u32;
        self.positions.extend([c[0], c[1], z]);
        for k in 0..n {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            self.positions
                .extend([c[0] + r * a.cos(), c[1] + r * a.sin(), z]);
        }
        for k in 0..n as u32 {
            self.indices
                .extend([base, base + 1 + k, base + 1 + (k + 1) % n as u32]);
        }
    }

    fn empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// The facets of a round bed's disc and of its circles.
const ROUND_SEGMENTS: usize = 96;

// ------------------------------------------------------------------------- the stroke font

/// The strokes of a character in a cell 0.8 wide and 1 high (y up), as polylines.
pub fn glyph(c: char) -> Vec<Vec<[f64; 2]>> {
    let oct = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let k = 0.15;
        vec![
            [x0 + k, y0],
            [x1 - k, y0],
            [x1, y0 + k],
            [x1, y1 - k],
            [x1 - k, y1],
            [x0 + k, y1],
            [x0, y1 - k],
            [x0, y0 + k],
            [x0 + k, y0],
        ]
    };
    match c {
        'F' => vec![
            vec![[0.0, 0.0], [0.0, 1.0], [0.7, 1.0]],
            vec![[0.0, 0.5], [0.55, 0.5]],
        ],
        'R' => vec![
            vec![
                [0.0, 0.0],
                [0.0, 1.0],
                [0.65, 1.0],
                [0.8, 0.85],
                [0.8, 0.65],
                [0.65, 0.5],
                [0.0, 0.5],
            ],
            vec![[0.4, 0.5], [0.8, 0.0]],
        ],
        'O' | '0' => vec![oct(0.0, 0.0, 0.8, 1.0)],
        'N' => vec![vec![[0.0, 0.0], [0.0, 1.0], [0.8, 0.0], [0.8, 1.0]]],
        'T' => vec![vec![[0.0, 1.0], [0.8, 1.0]], vec![[0.4, 1.0], [0.4, 0.0]]],
        '1' => vec![
            vec![[0.15, 0.8], [0.45, 1.0], [0.45, 0.0]],
            vec![[0.15, 0.0], [0.75, 0.0]],
        ],
        '2' => vec![vec![
            [0.0, 0.85],
            [0.15, 1.0],
            [0.65, 1.0],
            [0.8, 0.85],
            [0.8, 0.6],
            [0.0, 0.0],
            [0.8, 0.0],
        ]],
        '3' => vec![vec![
            [0.0, 1.0],
            [0.8, 1.0],
            [0.4, 0.55],
            [0.65, 0.55],
            [0.8, 0.4],
            [0.8, 0.15],
            [0.65, 0.0],
            [0.15, 0.0],
            [0.0, 0.15],
        ]],
        '4' => vec![vec![[0.6, 0.0], [0.6, 1.0], [0.0, 0.3], [0.8, 0.3]]],
        '5' => vec![vec![
            [0.8, 1.0],
            [0.0, 1.0],
            [0.0, 0.55],
            [0.65, 0.55],
            [0.8, 0.4],
            [0.8, 0.15],
            [0.65, 0.0],
            [0.15, 0.0],
            [0.0, 0.15],
        ]],
        '6' => vec![vec![
            [0.75, 1.0],
            [0.15, 1.0],
            [0.0, 0.85],
            [0.0, 0.15],
            [0.15, 0.0],
            [0.65, 0.0],
            [0.8, 0.15],
            [0.8, 0.4],
            [0.65, 0.55],
            [0.0, 0.55],
        ]],
        '7' => vec![vec![[0.0, 1.0], [0.8, 1.0], [0.3, 0.0]]],
        '8' => vec![oct(0.0, 0.5, 0.8, 1.0), oct(0.0, 0.0, 0.8, 0.5)],
        '9' => glyph('6')
            .into_iter()
            .map(|s| s.into_iter().map(|p| [0.8 - p[0], 1.0 - p[1]]).collect())
            .collect(),
        _ => Vec::new(),
    }
}

/// Text as strokes on a plane: `origin` is the left end of the baseline, `right` and `up` unit
/// vectors on the plane, `height` the height of the capitals, mm. Returns the width too.
fn text_strokes(
    m: &mut Mesh,
    text: &str,
    origin: [f64; 2],
    right: [f64; 2],
    up: [f64; 2],
    height: f64,
    z: f64,
) -> f64 {
    let adv = 1.1 * height;
    let w = height * 0.12;
    for (i, ch) in text.chars().enumerate() {
        let x0 = i as f64 * adv;
        for stroke in glyph(ch) {
            let pt = |p: [f64; 2]| {
                let (x, y) = (x0 + p[0] * height, p[1] * height);
                [
                    origin[0] + x * right[0] + y * up[0],
                    origin[1] + x * right[1] + y * up[1],
                ]
            };
            for pair in stroke.windows(2) {
                m.line(pt(pair[0]), pt(pair[1]), w, z);
            }
        }
    }
    text.chars().count() as f64 * adv - 0.3 * height
}

/// The width of a text in the stroke font, for a given height.
pub fn text_width(text: &str, height: f64) -> f64 {
    text.chars().count() as f64 * 1.1 * height - 0.3 * height
}

// ------------------------------------------------------------------------- the pieces

/// The screen directions of a viewer standing at the front: (right, up on the plane = away from
/// the viewer).
fn viewer(front: Front) -> ([f64; 2], [f64; 2]) {
    let o = front.out();
    let away = [-o[0], -o[1]];
    // right = (f.y, -f.x) with f the direction the viewer looks in (away from the front edge)
    ([away[1], -away[0]], away)
}

/// Where a point given in the viewer's frame (`u` to the right from the bed's front-left corner
/// as the viewer sees it, `v` away from the front edge) is on the plate.
fn viewer_point(bed: &Bed, u: f64, v: f64) -> [f64; 2] {
    let (right, away) = viewer(bed.front);
    // the front-left corner as the viewer sees it
    let (w, d) = (bed.width, bed.depth);
    let corner = match bed.front {
        Front::South => [0.0, 0.0],
        Front::North => [w, d],
        Front::East => [w, 0.0],
        Front::West => [0.0, d],
    };
    [
        corner[0] + u * right[0] + v * away[0],
        corner[1] + u * right[1] + v * away[1],
    ]
}

/// The length of the front edge as the viewer sees it (across) and the length away from it.
fn viewer_size(bed: &Bed) -> (f64, f64) {
    match bed.front {
        Front::South | Front::North => (bed.width, bed.depth),
        Front::East | Front::West => (bed.depth, bed.width),
    }
}

/// Where the grid lines are along one axis: multiples of `step` inside (0, len).
fn marks(len: f64, step: f64) -> Vec<f64> {
    let n = (len / step).floor() as i64;
    (1..=n)
        .map(|k| k as f64 * step)
        .filter(|v| *v < len - 1e-9)
        .collect()
}

/// How far from the middle of the bed a point is, 0 to 1 at the farthest corner (rectangle) or
/// the rim (disc).
fn far(bed: &Bed, p: [f64; 2]) -> f64 {
    let c = bed.centre();
    let r = if bed.round {
        bed.radius()
    } else {
        (c[0] * c[0] + c[1] * c[1]).sqrt()
    };
    ((p[0] - c[0]).hypot(p[1] - c[1]) / r).clamp(0.0, 1.0)
}

/// The tier (0 near the middle, 2 the farthest) a point belongs to: the lines fade outwards.
fn tier(bed: &Bed, p: [f64; 2]) -> usize {
    ((far(bed, p) * 3.0) as usize).min(2)
}

/// The colour `t` of the way from `a` to `b`.
fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    [0, 1, 2].map(|k| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t).round() as u8)
}

/// The colours of the three tiers of a kind of line: full, two thirds, one third of the way
/// from the fill to the line.
pub fn tier_colour(line: [u8; 3], tier: usize) -> [u8; 3] {
    mix(FILL, line, [1.0, 0.65, 0.35][tier.min(2)])
}

/// The parts of the line from `a` to `b` (on the bed) that are inside the disc, for a round bed.
fn clip(bed: &Bed, a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
    if !bed.round {
        return Some((a, b));
    }
    let c = bed.centre();
    let r = bed.radius();
    let d = [b[0] - a[0], b[1] - a[1]];
    let f = [a[0] - c[0], a[1] - c[1]];
    let qa = d[0] * d[0] + d[1] * d[1];
    let qb = 2.0 * (f[0] * d[0] + f[1] * d[1]);
    let qc = f[0] * f[0] + f[1] * f[1] - r * r;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc <= 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let (t0, t1) = (
        ((-qb - s) / (2.0 * qa)).max(0.0),
        ((-qb + s) / (2.0 * qa)).min(1.0),
    );
    (t1 - t0 > 1e-6).then(|| {
        (
            [a[0] + t0 * d[0], a[1] + t0 * d[1]],
            [a[0] + t1 * d[0], a[1] + t1 * d[1]],
        )
    })
}

const PIECE: f64 = 10.0;

fn grid(bed: &Bed, step: f64, major: bool, tiers: &mut [Mesh; 3]) {
    let (width, z) = if major { (0.7, MAJOR_Z) } else { (0.4, GRID_Z) };
    let skip = |v: f64| !major && (v / MAJOR - (v / MAJOR).round()).abs() < 1e-9;
    let mut one = |a: [f64; 2], b: [f64; 2]| {
        let Some((a, b)) = clip(bed, a, b) else {
            return;
        };
        // in pieces, each in the tier of its middle
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (l / PIECE).ceil().max(1.0) as usize;
        for k in 0..n {
            let p = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            let (p0, p1) = (p(t0), p(t1));
            let mid = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
            tiers[tier(bed, mid)].line(p0, p1, width, z);
        }
    };
    for x in marks(bed.width, step) {
        if !skip(x) {
            one([x, 0.0], [x, bed.depth]);
        }
    }
    for y in marks(bed.depth, step) {
        if !skip(y) {
            one([0.0, y], [bed.width, y]);
        }
    }
}

fn body(id: u32, name: &str, colour: [u8; 3], m: Mesh, tag: u64) -> Option<Body> {
    if m.empty() {
        return None;
    }
    let normals = m
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|_| [0.0, 0.0, 1.0])
        .collect();
    Some(Body {
        id,
        name: name.to_owned(),
        colour,
        revision: tag ^ u64::from(id),
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: m.positions,
            normals,
            indices: m.indices,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    })
}

/// A body of bars (the build volume, the Z axis): the normals are worked out per bar, so they
/// are not all up.
fn bars_body(id: u32, name: &str, colour: [u8; 3], m: Mesh, tag: u64) -> Option<Body> {
    if m.empty() {
        return None;
    }
    // a normal per corner from its triangle (flat shading)
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for t in m.indices.as_chunks::<3>().0 {
        let p = |k: u32| {
            let o = k as usize * 3;
            [m.positions[o], m.positions[o + 1], m.positions[o + 2]]
        };
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        for q in [a, b, c] {
            positions.extend(q);
            normals.extend(n.map(|x| x / l));
        }
    }
    let count = (positions.len() / 3) as u32;
    Some(Body {
        id,
        name: name.to_owned(),
        colour,
        revision: tag ^ u64::from(id),
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions,
            normals,
            indices: (0..count).collect(),
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    })
}

/// The height of the capitals of the plate number and of "Front", mm.
pub fn label_height(bed: &Bed) -> f64 {
    (0.05 * bed.width.min(bed.depth)).clamp(5.0, 14.0)
}

pub fn number_height(bed: &Bed) -> f64 {
    (0.12 * bed.width.min(bed.depth)).clamp(10.0, 32.0)
}

/// Where the plate number stands: the middle of its baseline in the viewer's frame.
pub fn number_origin(bed: &Bed) -> [f64; 2] {
    let (across, _) = viewer_size(bed);
    let h = number_height(bed);
    let w = text_width(&bed.number.to_string(), h);
    viewer_point(bed, 0.5 * (across - w), 0.06 * viewer_size(bed).1 + 4.0)
}

/// The bed as bodies; `tag` makes the revisions new whenever the bed was made again.
pub fn bodies(bed: &Bed, tag: u64) -> Vec<Body> {
    let mut out: Vec<Body> = Vec::new();
    // the fill
    let mut fill = Mesh::default();
    if bed.round {
        fill.disc(bed.centre(), bed.radius(), FILL_Z, ROUND_SEGMENTS);
    } else {
        fill.quad([
            [0.0, 0.0, FILL_Z],
            [bed.width, 0.0, FILL_Z],
            [bed.width, bed.depth, FILL_Z],
            [0.0, bed.depth, FILL_Z],
        ]);
    }
    add(&mut out, |id| body(id, "Bed", FILL, fill, tag));
    // the grid, in three tiers that fade towards the edge
    for (major, step, line) in [(false, MINOR, MINOR_LINE), (true, MAJOR, MAJOR_LINE)] {
        let mut tiers: [Mesh; 3] = Default::default();
        grid(bed, step, major, &mut tiers);
        for (t, m) in tiers.into_iter().enumerate() {
            let name = if major {
                "Bed major grid"
            } else {
                "Bed minor grid"
            };
            add(&mut out, |id| body(id, name, tier_colour(line, t), m, tag));
        }
    }
    // the front strip with its word, and the plate number
    let (across, _) = viewer_size(bed);
    let (right, away) = viewer(bed.front);
    let strip_len = (0.4 * across).clamp(30.0, 120.0).min(across);
    let u0 = 0.5 * (across - strip_len);
    let mut strip = Mesh::default();
    {
        // from the front edge outwards (towards the viewer): v from -(gap + depth) to -gap
        let rim = if bed.round {
            // a disc's edge is farther in at the sides, nearest at the middle: the strip stands
            // at the rectangle's edge, which is where the disc touches at its middle
            let (_, along) = viewer_size(bed);
            0.5 * (along - bed.radius() * 2.0)
        } else {
            0.0
        };
        let v1 = rim - STRIP_GAP;
        let v0 = v1 - STRIP_DEPTH;
        let p = |u: f64, v: f64| viewer_point(bed, u, v);
        let (a, b, c, d) = (
            p(u0, v0),
            p(u0 + strip_len, v0),
            p(u0 + strip_len, v1),
            p(u0, v1),
        );
        strip.quad([
            [a[0], a[1], MARK_Z],
            [b[0], b[1], MARK_Z],
            [c[0], c[1], MARK_Z],
            [d[0], d[1], MARK_Z],
        ]);
        let h = label_height(bed).min(0.7 * STRIP_DEPTH);
        let tw = text_width("FRONT", h);
        let o = p(u0 + 0.5 * (strip_len - tw), v0 + 0.5 * (STRIP_DEPTH - h));
        let mut text = Mesh::default();
        text_strokes(&mut text, "FRONT", o, right, away, h, MARK_Z + 0.02);
        add(&mut out, |id| {
            body(id, "Bed front strip", FRONT_STRIP, strip, tag)
        });
        add(&mut out, |id| body(id, "Bed front label", LABEL, text, tag));
    }
    let mut num = Mesh::default();
    text_strokes(
        &mut num,
        &bed.number.to_string(),
        number_origin(bed),
        right,
        away,
        number_height(bed),
        MARK_Z,
    );
    add(&mut out, |id| {
        body(id, "Bed plate number", NUMBER, num, tag)
    });
    // the axes at the plate's corner (0, 0)
    let len = (0.12 * bed.width.min(bed.depth)).clamp(15.0, 40.0);
    let mut ax = Mesh::default();
    ax.line([0.0, 0.0], [len, 0.0], 1.4, AXES_Z);
    add(&mut out, |id| body(id, "Bed axis X", AXIS_X, ax, tag));
    let mut ay = Mesh::default();
    ay.line([0.0, 0.0], [0.0, len], 1.4, AXES_Z);
    add(&mut out, |id| body(id, "Bed axis Y", AXIS_Y, ay, tag));
    let mut az = Mesh::default();
    az.bar([0.0, 0.0, 0.0], [0.0, 0.0, len], 1.4);
    add(&mut out, |id| bars_body(id, "Bed axis Z", AXIS_Z, az, tag));
    // the build volume: the outline at the top, and the posts (thin bars)
    let mut vol = Mesh::default();
    let h = bed.height;
    let t = 0.5;
    if bed.round {
        let c = bed.centre();
        let r = bed.radius();
        let p = |k: usize, z: f64| {
            let a = std::f64::consts::TAU * k as f64 / ROUND_SEGMENTS as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin(), z]
        };
        for k in 0..ROUND_SEGMENTS {
            vol.bar(p(k, h), p(k + 1, h), t);
        }
        for k in [
            0,
            ROUND_SEGMENTS / 4,
            ROUND_SEGMENTS / 2,
            3 * ROUND_SEGMENTS / 4,
        ] {
            vol.bar(p(k, 0.0), p(k, h), t);
        }
    } else {
        let (w, d) = (bed.width, bed.depth);
        let corners = [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]];
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            vol.bar([a[0], a[1], h], [b[0], b[1], h], t);
            vol.bar([a[0], a[1], 0.0], [a[0], a[1], h], t);
        }
    }
    add(&mut out, |id| {
        bars_body(id, "Bed build volume", VOLUME, vol, tag)
    });
    out
}

fn add(out: &mut Vec<Body>, f: impl FnOnce(u32) -> Option<Body>) {
    let id = BED_BODY + out.len() as u32;
    if let Some(b) = f(id) {
        out.push(b);
    }
}

/// Whether a body number is one of the bed's.
pub fn is_bed(id: u32) -> bool {
    (BED_BODY..BED_BODY + 0x00FF_FFFF).contains(&id)
}

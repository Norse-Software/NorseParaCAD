//! The cube: six faces, twelve edges, eight corners, each a flat shape that can be clicked, laid
//! out the way the old program's cube is (size 64, each facet floating 9.6 off the box).

use crate::V3;

/// The cube's size: the side of a face.
pub const SIZE: f64 = 64.0;
/// How far the facets stand off the box, a bit over a seventh of the size.
pub const EXTENSION: f64 = SIZE * 0.15;
/// The pixels a unit of the cube takes on the screen.
pub const PIXELS_PER_UNIT: f64 = 2.0 / 1.732_050_807_568_877_2;
/// Where the cube's centre is, in from the picture's top-right corner.
pub const CORNER_OFFSET: f64 = 85.0;
/// A facet seen more edge-on than this (degrees off its plane) cannot be picked.
pub const EDGE_ON_DEG: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Face,
    Edge,
    Corner,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facet {
    /// Which way it looks from the middle of the cube: each of x, y, z is -1, 0 or 1.
    pub dir: [i8; 3],
    pub kind: Kind,
    /// The corners of the shape, in the cube's own space (size 64, centre at the origin).
    pub polygon: Vec<V3>,
    /// What is written on a face.
    pub label: Option<&'static str>,
}

impl Facet {
    /// The way the facet faces, as a unit vector.
    pub fn normal(&self) -> V3 {
        unit(self.dir.map(f64::from))
    }

    /// The old program's name for it.
    pub fn name(&self) -> String {
        name_of(self.dir)
    }

    /// The plane the shape lies in: `normal . p == offset`.
    pub fn offset(&self) -> f64 {
        let n = self.normal();
        dot(n, self.polygon[0])
    }
}

/// `V3d_XposYnegZneg` and so on.
pub fn name_of(dir: [i8; 3]) -> String {
    let mut s = String::from("V3d_");
    for (axis, d) in ["X", "Y", "Z"].iter().zip(dir) {
        if d != 0 {
            s.push_str(axis);
            s.push_str(if d > 0 { "pos" } else { "neg" });
        }
    }
    s
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: V3) -> V3 {
    let n = dot(v, v).sqrt();
    v.map(|c| c / n)
}

fn label_of(dir: [i8; 3]) -> Option<&'static str> {
    match dir {
        [0, -1, 0] => Some("FRONT"),
        [0, 1, 0] => Some("BACK"),
        [0, 0, 1] => Some("TOP"),
        [0, 0, -1] => Some("BOTTOM"),
        [-1, 0, 0] => Some("LEFT"),
        [1, 0, 0] => Some("RIGHT"),
        _ => None,
    }
}

/// The rectangle `along` long by `across` wide, centred on `centre`, in the plane spanned by the
/// two unit vectors.
fn rectangle(centre: V3, u: V3, v: V3, hu: f64, hv: f64) -> Vec<V3> {
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(a, b)| [0, 1, 2].map(|i| centre[i] + u[i] * hu * a + v[i] * hv * b))
        .collect()
}

/// All 26 facets.
pub fn facets() -> Vec<Facet> {
    let h = SIZE / 2.0;
    let mut out = Vec::new();
    for x in -1i8..=1 {
        for y in -1i8..=1 {
            for z in -1i8..=1 {
                let dir = [x, y, z];
                let n = dir.iter().filter(|c| **c != 0).count();
                if n == 0 {
                    continue;
                }
                let d = dir.map(f64::from);
                let (kind, polygon) = match n {
                    1 => {
                        let nrm = d;
                        let centre = nrm.map(|c| c * (h + EXTENSION));
                        // the two axes across the face
                        let axes: Vec<V3> = (0..3)
                            .filter(|i| dir[*i] == 0)
                            .map(|i| {
                                let mut a = [0.0; 3];
                                a[i] = 1.0;
                                a
                            })
                            .collect();
                        (Kind::Face, rectangle(centre, axes[0], axes[1], h, h))
                    }
                    2 => {
                        let nrm = unit(d);
                        let thickness = (EXTENSION * 2f64.sqrt()).max(2.0);
                        let dist = h * 2f64.sqrt() + EXTENSION * std::f64::consts::FRAC_PI_4.cos();
                        let centre = nrm.map(|c| c * dist);
                        // along the edge: the axis the edge does not touch
                        let free = (0..3).find(|i| dir[*i] == 0).unwrap_or(0);
                        let mut along = [0.0; 3];
                        along[free] = 1.0;
                        let across = cross(nrm, along);
                        (
                            Kind::Edge,
                            rectangle(centre, along, across, h, thickness / 2.0),
                        )
                    }
                    _ => {
                        let base = d.map(|c| c * h);
                        let tri = (0..3)
                            .map(|i| {
                                let mut p = base;
                                p[i] += EXTENSION * d[i];
                                p
                            })
                            .collect::<Vec<V3>>();
                        (Kind::Corner, tri)
                    }
                };
                out.push(Facet {
                    dir,
                    kind,
                    polygon,
                    label: label_of(dir),
                });
            }
        }
    }
    out
}

/// The cube seen from a camera: where on the screen (pixels, y down) each point of the cube
/// falls and how near to the eye.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    pub right: V3,
    pub up: V3,
    pub towards: V3,
    /// Where the cube's centre is on the screen.
    pub centre: [f64; 2],
    pub scale: f64,
}

impl Seen {
    /// The cube as it sits in the corner of a picture `width` wide, for a camera looking from
    /// `towards` (the target to the eye) with `up` up on the screen.
    pub fn in_corner(towards: V3, up: V3, width: f64) -> Seen {
        Seen::at(towards, up, [width - CORNER_OFFSET, CORNER_OFFSET])
    }

    pub fn at(towards: V3, up: V3, centre: [f64; 2]) -> Seen {
        let towards = unit(towards);
        let a = dot(up, towards);
        let up = unit([0, 1, 2].map(|i| up[i] - a * towards[i]));
        Seen {
            right: unit(cross(up, towards)),
            up,
            towards,
            centre,
            scale: PIXELS_PER_UNIT,
        }
    }

    /// A point of the cube: x and y in pixels, and how far toward the eye.
    pub fn project(&self, p: V3) -> (f64, f64, f64) {
        (
            self.centre[0] + self.scale * dot(p, self.right),
            self.centre[1] - self.scale * dot(p, self.up),
            dot(p, self.towards),
        )
    }

    /// How squarely a facet faces the eye: 1 straight on, 0 edge-on, negative turned away.
    pub fn facing(&self, f: &Facet) -> f64 {
        dot(f.normal(), self.towards)
    }

    pub fn polygon(&self, f: &Facet) -> Vec<[f64; 2]> {
        f.polygon
            .iter()
            .map(|p| {
                let (x, y, _) = self.project(*p);
                [x, y]
            })
            .collect()
    }

    /// The depth of the plane of a facet at a point of the screen.
    fn depth_at(&self, f: &Facet, x: f64, y: f64) -> f64 {
        let a = (x - self.centre[0]) / self.scale;
        let b = -(y - self.centre[1]) / self.scale;
        let n = f.normal();
        let nt = dot(n, self.towards);
        (f.offset() - a * dot(n, self.right) - b * dot(n, self.up)) / nt
    }

    /// The facet under a pixel, if any. Only a pixel on the drawn cube counts; of the facets
    /// that face the eye enough and come within their reach of it, a corner beats an edge and an
    /// edge beats a face, and of two alike the nearer wins.
    pub fn pick(&self, facets: &[Facet], x: f64, y: f64) -> Option<usize> {
        let edge_on = EDGE_ON_DEG.to_radians().sin();
        let mut found: Vec<(usize, f64)> = Vec::new();
        let mut covered = false;
        for (i, f) in facets.iter().enumerate() {
            if self.facing(f) <= edge_on {
                continue;
            }
            let poly = self.polygon(f);
            covered |= inside(&poly, x, y);
            if touches_box(&poly, x, y, reach(f.kind)) {
                found.push((i, self.depth_at(f, x, y)));
            }
        }
        if !covered {
            return None;
        }
        // a corner wins over an edge, an edge over a face
        found
            .into_iter()
            .max_by(|a, b| {
                rank(facets[a.0].kind)
                    .cmp(&rank(facets[b.0].kind))
                    .then(a.1.total_cmp(&b.1))
            })
            .map(|f| f.0)
    }
}

/// How far, in pixels, a point may be from a facet and still be on it: the edges and corners
/// are small, so they take a margin. Fitted to the old program's own picks (see the tests).
pub const fn reach(kind: Kind) -> f64 {
    match kind {
        Kind::Face => 0.0,
        Kind::Edge => 4.0,
        Kind::Corner => 6.0,
    }
}

const fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Face => 0,
        Kind::Edge => 1,
        Kind::Corner => 2,
    }
}

/// Is the point inside the polygon (any winding)?
pub fn inside(poly: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// Does the polygon touch the square of half-size `t` round the point?
pub fn touches_box(poly: &[[f64; 2]], x: f64, y: f64, t: f64) -> bool {
    if inside(poly, x, y) {
        return true;
    }
    if t <= 0.0 {
        return false;
    }
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        // clip the segment against the square (Liang-Barsky)
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let mut ok = true;
        for (p, q) in [
            (-dx, a[0] - (x - t)),
            (dx, (x + t) - a[0]),
            (-dy, a[1] - (y - t)),
            (dy, (y + t) - a[1]),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    ok = false;
                    break;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        if ok && t0 <= t1 {
            return true;
        }
    }
    false
}

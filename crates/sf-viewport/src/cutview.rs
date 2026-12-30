//! Section views with more than one plane: two planes, a quarter cut, several planes, the caps
//! drawn where a plane goes through material, and bodies left whole.
//!
//! A plane takes away what lies on its far side: the points where `dot(p, normal) > offset`.
//! With [`Combine::Any`] a point is taken away when any plane takes it (what is kept is the part
//! on the near side of every plane); with [`Combine::All`] only when every plane takes it (two
//! planes then take a quarter away, three an eighth).
//!
//! The cap of a plane is the material the plane goes through, where the plane bounds what is
//! taken away: with `Any`, where no other plane takes the point; with `All`, where every other
//! plane does. The view draws the caps on the card (the inside of the body is seen through the
//! cut and painted as the cap, at the depth of the plane); [`SectionView::cap_area`] works the
//! same region out from the triangles, for a test and for a number to show.

use std::collections::BTreeMap;

use crate::model::{Body, Section, V3};

/// The most planes the card takes.
pub const MAX_PLANES: usize = 4;
/// The most bodies that can be left whole at once.
pub const MAX_UNCUT: usize = 32;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn lerp(a: V3, b: V3, t: f64) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// One cutting plane: what lies where `dot(p, normal) > offset` is taken away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipPlane {
    /// Unit normal, pointing to the side that is taken away.
    pub normal: V3,
    pub offset: f64,
}

impl ClipPlane {
    /// A plane square to an axis (0 x, 1 y, 2 z) at `position`, keeping the smaller coordinates
    /// (`keep_below`) or the larger ones.
    pub fn axis(axis: usize, position: f64, keep_below: bool) -> ClipPlane {
        let mut normal = [0.0; 3];
        let sign = if keep_below { 1.0 } else { -1.0 };
        normal[axis.min(2)] = sign;
        ClipPlane {
            normal,
            offset: sign * position,
        }
    }

    /// How far a point is on the side that is taken away (negative: on the kept side).
    pub fn side(&self, p: V3) -> f64 {
        dot(p, self.normal) - self.offset
    }

    /// Whether this plane alone takes the point away.
    pub fn removes(&self, p: V3) -> bool {
        self.side(p) > 0.0
    }
}

/// How several planes take material away together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Combine {
    /// A point goes when any plane takes it: what stays is on the near side of every plane.
    #[default]
    Any,
    /// A point goes only when every plane takes it: two planes take a quarter away.
    All,
}

impl Combine {
    pub fn key(self) -> &'static str {
        match self {
            Combine::Any => "any",
            Combine::All => "all",
        }
    }

    pub fn from_key(key: &str) -> Option<Combine> {
        match key {
            "any" => Some(Combine::Any),
            "all" => Some(Combine::All),
            _ => None,
        }
    }
}

/// How the cut faces are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Caps {
    /// Not drawn: the inside of the body is seen through the cut.
    Off,
    /// Filled with one colour.
    #[default]
    Colour,
    /// Filled, with hatch lines at 45 degrees.
    Hatch,
}

impl Caps {
    pub const ALL: [Caps; 3] = [Caps::Off, Caps::Colour, Caps::Hatch];

    pub fn key(self) -> &'static str {
        match self {
            Caps::Off => "off",
            Caps::Colour => "colour",
            Caps::Hatch => "hatch",
        }
    }

    pub fn from_key(key: &str) -> Option<Caps> {
        Caps::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Caps::Off => "Open",
            Caps::Colour => "Filled",
            Caps::Hatch => "Hatched",
        }
    }
}

/// A section view: the planes, how they combine, the caps and the bodies left whole.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionView {
    /// At most [`MAX_PLANES`] are used.
    pub planes: Vec<ClipPlane>,
    pub combine: Combine,
    pub caps: Caps,
    /// The colour of the caps; `None` gives each body's own colour, darker.
    pub cap_colour: Option<[u8; 3]>,
    /// The distance between hatch lines, in millimetres.
    pub hatch_mm: f64,
    /// Bodies (by their number) that the cut leaves whole. At most [`MAX_UNCUT`] are used.
    pub uncut: Vec<u32>,
}

impl SectionView {
    /// One plane, as the plain section view: no caps.
    pub fn single(s: Section) -> SectionView {
        SectionView {
            planes: vec![ClipPlane::axis(s.axis, s.position, s.keep_below)],
            combine: Combine::Any,
            caps: Caps::Off,
            cap_colour: None,
            hatch_mm: 3.0,
            uncut: Vec::new(),
        }
    }

    /// A quarter cut: two planes square to the axes `a` and `b` through `centre`, taking away
    /// the quarter on the larger side of both (or the smaller one, as `keep_below` says).
    pub fn quarter(centre: V3, a: usize, b: usize, keep_below: [bool; 2]) -> SectionView {
        SectionView {
            planes: vec![
                ClipPlane::axis(a, centre[a.min(2)], keep_below[0]),
                ClipPlane::axis(b, centre[b.min(2)], keep_below[1]),
            ],
            combine: Combine::All,
            caps: Caps::Colour,
            cap_colour: None,
            hatch_mm: 3.0,
            uncut: Vec::new(),
        }
    }

    /// The planes the card takes.
    pub fn used_planes(&self) -> &[ClipPlane] {
        &self.planes[..self.planes.len().min(MAX_PLANES)]
    }

    /// Whether the cut takes the point away (for a body that is cut).
    pub fn removes(&self, p: V3) -> bool {
        let planes = self.used_planes();
        if planes.is_empty() {
            return false;
        }
        match self.combine {
            Combine::Any => planes.iter().any(|c| c.removes(p)),
            Combine::All => planes.iter().all(|c| c.removes(p)),
        }
    }

    /// Whether the body with this number is cut.
    pub fn cuts_body(&self, id: u32) -> bool {
        !self.uncut.iter().take(MAX_UNCUT).any(|u| *u == id)
    }

    /// The cap of plane `k` through the body, as closed loops on the plane (counter-clockwise
    /// seen from the side that is taken away round material, clockwise round holes). Empty when
    /// the body is not cut or the plane misses it.
    pub fn cap_loops(&self, body: &Body, k: usize) -> Vec<Vec<V3>> {
        let planes = self.used_planes();
        let Some(plane) = planes.get(k) else {
            return Vec::new();
        };
        if !self.cuts_body(body.id) {
            return Vec::new();
        }
        let mut loops = section_loops(body, plane);
        for (j, other) in planes.iter().enumerate() {
            if j == k {
                continue;
            }
            // keep what the other plane keeps (Any) or what it takes away (All)
            let flip = self.combine == Combine::All;
            loops = loops
                .into_iter()
                .map(|l| clip_loop(&l, |p| if flip { -other.side(p) } else { other.side(p) }))
                .filter(|l| l.len() >= 3)
                .collect();
        }
        loops
    }

    /// The area of the cap of plane `k` through the body, in square millimetres: the material
    /// of the body on the plane, where the plane bounds the cut.
    pub fn cap_area(&self, body: &Body, k: usize) -> f64 {
        let Some(plane) = self.used_planes().get(k) else {
            return 0.0;
        };
        self.cap_loops(body, k)
            .iter()
            .map(|l| signed_area(l, plane.normal))
            .sum()
    }
}

/// The area of a closed loop seen along `normal` (positive when it runs counter-clockwise).
pub fn signed_area(points: &[V3], normal: V3) -> f64 {
    let mut s = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let c = cross(*a, b);
        for k in 0..3 {
            s[k] += c[k];
        }
    }
    0.5 * dot(s, normal)
}

/// Cut a closed loop to where `f(p) <= 0` (Sutherland and Hodgman, one half-space).
pub fn clip_loop(points: &[V3], f: impl Fn(V3) -> f64) -> Vec<V3> {
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (fa, fb) = (f(*a), f(b));
        let (ina, inb) = (fa <= 0.0, fb <= 0.0);
        if ina {
            out.push(*a);
        }
        if ina != inb {
            out.push(lerp(*a, b, fa / (fa - fb)));
        }
    }
    out
}

/// Where the plane goes through the triangles of a body: the cut as line segments, each running
/// so that material is on its left seen from the side that is taken away, joined into loops.
pub fn section_loops(body: &Body, plane: &ClipPlane) -> Vec<Vec<V3>> {
    let mut segments: Vec<(V3, V3)> = Vec::new();
    for face in body.faces.iter().flatten() {
        let node = |i: u32, from: &[f64]| {
            let k = i as usize * 3;
            [from[k], from[k + 1], from[k + 2]]
        };
        for t in face.indices.as_chunks::<3>().0 {
            let p = t.map(|i| node(i, &face.positions));
            let mut n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            // the winding is outwards; the node normals decide when it is not clear
            let avg = t
                .map(|i| node(i, &face.normals))
                .into_iter()
                .fold([0.0; 3], |s, v| [s[0] + v[0], s[1] + v[1], s[2] + v[2]]);
            if dot(n, avg) < 0.0 {
                n = n.map(|v| -v);
            }
            let s = p.map(|q| plane.side(q));
            let mut cuts = Vec::with_capacity(2);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if (s[a] > 0.0) != (s[b] > 0.0) {
                    // the same point from both triangles of an edge: always from the lower end
                    let (a, b) = if (p[a], s[a]) < (p[b], s[b]) {
                        (a, b)
                    } else {
                        (b, a)
                    };
                    cuts.push(lerp(p[a], p[b], s[a] / (s[a] - s[b])));
                }
            }
            if let [a, b] = cuts[..] {
                let along = cross(plane.normal, n);
                if dot(sub(b, a), along) >= 0.0 {
                    segments.push((a, b));
                } else {
                    segments.push((b, a));
                }
            }
        }
    }
    chain(segments)
}

fn key(p: V3) -> [i64; 3] {
    p.map(|v| (v * 1e4).round() as i64)
}

/// Join segments end to start into loops (an open chain is closed as it is).
fn chain(segments: Vec<(V3, V3)>) -> Vec<Vec<V3>> {
    let mut from: BTreeMap<[i64; 3], Vec<usize>> = BTreeMap::new();
    for (i, s) in segments.iter().enumerate() {
        from.entry(key(s.0)).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut loops = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut l = vec![segments[start].0];
        let mut end = segments[start].1;
        let stop = key(segments[start].0);
        loop {
            let k = key(end);
            if k == stop {
                break;
            }
            let next = from
                .get(&k)
                .and_then(|list| list.iter().copied().find(|i| !used[*i]));
            let Some(next) = next else { break };
            used[next] = true;
            l.push(end);
            end = segments[next].1;
        }
        if l.len() >= 2 {
            loops.push(l);
        }
    }
    loops
}

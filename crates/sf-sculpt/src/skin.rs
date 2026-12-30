//! The skin: a closed mesh over the frame. Its points are anchors, integer grid positions on
//! the frame surface; the same anchor is the same point wherever faces meet (box edges, cylinder
//! rims, the poles), so the mesh is one piece. Where the frame changes size, the grid stays and
//! the cells stretch; a finer skin is a new skin (remesh) and layers are carried over by
//! position.
//!
//! The meaning of the three integers depends on the kind of frame:
//! * box: `[x, y, z]`, each 0..=n, at least one on 0 or n (a point of the unit cube surface);
//! * cylinder: `[turn, height, radius]` with `turn` in 0..4n, `height` and `radius` in 0..=n
//!   (the side has radius n, a cap has height 0 or n; a cap centre is `[0, h, 0]`);
//! * sphere: `[turn, latitude, 0]` with `turn` in 0..4n and `latitude` in 0..=2n (the poles are
//!   `[0, 0, 0]` and `[0, 2n, 0]`).

use crate::V3;
use crate::frame::{Frame, FrameKind, Param};
use std::collections::HashMap;
use std::sync::OnceLock;

/// A place on the frame: grid coordinates (see the module text for what they mean per frame).
pub type Anchor = [u32; 3];

pub struct Skin {
    pub kind: FrameKind,
    /// Grid resolution (cells along a box edge, cylinder height or radius).
    pub n: u32,
    pub anchors: Vec<Anchor>,
    index: HashMap<Anchor, u32>,
    /// Triangles over the anchor numbers, wound outwards.
    pub triangles: Vec<[u32; 3]>,
    /// For a skin built by its frame (`from_parts`): the parameter of each anchor, by anchor
    /// number.
    params: Option<Vec<Param>>,
    /// Who is next to whom, made the first time it is asked for (see `links`).
    links: OnceLock<Links>,
}

/// For every point of a skin, by number: the points it shares an edge with, in the order a walk
/// over the triangles meets them, and the triangles it is a corner of, in the order of the
/// triangles (a triangle with a corner twice is listed twice). Two flat lists, made once for
/// a skin.
pub struct Links {
    near_start: Vec<u32>,
    near: Vec<u32>,
    tri_start: Vec<u32>,
    tris: Vec<u32>,
}

impl Links {
    fn of(skin: &Skin) -> Links {
        let mut nb: Vec<Vec<u32>> = vec![Vec::new(); skin.len()];
        for t in &skin.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !nb[a as usize].contains(&b) {
                    nb[a as usize].push(b);
                }
                if !nb[b as usize].contains(&a) {
                    nb[b as usize].push(a);
                }
            }
        }
        let mut near_start = Vec::with_capacity(skin.len() + 1);
        near_start.push(0);
        for l in &nb {
            near_start.push(near_start.last().copied().unwrap_or(0) + l.len() as u32);
        }
        let near: Vec<u32> = nb.into_iter().flatten().collect();
        let mut tri_start = vec![0u32; skin.len() + 1];
        for t in &skin.triangles {
            for &i in t {
                tri_start[i as usize + 1] += 1;
            }
        }
        for i in 0..skin.len() {
            tri_start[i + 1] += tri_start[i];
        }
        let mut fill = tri_start.clone();
        let mut tris = vec![0u32; skin.triangles.len() * 3];
        for (k, t) in skin.triangles.iter().enumerate() {
            for &i in t {
                tris[fill[i as usize] as usize] = k as u32;
                fill[i as usize] += 1;
            }
        }
        Links {
            near_start,
            near,
            tri_start,
            tris,
        }
    }

    /// The points that share an edge with point `i`.
    pub fn neighbours(&self, i: usize) -> &[u32] {
        &self.near[self.near_start[i] as usize..self.near_start[i + 1] as usize]
    }

    /// The triangles point `i` is a corner of.
    pub fn triangles(&self, i: usize) -> &[u32] {
        &self.tris[self.tri_start[i] as usize..self.tri_start[i + 1] as usize]
    }
}

impl Skin {
    /// A skin with `n` cells along every edge of the box (6 n^2 quads).
    pub fn on_box(n: u32) -> Skin {
        Skin::of_kind(FrameKind::Box, n)
    }

    /// A skin for the kind of the given frame.
    pub fn on_frame(frame: &(impl Frame + ?Sized), n: u32) -> Skin {
        Skin::of_kind(frame.kind(), n)
    }

    pub fn of_kind(kind: FrameKind, n: u32) -> Skin {
        assert!(n >= 1, "a skin needs at least one cell");
        let (anchors, triangles) = match kind {
            FrameKind::Box => box_topology(n),
            FrameKind::Cylinder => cylinder_topology(n),
            FrameKind::Sphere => sphere_topology(n),
            FrameKind::Brep => {
                panic!("a skin on a B-rep is built by its frame (Skin::from_parts), not by kind")
            }
        };
        let index = anchors
            .iter()
            .enumerate()
            .map(|(i, &a)| (a, i as u32))
            .collect();
        Skin {
            kind,
            n,
            anchors,
            index,
            triangles,
            params: None,
            links: OnceLock::new(),
        }
    }

    /// A skin whose anchors, their parameters and triangles are given by the frame (a B-rep
    /// frame, where the grid follows the faces). `params[i]` is the parameter of `anchors[i]`.
    pub fn from_parts(
        kind: FrameKind,
        n: u32,
        anchors: Vec<Anchor>,
        params: Vec<Param>,
        triangles: Vec<[u32; 3]>,
    ) -> Skin {
        assert_eq!(anchors.len(), params.len(), "one parameter per anchor");
        let index = anchors
            .iter()
            .enumerate()
            .map(|(i, &a)| (a, i as u32))
            .collect();
        Skin {
            kind,
            n,
            anchors,
            index,
            triangles,
            params: Some(params),
            links: OnceLock::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.anchors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.anchors.is_empty()
    }

    pub fn number_of(&self, anchor: Anchor) -> Option<u32> {
        self.index.get(&anchor).copied()
    }

    /// The anchor as a parameter of the frame (for a box: the unit-cube position).
    pub fn param(&self, anchor: Anchor) -> Param {
        if let Some(table) = &self.params {
            return self
                .index
                .get(&anchor)
                .map_or([0.0; 3], |&i| table[i as usize]);
        }
        let n = f64::from(self.n);
        let [a, b, c] = anchor.map(f64::from);
        match self.kind {
            FrameKind::Box => [a / n, b / n, c / n],
            FrameKind::Cylinder => [a / (4.0 * n), b / n, c / n],
            FrameKind::Sphere => [a / (4.0 * n), b / (2.0 * n), 1.0],
            FrameKind::Brep => [0.0; 3],
        }
    }

    /// The parameter of anchor number `i` (the same as `param(anchors[i])`, without looking the
    /// anchor up).
    pub fn param_at(&self, i: usize) -> Param {
        match &self.params {
            Some(table) => table[i],
            None => self.param(self.anchors[i]),
        }
    }

    /// Who is next to whom (see [`Links`]), made the first time it is asked for. The triangles
    /// of a skin are not changed after it is made, so the links stay right.
    pub fn links(&self) -> &Links {
        self.links.get_or_init(|| Links::of(self))
    }

    /// The anchor as a unit-cube position (same as `param`; the name from the box prototype).
    pub fn unit(&self, anchor: Anchor) -> V3 {
        self.param(anchor)
    }

    /// Where the anchor lies on the bare frame.
    pub fn point(&self, frame: &(impl Frame + ?Sized), anchor: Anchor) -> V3 {
        frame.at(self.param(anchor))
    }

    /// Where every anchor lies on the bare frame (also those whose place has gone).
    pub fn bare(&self, frame: &(impl Frame + ?Sized)) -> Vec<V3> {
        self.anchors.iter().map(|&a| self.point(frame, a)).collect()
    }

    /// Whether the place of the anchor still exists on the frame.
    pub fn exists(&self, frame: &(impl Frame + ?Sized), anchor: Anchor) -> bool {
        frame.exists_at(self.param(anchor))
    }

    /// The triangles whose three corners all still exist.
    pub fn live_triangles(&self, frame: &(impl Frame + ?Sized)) -> Vec<[u32; 3]> {
        let live: Vec<bool> = self
            .anchors
            .iter()
            .map(|&a| self.exists(frame, a))
            .collect();
        self.triangles
            .iter()
            .filter(|t| t.iter().all(|&i| live[i as usize]))
            .copied()
            .collect()
    }
}

type Topology = (Vec<Anchor>, Vec<[u32; 3]>);

struct Builder {
    anchors: Vec<Anchor>,
    index: HashMap<Anchor, u32>,
    triangles: Vec<[u32; 3]>,
}

impl Builder {
    fn new() -> Self {
        Builder {
            anchors: Vec::new(),
            index: HashMap::new(),
            triangles: Vec::new(),
        }
    }

    fn add(&mut self, a: Anchor) {
        if !self.index.contains_key(&a) {
            self.index.insert(a, self.anchors.len() as u32);
            self.anchors.push(a);
        }
    }

    fn tri(&mut self, a: Anchor, b: Anchor, c: Anchor) {
        let t = [self.index[&a], self.index[&b], self.index[&c]];
        self.triangles.push(t);
    }

    fn done(self) -> Topology {
        (self.anchors, self.triangles)
    }
}

fn box_topology(n: u32) -> Topology {
    let mut b = Builder::new();
    for x in 0..=n {
        for y in 0..=n {
            for z in 0..=n {
                let on_surface = [x, y, z].iter().any(|&c| c == 0 || c == n);
                if on_surface {
                    b.add([x, y, z]);
                }
            }
        }
    }
    // (fixed axis, fixed value, u axis, v axis): u x v points out of the box
    let faces = [
        (0usize, 0u32, 2usize, 1usize),
        (0, n, 1, 2),
        (1, 0, 0, 2),
        (1, n, 2, 0),
        (2, 0, 1, 0),
        (2, n, 0, 1),
    ];
    for (axis, value, ua, va) in faces {
        for i in 0..n {
            for j in 0..n {
                let at = |du: u32, dv: u32| {
                    let mut a = [0u32; 3];
                    a[axis] = value;
                    a[ua] = i + du;
                    a[va] = j + dv;
                    a
                };
                let (p00, p10, p11, p01) = (at(0, 0), at(1, 0), at(1, 1), at(0, 1));
                b.tri(p00, p10, p11);
                b.tri(p00, p11, p01);
            }
        }
    }
    b.done()
}

fn cylinder_topology(n: u32) -> Topology {
    let turns = 4 * n;
    let mut b = Builder::new();
    // side rings, including both rims
    for h in 0..=n {
        for u in 0..turns {
            b.add([u, h, n]);
        }
    }
    // cap rings inside the rim, and the cap centres
    for h in [0, n] {
        for r in 1..n {
            for u in 0..turns {
                b.add([u, h, r]);
            }
        }
        b.add([0, h, 0]);
    }
    let ring =
        |u: u32, h: u32, r: u32| -> Anchor { if r == 0 { [0, h, 0] } else { [u % turns, h, r] } };
    for u in 0..turns {
        for h in 0..n {
            let (a, bb, c, d) = (
                ring(u, h, n),
                ring(u + 1, h, n),
                ring(u + 1, h + 1, n),
                ring(u, h + 1, n),
            );
            b.tri(a, bb, c);
            b.tri(a, c, d);
        }
        // caps: the top (outward is +Z) and the bottom (outward is -Z, so reversed)
        for (h, up) in [(n, true), (0, false)] {
            for r in 0..n {
                let (a, bb, c, d) = (
                    ring(u, h, r),
                    ring(u + 1, h, r),
                    ring(u + 1, h, r + 1),
                    ring(u, h, r + 1),
                );
                if r == 0 {
                    // the centre fan
                    if up {
                        b.tri(a, d, c);
                    } else {
                        b.tri(a, c, d);
                    }
                } else if up {
                    b.tri(a, d, c);
                    b.tri(a, c, bb);
                } else {
                    b.tri(a, c, d);
                    b.tri(a, bb, c);
                }
            }
        }
    }
    b.done()
}

fn sphere_topology(n: u32) -> Topology {
    let turns = 4 * n;
    let rings = 2 * n;
    let mut b = Builder::new();
    for lat in 0..=rings {
        if lat == 0 || lat == rings {
            b.add([0, lat, 0]);
        } else {
            for u in 0..turns {
                b.add([u, lat, 0]);
            }
        }
    }
    let at = |u: u32, lat: u32| -> Anchor {
        if lat == 0 || lat == rings {
            [0, lat, 0]
        } else {
            [u % turns, lat, 0]
        }
    };
    for lat in 0..rings {
        for u in 0..turns {
            let (a, bb, c, d) = (
                at(u, lat),
                at(u + 1, lat),
                at(u + 1, lat + 1),
                at(u, lat + 1),
            );
            if lat == 0 {
                b.tri(a, c, d);
            } else if lat + 1 == rings {
                b.tri(a, bb, c);
            } else {
                b.tri(a, bb, c);
                b.tri(a, c, d);
            }
        }
    }
    b.done()
}

/// Enclosed volume of a closed triangle mesh (divergence theorem).
pub fn volume(points: &[V3], triangles: &[[u32; 3]]) -> f64 {
    let mut v = 0.0;
    for t in triangles {
        let (a, b, c) = (
            points[t[0] as usize],
            points[t[1] as usize],
            points[t[2] as usize],
        );
        v += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    v / 6.0
}

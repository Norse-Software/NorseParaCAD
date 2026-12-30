//! Visual styles: how faces and edges are drawn, beside the plain shaded view. Edges hidden
//! behind faces can be drawn dashed and faint; the outline (silhouette) of each body can be
//! drawn over it; the bodies can be seen through (x-ray); and the wireframe comes with the
//! hidden edges shown, dashed or taken away.
//!
//! Hidden edges are dashed along their length (a dash and a gap of five pixels each).
//!
//! The outline is worked out on the processor for each picture from the triangles: an edge
//! where a triangle that faces the eye meets one that faces away (and the open border of a
//! sheet). Corners at the same place count as one, so the faces of a body, meshed apart, join.

use std::collections::BTreeMap;

use crate::model::{Body, V3};

/// How the faces are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceDraw {
    /// Lit and coloured.
    Shaded,
    /// Not drawn, but they still hide what lies behind them.
    HideOnly,
    /// Not drawn at all: every edge is seen.
    Nothing,
    /// Drawn faint, blended with what is behind; every edge is seen.
    SeeThrough,
}

/// How edges behind faces are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenDraw {
    Off,
    /// Dashed and faint.
    Dashed,
}

/// A visual style of the 3D view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisualStyle {
    /// Lit faces; the edges as the view's own switch says.
    #[default]
    Shaded,
    /// Lit faces with their edges.
    ShadedEdges,
    /// Lit faces, their edges, and the hidden edges dashed.
    ShadedHidden,
    /// Edges only, all of them, solid.
    Wireframe,
    /// Edges only, the hidden ones dashed.
    WireframeHidden,
    /// Edges only, the hidden ones taken away (a hidden-line view).
    HiddenLine,
    /// Faint faces and every edge, to see inside.
    XRay,
    /// Lit faces with only the outline of each body.
    Outline,
}

impl VisualStyle {
    pub const ALL: [VisualStyle; 8] = [
        VisualStyle::Shaded,
        VisualStyle::ShadedEdges,
        VisualStyle::ShadedHidden,
        VisualStyle::Wireframe,
        VisualStyle::WireframeHidden,
        VisualStyle::HiddenLine,
        VisualStyle::XRay,
        VisualStyle::Outline,
    ];

    pub fn key(self) -> &'static str {
        match self {
            VisualStyle::Shaded => "shaded",
            VisualStyle::ShadedEdges => "shaded_edges",
            VisualStyle::ShadedHidden => "shaded_hidden",
            VisualStyle::Wireframe => "wireframe",
            VisualStyle::WireframeHidden => "wireframe_hidden",
            VisualStyle::HiddenLine => "hidden_line",
            VisualStyle::XRay => "xray",
            VisualStyle::Outline => "outline",
        }
    }

    pub fn from_key(key: &str) -> Option<VisualStyle> {
        VisualStyle::ALL.into_iter().find(|s| s.key() == key)
    }

    /// What the person reads.
    pub fn label(self) -> &'static str {
        match self {
            VisualStyle::Shaded => "Shaded",
            VisualStyle::ShadedEdges => "Shaded with edges",
            VisualStyle::ShadedHidden => "Shaded, hidden edges dashed",
            VisualStyle::Wireframe => "Wireframe",
            VisualStyle::WireframeHidden => "Wireframe, hidden dashed",
            VisualStyle::HiddenLine => "Hidden lines removed",
            VisualStyle::XRay => "X-ray",
            VisualStyle::Outline => "Outline",
        }
    }

    pub fn faces(self) -> FaceDraw {
        match self {
            VisualStyle::Shaded
            | VisualStyle::ShadedEdges
            | VisualStyle::ShadedHidden
            | VisualStyle::Outline => FaceDraw::Shaded,
            VisualStyle::Wireframe => FaceDraw::Nothing,
            VisualStyle::WireframeHidden | VisualStyle::HiddenLine => FaceDraw::HideOnly,
            VisualStyle::XRay => FaceDraw::SeeThrough,
        }
    }

    /// Whether the style draws the edges itself (`Shaded` and `Outline` leave them to the
    /// view's own switch, which `Outline` turns off in the window).
    pub fn edges(self) -> bool {
        !matches!(self, VisualStyle::Shaded | VisualStyle::Outline)
    }

    pub fn hidden(self) -> HiddenDraw {
        match self {
            VisualStyle::ShadedHidden | VisualStyle::WireframeHidden => HiddenDraw::Dashed,
            _ => HiddenDraw::Off,
        }
    }

    /// Whether the outline is drawn whatever the switch says.
    pub fn outline(self) -> bool {
        self == VisualStyle::Outline
    }
}

/// Where the eye is, for which way a triangle faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Eye {
    /// A parallel view looking along this direction.
    Along(V3),
    /// A perspective view from this point.
    At(V3),
}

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

/// The edges of a triangle mesh with the triangles on each side, made once per body.
#[derive(Debug, Clone, Default)]
pub struct Adjacency {
    /// Both ends of each edge.
    ends: Vec<[V3; 2]>,
    /// The triangles on each side (`u32::MAX` for a border).
    sides: Vec<[u32; 2]>,
    /// For each triangle, its outward normal (not unit) and a point of it.
    tris: Vec<(V3, V3)>,
}

impl Adjacency {
    /// From corners and triangles (three corner numbers each). Corners within a ten thousandth
    /// of a millimetre are one; an edge met by more than two triangles is kept with the first two.
    pub fn of(points: &[V3], normals: Option<&[V3]>, triangles: &[[u32; 3]]) -> Adjacency {
        let key = |p: V3| p.map(|v| (v * 1e4).round() as i64);
        let mut ids: BTreeMap<[i64; 3], u32> = BTreeMap::new();
        let welded: Vec<u32> = points
            .iter()
            .map(|p| {
                let n = ids.len() as u32;
                *ids.entry(key(*p)).or_insert(n)
            })
            .collect();
        let mut edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        let mut adj = Adjacency::default();
        for (ti, t) in triangles.iter().enumerate() {
            let p = t.map(|i| points[i as usize]);
            let mut n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            if let Some(ns) = normals {
                let avg = t
                    .map(|i| ns[i as usize])
                    .into_iter()
                    .fold([0.0; 3], |s, v| [s[0] + v[0], s[1] + v[1], s[2] + v[2]]);
                if dot(n, avg) < 0.0 {
                    n = n.map(|v| -v);
                }
            }
            let centre = [
                (p[0][0] + p[1][0] + p[2][0]) / 3.0,
                (p[0][1] + p[1][1] + p[2][1]) / 3.0,
                (p[0][2] + p[1][2] + p[2][2]) / 3.0,
            ];
            adj.tris.push((n, centre));
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (wa, wb) = (welded[t[a] as usize], welded[t[b] as usize]);
                if wa == wb {
                    continue;
                }
                let k = (wa.min(wb), wa.max(wb));
                match edges.get(&k) {
                    Some(&e) => {
                        if adj.sides[e][1] == u32::MAX {
                            adj.sides[e][1] = ti as u32;
                        }
                    }
                    None => {
                        edges.insert(k, adj.ends.len());
                        adj.ends.push([p[a], p[b]]);
                        adj.sides.push([ti as u32, u32::MAX]);
                    }
                }
            }
        }
        adj
    }

    /// All the triangles of a body.
    pub fn of_body(body: &Body) -> Adjacency {
        let (mut points, mut normals, mut tris) = (Vec::new(), Vec::new(), Vec::new());
        for face in body.faces.iter().flatten() {
            let base = points.len() as u32;
            for (p, n) in face
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .zip(face.normals.as_chunks::<3>().0)
            {
                points.push(*p);
                normals.push(*n);
            }
            for t in face.indices.as_chunks::<3>().0 {
                tris.push(t.map(|i| base + i));
            }
        }
        Adjacency::of(&points, Some(&normals), &tris)
    }

    pub fn edge_count(&self) -> usize {
        self.ends.len()
    }

    /// Whether triangle `t` faces the eye.
    fn faces_eye(&self, t: u32, eye: Eye) -> bool {
        let (n, c) = self.tris[t as usize];
        let towards = match eye {
            Eye::Along(d) => d,
            Eye::At(e) => sub(c, e),
        };
        dot(n, towards) < 0.0
    }

    /// The outline seen from the eye: edges between a triangle facing it and one facing away,
    /// and the open borders.
    pub fn outline(&self, eye: Eye) -> Vec<[V3; 2]> {
        self.ends
            .iter()
            .zip(&self.sides)
            .filter(|(_, s)| {
                s[1] == u32::MAX || self.faces_eye(s[0], eye) != self.faces_eye(s[1], eye)
            })
            .map(|(e, _)| *e)
            .collect()
    }
}

/// The outline of a body seen from the eye.
pub fn body_outline(body: &Body, eye: Eye) -> Vec<[V3; 2]> {
    Adjacency::of_body(body).outline(eye)
}

/// Whether a point `pixels` along a hidden edge is drawn: a dash of `cell` pixels, then a gap
/// as long, from the start of the edge. The card does the same.
pub fn dash_on(pixels: f64, cell: f64) -> bool {
    (pixels / (2.0 * cell)).rem_euclid(1.0) < 0.5
}

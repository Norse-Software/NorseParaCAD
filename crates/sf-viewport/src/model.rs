//! What the viewport draws: bodies with their faces as triangles and their edges as lines,
//! in world coordinates. A body has a number the caller chooses, and a revision the caller
//! raises when the body changed, so the viewport uploads only what is new.

use std::collections::BTreeMap;
use std::sync::Arc;

use sf_kernel::mesh::{self, FaceMesh};
use sf_render::{Polyline, Scene, Triangle};

pub type V3 = [f64; 3];

/// A picture a surface can be covered with: RGBA bytes, row 0 first, 8 bits per channel.
/// `id` is its identity: the viewport uploads one image per id and compares images by id
/// (and size), never by their bytes, so change the id when the bytes change.
#[derive(Clone)]
pub struct TextureImage {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl TextureImage {
    /// Whether the bytes are as many as the size says (an image that is not is not drawn).
    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.rgba.len() as u64 == u64::from(self.width) * u64::from(self.height) * 4
    }
}

impl PartialEq for TextureImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.width == other.width && self.height == other.height
    }
}

impl std::fmt::Debug for TextureImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "TextureImage {{ id: {}, {}x{} }}",
            self.id, self.width, self.height
        )
    }
}

/// How a texture is laid on a surface. Lengths are in millimetres of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Projection {
    /// Straight down the world Z axis: the point (x, y) of the world is the point of the
    /// pattern.
    #[default]
    Planar,
    /// Each triangle is projected along the axis its normal points along most (Z, then X, then
    /// Y when equal): Z gives (x, y), X gives (y, z), Y gives (x, z).
    Box,
    /// Round the world Z axis: along the circle is the arc length (angle in radians from the
    /// X axis times the distance from the axis), up is z. A face whose normal points along Z
    /// most (an end of a cylinder) is laid planar.
    Cylindrical,
}

/// What a face looks like. A texture replaces the colour; a colour then tints it.
///
/// The pattern of one tile covers `scale_mm` in both directions. A point of the world gives a
/// point (u, v) of the projection (see `Projection`); the pattern is then moved by
/// `offset_mm`, turned counter-clockwise by `rotation_deg` about that offset, and the tile
/// coordinate is the result divided by `scale_mm`. The tile repeats. In the tile, x goes along
/// the image's row and y along its column, so row 0 of the image is at y in 0 to 1/height.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    /// Replaces the body's colour (or multiplies the texture).
    pub colour: Option<[u8; 3]>,
    pub texture: Option<Arc<TextureImage>>,
    pub projection: Projection,
    pub scale_mm: f64,
    pub rotation_deg: f64,
    pub offset_mm: [f64; 2],
    /// 0 is matt, 1 is a sharp, strong highlight.
    pub gloss: f32,
    /// 0 gives a white highlight, 1 one of the surface's own colour.
    pub metallic: f32,
    /// 1 is solid; less is blended with what is behind.
    pub opacity: f32,
}

impl Default for Surface {
    fn default() -> Self {
        Surface {
            colour: None,
            texture: None,
            projection: Projection::Planar,
            scale_mm: 10.0,
            rotation_deg: 0.0,
            offset_mm: [0.0; 2],
            gloss: 0.0,
            metallic: 0.0,
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// The caller's number for the body. Picking gives it back.
    pub id: u32,
    pub name: String,
    pub colour: [u8; 3],
    /// Raised by the caller whenever the faces or edges changed.
    pub revision: u64,
    /// One entry per face, in the order the kernel lists faces: the number of a face is its
    /// place here. A face that would not triangulate is `None`.
    pub faces: Vec<Option<FaceMesh>>,
    /// One polyline per edge, in the kernel's order of edges.
    pub edges: Vec<Vec<V3>>,
    /// How the body looks; `None` is the plain `colour`.
    pub surface: Option<Surface>,
    /// Faces that look different from the rest, by the face's place in `faces`.
    pub face_surfaces: BTreeMap<u32, Surface>,
}

impl Body {
    /// Mesh a shape. Faces come in the kernel's order, so a face number here is the number
    /// `Shape::faces` gives it.
    pub fn from_shape(
        id: u32,
        name: &str,
        colour: [u8; 3],
        revision: u64,
        shape: &sf_kernel::Shape,
    ) -> Result<Body, sf_kernel::KernelError> {
        let faces = mesh::mesh_data(shape, None)?.faces;
        let edges = mesh::edge_lines(shape, mesh::deflection(shape))?;
        Ok(Body {
            id,
            name: name.to_owned(),
            colour,
            revision,
            faces,
            edges,
            surface: None,
            face_surfaces: BTreeMap::new(),
        })
    }

    pub fn triangle_count(&self) -> usize {
        self.faces
            .iter()
            .flatten()
            .map(|f| f.triangle_count())
            .sum()
    }

    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut any = false;
        let mut take = |p: V3| {
            any = true;
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        };
        for f in self.faces.iter().flatten() {
            for p in f.positions.as_chunks::<3>().0 {
                take([p[0], p[1], p[2]]);
            }
        }
        for e in &self.edges {
            e.iter().for_each(|p| take(*p));
        }
        any.then_some((lo, hi))
    }

    /// The same body as the CPU renderer draws it, without edges: the reference the GPU
    /// picture is checked against.
    pub fn add_to_scene(&self, scene: &mut Scene, edges: bool) {
        for face in self.faces.iter().flatten() {
            let node = |i: u32, from: &[f64]| {
                let k = i as usize * 3;
                [from[k], from[k + 1], from[k + 2]]
            };
            for t in face.indices.as_chunks::<3>().0 {
                scene.triangles.push(Triangle {
                    p: [0, 1, 2].map(|c| node(t[c], &face.positions)),
                    n: [0, 1, 2].map(|c| node(t[c], &face.normals)),
                    colour: self.colour,
                });
            }
        }
        if edges {
            for e in self.edges.iter().filter(|e| e.len() >= 2) {
                scene.lines.push(Polyline {
                    points: e.clone(),
                    colour: [30, 50, 140],
                    width: 1.5,
                });
            }
        }
    }
}

/// Where a ray first meets a body: the distance along it, and the point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub body: u32,
    pub distance: f64,
    pub point: V3,
}

impl Body {
    /// The nearest place in front of `origin` where the ray along the unit vector `dir` meets one of
    /// the body's triangles (Moller-Trumbore), as a distance along the ray.
    pub fn ray_distance(&self, origin: V3, dir: V3) -> Option<f64> {
        let mut best: Option<f64> = None;
        for face in self.faces.iter().flatten() {
            let at = |i: u32| {
                let k = i as usize * 3;
                [
                    face.positions[k],
                    face.positions[k + 1],
                    face.positions[k + 2],
                ]
            };
            for t in face.indices.as_chunks::<3>().0 {
                if let Some(d) = ray_triangle(origin, dir, at(t[0]), at(t[1]), at(t[2]))
                    && best.is_none_or(|b| d < b)
                {
                    best = Some(d);
                }
            }
        }
        best
    }
}

impl Body {
    /// As `ray_distance`, and which face the nearest triangle belongs to (the face's place in
    /// `faces`).
    pub fn ray_face(&self, origin: V3, dir: V3) -> Option<(u32, f64)> {
        let mut best: Option<(u32, f64)> = None;
        for (k, face) in self.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            let at = |i: u32| {
                let j = i as usize * 3;
                [
                    face.positions[j],
                    face.positions[j + 1],
                    face.positions[j + 2],
                ]
            };
            for t in face.indices.as_chunks::<3>().0 {
                if let Some(d) = ray_triangle(origin, dir, at(t[0]), at(t[1]), at(t[2]))
                    && best.is_none_or(|(_, b)| d < b)
                {
                    best = Some((k as u32, d));
                }
            }
        }
        best
    }
}

/// The distance in pixels from a point to a segment, and where along the segment (0 to 1) the
/// nearest point is.
fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.0 + dx * t, a.1 + dy * t);
    (((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt(), t)
}

/// What is under a pixel, found on the processor: the same answer the picture of numbers on the
/// graphics card gives, for a window with no card (and for a test that clicks). An edge within
/// `radius` pixels that is not hidden behind a face wins over the face; otherwise the face the
/// pointer is on; otherwise nothing. `width` and `height` are the picture's size in pixels.
#[allow(clippy::too_many_arguments)]
pub fn pick_cpu<'a>(
    bodies: impl IntoIterator<Item = &'a Body> + Clone,
    cam: &crate::OrbitCamera,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    radius: f64,
) -> Option<Pick> {
    let (o, d) = cam.ray(x, y, width, height);
    // the nearest face under the pointer, and how far it is along the view
    let mut face: Option<(u32, u32, f64)> = None;
    for b in bodies.clone() {
        if let Some((k, dist)) = b.ray_face(o, d)
            && face.is_none_or(|(_, _, best)| dist < best)
        {
            face = Some((b.id, k, dist));
        }
    }
    let face_depth = face.and_then(|(_, _, dist)| {
        let pt = [0, 1, 2].map(|i| o[i] + d[i] * dist);
        cam.project(pt, width, height).map(|p| p.2)
    });
    // the nearest edge to the pointer that is not behind that face (what a few pixels are worth
    // in the world is how much nearer or further it may be and still lie on it)
    let slack = 3.0 * radius * cam.view_height() / height.max(1.0);
    let mut edge: Option<(u32, u32, f64)> = None;
    for b in bodies {
        for (k, line) in b.edges.iter().enumerate() {
            for w in line.windows(2) {
                let (Some(p0), Some(p1)) = (
                    cam.project(w[0], width, height),
                    cam.project(w[1], width, height),
                ) else {
                    continue;
                };
                let (dist, t) = segment_distance((x, y), (p0.0, p0.1), (p1.0, p1.1));
                if dist > radius {
                    continue;
                }
                // the depth along the view of the place on the line under `t` of the way across
                // the screen: in perspective the screen squeezes what is far, so the depth goes as
                // its reciprocal does (taken as straight, the middle of a line that leans away
                // came out behind the face it lies on, and was never picked)
                let depth = if cam.perspective && p0.2 > 0.0 && p1.2 > 0.0 {
                    1.0 / ((1.0 - t) / p0.2 + t / p1.2)
                } else {
                    p0.2 + (p1.2 - p0.2) * t
                };
                // an edge lies on the face it bounds: allow a little for the nearest point of the
                // pointer being a little off it
                if face_depth.is_some_and(|fd| depth > fd + 1e-3 * fd.abs() + slack) {
                    continue;
                }
                if edge.is_none_or(|(_, _, best)| dist < best) {
                    edge = Some((b.id, k as u32, dist));
                }
            }
        }
    }
    if let Some((body, k, _)) = edge {
        return Some(Pick {
            body,
            element: Element::Edge(k),
        });
    }
    face.map(|(body, k, _)| Pick {
        body,
        element: Element::Face(k),
    })
}

fn ray_triangle(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<f64> {
    let sub = |p: V3, q: V3| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let cross = |p: V3, q: V3| {
        [
            p[1] * q[2] - p[2] * q[1],
            p[2] * q[0] - p[0] * q[2],
            p[0] * q[1] - p[1] * q[0],
        ]
    };
    let dot = |p: V3, q: V3| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return None; // parallel to the triangle
    }
    let f = 1.0 / det;
    let s = sub(o, a);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * dot(e2, q);
    (t > 1e-9).then_some(t)
}

/// What a ray meets first among bodies.
pub fn ray_hit<'a>(bodies: impl IntoIterator<Item = &'a Body>, origin: V3, dir: V3) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for b in bodies {
        if let Some(d) = b.ray_distance(origin, dir)
            && best.is_none_or(|h| d < h.distance)
        {
            best = Some(Hit {
                body: b.id,
                distance: d,
                point: [0, 1, 2].map(|i| origin[i] + dir[i] * d),
            });
        }
    }
    best
}

/// The box round several bodies.
pub fn bounds_of<'a>(bodies: impl IntoIterator<Item = &'a Body>) -> Option<(V3, V3)> {
    let mut out: Option<(V3, V3)> = None;
    for b in bodies {
        if let Some((lo, hi)) = b.bounds() {
            out = Some(match out {
                None => (lo, hi),
                Some((l, h)) => (
                    [l[0].min(lo[0]), l[1].min(lo[1]), l[2].min(lo[2])],
                    [h[0].max(hi[0]), h[1].max(hi[1]), h[2].max(hi[2])],
                ),
            });
        }
    }
    out
}

/// A face or an edge of a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Element {
    Face(u32),
    Edge(u32),
}

/// What is under a pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pick {
    pub body: u32,
    pub element: Element,
}

/// How a pick is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Selected,
    Hover,
}

/// What to light up: a face, an edge, or a whole body (`element: None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    pub body: u32,
    pub element: Option<Element>,
    pub mark: Mark,
}

/// Half-space cut: what lies on the far side of the plane is not drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    pub axis: usize,
    pub position: f64,
    /// Keep what is below the plane (smaller coordinates) or above.
    pub keep_below: bool,
}

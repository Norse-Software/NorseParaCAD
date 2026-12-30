//! What lies under a pixel and inside a rectangle of a picture, found on the processor from the
//! meshes that are drawn. The 3D view uses it to "select other" (everything under the pointer,
//! front to back, not only the first) and to select with a window or a crossing rectangle; the
//! agent commands use it on the same camera `view.render` draws with, so an agent can pick what
//! a person would.
//!
//! Pixels have y down, from the top left corner of the picture, as in the picture itself.

use crate::camera::{Camera, Projection, dot, sub};
use crate::scene::V3;

/// A camera and the size of the picture it draws: points of the world to pixels and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    cam: Camera,
    basis: (V3, V3, V3),
    width: f64,
    height: f64,
}

impl Lens {
    pub fn new(cam: &Camera, width: f64, height: f64) -> Lens {
        Lens {
            cam: *cam,
            basis: cam.basis(),
            width: width.max(1.0),
            height: height.max(1.0),
        }
    }

    pub fn size(&self) -> (f64, f64) {
        (self.width, self.height)
    }

    fn half_tan(&self) -> f64 {
        match self.cam.projection {
            Projection::Perspective { fov_deg } => (fov_deg.to_radians() / 2.0).tan(),
            Projection::Orthographic => 0.0,
        }
    }

    /// Where a point of the world is in the picture (pixels, y down) and how far along the view
    /// it is. `None` for a point behind the eye.
    pub fn project(&self, p: V3) -> Option<(f64, f64, f64)> {
        let (r, u, f) = self.basis;
        let rel = sub(p, self.cam.eye);
        let (x, y, z) = (dot(rel, r), dot(rel, u), dot(rel, f));
        let aspect = self.width / self.height;
        match self.cam.projection {
            Projection::Orthographic => {
                let h = self.cam.ortho_height;
                Some((
                    (x / (h * aspect) + 0.5) * self.width,
                    (0.5 - y / h) * self.height,
                    z,
                ))
            }
            Projection::Perspective { .. } => {
                if z <= 1e-9 {
                    return None;
                }
                let t2 = 2.0 * self.half_tan();
                Some((
                    (x / (z * t2 * aspect) + 0.5) * self.width,
                    (0.5 - y / (z * t2)) * self.height,
                    z,
                ))
            }
        }
    }

    /// A pixel as a ray: its start and unit direction. The inverse of `project`.
    pub fn ray(&self, px: f64, py: f64) -> (V3, V3) {
        let (r, u, f) = self.basis;
        let aspect = self.width / self.height;
        let nx = (px / self.width - 0.5) * aspect;
        let ny = 0.5 - py / self.height;
        match self.cam.projection {
            Projection::Orthographic => {
                let h = self.cam.ortho_height;
                let o = [0, 1, 2].map(|i| self.cam.eye[i] + r[i] * nx * h + u[i] * ny * h);
                (o, f)
            }
            Projection::Perspective { .. } => {
                let t2 = 2.0 * self.half_tan();
                let d = [0, 1, 2].map(|i| f[i] + r[i] * nx * t2 + u[i] * ny * t2);
                let n = dot(d, d).sqrt();
                (self.cam.eye, d.map(|v| v / n))
            }
        }
    }

    /// How long one pixel is in the world, at the target.
    pub fn world_per_pixel(&self) -> f64 {
        match self.cam.projection {
            Projection::Orthographic => self.cam.ortho_height / self.height,
            Projection::Perspective { .. } => {
                let d = sub(self.cam.target, self.cam.eye);
                2.0 * dot(d, d).sqrt() * self.half_tan() / self.height
            }
        }
    }
}

/// A body as it is drawn: its faces as triangles (positions x, y, z one after another, and three
/// indices per triangle) by the face's number, and its edges as polylines by the edge's number.
#[derive(Debug, Clone)]
pub struct Mesh<'a> {
    pub id: u32,
    /// `None` for a face that would not triangulate.
    pub faces: Vec<Option<(&'a [f64], &'a [u32])>>,
    pub edges: &'a [Vec<V3>],
}

/// A face or an edge of a body, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Face(u32),
    Edge(u32),
}

/// One thing under the pointer, and how far along the view it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Under {
    pub body: u32,
    pub part: Part,
    /// Along the view, from the eye.
    pub depth: f64,
    /// From the pointer to the edge, in pixels (0 for a face).
    pub pixels: f64,
}

/// How a rectangle selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only what lies wholly inside.
    Window,
    /// Everything inside and everything the rectangle's sides cross.
    Crossing,
}

impl Mode {
    /// The rectangle drawn from left to right is a window, from right to left a crossing.
    pub fn from_drag(start_x: f64, end_x: f64) -> Mode {
        if end_x >= start_x {
            Mode::Window
        } else {
            Mode::Crossing
        }
    }
}

/// What a rectangle selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grain {
    Faces,
    Edges,
    Bodies,
}

fn triangles<'a>(positions: &'a [f64], indices: &'a [u32]) -> impl Iterator<Item = [V3; 3]> + 'a {
    let at = move |i: u32| {
        let k = i as usize * 3;
        [positions[k], positions[k + 1], positions[k + 2]]
    };
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(move |t| t.iter().all(|&i| (i as usize * 3 + 2) < positions.len()))
        .map(move |t| [at(t[0]), at(t[1]), at(t[2])])
}

/// Where a ray meets a triangle (Moller-Trumbore), as the distance along the ray.
pub fn ray_triangle(o: V3, d: V3, tri: [V3; 3]) -> Option<f64> {
    let cross = crate::camera::cross;
    let [a, b, c] = tri;
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return None;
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

/// The distance in pixels from a point to a segment, and where along it (0 to 1) the nearest
/// point is.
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

/// Everything under the pixel (x, y), front to back: every face the ray through it crosses (once,
/// where it first does), and every edge that passes within `radius` pixels, whether something
/// hides it or not. An edge counts as a little in front of the face it lies on (by what three
/// times `radius` pixels are worth in the world), so the edge of a face comes before the face, as
/// a click picks it.
pub fn under(meshes: &[Mesh], lens: &Lens, x: f64, y: f64, radius: f64) -> Vec<Under> {
    let (o, d) = lens.ray(x, y);
    let slack = 3.0 * radius * lens.world_per_pixel();
    let mut out = Vec::new();
    for m in meshes {
        for (k, face) in m.faces.iter().enumerate() {
            let Some((pos, idx)) = face else { continue };
            let near = triangles(pos, idx)
                .filter_map(|t| ray_triangle(o, d, t))
                .min_by(f64::total_cmp);
            if let Some(t) = near {
                let pt = [0, 1, 2].map(|i| o[i] + d[i] * t);
                if let Some((_, _, depth)) = lens.project(pt) {
                    out.push(Under {
                        body: m.id,
                        part: Part::Face(k as u32),
                        depth,
                        pixels: 0.0,
                    });
                }
            }
        }
        for (k, line) in m.edges.iter().enumerate() {
            let mut best: Option<(f64, f64)> = None;
            for w in line.windows(2) {
                let (Some(p0), Some(p1)) = (lens.project(w[0]), lens.project(w[1])) else {
                    continue;
                };
                let (dist, t) = segment_distance((x, y), (p0.0, p0.1), (p1.0, p1.1));
                if dist > radius {
                    continue;
                }
                // in perspective the depth goes as its reciprocal does along the screen
                let depth = match lens.cam.projection {
                    Projection::Perspective { .. } if p0.2 > 0.0 && p1.2 > 0.0 => {
                        1.0 / ((1.0 - t) / p0.2 + t / p1.2)
                    }
                    _ => p0.2 + (p1.2 - p0.2) * t,
                };
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, depth));
                }
            }
            if let Some((pixels, depth)) = best {
                out.push(Under {
                    body: m.id,
                    part: Part::Edge(k as u32),
                    depth,
                    pixels,
                });
            }
        }
    }
    let key = |u: &Under| match u.part {
        Part::Edge(_) => u.depth - slack,
        Part::Face(_) => u.depth,
    };
    out.sort_by(|a, b| {
        key(a)
            .total_cmp(&key(b))
            .then(a.pixels.total_cmp(&b.pixels))
            .then((a.body, a.part).cmp(&(b.body, b.part)))
    });
    out
}

/// A rectangle of the picture, its corners in any order, as (left, top, right, bottom).
fn normalised(rect: [f64; 4]) -> [f64; 4] {
    [
        rect[0].min(rect[2]),
        rect[1].min(rect[3]),
        rect[0].max(rect[2]),
        rect[1].max(rect[3]),
    ]
}

fn inside(r: &[f64; 4], p: (f64, f64)) -> bool {
    p.0 >= r[0] && p.0 <= r[2] && p.1 >= r[1] && p.1 <= r[3]
}

/// Whether a segment of the picture touches the rectangle (Liang-Barsky clipping).
fn segment_touches(r: &[f64; 4], a: (f64, f64), b: (f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.0 - r[0]),
        (dx, r[2] - a.0),
        (-dy, a.1 - r[1]),
        (dy, r[3] - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Whether a triangle of the picture and the rectangle overlap (separating axes: the rectangle's
/// two and the triangle's three).
fn triangle_touches(r: &[f64; 4], t: [(f64, f64); 3]) -> bool {
    let lo_x = t.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let hi_x = t.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let lo_y = t.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let hi_y = t.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    if hi_x < r[0] || lo_x > r[2] || hi_y < r[1] || lo_y > r[3] {
        return false;
    }
    let corners = [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])];
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let n = (b.1 - a.1, a.0 - b.0);
        let proj = |p: (f64, f64)| n.0 * p.0 + n.1 * p.1;
        let tri: Vec<f64> = t.iter().map(|p| proj(*p)).collect();
        let (tlo, thi) = (
            tri.iter().copied().fold(f64::INFINITY, f64::min),
            tri.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        let rect: Vec<f64> = corners.iter().map(|p| proj(*p)).collect();
        let (rlo, rhi) = (
            rect.iter().copied().fold(f64::INFINITY, f64::min),
            rect.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        if thi < rlo || rhi < tlo {
            return false;
        }
    }
    true
}

/// How a face or an edge lies against the rectangle: wholly inside, touching it, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fit {
    all_inside: bool,
    touches: bool,
}

impl Fit {
    fn empty() -> Fit {
        Fit {
            all_inside: true,
            touches: false,
        }
    }

    fn and(self, o: Fit) -> Fit {
        Fit {
            all_inside: self.all_inside && o.all_inside,
            touches: self.touches || o.touches,
        }
    }

    fn chosen(self, mode: Mode, any: bool) -> bool {
        any && match mode {
            Mode::Window => self.all_inside,
            Mode::Crossing => self.touches,
        }
    }
}

fn edge_fit(lens: &Lens, r: &[f64; 4], line: &[V3]) -> (Fit, bool) {
    let mut fit = Fit::empty();
    let pts: Vec<Option<(f64, f64)>> = line
        .iter()
        .map(|p| lens.project(*p).map(|(x, y, _)| (x, y)))
        .collect();
    let any = !pts.is_empty();
    for p in &pts {
        match p {
            // a point behind the eye is not in the picture
            None => fit.all_inside = false,
            Some(p) if !inside(r, *p) => fit.all_inside = false,
            Some(_) => fit.touches = true,
        }
    }
    for w in pts.windows(2) {
        if let (Some(a), Some(b)) = (w[0], w[1])
            && segment_touches(r, a, b)
        {
            fit.touches = true;
        }
    }
    (fit, any)
}

fn face_fit(lens: &Lens, r: &[f64; 4], positions: &[f64], indices: &[u32]) -> (Fit, bool) {
    let mut fit = Fit::empty();
    let mut any = false;
    for t in triangles(positions, indices) {
        any = true;
        let p = t.map(|v| lens.project(v).map(|(x, y, _)| (x, y)));
        match p {
            [Some(a), Some(b), Some(c)] => {
                if [a, b, c].iter().any(|q| !inside(r, *q)) {
                    fit.all_inside = false;
                }
                if !fit.touches && triangle_touches(r, [a, b, c]) {
                    fit.touches = true;
                }
            }
            _ => fit.all_inside = false,
        }
    }
    (fit, any)
}

/// What a rectangle of the picture selects (`rect` is two opposite corners in pixels, in any
/// order): with `Mode::Window` what lies wholly inside it, with `Mode::Crossing` also what its
/// sides cross. `Grain` says whether faces, edges or whole bodies are chosen (a body is inside when
/// all its faces and edges are, and touched when one of them is). Hidden faces and edges count as
/// well as those in front. The answer is in order of body and number: `None` for a whole body.
pub fn in_rect(
    meshes: &[Mesh],
    lens: &Lens,
    rect: [f64; 4],
    mode: Mode,
    grain: Grain,
) -> Vec<(u32, Option<Part>)> {
    let r = normalised(rect);
    let mut out = Vec::new();
    for m in meshes {
        match grain {
            Grain::Faces => {
                for (k, face) in m.faces.iter().enumerate() {
                    let Some((pos, idx)) = face else { continue };
                    let (fit, any) = face_fit(lens, &r, pos, idx);
                    if fit.chosen(mode, any) {
                        out.push((m.id, Some(Part::Face(k as u32))));
                    }
                }
            }
            Grain::Edges => {
                for (k, line) in m.edges.iter().enumerate() {
                    let (fit, any) = edge_fit(lens, &r, line);
                    if fit.chosen(mode, any) {
                        out.push((m.id, Some(Part::Edge(k as u32))));
                    }
                }
            }
            Grain::Bodies => {
                let mut fit = Fit::empty();
                let mut any = false;
                for (pos, idx) in m.faces.iter().flatten() {
                    let (f, a) = face_fit(lens, &r, pos, idx);
                    fit = fit.and(f);
                    any |= a;
                }
                for line in m.edges {
                    let (f, a) = edge_fit(lens, &r, line);
                    fit = fit.and(f);
                    any |= a;
                }
                if fit.chosen(mode, any) {
                    out.push((m.id, None));
                }
            }
        }
    }
    out
}

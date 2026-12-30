//! What the Sculpt tab draws over the 3D view: the stretch heat map, the overhangs, the brush
//! circle on the surface under the pointer, and the pick of a place on the skin. The numbers
//! (the colour of a ratio, the circle round a point, the ray against the skin) are plain
//! functions, so they can be tested without a window.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use sf_bridge::sculpt::{SculptPick, SculptView};
use sf_viewport::OrbitCamera;

pub type V3 = [f64; 3];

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

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l < 1e-300 {
        [0.0, 0.0, 1.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

fn wide(p: [f32; 3]) -> V3 {
    p.map(f64::from)
}

/// The colour of a stretch ratio: cold blue where it is 1 (not stretched), through green and
/// yellow to hot red at `top`. Ratios below 1 (squeezed) are as cold as 1.
pub fn heat_colour(ratio: f64, top: f64) -> [u8; 3] {
    let t = if top > 1.0 {
        ((ratio - 1.0) / (top - 1.0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let stops: [(f64, [f64; 3]); 4] = [
        (0.0, [40.0, 90.0, 230.0]),
        (0.33, [60.0, 200.0, 110.0]),
        (0.66, [240.0, 210.0, 60.0]),
        (1.0, [230.0, 50.0, 40.0]),
    ];
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = (t - t0) / (t1 - t0);
            return [0, 1, 2].map(|i| (c0[i] + (c1[i] - c0[i]) * f).round() as u8);
        }
    }
    [230, 50, 40]
}

/// `n` points on a circle of `radius` round `centre`, in the plane across `normal`.
pub fn circle_points(centre: V3, normal: V3, radius: f64, n: usize) -> Vec<V3> {
    let nn = unit(normal);
    let helper = if nn[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit(cross(nn, helper));
    let v = cross(nn, u);
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [0, 1, 2].map(|k| centre[k] + radius * (a.cos() * u[k] + a.sin() * v[k]))
        })
        .collect()
}

fn px(cam: &OrbitCamera, rect: Rect, p: V3) -> Option<Pos2> {
    let (x, y, _) = cam.project(p, f64::from(rect.width()), f64::from(rect.height()))?;
    Some(Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32))
}

/// The brush circle on the surface: a ring of the brush radius round the point, and a short
/// stalk along the normal.
pub fn paint_brush(ui: &egui::Ui, rect: Rect, cam: &OrbitCamera, hit: &SculptPick, radius: f64) {
    let painter = ui.painter_at(rect);
    let ring_colour = crate::theme::tokens_of(ui).view_selected;
    // the ring follows the surface a little: it is drawn in the plane of the hit
    let ring: Vec<Pos2> = circle_points(hit.point, hit.normal, radius, 64)
        .into_iter()
        .filter_map(|p| px(cam, rect, p))
        .collect();
    if ring.len() == 64 {
        painter.add(egui::Shape::closed_line(
            ring.clone(),
            Stroke::new(3.0, Color32::from_black_alpha(140)),
        ));
        painter.add(egui::Shape::closed_line(
            ring,
            Stroke::new(1.5, ring_colour),
        ));
    }
    if let (Some(a), Some(b)) = (
        px(cam, rect, hit.point),
        px(
            cam,
            rect,
            [0, 1, 2].map(|k| hit.point[k] + hit.normal[k] * radius * 0.5),
        ),
    ) {
        painter.line_segment([a, b], Stroke::new(1.5, ring_colour));
    }
}

/// The skin painted over the view, a colour at each point (the heat map or the overhangs).
/// Only triangles that face the eye are painted. `colour` gives a point's colour. Returns how
/// many triangles were painted.
pub fn paint_skin(
    ui: &egui::Ui,
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    colour: &dyn Fn(usize) -> Option<Color32>,
) -> usize {
    let (mesh, painted) = skin_mesh(rect, cam, skin, colour);
    if !mesh.is_empty() {
        ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    }
    painted
}

/// The mesh [`paint_skin`] paints, and how many triangles it holds.
pub fn skin_mesh(
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    colour: &dyn Fn(usize) -> Option<Color32>,
) -> (egui::Mesh, usize) {
    let eye = cam.camera(1.0, 2.0).eye;
    let mut mesh = egui::Mesh::default();
    let screen: Vec<Option<Pos2>> = skin
        .positions
        .iter()
        .map(|p| px(cam, rect, wide(*p)))
        .collect();
    let mut index = vec![u32::MAX; skin.positions.len()];
    let mut painted = 0;
    for t in skin.triangles.iter() {
        let ids = t.map(|i| i as usize);
        let (Some(a), Some(b), Some(c)) = (
            skin.positions.get(ids[0]),
            skin.positions.get(ids[1]),
            skin.positions.get(ids[2]),
        ) else {
            continue;
        };
        let (a, b, c) = (wide(*a), wide(*b), wide(*c));
        // facing the eye: the normal of the triangle against the way to the eye
        let n = cross(sub(b, a), sub(c, a));
        if dot(n, sub(eye, a)) <= 0.0 {
            continue;
        }
        let mut pts = [None; 3];
        for (j, &i) in ids.iter().enumerate() {
            if let (Some(pos), Some(col)) = (screen[i], colour(i)) {
                pts[j] = Some((i, pos, col));
            }
        }
        if pts.iter().any(Option::is_none) {
            continue;
        }
        painted += 1;
        for (i, pos, col) in pts.into_iter().flatten() {
            if index[i] == u32::MAX {
                index[i] = mesh.vertices.len() as u32;
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv: egui::epaint::WHITE_UV,
                    color: col,
                });
            }
            mesh.indices.push(index[i]);
        }
    }
    (mesh, painted)
}

/// The heat of one triangle: the lowest of its three corners' heats, or None when a corner has
/// no heat. A corner's heat is the largest stretch of any triangle that meets there, so a
/// triangle's own stretch can be no higher than any of its corners'; the lowest corner is the
/// closest bound. Painting each triangle in one colour of this keeps a hot side from bleeding
/// into the cold triangles that only touch it along an edge (the bands that followed the long
/// thin triangles of a long side when the corners' heats were blended across the triangle).
pub fn triangle_heat(heat: &[f32], ids: [usize; 3]) -> Option<f64> {
    let mut lowest = f64::INFINITY;
    for i in ids {
        lowest = lowest.min(f64::from(*heat.get(i)?));
    }
    Some(lowest)
}

/// As [`paint_skin`], but `colour` gives each triangle one colour from the numbers of its
/// corners (None leaves the triangle out). Returns how many triangles were painted.
pub fn paint_skin_flat(
    ui: &egui::Ui,
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    colour: &dyn Fn([usize; 3]) -> Option<Color32>,
) -> usize {
    let (mesh, painted) = skin_mesh_flat(rect, cam, skin, colour);
    if !mesh.is_empty() {
        ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    }
    painted
}

/// The mesh [`paint_skin_flat`] paints, and how many triangles it holds.
pub fn skin_mesh_flat(
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    colour: &dyn Fn([usize; 3]) -> Option<Color32>,
) -> (egui::Mesh, usize) {
    let eye = cam.camera(1.0, 2.0).eye;
    let screen: Vec<Option<Pos2>> = skin
        .positions
        .iter()
        .map(|p| px(cam, rect, wide(*p)))
        .collect();
    let mut mesh = egui::Mesh::default();
    let mut painted = 0;
    for t in skin.triangles.iter() {
        let ids = t.map(|i| i as usize);
        let (Some(a), Some(b), Some(c)) = (
            skin.positions.get(ids[0]),
            skin.positions.get(ids[1]),
            skin.positions.get(ids[2]),
        ) else {
            continue;
        };
        let (a, b, c) = (wide(*a), wide(*b), wide(*c));
        let n = cross(sub(b, a), sub(c, a));
        if dot(n, sub(eye, a)) <= 0.0 {
            continue;
        }
        let (Some(col), Some(p0), Some(p1), Some(p2)) =
            (colour(ids), screen[ids[0]], screen[ids[1]], screen[ids[2]])
        else {
            continue;
        };
        painted += 1;
        let base = mesh.vertices.len() as u32;
        for pos in [p0, p1, p2] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    (mesh, painted)
}

/// A heat map or mask painted over the view, kept for the next frame: what it was painted for
/// (the kind, the skin's revision and name, the layer or the top of the colour scale, the
/// camera and the view's rectangle) and the mesh.
pub struct KeptOverlay {
    kind: &'static str,
    revision: u64,
    name: String,
    detail: String,
    cam: OrbitCamera,
    rect: Rect,
    mesh: std::sync::Arc<egui::Mesh>,
    painted: usize,
}

/// Paint an overlay over the view: the one kept from the last frame when it was painted for the
/// same, else `make` (and keep that). Returns how many triangles it holds.
#[allow(clippy::too_many_arguments)]
fn paint_kept(
    kept: &mut Vec<KeptOverlay>,
    ui: &egui::Ui,
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    kind: &'static str,
    detail: String,
    make: impl FnOnce() -> (egui::Mesh, usize),
) -> usize {
    let same = |k: &KeptOverlay| {
        k.kind == kind
            && k.revision == skin.revision
            && k.name == skin.name
            && k.detail == detail
            && k.cam == *cam
            && k.rect == rect
    };
    let at = match kept.iter().position(same) {
        Some(at) => at,
        None => {
            let (mesh, painted) = make();
            kept.retain(|k| k.kind != kind);
            kept.push(KeptOverlay {
                kind,
                revision: skin.revision,
                name: skin.name.clone(),
                detail,
                cam: *cam,
                rect,
                mesh: std::sync::Arc::new(mesh),
                painted,
            });
            kept.len() - 1
        }
    };
    let k = &kept[at];
    if !k.mesh.is_empty() {
        ui.painter_at(rect)
            .add(egui::Shape::Mesh(std::sync::Arc::clone(&k.mesh)));
    }
    k.painted
}

/// The legend of the heat map: a bar from cold to hot with the ratios at its ends.
pub fn paint_legend(ui: &egui::Ui, rect: Rect, top: f64, hottest: f64, limit: f64) {
    let painter = ui.painter_at(rect);
    let w = 150.0;
    let bar = Rect::from_min_size(
        Pos2::new(rect.min.x + 12.0, rect.max.y - 54.0),
        egui::vec2(w, 12.0),
    );
    // (a second line under the bar: the two figures below it do not fit side by side)
    let mut plate = bar
        .expand2(egui::vec2(8.0, 22.0))
        .translate(egui::vec2(0.0, -8.0));
    plate.max.y += 15.0;
    painter.rect_filled(plate, 4.0, Color32::from_black_alpha(150));
    let steps = 30;
    for i in 0..steps {
        let t = f64::from(i) / f64::from(steps - 1);
        let c = heat_colour(1.0 + t * (top - 1.0), top);
        let x0 = bar.min.x + w * i as f32 / steps as f32;
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(x0, bar.min.y),
                Pos2::new(x0 + w / steps as f32 + 0.5, bar.max.y),
            ),
            0.0,
            Color32::from_rgb(c[0], c[1], c[2]),
        );
    }
    let font = egui::FontId::proportional(11.0);
    let white = Color32::WHITE;
    painter.text(
        Pos2::new(bar.min.x, bar.min.y - 3.0),
        egui::Align2::LEFT_BOTTOM,
        "Stretch: 1.0 (none)",
        font.clone(),
        white,
    );
    painter.text(
        Pos2::new(bar.max.x, bar.max.y + 3.0),
        egui::Align2::RIGHT_TOP,
        format!("{top:.1}x or more"),
        font.clone(),
        white,
    );
    painter.text(
        Pos2::new(bar.min.x, bar.max.y + 18.0),
        egui::Align2::LEFT_TOP,
        format!("most {hottest:.2}x, limit {limit:.2}"),
        font,
        white,
    );
}

/// Lays the touches of a brush along the path of the pointer, a fixed distance apart however
/// fast the pointer moves.
#[derive(Debug, Clone, Default)]
pub struct Sampler {
    last: Option<V3>,
    /// How far the pointer is past the last touch.
    carry: f64,
}

impl Sampler {
    /// The first touch is where the pointer went down.
    pub fn start(&mut self, p: V3) -> Vec<V3> {
        self.last = Some(p);
        self.carry = 0.0;
        vec![p]
    }

    /// The touches between the last place and `p`, `spacing` millimetres apart.
    pub fn push(&mut self, p: V3, spacing: f64) -> Vec<V3> {
        let Some(l) = self.last else {
            return self.start(p);
        };
        let d = (0..3).map(|k| (p[k] - l[k]).powi(2)).sum::<f64>().sqrt();
        let mut out = Vec::new();
        if d > 0.0 && spacing > 0.0 {
            let mut along = spacing - self.carry;
            while along <= d + 1e-9 {
                let f = along / d;
                out.push([0, 1, 2].map(|k| l[k] + (p[k] - l[k]) * f));
                along += spacing;
            }
            self.carry = if out.is_empty() {
                self.carry + d
            } else {
                d - (along - spacing)
            };
        }
        self.last = Some(p);
        out
    }

    pub fn stop(&mut self) {
        self.last = None;
        self.carry = 0.0;
    }

    pub fn active(&self) -> bool {
        self.last.is_some()
    }
}

/// The number the body of a sculpt that hangs on no body of the part has, counted from here.
pub const SKIN_ID: u32 = 90_500;

/// The angle (degrees) above which two triangles that meet at a point are drawn with a hard
/// edge between them: a box edge stays sharp, a smooth bump stays smooth.
pub const CREASE_DEGREES: f64 = 40.0;

/// A triangle mesh ready to draw with a crease angle: every corner of every triangle is its own
/// vertex, and its normal is the area-weighted average of the normals of the triangles that
/// meet at that point and lean less than `crease_degrees` away from this triangle. Returns
/// positions, normals and indices (three numbers per vertex in the first two).
pub fn creased(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    crease_degrees: f64,
) -> (Vec<f64>, Vec<f64>, Vec<u32>) {
    let normals = corner_normals(positions, triangles, crease_degrees);
    let mut out_p = Vec::with_capacity(triangles.len() * 9);
    let mut out_n = Vec::with_capacity(triangles.len() * 9);
    for (c, n) in normals.iter().enumerate() {
        let i = triangles[c / 3][c % 3];
        out_p.extend(positions[i as usize].map(f64::from));
        out_n.extend(*n);
    }
    let out_i = (0..normals.len() as u32).collect();
    (out_p, out_n, out_i)
}

/// As [`creased`], with the corners that have the same point and the same normal (to the bit)
/// made one vertex: inside a smooth area every corner at a point gets the same normal, so a
/// point is one vertex there and only a crease splits it. Every triangle is drawn with the
/// same position and normal at each corner as `creased` gives it, with about a sixth of the
/// vertices.
pub fn creased_indexed(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    crease_degrees: f64,
) -> (Vec<f64>, Vec<f64>, Vec<u32>) {
    let normals = corner_normals(positions, triangles, crease_degrees);
    index_corners(positions, triangles, &normals)
}

/// The vertices of [`creased_indexed`] from the normal of every corner.
fn index_corners(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    normals: &[V3],
) -> (Vec<f64>, Vec<f64>, Vec<u32>) {
    const NONE: u32 = u32::MAX;
    // the vertices made for each point: the last one, and from each the one made before it
    let mut last = vec![NONE; positions.len()];
    let mut before: Vec<u32> = Vec::new();
    let mut made: Vec<(u32, [u64; 3])> = Vec::new();
    let mut out_p = Vec::new();
    let mut out_n = Vec::new();
    let mut out_i = Vec::with_capacity(normals.len());
    for (c, n) in normals.iter().enumerate() {
        let i = triangles[c / 3][c % 3];
        let bits = n.map(f64::to_bits);
        let mut v = last[i as usize];
        while v != NONE && made[v as usize].1 != bits {
            v = before[v as usize];
        }
        if v == NONE {
            v = made.len() as u32;
            made.push((i, bits));
            before.push(last[i as usize]);
            last[i as usize] = v;
            out_p.extend(positions[i as usize].map(f64::from));
            out_n.extend(*n);
        }
        out_i.push(v);
    }
    (out_p, out_n, out_i)
}

/// What the crease pass works with: the face normal of each triangle (not unit, its length is
/// twice the area) and its unit, and the triangles at each point in two flat lists (the
/// triangles of point `i` are `at[start[i]..start[i + 1]]`, in the order of the triangles, a
/// triangle once for each of its corners there).
struct CreaseParts {
    face: Vec<V3>,
    units: Vec<V3>,
    start: Vec<u32>,
    at: Vec<u32>,
}

impl CreaseParts {
    fn new(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> CreaseParts {
        let face: Vec<V3> = triangles.iter().map(|t| face_of(positions, *t)).collect();
        let units: Vec<V3> = face.iter().map(|f| unit(*f)).collect();
        let mut start = vec![0u32; positions.len() + 1];
        for t in triangles {
            for &i in t {
                start[i as usize + 1] += 1;
            }
        }
        for i in 0..positions.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut at = vec![0u32; triangles.len() * 3];
        for (k, t) in triangles.iter().enumerate() {
            for &i in t {
                at[fill[i as usize] as usize] = k as u32;
                fill[i as usize] += 1;
            }
        }
        CreaseParts {
            face,
            units,
            start,
            at,
        }
    }

    fn at(&self, i: usize) -> &[u32] {
        &self.at[self.start[i] as usize..self.start[i + 1] as usize]
    }

    /// The normal of the corner of triangle `k` at point `i` (see [`creased`]).
    fn corner(&self, k: usize, i: usize, limit: f64) -> V3 {
        let own = self.units[k];
        let mut sum = [0.0; 3];
        for &j in self.at(i) {
            // a triangle with no area has no direction to share
            if dot(self.units[j as usize], own) >= limit {
                for c in 0..3 {
                    sum[c] += self.face[j as usize][c];
                }
            }
        }
        unit(sum)
    }
}

fn face_of(positions: &[[f32; 3]], t: [u32; 3]) -> V3 {
    let [a, b, c] = t.map(|i| wide(positions[i as usize]));
    cross(sub(b, a), sub(c, a))
}

/// The normal of every corner of every triangle (corner `3 k + m` is corner `m` of triangle
/// `k`), as [`creased`] describes it.
fn corner_normals(positions: &[[f32; 3]], triangles: &[[u32; 3]], crease_degrees: f64) -> Vec<V3> {
    let parts = CreaseParts::new(positions, triangles);
    let limit = crease_degrees.to_radians().cos();
    let mut out = Vec::with_capacity(triangles.len() * 3);
    for (k, t) in triangles.iter().enumerate() {
        for &i in t {
            out.push(parts.corner(k, i as usize, limit));
        }
    }
    out
}

/// The crease pass of one skin ([`creased_indexed`]) kept for the next view of the same skin:
/// after a brush stroke only the triangles around the points that moved, and the corners at
/// their corners, are worked out again. When the corners at a point still split into the same
/// vertices (inside a smooth area: one vertex a point), the vertices keep their numbers and
/// only their positions and normals change; otherwise the pass is made in full. Either way the
/// result is what `creased_indexed` gives, to the bit.
pub struct KeptCrease {
    positions: Vec<[f32; 3]>,
    triangles: std::sync::Arc<Vec<[u32; 3]>>,
    crease_degrees: f64,
    parts: CreaseParts,
    normals: Vec<V3>,
    /// Positions, normals (three numbers a vertex) and the vertex of each corner.
    pub out: (Vec<f64>, Vec<f64>, Vec<u32>),
}

impl KeptCrease {
    pub fn new(
        positions: &[[f32; 3]],
        triangles: &std::sync::Arc<Vec<[u32; 3]>>,
        crease_degrees: f64,
    ) -> KeptCrease {
        let parts = CreaseParts::new(positions, triangles);
        let limit = crease_degrees.to_radians().cos();
        let mut normals = Vec::with_capacity(triangles.len() * 3);
        for (k, t) in triangles.iter().enumerate() {
            for &i in t {
                normals.push(parts.corner(k, i as usize, limit));
            }
        }
        let out = index_corners(positions, triangles, &normals);
        KeptCrease {
            positions: positions.to_vec(),
            triangles: std::sync::Arc::clone(triangles),
            crease_degrees,
            parts,
            normals,
            out,
        }
    }

    /// Take the skin at new positions over the same triangles. False when it is not the same
    /// skin (other triangles or another number of points) or another angle: then make a new one.
    pub fn follow(
        &mut self,
        positions: &[[f32; 3]],
        triangles: &std::sync::Arc<Vec<[u32; 3]>>,
        crease_degrees: f64,
    ) -> bool {
        if positions.len() != self.positions.len()
            || crease_degrees.to_bits() != self.crease_degrees.to_bits()
            || !(std::sync::Arc::ptr_eq(triangles, &self.triangles)
                || **triangles == *self.triangles)
        {
            return false;
        }
        let bits = |p: [f32; 3]| p.map(f32::to_bits);
        let moved: Vec<usize> = (0..positions.len())
            .filter(|&i| bits(positions[i]) != bits(self.positions[i]))
            .collect();
        if moved.is_empty() {
            return true;
        }
        if moved.len() > positions.len() / 4 {
            *self = KeptCrease::new(positions, triangles, crease_degrees);
            return true;
        }
        let tris = &self.triangles;
        // the triangles that moved, and the points at their corners
        let mut dirty: Vec<u32> = moved
            .iter()
            .flat_map(|&i| self.parts.at(i).iter().copied())
            .collect();
        dirty.sort_unstable();
        dirty.dedup();
        for &k in &dirty {
            let f = face_of(positions, tris[k as usize]);
            self.parts.face[k as usize] = f;
            self.parts.units[k as usize] = unit(f);
        }
        let mut points: Vec<u32> = dirty.iter().flat_map(|&k| tris[k as usize]).collect();
        points.sort_unstable();
        points.dedup();
        // the corners at those points, worked out again; the vertices they make must split the
        // same way as before
        let limit = crease_degrees.to_radians().cos();
        let mut same = true;
        let mut corners: Vec<(usize, V3)> = Vec::new();
        for &p in &points {
            let p = p as usize;
            let start = corners.len();
            let mut last = u32::MAX;
            for &k in self.parts.at(p) {
                if k == last {
                    continue;
                }
                last = k;
                for (m, &corner) in tris[k as usize].iter().enumerate() {
                    if corner as usize == p {
                        let c = 3 * k as usize + m;
                        corners.push((c, self.parts.corner(k as usize, p, limit)));
                    }
                }
            }
            // two corners share a vertex now exactly when they did
            let here = &corners[start..];
            for (x, &(c1, n1)) in here.iter().enumerate() {
                for &(c2, n2) in &here[x + 1..] {
                    let was = self.out.2[c1] == self.out.2[c2];
                    let is = n1.map(f64::to_bits) == n2.map(f64::to_bits);
                    if was != is {
                        same = false;
                    }
                }
            }
            if !same {
                break;
            }
        }
        self.positions.copy_from_slice(positions);
        if !same {
            *self = KeptCrease::new(positions, triangles, crease_degrees);
            return true;
        }
        for &(c, n) in &corners {
            self.normals[c] = n;
            let v = self.out.2[c] as usize;
            let p = tris[c / 3][c % 3] as usize;
            self.out.0[3 * v..3 * v + 3].copy_from_slice(&positions[p].map(f64::from));
            self.out.1[3 * v..3 * v + 3].copy_from_slice(&n);
        }
        true
    }
}

/// The crease passes of the skins of one document, kept from one scene to the next (see
/// [`KeptCrease`]), by the name of the sculpt.
#[derive(Default)]
pub struct SkinCache {
    kept: Vec<(String, KeptCrease)>,
    /// The bodies made for the skins at the last scene (number, sculpt), and the meshes of
    /// those bodies given back when the scene was replaced: the next skin body is written into
    /// them instead of new lists (a skin of 500k triangles is lists of 18 MB).
    made: Vec<(u32, String)>,
    spare: Vec<(String, sf_kernel::mesh::FaceMesh)>,
}

impl SkinCache {
    /// Take back the meshes of the skin bodies of a scene that is being replaced.
    pub fn recycle(&mut self, bodies: &mut [sf_viewport::Body]) {
        self.spare.clear();
        for (id, name) in std::mem::take(&mut self.made) {
            if let Some(b) = bodies.iter_mut().find(|b| b.id == id)
                && b.faces.len() == 1
                && let Some(Some(mesh)) = b.faces.pop()
            {
                self.spare.push((name, mesh));
            }
        }
    }

    /// The mesh of the body of skin `v`: its crease pass, in a mesh given back if there is one
    /// of the size.
    fn mesh(&mut self, v: &SculptView) -> sf_kernel::mesh::FaceMesh {
        let spare = self
            .spare
            .iter()
            .position(|(n, _)| n == &v.name)
            .map(|at| self.spare.swap_remove(at).1);
        let out = &self.creased(v).out;
        match spare {
            Some(mut m)
                if m.positions.len() == out.0.len()
                    && m.normals.len() == out.1.len()
                    && m.indices.len() == out.2.len() =>
            {
                m.deflection = 0.0;
                m.positions.copy_from_slice(&out.0);
                m.normals.copy_from_slice(&out.1);
                m.indices.copy_from_slice(&out.2);
                m
            }
            _ => sf_kernel::mesh::FaceMesh {
                deflection: 0.0,
                positions: out.0.clone(),
                normals: out.1.clone(),
                indices: out.2.clone(),
            },
        }
    }

    /// The crease pass of the skin of view `v` (made in full, or followed from the last one).
    fn creased(&mut self, v: &SculptView) -> &KeptCrease {
        let at = match self.kept.iter().position(|(n, _)| n == &v.name) {
            Some(at) => {
                let k = &mut self.kept[at].1;
                if !k.follow(&v.positions, &v.triangles, CREASE_DEGREES) {
                    *k = KeptCrease::new(&v.positions, &v.triangles, CREASE_DEGREES);
                }
                at
            }
            None => {
                self.kept.push((
                    v.name.clone(),
                    KeptCrease::new(&v.positions, &v.triangles, CREASE_DEGREES),
                ));
                self.kept.len() - 1
            }
        };
        let k = &self.kept[at].1;
        // a pass followed through the strokes is the pass made in full (checked on small skins)
        #[cfg(debug_assertions)]
        if v.positions.len() <= 50_000 {
            let full = creased_indexed(&v.positions, &v.triangles, CREASE_DEGREES);
            let bits = |x: &[f64]| x.iter().map(|c| c.to_bits()).collect::<Vec<_>>();
            assert!(
                bits(&k.out.0) == bits(&full.0)
                    && bits(&k.out.1) == bits(&full.1)
                    && k.out.2 == full.2,
                "the kept crease pass of `{}` is not the pass made in full",
                v.name
            );
        }
        k
    }

    /// Forget the skins of sculpts that are gone.
    fn keep_only(&mut self, sculpts: &[SculptView]) {
        self.kept
            .retain(|(n, _)| sculpts.iter().any(|v| &v.name == n));
    }
}

/// The skin of a sculpt as a body the view can draw.
fn skin_body(
    id: u32,
    name: &str,
    colour: [u8; 3],
    v: &SculptView,
    cache: &mut SkinCache,
) -> sf_viewport::Body {
    let mesh = cache.mesh(v);
    cache.made.push((id, v.name.clone()));
    sf_viewport::Body {
        id,
        name: name.to_owned(),
        colour,
        revision: v.revision,
        faces: vec![Some(mesh)],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// The revision of a body that a skin covers and that is drawn empty (high bits, so it does not
/// meet the revisions of real meshes, which are hashes).
const HIDDEN_REVISION: u64 = 0xC0DE_0000_0000_0000;

/// The numbers of the bodies that are drawn as the skin of a sculpt (after `show_skins`): the
/// body a skin took the place of, or the skin's own body.
pub fn skin_ids(bodies: &[sf_viewport::Body], sculpts: &[SculptView]) -> Vec<u32> {
    sculpts
        .iter()
        .enumerate()
        .filter(|(_, v)| v.error.is_none() && !v.positions.is_empty())
        .filter_map(|(k, v)| {
            let own = SKIN_ID + k as u32;
            v.body
                .as_ref()
                .and_then(|n| bodies.iter().find(|b| &b.name == n))
                .or_else(|| (v.frame == "body" && bodies.len() == 1).then(|| &bodies[0]))
                .map(|b| b.id)
                .or_else(|| bodies.iter().any(|b| b.id == own).then_some(own))
        })
        .collect()
}

/// Put the sculpts into the bodies of a scene: the skin takes the place of the body it hangs
/// on (the same number, name and colour, so the tree and the selection keep working), and the
/// skin of a box, cylinder or sphere frame is a body of its own.
///
/// A skin that is a body of its own is drawn in the look of the part (`given`), as a solid body
/// is, and otherwise in the colour a body at its place in the list would have: the first is the
/// gold the Render window uses too.
pub fn show_skins(
    bodies: &mut Vec<sf_viewport::Body>,
    sculpts: &[SculptView],
    given: Option<[u8; 3]>,
) {
    show_skins_kept(bodies, sculpts, given, &mut SkinCache::default());
}

/// As [`show_skins`], with the crease passes of the skins kept in `cache` from the last scene,
/// so that a scene after a brush stroke works out only what the stroke moved.
pub fn show_skins_kept(
    bodies: &mut Vec<sf_viewport::Body>,
    sculpts: &[SculptView],
    given: Option<[u8; 3]>,
    cache: &mut SkinCache,
) {
    cache.keep_only(sculpts);
    cache.made.clear();
    for (k, v) in sculpts.iter().enumerate() {
        if v.error.is_some() || v.positions.is_empty() {
            continue;
        }
        let target = v
            .body
            .as_ref()
            .and_then(|n| bodies.iter().position(|b| &b.name == n))
            .or_else(|| (v.frame == "body" && bodies.len() == 1).then_some(0));
        match target {
            Some(i) => {
                let old = &bodies[i];
                let skin = skin_body(old.id, &old.name, old.colour, v, cache);
                bodies[i] = sf_viewport::Body {
                    surface: old.surface.clone(),
                    ..skin
                };
                // the other bodies under the same skin (a wing that pokes into the body): the
                // skin is their union, so their own faces and edges would show inside it and
                // through it. They keep their number and name for the tree and the selection.
                for (j, b) in bodies.iter_mut().enumerate() {
                    if j != i && v.covers.contains(&b.name) {
                        b.faces.clear();
                        b.edges.clear();
                        b.face_surfaces.clear();
                        // the same empty mesh is the same revision: upload once
                        b.revision = HIDDEN_REVISION | u64::from(b.id);
                    }
                }
            }
            None => {
                let colour =
                    given.unwrap_or(sf_bridge::PALETTE[bodies.len() % sf_bridge::PALETTE.len()]);
                bodies.push(skin_body(
                    SKIN_ID + k as u32,
                    &format!("Sculpt {}", v.name),
                    colour,
                    v,
                    cache,
                ));
            }
        }
    }
}

// ------------------------------------------------------------------ the brush in the view

use eframe::egui::Rect as R2;
use serde_json::{Value, json};

use crate::sculptui::{Brush, Where};
use crate::shell::Shell;

/// How far apart (millimetres) the touches of a drag are laid on the skin. Draw and Inflate lay
/// them a tenth of the radius apart, so the skin follows the pointer smoothly (BUG-58: a third
/// of the radius changed the picture only every 13 mm with a brush of 44 mm); while the session
/// is `behind` (a stroke command waits for its turn) they go back to a third, since finer touches
/// would only pile up and the picture would come later. The other brushes keep a third.
pub fn spacing(brush: Brush, radius: f64, behind: bool) -> f64 {
    let share = if matches!(brush, Brush::Draw | Brush::Inflate) && !behind {
        0.1
    } else {
        0.3
    };
    (radius * share).max(0.2)
}

/// The share of the depth a touch of a drag after the first gives with Draw and Inflate when the
/// touches are laid `spacing` apart: touches laid closer give less each, so a drag builds up as
/// much per millimetre as touches a third of the radius apart with the whole depth. The first
/// touch of a drag (a click) gives the whole depth.
pub fn drag_depth_share(brush: Brush, radius: f64, spacing: f64) -> f64 {
    if matches!(brush, Brush::Draw | Brush::Inflate) {
        spacing / (radius * 0.3).max(0.2)
    } else {
        1.0
    }
}

/// Where the pointer at `(px, py)` (pixels from the top left of a view of `width` x `height`)
/// is in the plane of the view through `anchor`: the plane square to the line of sight that
/// holds `anchor`. A grab moves what it holds by the way this point goes, so the clay follows
/// the pointer 1:1 on the screen (BUG-58/54). `None` when the ray runs along the plane.
pub fn view_plane_point(
    cam: &OrbitCamera,
    width: f64,
    height: f64,
    px: f64,
    py: f64,
    anchor: V3,
) -> Option<V3> {
    let (o, d) = cam.ray(px, py, width, height);
    let (_, _, forward) = cam.camera(1.0, 2.0).basis();
    let across = dot(d, forward);
    if across.abs() < 1e-12 {
        return None;
    }
    let t = dot(sub(anchor, o), forward) / across;
    Some([0, 1, 2].map(|k| o[k] + d[k] * t))
}

/// The `sculpt.stroke` command for one step of a grab: the area round `centre` (a place on the
/// frame, in its parameters: the anchor the drag began on, so a lump pulled out earlier is held
/// by its own anchors) moves by `drag` (millimetres, in the plane of the view). All the steps of
/// one drag hold the same centre, so they add up to the whole way the pointer went.
pub fn grab_touch(
    layer: &str,
    centre: V3,
    drag: V3,
    set: &crate::sculptui::BrushSettings,
) -> (&'static str, Value) {
    let mut a = json!({
        "layer": layer, "radius": set.radius, "centre": centre, "drag": drag,
        "brush": {
            "kind": Brush::Grab.word(), "falloff": set.falloff.word(), "strength": set.strength,
            "collide": set.collide,
        },
    });
    symmetry_into(&mut a, set);
    ("sculpt.stroke", a)
}

/// The symmetry of the brush settings put into the arguments of a stroke.
fn symmetry_into(a: &mut Value, set: &crate::sculptui::BrushSettings) {
    if set.mirror.iter().any(|m| *m) || set.radial > 1 {
        let axes: Vec<&str> = ["x", "y", "z"]
            .iter()
            .zip(set.mirror)
            .filter(|(_, on)| *on)
            .map(|(n, _)| *n)
            .collect();
        let mut sym = json!({"mirror": axes});
        if set.radial > 1 {
            sym["radial"] = json!(set.radial);
        }
        a["symmetry"] = sym;
    }
}

/// Two queued steps of the same grab (the same layer, centre, radius, brush and symmetry) are
/// one step by the sum of their drags: a grab step moves the anchors by its drag times a weight
/// that depends on the centre alone, so the sum moves them the same. `true`: `new` was added to
/// `back`.
pub fn join_grab(back: &mut Value, new: &Value) -> bool {
    let grab = |v: &Value| v["brush"]["kind"] == json!("grab") && v["centre"].is_array();
    if !grab(back) || !grab(new) {
        return false;
    }
    for k in ["layer", "centre", "radius", "brush", "symmetry"] {
        if back.get(k) != new.get(k) {
            return false;
        }
    }
    let (Some(a), Some(b)) = (back["drag"].as_array(), new["drag"].as_array()) else {
        return false;
    };
    if a.len() != 3 || b.len() != 3 {
        return false;
    }
    let sum: Vec<f64> = (0..3)
        .map(|k| a[k].as_f64().unwrap_or(0.0) + b[k].as_f64().unwrap_or(0.0))
        .collect();
    back["drag"] = json!(sum);
    true
}

/// The `sculpt.stroke` (or `sculpt.mask_set`) command for one touch of a brush at `at`, the
/// place on the skin. A grab is not made of touches (see [`grab_touch`]): `None` for it.
pub fn touch(
    brush: Brush,
    layer: &str,
    at: V3,
    _from: Option<V3>,
    _normal: V3,
    set: &crate::sculptui::BrushSettings,
) -> Option<(&'static str, Value)> {
    if brush == Brush::Mask {
        return Some((
            "sculpt.mask_set",
            json!({
                "layer": layer, "action": "set", "point": at, "radius": set.radius,
                "value": if set.cut_in { 1.0 } else { 0.0 }, "falloff": "constant",
            }),
        ));
    }
    let mut a = json!({
        "layer": layer, "radius": set.radius,
        "brush": {
            "kind": brush.word(), "falloff": set.falloff.word(), "strength": set.strength,
            "collide": set.collide,
        },
    });
    match brush {
        Brush::Draw | Brush::Inflate => {
            a["at_point"] = json!(at);
            a["depth"] = json!(if set.cut_in { -set.depth } else { set.depth });
        }
        Brush::Grab => return None,
        _ => {
            a["at_point"] = json!(at);
        }
    }
    symmetry_into(&mut a, set);
    Some(("sculpt.stroke", a))
}

impl Shell {
    /// The left button is a brush now, not the camera.
    pub fn sculpt_active(&self, i: usize) -> bool {
        self.sculpt.brush.is_some()
            && i == self.active
            && self.docs.get(i).is_some_and(|d| !d.sculpts.is_empty())
    }

    /// The brush bar is over the view of document `i`: its Sculpt tab is in front and it has a
    /// sculpt (with a brush in the hand or not).
    pub fn sculpt_bar_shown(&self, i: usize) -> bool {
        i == self.active
            && self.on_sculpt_tab()
            && self.docs.get(i).is_some_and(|d| !d.sculpts.is_empty())
    }

    /// The automatic framing of the camera waits while a brush of the Sculpt tab is in the
    /// hand: a stroke that makes the skin grow out of the box the camera was framed round must
    /// not move the view under the brush. The camera moves only when the person moves it.
    pub fn sculpt_holds_camera(&self, i: usize) -> bool {
        self.sculpt_active(i) && self.on_sculpt_tab()
    }

    fn sculpt_pick(
        &self,
        i: usize,
        rect: R2,
        p: egui::Pos2,
    ) -> Option<sf_bridge::sculpt::SculptPick> {
        let doc = &self.docs[i];
        let (o, d) = doc.camera.ray(
            f64::from(p.x - rect.min.x),
            f64::from(p.y - rect.min.y),
            f64::from(rect.width()),
            f64::from(rect.height()),
        );
        let mut hit = sf_bridge::sculpt::pick(&doc.sculpts, o, d)?;
        // the sculpt worked on is the one a stroke goes to
        if let Some(cur) = &self.sculpt.current
            && hit.sculpt != *cur
        {
            hit = doc
                .sculpts
                .iter()
                .find(|s| &s.name == cur)
                .and_then(|s| s.pick(o, d))?;
        }
        Some(hit)
    }

    /// A left click in the Sculpt tab with no brush in the hand, on the skin of a sculpt: it does
    /// not select a face of the frame under the skin (that side is hidden and nothing in the tab
    /// uses it); the status line says how to sculpt instead. `true`: the click was taken.
    pub fn sculpt_click_without_brush(&mut self, i: usize, rect: R2, p: egui::Pos2) -> bool {
        if self.sculpt.brush.is_some()
            || i != self.active
            || !self.on_sculpt_tab()
            || self.docs.get(i).is_none_or(|d| d.sculpts.is_empty())
            || !rect.contains(p)
            || self.sculpt_pick(i, rect, p).is_none()
        {
            return false;
        }
        self.status = crate::sculptui::BRUSH_HINT.into();
        true
    }

    /// The pointer over the 3D view with a brush: the circle on the skin, and a drag that lays
    /// touches (all of one drag are one step for Undo).
    #[allow(clippy::too_many_arguments)]
    pub fn sculpt_pointer(
        &mut self,
        ui: &egui::Ui,
        i: usize,
        rect: R2,
        pointer: Option<egui::Pos2>,
        pressed: bool,
        down: bool,
        over_view: bool,
        nav_busy: bool,
    ) {
        if !self.sculpt_active(i) {
            self.sculpt.hover = None;
            if self.sculpt.stroking {
                self.sculpt_end_drag();
            }
            return;
        }
        let Some(brush) = self.sculpt.brush else {
            return;
        };
        let shift = ui.input(|inp| inp.modifiers.shift);
        let hit = pointer
            .filter(|p| over_view && rect.contains(*p))
            .and_then(|p| self.sculpt_pick(i, rect, p));
        self.sculpt.hover = hit.clone();
        if pressed && over_view && !nav_busy && !shift && !self.sculpt.stroking {
            match (&hit, self.sculpt.layer.clone()) {
                (Some(h), Some(layer)) => {
                    self.sculpt.stroking = true;
                    self.sculpt.drags += 1;
                    self.sculpt_send(
                        "session.begin_group",
                        json!({"label": format!("{} stroke", brush.label())}),
                        Where::Brush,
                    );
                    self.sculpt.last_dab = None;
                    if brush == Brush::Grab {
                        // a grab holds the anchor under the pointer and moves the area round it
                        // the way the pointer goes in the plane of the view through that place
                        let p = pointer.unwrap_or(rect.center());
                        let cam = self.docs[i].camera;
                        let (w, hh) = (f64::from(rect.width()), f64::from(rect.height()));
                        let (x, y) = (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
                        self.sculpt.grab = view_plane_point(&cam, w, hh, x, y, h.point)
                            .map(|q| (h.param, h.point, q));
                    } else {
                        let first = self.sculpt.sampler.start(h.point);
                        for p in first {
                            self.sculpt_touch(brush, &layer, p, h.normal, 1.0);
                        }
                    }
                }
                (None, _) => self.status = format!("{}: that is not on the sculpt", brush.label()),
                (_, None) => {
                    self.status = format!("{}: add a layer first (Layers)", brush.label());
                }
            }
        } else if self.sculpt.stroking {
            if down {
                if brush == Brush::Grab {
                    // the pointer need not be over the skin (nor the view) while it pulls
                    if let (Some(p), Some(layer), Some((centre, anchor, last))) =
                        (pointer, self.sculpt.layer.clone(), self.sculpt.grab)
                    {
                        let cam = self.docs[i].camera;
                        let (w, hh) = (f64::from(rect.width()), f64::from(rect.height()));
                        let (x, y) = (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
                        if let Some(q) = view_plane_point(&cam, w, hh, x, y, anchor) {
                            let drag = sub(q, last);
                            if dot(drag, drag) > 1e-12 {
                                self.sculpt.grab = Some((centre, anchor, q));
                                let (_, args) =
                                    grab_touch(&layer, centre, drag, &self.sculpt.settings());
                                self.sculpt.dabs += 1;
                                self.sculpt_stroke(args);
                            }
                        }
                    }
                } else if let (Some(h), Some(layer)) = (hit, self.sculpt.layer.clone()) {
                    let radius = f64::from(self.sculpt.radius);
                    let apart = spacing(brush, radius, self.sculpt.pending() > 0);
                    let share = drag_depth_share(brush, radius, apart);
                    for p in self.sculpt.sampler.push(h.point, apart) {
                        self.sculpt_touch(brush, &layer, p, h.normal, share);
                    }
                }
            } else {
                self.sculpt_end_drag();
            }
        }
    }

    /// One touch at `at`; a touch after the first of a drag gives `share` of the depth.
    fn sculpt_touch(&mut self, brush: Brush, layer: &str, at: V3, normal: V3, share: f64) {
        let from = self.sculpt.last_dab;
        self.sculpt.last_dab = Some(at);
        let mut set = self.sculpt.settings();
        if from.is_some() {
            // the touches after the first of a drag lie closer and give less each
            set.depth *= share;
        }
        if let Some((name, args)) = touch(brush, layer, at, from, normal, &set) {
            if name == "sculpt.stroke" {
                // touches that wait for the session are joined into one `sculpt.strokes`
                self.sculpt.dabs += 1;
                self.sculpt_stroke(args);
                return;
            }
            // a mask touch cannot be joined: a fast drag lets some go when many wait
            if self.sculpt.pending() > 8 {
                return;
            }
            self.sculpt.dabs += 1;
            self.sculpt_send(name, args, Where::Brush);
        }
    }

    /// The button went up (or the pointer left): the group of touches is closed.
    pub fn sculpt_end_drag(&mut self) {
        if self.sculpt.stroking {
            self.sculpt.stroking = false;
            self.sculpt.sampler.stop();
            self.sculpt.grab = None;
            self.sculpt_send("session.end_group", json!({}), Where::Brush);
        }
    }

    /// What is painted over the view: the heat map with its legend, the overhangs, the brush.
    pub fn sculpt_overlay(&mut self, ui: &mut egui::Ui, rect: R2, i: usize) {
        if i != self.active {
            return;
        }
        let cam = self.docs[i].camera;
        self.sculpt.painted_heat = 0;
        self.sculpt.painted_overhang = 0;
        let on_tab = self.on_sculpt_tab();
        // the view is looked at where it is (a copy of it every frame was a copy of the whole
        // mesh); only the counts of what was painted are written, into the sculpt state
        let name = &self.sculpt.current;
        let Some(view) = self.docs[i]
            .sculpts
            .iter()
            .find(|s| Some(&s.name) == name.as_ref())
        else {
            return;
        };
        if self.sculpt.heat && !view.heat.is_empty() {
            let limit = f64::from(self.sculpt.threshold);
            let hottest = f64::from(view.heat.iter().copied().fold(1.0, f32::max));
            let top = hottest.max(limit + 0.5).max(2.0);
            let heat = &view.heat;
            self.sculpt.painted_heat = paint_kept(
                &mut self.sculpt.overlays,
                ui,
                rect,
                &cam,
                view,
                "heat",
                format!("{:x}", top.to_bits()),
                || {
                    skin_mesh_flat(rect, &cam, view, &|ids| {
                        let [r, g, b] = heat_colour(triangle_heat(heat, ids)?, top);
                        Some(Color32::from_rgba_unmultiplied(r, g, b, 170))
                    })
                },
            );
            paint_legend(ui, rect, top, hottest, limit);
            let legend = ui.interact(
                Rect::from_min_size(
                    Pos2::new(rect.min.x + 4.0, rect.max.y - 80.0),
                    egui::vec2(180.0, 70.0),
                ),
                ui.id().with("sculpt_heat_legend"),
                egui::Sense::hover(),
            );
            legend.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Label,
                    true,
                    format!(
                        "Heat map legend: blue is not stretched, red is stretched {top:.1} times or more; most stretched {hottest:.2}"
                    ),
                )
            });
        }
        // the mask of the layer strokes go on: the protected places are painted dark (in the
        // Sculpt tab only: it is for the brushes, and in the other tabs it looked like a mark
        // on the part)
        self.sculpt.painted_mask = 0;
        if on_tab
            && let Some(layer) = &self.sculpt.layer
            && let Some(m) = view.masks.iter().find(|m| &m.layer == layer)
        {
            let values = &m.values;
            self.sculpt.painted_mask = paint_kept(
                &mut self.sculpt.overlays,
                ui,
                rect,
                &cam,
                view,
                "mask",
                layer.clone(),
                || {
                    skin_mesh(rect, &cam, view, &|k| {
                        let v = f64::from(*values.get(k)?);
                        Some(Color32::from_rgba_unmultiplied(
                            20,
                            20,
                            30,
                            ((1.0 - v) * 200.0) as u8,
                        ))
                    })
                },
            );
        }
        // thin walls and overhangs: the triangles `sculpt.health` listed, for this picture
        self.sculpt.painted_thin = 0;
        if self.sculpt.show_thin {
            let tris = self.sculpt.health_triangles("thin_triangles", view);
            self.sculpt.painted_thin = paint_triangles(ui, rect, &cam, view, &tris, THIN_COLOUR);
        }
        if self.sculpt.show_overhangs {
            let tris = self.sculpt.health_triangles("overhang_triangles", view);
            self.sculpt.painted_overhang =
                paint_triangles(ui, rect, &cam, view, &tris, OVERHANG_COLOUR);
        }
        if self.sculpt.brush.is_some()
            && let Some(h) = &self.sculpt.hover
        {
            paint_brush(ui, rect, &cam, h, f64::from(self.sculpt.radius));
        }
    }
}

/// The colour of the thin walls the health check found (orange) and of the overhangs (purple).
pub const THIN_COLOUR: Color32 = Color32::from_rgba_premultiplied(204, 120, 24, 204);
pub const OVERHANG_COLOUR: Color32 = Color32::from_rgba_premultiplied(128, 56, 176, 204);

/// The triangles of the skin that need support when it is printed upright, by the engine's own
/// rule (the same rule as `sculpt.health`; the view paints what the command listed).
pub fn overhang_triangles(v: &SculptView, max_angle: f64) -> Vec<usize> {
    let mesh = sf_sculpt::export::Mesh {
        points: v.positions.iter().map(|p| p.map(f64::from)).collect(),
        triangles: v.triangles.to_vec(),
    };
    let opt = sf_sculpt::export::OverhangOptions {
        max_angle_deg: max_angle,
        ..Default::default()
    };
    sf_sculpt::export::overhangs(&mesh, &opt)
        .triangles
        .into_iter()
        .map(|t| t as usize)
        .collect()
}

/// Some triangles of the skin painted one colour; those that face the eye.
pub fn paint_triangles(
    ui: &egui::Ui,
    rect: Rect,
    cam: &OrbitCamera,
    skin: &SculptView,
    tris: &[usize],
    colour: Color32,
) -> usize {
    let eye = cam.camera(1.0, 2.0).eye;
    let mut mesh = egui::Mesh::default();
    let mut painted = 0;
    for &k in tris {
        let Some(t) = skin.triangles.get(k) else {
            continue;
        };
        let p = t.map(|i| skin.positions.get(i as usize).copied().map(wide));
        let [Some(a), Some(b), Some(c)] = p else {
            continue;
        };
        if dot(cross(sub(b, a), sub(c, a)), sub(eye, a)) <= 0.0 {
            continue;
        }
        let (Some(pa), Some(pb), Some(pc)) = (px(cam, rect, a), px(cam, rect, b), px(cam, rect, c))
        else {
            continue;
        };
        painted += 1;
        let base = mesh.vertices.len() as u32;
        for pos in [pa, pb, pc] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: colour,
            });
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    if !mesh.is_empty() {
        ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    }
    painted
}

/// The average direction of the surface within `radius` of a point: the vertex normals added
/// and made one unit long.
pub fn average_normal(v: &SculptView, at: V3, radius: f64) -> V3 {
    let mut sum = [0.0; 3];
    for (p, n) in v.positions.iter().zip(&v.normals) {
        let q = wide(*p);
        if dot(sub(q, at), sub(q, at)).sqrt() <= radius {
            for k in 0..3 {
                sum[k] += f64::from(n[k]);
            }
        }
    }
    unit(sum)
}

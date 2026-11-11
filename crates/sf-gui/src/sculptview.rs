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
            Stroke::new(1.5, Color32::from_rgb(255, 210, 90)),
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
        painter.line_segment([a, b], Stroke::new(1.5, Color32::from_rgb(255, 210, 90)));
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
    let eye = cam.camera(1.0, 2.0).eye;
    let mut mesh = egui::Mesh::default();
    let screen: Vec<Option<Pos2>> = skin
        .positions
        .iter()
        .map(|p| px(cam, rect, wide(*p)))
        .collect();
    let mut index = vec![u32::MAX; skin.positions.len()];
    let mut painted = 0;
    for t in &skin.triangles {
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
    if !mesh.is_empty() {
        ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    }
    painted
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
    let eye = cam.camera(1.0, 2.0).eye;
    let screen: Vec<Option<Pos2>> = skin
        .positions
        .iter()
        .map(|p| px(cam, rect, wide(*p)))
        .collect();
    let mut mesh = egui::Mesh::default();
    let mut painted = 0;
    for t in &skin.triangles {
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
    if !mesh.is_empty() {
        ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    }
    painted
}

/// The legend of the heat map: a bar from cold to hot with the ratios at its ends.
pub fn paint_legend(ui: &egui::Ui, rect: Rect, top: f64, hottest: f64, limit: f64) {
    let painter = ui.painter_at(rect);
    let w = 150.0;
    let bar = Rect::from_min_size(
        Pos2::new(rect.min.x + 12.0, rect.max.y - 54.0),
        egui::vec2(w, 12.0),
    );
    painter.rect_filled(
        bar.expand2(egui::vec2(8.0, 22.0))
            .translate(egui::vec2(0.0, -8.0)),
        4.0,
        Color32::from_black_alpha(150),
    );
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
        Pos2::new(bar.min.x, bar.max.y + 3.0),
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
    // the face normal of each triangle, not unit (its length is twice the area)
    let face: Vec<V3> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| wide(positions[i as usize]));
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    let mut at_vertex: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
    for (k, t) in triangles.iter().enumerate() {
        for &i in t {
            at_vertex[i as usize].push(k);
        }
    }
    let limit = crease_degrees.to_radians().cos();
    let mut out_p = Vec::with_capacity(triangles.len() * 9);
    let mut out_n = Vec::with_capacity(triangles.len() * 9);
    let mut out_i = Vec::with_capacity(triangles.len() * 3);
    for (k, t) in triangles.iter().enumerate() {
        let own = unit(face[k]);
        for &i in t {
            let mut sum = [0.0; 3];
            for &j in &at_vertex[i as usize] {
                // a triangle with no area has no direction to share
                if dot(unit(face[j]), own) >= limit {
                    for c in 0..3 {
                        sum[c] += face[j][c];
                    }
                }
            }
            let n = unit(sum);
            out_p.extend(positions[i as usize].map(f64::from));
            out_n.extend(n);
            out_i.push((out_i.len()) as u32);
        }
    }
    (out_p, out_n, out_i)
}

/// The skin of a sculpt as a body the view can draw.
fn skin_body(id: u32, name: &str, colour: [u8; 3], v: &SculptView) -> sf_viewport::Body {
    let (positions, normals, indices) = creased(&v.positions, &v.triangles, CREASE_DEGREES);
    sf_viewport::Body {
        id,
        name: name.to_owned(),
        colour,
        revision: v.revision,
        faces: vec![Some(sf_kernel::mesh::FaceMesh {
            deflection: 0.0,
            positions,
            normals,
            indices,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// Put the sculpts into the bodies of a scene: the skin takes the place of the body it hangs
/// on (the same number, name and colour, so the tree and the selection keep working), and the
/// skin of a box, cylinder or sphere frame is a body of its own.
pub fn show_skins(bodies: &mut Vec<sf_viewport::Body>, sculpts: &[SculptView]) {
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
                let skin = skin_body(old.id, &old.name, old.colour, v);
                bodies[i] = sf_viewport::Body {
                    surface: old.surface.clone(),
                    ..skin
                };
            }
            None => {
                let colour = sf_bridge::PALETTE[(k + 1) % sf_bridge::PALETTE.len()];
                bodies.push(skin_body(
                    SKIN_ID + k as u32,
                    &format!("Sculpt {}", v.name),
                    colour,
                    v,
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

/// The `sculpt.stroke` (or `sculpt.mask_set`) command for one touch of a brush. `at` is the
/// place on the skin, `from` the place of the touch before it (a grab pulls from there to `at`).
pub fn touch(
    brush: Brush,
    layer: &str,
    at: V3,
    from: Option<V3>,
    normal: V3,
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
        },
    });
    match brush {
        Brush::Draw | Brush::Inflate => {
            a["at_point"] = json!(at);
            a["depth"] = json!(if set.cut_in { -set.depth } else { set.depth });
        }
        Brush::Grab => {
            // a grab pulls the area from the last touch towards this one
            let from = from?;
            // along the surface: the part of the way that goes through it is left out
            let d = [0, 1, 2].map(|k| at[k] - from[k]);
            let n = unit(normal);
            let through = dot(d, n);
            a["at_point"] = json!(from);
            a["drag"] = json!([0, 1, 2].map(|k| d[k] - through * n[k]));
        }
        _ => {
            a["at_point"] = json!(at);
        }
    }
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
    Some(("sculpt.stroke", a))
}

impl Shell {
    /// The left button is a brush now, not the camera.
    pub fn sculpt_active(&self, i: usize) -> bool {
        self.sculpt.brush.is_some()
            && i == self.active
            && self.docs.get(i).is_some_and(|d| !d.sculpts.is_empty())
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
                    let first = self.sculpt.sampler.start(h.point);
                    self.sculpt.last_dab = None;
                    // a grab keeps to the plane across the average direction of the surface
                    // under the brush where the drag began
                    self.sculpt.grab_normal = self.docs[i]
                        .sculpts
                        .iter()
                        .find(|s| s.name == h.sculpt)
                        .map(|s| average_normal(s, h.point, f64::from(self.sculpt.radius)))
                        .unwrap_or(h.normal);
                    for p in first {
                        self.sculpt_touch(brush, &layer, p, h.normal);
                    }
                }
                (None, _) => self.status = format!("{}: that is not on the sculpt", brush.label()),
                (_, None) => {
                    self.status = format!("{}: add a layer first (Layers)", brush.label());
                }
            }
        } else if self.sculpt.stroking {
            if down {
                if let (Some(h), Some(layer)) = (hit, self.sculpt.layer.clone()) {
                    let spacing = (f64::from(self.sculpt.radius) * 0.3).max(0.2);
                    for p in self.sculpt.sampler.push(h.point, spacing) {
                        self.sculpt_touch(brush, &layer, p, h.normal);
                    }
                }
            } else {
                self.sculpt_end_drag();
            }
        }
    }

    fn sculpt_touch(&mut self, brush: Brush, layer: &str, at: V3, normal: V3) {
        let from = self.sculpt.last_dab;
        self.sculpt.last_dab = Some(at);
        let set = self.sculpt.settings();
        let normal = if brush == Brush::Grab {
            self.sculpt.grab_normal
        } else {
            normal
        };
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
        let name = self.sculpt.current.clone();
        let Some(view) = self.docs[i]
            .sculpts
            .iter()
            .find(|s| Some(&s.name) == name.as_ref())
            .cloned()
        else {
            return;
        };
        if self.sculpt.heat && !view.heat.is_empty() {
            let limit = f64::from(self.sculpt.threshold);
            let hottest = f64::from(view.heat.iter().copied().fold(1.0, f32::max));
            let top = hottest.max(limit + 0.5).max(2.0);
            let heat = view.heat.clone();
            self.sculpt.painted_heat = paint_skin_flat(ui, rect, &cam, &view, &|ids| {
                let [r, g, b] = heat_colour(triangle_heat(&heat, ids)?, top);
                Some(Color32::from_rgba_unmultiplied(r, g, b, 170))
            });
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
        // the mask of the layer strokes go on: the protected places are painted dark
        self.sculpt.painted_mask = 0;
        if let Some(layer) = self.sculpt.layer.clone()
            && let Some(m) = view.masks.iter().find(|m| m.layer == layer)
        {
            let values = m.values.clone();
            self.sculpt.painted_mask = paint_skin(ui, rect, &cam, &view, &|k| {
                let v = f64::from(*values.get(k)?);
                Some(Color32::from_rgba_unmultiplied(
                    20,
                    20,
                    30,
                    ((1.0 - v) * 200.0) as u8,
                ))
            });
        }
        // thin walls and overhangs: the triangles `sculpt.health` listed, for this picture
        self.sculpt.painted_thin = 0;
        if self.sculpt.show_thin {
            let tris = self.sculpt.health_triangles("thin_triangles", &view);
            self.sculpt.painted_thin = paint_triangles(ui, rect, &cam, &view, &tris, THIN_COLOUR);
        }
        if self.sculpt.show_overhangs {
            let tris = self.sculpt.health_triangles("overhang_triangles", &view);
            self.sculpt.painted_overhang =
                paint_triangles(ui, rect, &cam, &view, &tris, OVERHANG_COLOUR);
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
        triangles: v.triangles.clone(),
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

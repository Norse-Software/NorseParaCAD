//! What is drawn over the 3D view: the cube that turns it, the axes in the corner, and the planes
//! and axes of the origin. All of it is painted with 2D shapes from the camera, so it is crisp at
//! any scale of the window and costs the card nothing.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use sf_nav::nav::{Hover, Nav};
use sf_nav::overlay::Button;
use sf_viewport::OrbitCamera;

mod axes;
mod cement;
mod look;
mod obsidian;
mod skins;
mod timber;
pub use axes::AxisMark;
pub use look::Colours as LookColours;
pub use skins::{CubeStyle, FacetInfo, Skin};

/// The dot where the axes meet: a muted grey in every style, never white.
const DOT: Color32 = Color32::from_rgb(0x8c, 0x98, 0xa4);

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A point of the world seen from a camera: x to the right, y down.
fn seen(cam: &OrbitCamera, p: V3, scale: f32, centre: Pos2) -> Pos2 {
    let (r, u) = cam.screen_axes();
    pos2(
        centre.x + dot(p, r) as f32 * scale,
        centre.y - dot(p, u) as f32 * scale,
    )
}

/// The height of the words on the faces, in the cube's own units.
const LETTERS: f32 = 10.5;

/// How lit a facet that faces `n` (a unit vector in the cube's space) is, seen with `cam`: 0 to 1,
/// from a light up on the left. Every style turns it into its own colours.
fn lighting(cam: &OrbitCamera, n: V3) -> f32 {
    let (r, u) = cam.screen_axes();
    let v = [dot(n, r), dot(n, u), dot(n, cam.towards)];
    let l: [f64; 3] = [-0.25, 0.5, 0.8];
    let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    ((v[0] * l[0] + v[1] * l[1] + v[2] * l[2]) / len).clamp(0.0, 1.0) as f32
}

/// The least size of a view that has the cube: in a smaller one it would cover most of the
/// picture, so it is left out (the View tab and the keys still turn the view).
pub const MIN_VIEW: Vec2 = vec2(400.0, 300.0);

/// Whether a view this big has room for the cube and the buttons round it.
pub fn has_room(view: Rect) -> bool {
    view.width() >= MIN_VIEW.x && view.height() >= MIN_VIEW.y
}

/// What the cube and its buttons need from the picture under them: where it is, how the camera
/// stands and what the pointer is over.
pub struct NavLook<'a> {
    pub view: Rect,
    pub cam: &'a OrbitCamera,
    pub nav: &'a Nav,
    pub hover: Hover,
    /// The button the pointer is pressing, drawn as if hovered.
    pub down: Option<Button>,
    /// How the cube and its buttons are painted (a setting).
    pub style: CubeStyle,
}

enum Part {
    Facet(usize),
    Axis(usize),
}

/// Paint the cube with its axes, the arrows round it and the three round buttons; give each
/// button an accessible widget (and its tip), so the same things can be reached without the
/// mouse. Nothing here decides what a press does: that is `sf_nav::nav::Nav`.
pub fn paint_nav(ui: &mut Ui, look: &NavLook) -> Option<Button> {
    let NavLook {
        view,
        cam,
        nav,
        hover,
        down,
        style,
    } = *look;
    let skin = style.skin();
    let t = crate::theme::tokens_of(ui);
    if !has_room(view) {
        return None; // too small a view has no room for it
    }
    let mut by_key = None;
    let width = f64::from(view.width());
    let sn = nav.seen(cam, width);
    let at = |x: f64, y: f64| pos2(view.left() + x as f32, view.top() + y as f32);
    let proj = |p: V3| {
        let (x, y, d) = sn.project(p);
        (at(x, y), d)
    };
    // the parts in order from the far to the near
    let mut parts: Vec<(f64, Part)> = Vec::new();
    for (i, f) in nav.facets.iter().enumerate() {
        if sn.facing(f) <= 0.0 {
            continue;
        }
        let depth = f.polygon.iter().map(|p| proj(*p).1).sum::<f64>() / f.polygon.len() as f64;
        parts.push((depth, Part::Facet(i)));
    }
    let (corner, axis_len) = cube_axis_frame();
    let marks = cube_axes_kept(ui, view, cam, nav);
    for (k, d) in AXIS_DIRS.iter().enumerate() {
        let mid = [0, 1, 2].map(|i| corner[i] + d[i] * axis_len * 0.5);
        parts.push((proj(mid).1, Part::Axis(k)));
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    // what is seen of the cube, for a style's shadow under it
    let seen_pts: Vec<Pos2> = parts
        .iter()
        .filter_map(|(_, p)| match p {
            Part::Facet(i) => Some(&nav.facets[*i]),
            Part::Axis(_) => None,
        })
        .flat_map(|f| f.polygon.iter().map(|p| proj(*p).0))
        .collect();
    let hull = convex_hull(&seen_pts);
    if hull.len() >= 3 {
        skin.backdrop(ui.painter(), &hull);
    }
    let sphere_depth = proj(corner).1;
    let mut sphere_done = false;
    let paint_sphere = |ui: &Ui| {
        let (c, _) = proj(corner);
        skin.sphere(ui.painter(), c, 4.0 * sn.scale as f32);
    };
    for (depth, part) in &parts {
        if !sphere_done && *depth > sphere_depth {
            paint_sphere(ui);
            sphere_done = true;
        }
        match part {
            Part::Facet(i) => {
                let f = &nav.facets[*i];
                let pts: Vec<Pos2> = f.polygon.iter().map(|p| proj(*p).0).collect();
                let lit = hover.facet == Some(*i);
                skin.facet(
                    ui.painter(),
                    &pts,
                    lighting(cam, f.normal()),
                    lit,
                    FacetInfo {
                        id: *i,
                        label: f.label,
                    },
                );
                if let Some(text) = f.label {
                    let font = if skin.app_font() {
                        axes::font(ui.painter(), crate::theme::text::SMALL)
                    } else {
                        FontId::proportional(LETTERS * sf_nav::cube::PIXELS_PER_UNIT as f32)
                    };
                    letters(ui, view.min, &sn, f, text, font, &skin.engraving(lit, &t));
                }
            }
            Part::Axis(k) => {
                let m = &marks[*k];
                let colour = skin.axis(*k, &t);
                ui.painter()
                    .line_segment(m.shaft, Stroke::new(2.0 * m.half_width, colour));
                // the head: a cone seen flat, as a triangle across the line
                ui.painter().add(egui::Shape::convex_polygon(
                    m.head.to_vec(),
                    colour,
                    Stroke::NONE,
                ));
            }
        }
    }
    if !sphere_done {
        paint_sphere(ui);
    }
    // the buttons round it
    for b in sf_nav::overlay::BUTTONS {
        let hot = hover.button == Some(b) || down == Some(b);
        if b.is_round() {
            // the outline is a polygon of a circle: the circle itself is nicer on the screen
            let c = b.anchor(width);
            skin.round_button(
                ui.painter(),
                at(c[0], c[1]),
                sf_nav::overlay::ROUND_RADIUS as f32,
                hot,
            );
            let lines: Vec<Vec<Pos2>> = sf_nav::overlay::glyph(b, c[0], c[1])
                .iter()
                .map(|line| line.iter().map(|p| at(p[0], p[1])).collect())
                .collect();
            skin.glyph(ui.painter(), &lines, hot);
        } else {
            let pts: Vec<Pos2> = b.on_screen(width).iter().map(|p| at(p[0], p[1])).collect();
            let tris = sf_nav::overlay::triangulate(&b.on_screen(width));
            skin.arrow_button(ui.painter(), &pts, &tris, hot);
        }
        // a small widget on the button for the screen reader, the tip and the keyboard
        let c = b.anchor(width);
        let r = Rect::from_center_size(at(c[0], c[1]), Vec2::splat(10.0));
        let resp = ui.interact(r, ui.id().with(("nav button", b.key())), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, b.tip()));
        // a pointer press has already done its work (at the press); a click with no pointer
        // released is the keyboard's or a screen reader's
        if resp.clicked() && !ui.input(|i| i.pointer.any_released()) {
            by_key = Some(b);
        }
        resp.on_hover_text(b.tip());
    }
    // the letters last, so that no arrow, face or button is ever over one
    axes::paint_letters(ui.painter(), &marks, axes::CUBE_LETTER, &t, style, |k| {
        skin.axis(k, &t)
    });
    by_key
}

/// The convex hull of `pts` (Andrew's monotone chain).
fn convex_hull(pts: &[Pos2]) -> Vec<Pos2> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| (*a - *b).length_sq() < 1e-6);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: Pos2, a: Pos2, b: Pos2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Pos2> = Vec::new();
    for q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *q) <= 0.0 {
            lower.pop();
        }
        lower.push(*q);
    }
    let mut upper: Vec<Pos2> = Vec::new();
    for q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *q) <= 0.0 {
            upper.pop();
        }
        upper.push(*q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Where the cube's corner and the length of its axes are, in the cube's own units.
fn cube_axis_frame() -> (V3, f64) {
    let o = -(sf_nav::cube::SIZE / 2.0 + sf_nav::cube::EXTENSION + sf_nav::cube::SIZE * 0.1);
    let len = sf_nav::cube::SIZE + 2.0 * sf_nav::cube::EXTENSION + sf_nav::cube::SIZE * 0.1;
    ([o, o, o], len)
}

/// What a letter on the cube or on a button round it costs, in points of distance from its tip:
/// a letter of an axis hidden behind the cube goes out beside it rather than on a face, and one
/// goes round a button when there is room close by.
const CUBE_COST: f32 = 90.0;
const BUTTON_COST: f32 = 20.0;

const AXIS_DIRS: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// [`cube_axes`], worked out again only when the view or the way the camera looks has changed:
/// the search for the letters' places is too slow to run every frame (26 ms a frame in a debug
/// build, where the window must keep drawing at 60 Hz while the session builds: tools3d.rs).
fn cube_axes_kept(ui: &Ui, view: Rect, cam: &OrbitCamera, nav: &Nav) -> [AxisMark; 3] {
    type Kept = ((Rect, V3, V3, usize), [AxisMark; 3]);
    let id = ui.id().with("view cube axes");
    let key = (view, cam.towards, cam.up, nav.facets.len());
    if let Some((k, marks)) = ui.ctx().data(|d| d.get_temp::<Kept>(id))
        && k == key
    {
        return marks;
    }
    let marks = cube_axes(view, cam, nav);
    ui.ctx()
        .data_mut(|d| d.insert_temp::<Kept>(id, (key, marks)));
    marks
}

/// The three axes at the cube's corner as they are painted in `view` from `cam`: their shafts,
/// heads and where their letters go (clear of every arrow, the ball and each other).
pub fn cube_axes(view: Rect, cam: &OrbitCamera, nav: &Nav) -> [AxisMark; 3] {
    let width = f64::from(view.width());
    let sn = nav.seen(cam, width);
    let proj = |p: V3| {
        let (x, y, _) = sn.project(p);
        pos2(view.left() + x as f32, view.top() + y as f32)
    };
    let (corner, axis_len) = cube_axis_frame();
    let head = axis_len * 0.2;
    let scale = sn.scale as f32;
    let mut marks = [0, 1, 2].map(|k| {
        let d = AXIS_DIRS[k];
        let along = |s: f64| [0, 1, 2].map(|i| corner[i] + d[i] * s);
        let a = proj(along(0.0));
        let b = proj(along(axis_len - head));
        let tip = proj(along(axis_len));
        // an axis seen end-on has no head to speak of (and no direction to lay one across)
        let head = if (tip - b).length() < 0.5 {
            [tip; 3]
        } else {
            let dir = (tip - b).normalized();
            let side = vec2(-dir.y, dir.x) * 3.0 * scale;
            [tip, b + side, b - side]
        };
        AxisMark {
            k,
            name: axes::NAMES[k],
            shaft: [a, b],
            half_width: scale,
            head,
            letter: Rect::NOTHING,
        }
    });
    let ball = axes::Obstacle::Circle(proj(corner), 4.0 * scale);
    let centre = proj([0.0; 3]);
    // the cube and the buttons round it: a letter goes beside them when it can
    let mut soft = Vec::new();
    let seen_pts: Vec<Pos2> = nav
        .facets
        .iter()
        .filter(|f| sn.facing(f) > 0.0)
        .flat_map(|f| f.polygon.iter().map(|p| proj(*p)))
        .collect();
    let hull = convex_hull(&seen_pts);
    for i in 1..hull.len().saturating_sub(1) {
        soft.push((
            axes::Obstacle::Triangle([hull[0], hull[i], hull[i + 1]]),
            CUBE_COST,
        ));
    }
    let at = |q: [f64; 2]| pos2(view.left() + q[0] as f32, view.top() + q[1] as f32);
    for b in sf_nav::overlay::BUTTONS {
        if b.is_round() {
            let c = b.anchor(width);
            soft.push((
                axes::Obstacle::Circle(at(c), sf_nav::overlay::ROUND_RADIUS as f32),
                BUTTON_COST,
            ));
        } else {
            let pts = b.on_screen(width);
            for t in sf_nav::overlay::triangulate(&pts) {
                soft.push((axes::Obstacle::Triangle(t.map(|i| at(pts[i]))), BUTTON_COST));
            }
        }
    }
    axes::place(&mut marks, axes::CUBE_BADGE, &[ball], &soft, view, centre);
    marks
}

/// The three axes in the corner of the view, as they are painted: lines from the dot, and where
/// their letters go.
pub fn triad_axes(view: Rect, cam: &OrbitCamera) -> [AxisMark; 3] {
    let origin = triad_origin(view);
    let mut marks = [0, 1, 2].map(|k| {
        let tip = seen(cam, AXIS_DIRS[k], TRIAD_LEN, origin);
        AxisMark {
            k,
            name: axes::NAMES[k],
            shaft: [origin, tip],
            half_width: TRIAD_STROKE / 2.0,
            head: [tip; 3],
            letter: Rect::NOTHING,
        }
    });
    let dot = axes::Obstacle::Circle(origin, TRIAD_DOT);
    axes::place(&mut marks, axes::TRIAD_BADGE, &[dot], &[], view, origin);
    marks
}

/// The colour of the small card under an axis letter, for a look and a cube style.
pub fn axis_card_colour(t: &crate::theme::Tokens, style: CubeStyle) -> Color32 {
    axes::card_fill(t, style)
}

/// The colour an axis letter is painted in, for a look and a cube style.
pub fn axis_letter_colour(t: &crate::theme::Tokens, style: CubeStyle, k: usize) -> Color32 {
    axes::letter_colour(t, style, style.skin().axis(k, t))
}

/// A word on a face, laid on the face in the cube's space and seen from the camera, so it
/// leans and shrinks with the face. The glyphs are cut from the font's own picture and their
/// corners moved.
fn letters(
    ui: &Ui,
    origin: Pos2,
    sn: &sf_nav::cube::Seen,
    f: &sf_nav::cube::Facet,
    text: &str,
    font: FontId,
    layers: &[(Vec2, Color32)],
) {
    // the font is given in points on the screen; the word is laid in the cube's units
    let per_unit = sn.scale as f32;
    let n = f.normal();
    let up: V3 = match f.dir {
        [0, 0, 1] => [0.0, 1.0, 0.0],
        [0, 0, -1] => [0.0, -1.0, 0.0],
        _ => [0.0, 0.0, 1.0],
    };
    // the text runs along up x normal, as the old cube sets it
    let right = [
        up[1] * n[2] - up[2] * n[1],
        up[2] * n[0] - up[0] * n[2],
        up[0] * n[1] - up[1] * n[0],
    ];
    let lift = sf_nav::cube::SIZE / 2.0 + sf_nav::cube::EXTENSION + 2.0;
    let centre = n.map(|c| c * lift);
    let tex = ui.ctx().fonts(|fonts| fonts.font_image_size());
    let norm = vec2(1.0 / tex[0] as f32, 1.0 / tex[1] as f32);
    // each layer is the same word in another colour and a little off: the engraving
    for &(shift, colour) in layers {
        let galley = ui.painter().layout_no_wrap(
            text.to_owned(),
            FontId::new(font.size / per_unit, font.family.clone()),
            colour,
        );
        let mid = galley.rect.center();
        let mut mesh = egui::Mesh::default();
        for row in &galley.rows {
            let m = &row.row.visuals.mesh;
            let base = mesh.vertices.len() as u32;
            for v in &m.vertices {
                let local = row.pos + v.pos.to_vec2();
                let (dx, dy) = (f64::from(local.x - mid.x), f64::from(local.y - mid.y));
                let world = [0, 1, 2].map(|i| centre[i] + right[i] * dx - up[i] * dy);
                let (x, y, _) = sn.project(world);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: origin + vec2(x as f32, y as f32) + shift,
                    uv: pos2(v.uv.x * norm.x, v.uv.y * norm.y),
                    color: v.color,
                });
            }
            mesh.indices.extend(m.indices.iter().map(|i| i + base));
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }
}

/// Where the triad sits in the view, how long its axes are, how wide and the dot's radius.
fn triad_origin(view: Rect) -> Pos2 {
    pos2(view.left() + 40.0, view.bottom() - 40.0)
}
const TRIAD_LEN: f32 = 24.0;
const TRIAD_STROKE: f32 = 1.8;
const TRIAD_DOT: f32 = 2.4;

/// The three axes in the corner of the view, as the camera sees them.
pub fn triad(ui: &Ui, view: Rect, cam: &OrbitCamera, style: CubeStyle) {
    let skin = style.skin();
    let t = crate::theme::tokens_of(ui);
    let painter = ui.painter();
    let marks = triad_axes(view, cam);
    // the ones that point away from us first, so the ones that come at us are on top
    let f = cam.towards_eye();
    let mut order = [0usize, 1, 2];
    order.sort_by(|a, b| dot(AXIS_DIRS[*a], f).total_cmp(&dot(AXIS_DIRS[*b], f)));
    for k in order {
        let m = &marks[k];
        painter.line_segment(m.shaft, Stroke::new(TRIAD_STROKE, skin.axis(k, &t)));
    }
    painter.circle_filled(triad_origin(view), TRIAD_DOT, skin.dot(&t));
    axes::paint_letters(painter, &marks, axes::TRIAD_LETTER, &t, style, |k| {
        skin.axis(k, &t)
    });
}

/// The colour of a plane's name: `dark` on a dark view, `light` on a light one.
fn plane_ink(ui: &Ui, dark: Color32, light: Color32) -> Color32 {
    if ui.visuals().dark_mode { dark } else { light }
}

/// The planes and axes of the origin, drawn as thin lines with their names.
pub fn origin(ui: &Ui, view: Rect, cam: &OrbitCamera, half: f64) {
    origin_planes(ui, view, cam, half, [true; 3]);
}

/// As [`origin`], with only the planes `shown` says drawn (XY, XZ, YZ); the axes go with them.
pub fn origin_planes(ui: &Ui, view: Rect, cam: &OrbitCamera, half: f64, shown: [bool; 3]) {
    if !shown.contains(&true) {
        return;
    }
    let painter = ui.painter_at(view);
    let (w, h) = (f64::from(view.width()), f64::from(view.height()));
    let to = |p: V3| {
        cam.project(p, w, h)
            .map(|(x, y, _)| pos2(view.left() + x as f32, view.top() + y as f32))
    };
    let planes: [(&str, [V3; 4], Color32); 3] = [
        (
            "XY Plane",
            [
                [-half, -half, 0.0],
                [half, -half, 0.0],
                [half, half, 0.0],
                [-half, half, 0.0],
            ],
            plane_ink(
                ui,
                Color32::from_rgb(110, 150, 230),
                Color32::from_rgb(30, 70, 170),
            ),
        ),
        (
            "XZ Plane",
            [
                [-half, 0.0, -half],
                [half, 0.0, -half],
                [half, 0.0, half],
                [-half, 0.0, half],
            ],
            plane_ink(
                ui,
                Color32::from_rgb(130, 200, 130),
                Color32::from_rgb(20, 105, 40),
            ),
        ),
        (
            "YZ Plane",
            [
                [0.0, -half, -half],
                [0.0, half, -half],
                [0.0, half, half],
                [0.0, -half, half],
            ],
            plane_ink(
                ui,
                Color32::from_rgb(220, 120, 120),
                Color32::from_rgb(175, 40, 40),
            ),
        ),
    ];
    for (k, (name, corners, colour)) in planes.into_iter().enumerate() {
        if !shown[k] {
            continue;
        }
        let pts: Vec<Option<Pos2>> = corners.iter().map(|c| to(*c)).collect();
        for i in 0..4 {
            if let (Some(a), Some(b)) = (pts[i], pts[(i + 1) % 4]) {
                painter.line_segment([a, b], Stroke::new(1.0, colour.gamma_multiply(0.8)));
            }
        }
        if let Some(l) = pts[1] {
            painter.text(
                l + vec2(-4.0, 10.0),
                Align2::RIGHT_CENTER,
                name,
                FontId::proportional(9.0),
                colour,
            );
        }
    }
    let axes: [(V3, Color32); 3] = [
        ([half * 0.7, 0.0, 0.0], Color32::from_rgb(220, 110, 110)),
        ([0.0, half * 0.7, 0.0], Color32::from_rgb(120, 200, 120)),
        ([0.0, 0.0, half * 0.7], Color32::from_rgb(110, 150, 240)),
    ];
    let zero = to([0.0, 0.0, 0.0]);
    for (tip, colour) in axes {
        let back = [-tip[0], -tip[1], -tip[2]];
        if let (Some(a), Some(b)) = (to(back), to(tip)) {
            painter.line_segment([a, b], Stroke::new(1.2, colour.gamma_multiply(0.85)));
        }
    }
    if let Some(z) = zero {
        painter.circle_filled(z, 2.5, DOT);
    }
}

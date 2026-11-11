//! What is drawn over the 3D view: the cube that turns it, the axes in the corner, and the planes
//! and axes of the origin. All of it is painted with 2D shapes from the camera, so it is crisp at
//! any scale of the window and costs the card nothing.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use sf_nav::nav::{Hover, Nav};
use sf_nav::overlay::Button;
use sf_viewport::OrbitCamera;

mod cement;
mod obsidian;
mod skins;
mod timber;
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
    let corner = {
        let o = -(sf_nav::cube::SIZE / 2.0 + sf_nav::cube::EXTENSION + sf_nav::cube::SIZE * 0.1);
        [o, o, o]
    };
    let axis_len = sf_nav::cube::SIZE + 2.0 * sf_nav::cube::EXTENSION + sf_nav::cube::SIZE * 0.1;
    let axis_dirs: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (k, d) in axis_dirs.iter().enumerate() {
        let mid = [0, 1, 2].map(|i| corner[i] + d[i] * axis_len * 0.5);
        parts.push((proj(mid).1, Part::Axis(k)));
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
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
                    letters(ui, view.min, &sn, f, text, &skin.engraving(lit));
                }
            }
            Part::Axis(k) => {
                let d = axis_dirs[*k];
                let along = |t: f64| [0, 1, 2].map(|i| corner[i] + d[i] * t);
                let head = axis_len * 0.2;
                let (a, _) = proj(along(0.0));
                let (b, _) = proj(along(axis_len - head));
                let (tip, _) = proj(along(axis_len));
                let colour = skin.axis(*k);
                ui.painter()
                    .line_segment([a, b], Stroke::new(2.0 * sn.scale as f32, colour));
                // the head: a cone seen flat, as a triangle across the line
                let dir = (tip - b).normalized();
                let side = vec2(-dir.y, dir.x) * 3.0 * sn.scale as f32;
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![tip, b + side, b - side],
                    colour,
                    Stroke::NONE,
                ));
                let (lab, _) = proj(along(axis_len + head));
                ui.painter().text(
                    lab,
                    Align2::CENTER_CENTER,
                    ["X", "Y", "Z"][*k],
                    FontId::proportional(13.0),
                    axis_letter(ui, colour),
                );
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
    by_key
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
    layers: &[(Vec2, Color32)],
) {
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
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_owned(), FontId::proportional(LETTERS), colour);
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

/// The three axes in the corner of the view, as the camera sees them.
pub fn triad(ui: &Ui, view: Rect, cam: &OrbitCamera, style: CubeStyle) {
    let skin = style.skin();
    let origin = pos2(view.left() + 40.0, view.bottom() - 40.0);
    let painter = ui.painter();
    let mut axes = [
        ("X", [1.0, 0.0, 0.0], skin.axis(0)),
        ("Y", [0.0, 1.0, 0.0], skin.axis(1)),
        ("Z", [0.0, 0.0, 1.0], skin.axis(2)),
    ];
    // the ones that point away from us first, so the ones that come at us are on top
    let f = [
        -cam.towards_eye()[0],
        -cam.towards_eye()[1],
        -cam.towards_eye()[2],
    ];
    axes.sort_by(|a, b| {
        dot(b.1, f)
            .partial_cmp(&dot(a.1, f))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (name, dir, colour) in axes {
        let tip = seen(cam, dir, 24.0, origin);
        painter.line_segment([origin, tip], Stroke::new(1.8, colour));
        let beyond = origin + (tip - origin) * 1.28;
        // (the letter is a step lighter than the stroke on a dark view: 4.5:1 on its ground)
        let letter = axis_letter(ui, colour);
        painter.text(
            beyond,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(11.0),
            letter,
        );
    }
    painter.circle_filled(origin, 2.4, skin.dot());
}

/// The colour of an axis letter: a step lighter than the axis on a dark view, so that the letter
/// has 4.5:1 on its ground.
fn axis_letter(ui: &Ui, colour: Color32) -> Color32 {
    if ui.visuals().dark_mode {
        skins::mix(colour, Color32::WHITE, 0.28)
    } else {
        colour
    }
}

/// The colour of a plane's name: `dark` on a dark view, `light` on a light one.
fn plane_ink(ui: &Ui, dark: Color32, light: Color32) -> Color32 {
    if ui.visuals().dark_mode { dark } else { light }
}

/// The planes and axes of the origin, drawn as thin lines with their names.
pub fn origin(ui: &Ui, view: Rect, cam: &OrbitCamera, half: f64) {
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
    for (name, corners, colour) in planes {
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

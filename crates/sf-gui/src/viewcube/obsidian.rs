//! Obsidian Ice: black glass with ice-blue engraving, dark glass buttons with grey icons, and a
//! brighter ice-blue face under the pointer. Nothing in it is brighter than `#c8d4e0`: on a
//! screen that is dark everywhere else, a white button is a flash.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

use super::skins::{FacetInfo, Skin, circle_points, gradient_fan, gradient_tris, mix};
use crate::theme::Tokens;

pub(super) const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

// faces: a dark pair (turned away from the light) and a lit pair, each from its light corner
// (up left) to its dark corner (down right)
const FACE_DARK: (Color32, Color32) = (rgb(0x161a20), rgb(0x07080a));
const FACE_LIT: (Color32, Color32) = (rgb(0x2a303a), rgb(0x12151a));
// under the pointer
const FACE_HOT: (Color32, Color32) = (rgb(0x2f7894), rgb(0x123a4c));
// the engraving
const ICE: Color32 = rgb(0x6fb8d0);
const ICE_HOT: Color32 = rgb(0x98c8d0);
const SHADOW: Color32 = Color32::BLACK;
// the edge of a face, from the lit side to the dark side
const RIM_LIGHT: Color32 = rgb(0x5a6674);
const RIM_DARK: Color32 = rgb(0x050607);
// buttons
const BUTTON: (Color32, Color32) = (rgb(0x2c333d), rgb(0x0c0f13));
const BUTTON_HOT: (Color32, Color32) = (rgb(0x2a6b86), rgb(0x0f3040));
const BUTTON_RIM_LIGHT: Color32 = rgb(0x6c7886);
const GLYPH: Color32 = rgb(0x9aa4ae);
const GLOSS: Color32 = rgb(0xb8c8d0);
// the axes, muted
pub(super) const X: Color32 = rgb(0xa8625c);
pub(super) const Y: Color32 = rgb(0x6e9f74);
pub(super) const Z: Color32 = rgb(0x6088b8);
pub(super) const BALL: Color32 = rgb(0x8c98a4);
pub(super) const BALL_RIM: Color32 = rgb(0x3a424c);

/// The light comes from up left: 1 for a point on the lit side of a shape, 0 on the other.
pub(super) fn along_light(p: Pos2, rect: Rect) -> f32 {
    let w = (rect.width() + rect.height()).max(1.0);
    (((p.x - rect.left()) + (p.y - rect.top())) / w).clamp(0.0, 1.0)
}

pub(super) fn bounds(pts: &[Pos2]) -> Rect {
    Rect::from_points(pts)
}

/// The edge of a polygon, each side lighter where it faces up left.
pub(super) fn rim(p: &Painter, pts: &[Pos2], light: Color32, dark: Color32, width: f32) {
    let sum = pts.iter().fold(Vec2::ZERO, |s, q| s + q.to_vec2());
    let mid = (sum / pts.len() as f32).to_pos2();
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let out = ((a.to_vec2() + b.to_vec2()) * 0.5 - mid.to_vec2()).normalized();
        let facing = 0.5 - 0.5 * (out.x + out.y) * std::f32::consts::FRAC_1_SQRT_2;
        p.line_segment([a, b], Stroke::new(width, mix(light, dark, facing)));
    }
}

/// A round glass button: a soft shadow, a vertical gradient, a gloss cap on the upper half
/// (colour and opacity in `gloss`) and a rim lighter up left. Shared by the styles with glass
/// buttons.
pub(super) fn glass_round(
    p: &Painter,
    c: Pos2,
    r: f32,
    (top, bottom): (Color32, Color32),
    (gloss, shine_alpha): (Color32, u8),
    (rim_light, rim_dark): (Color32, Color32),
) {
    p.circle_filled(
        c + vec2(0.0, 1.5),
        r + 0.5,
        Color32::from_rgba_unmultiplied(0, 0, 0, 90),
    );
    let ring = circle_points(c, r, 32);
    gradient_fan(p, &ring, |q| {
        mix(top, bottom, ((q.y - (c.y - r)) / (2.0 * r)).clamp(0.0, 1.0))
    });
    let n = 12;
    let clear = Color32::from_rgba_unmultiplied(gloss.r(), gloss.g(), gloss.b(), 0);
    let shine = Color32::from_rgba_unmultiplied(gloss.r(), gloss.g(), gloss.b(), shine_alpha);
    let mut mesh = eframe::egui::Mesh::default();
    for i in 0..=n {
        let a = std::f32::consts::PI * (1.0 + i as f32 / n as f32);
        let (cx, cy) = (a.cos(), a.sin());
        mesh.colored_vertex(c + vec2(cx, cy) * (r * 0.9), shine);
        mesh.colored_vertex(c + vec2(cx * 0.9 * r, cy * r * 0.15), clear);
    }
    for i in 0..n as u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(Shape::mesh(mesh));
    rim(p, &circle_points(c, r, 32), rim_light, rim_dark, 1.0);
}

pub struct ObsidianIce;

impl Skin for ObsidianIce {
    fn palette(&self, _t: &Tokens) -> Vec<Color32> {
        vec![
            FACE_DARK.0,
            FACE_DARK.1,
            FACE_LIT.0,
            FACE_LIT.1,
            FACE_HOT.0,
            FACE_HOT.1,
            ICE,
            ICE_HOT,
            SHADOW,
            RIM_LIGHT,
            RIM_DARK,
            BUTTON.0,
            BUTTON.1,
            BUTTON_HOT.0,
            BUTTON_HOT.1,
            BUTTON_RIM_LIGHT,
            GLYPH,
            GLOSS,
            X,
            Y,
            Z,
            BALL,
            BALL_RIM,
        ]
    }

    fn contrast_pairs(&self, _t: &Tokens) -> Vec<(&'static str, Color32, Color32, f64)> {
        let mut v = Vec::new();
        for face in [FACE_DARK.0, FACE_DARK.1, FACE_LIT.0, FACE_LIT.1] {
            v.push(("engraving on a face", ICE, face, 4.5));
        }
        for b in [BUTTON.0, BUTTON.1] {
            v.push(("arrow on a button", GLYPH, b, 4.5));
        }
        v
    }

    fn facet(&self, p: &Painter, pts: &[Pos2], lighting: f32, hot: bool, _info: FacetInfo) {
        let (light, dark) = if hot {
            FACE_HOT
        } else {
            (
                mix(FACE_DARK.0, FACE_LIT.0, lighting),
                mix(FACE_DARK.1, FACE_LIT.1, lighting),
            )
        };
        let r = bounds(pts);
        gradient_fan(p, pts, |q| mix(light, dark, along_light(q, r)));
        if hot {
            let mut closed = pts.to_vec();
            closed.push(pts[0]);
            p.add(Shape::line(closed, Stroke::new(1.6, ICE)));
        } else {
            rim(p, pts, RIM_LIGHT, RIM_DARK, 1.0);
        }
    }

    fn engraving(&self, hot: bool, _t: &Tokens) -> Vec<(Vec2, Color32)> {
        let main = if hot { ICE_HOT } else { ICE };
        vec![
            // the shadow inside the cut, up left
            (vec2(-0.7, -0.7), SHADOW),
            // the light on the far lip of the cut, down right
            (
                vec2(0.7, 0.7),
                Color32::from_rgba_unmultiplied(ICE.r(), ICE.g(), ICE.b(), 90),
            ),
            (Vec2::ZERO, main),
        ]
    }

    fn axis(&self, k: usize, _t: &Tokens) -> Color32 {
        [X, Y, Z][k.min(2)]
    }

    fn sphere(&self, p: &Painter, c: Pos2, r: f32) {
        p.circle_filled(c, r, BALL);
        p.circle_stroke(c, r, Stroke::new(0.8, BALL_RIM));
    }

    fn dot(&self, _t: &Tokens) -> Color32 {
        BALL
    }

    fn round_button(&self, p: &Painter, c: Pos2, r: f32, hot: bool) {
        let (top, bottom) = if hot { BUTTON_HOT } else { BUTTON };
        let rim_light = if hot { ICE } else { BUTTON_RIM_LIGHT };
        glass_round(p, c, r, (top, bottom), (GLOSS, 40), (rim_light, RIM_DARK));
    }

    fn arrow_button(&self, p: &Painter, pts: &[Pos2], tris: &[[usize; 3]], hot: bool) {
        let (top, bottom) = if hot { BUTTON_HOT } else { BUTTON };
        let r = bounds(pts);
        gradient_tris(p, pts, tris, |q| mix(top, bottom, along_light(q, r)));
        let rim_light = if hot { ICE } else { BUTTON_RIM_LIGHT };
        rim(p, pts, rim_light, RIM_DARK, 1.0);
    }

    fn glyph(&self, p: &Painter, lines: &[Vec<Pos2>], hot: bool) {
        let colour = if hot { ICE_HOT } else { GLYPH };
        for line in lines {
            // engraved: a dark cut up left, the stroke over it
            let shifted: Vec<Pos2> = line.iter().map(|q| *q + vec2(-0.5, -0.5)).collect();
            p.add(Shape::line(shifted, Stroke::new(1.6, SHADOW)));
            p.add(Shape::line(line.clone(), Stroke::new(1.6, colour)));
        }
    }
}

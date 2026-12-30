//! Dark timber: the cube as walnut boards (a few lines of grain on every face, a plank joint on
//! the front), words engraved in old gold, dark glass buttons with grey arrows. It follows what
//! the nine proposals of the classical-wood round have in common (`assets/cube-proposals-3`):
//! dark brown faces, engraving in `#c4a06a`, glass buttons with a tan rim, grey icons. It is
//! provisional until one of the proposals is chosen. Nothing in it is brighter than `#c8a868`.
//! The grain is placed from the number of the face, so it is the same every frame.

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2, vec2};

use super::obsidian::{BALL, BALL_RIM, X, Y, Z, along_light, bounds, glass_round, rgb, rim};
use super::skins::{FacetInfo, Skin, gradient_fan, gradient_tris, mix};
use crate::theme::Tokens;

const FACE_DARK: (Color32, Color32) = (rgb(0x4a2f1b), rgb(0x2f1c0e));
const FACE_LIT: (Color32, Color32) = (rgb(0x543520), rgb(0x3a2312));
const CHAMFER: Color32 = rgb(0x8a6a44);
const TINT: Color32 = rgb(0x6aa0b0);
const TINT_LINE: Color32 = rgb(0x8fbcc8);
const RIM_LIGHT: Color32 = rgb(0x8a6a44);
const RIM_DARK: Color32 = rgb(0x1a0f07);
const GRAIN: Color32 = rgb(0x20120a);
const JOINT: Color32 = rgb(0x160b05);
// the engraving: old gold in a dark cut
const GOLD: Color32 = rgb(0xc8a868);
const GOLD_HOT: Color32 = rgb(0xc0c8b8);
const CUT_SHADOW: Color32 = rgb(0x0e0703);
const BUTTON: (Color32, Color32) = (rgb(0x3a2c20), rgb(0x1c140d));
const BUTTON_HOT: (Color32, Color32) = (rgb(0x2d5a68), rgb(0x1b2f36));
const BUTTON_RIM_LIGHT: Color32 = rgb(0xa08a62);
const BUTTON_RIM_DARK: Color32 = rgb(0x0e0804);
const BUTTON_RIM_HOT: Color32 = rgb(0x7fb4c8);
const GLYPH: Color32 = rgb(0xa0aab4);
const GLYPH_HOT: Color32 = rgb(0xb8c8c8);
const GLOSS: Color32 = rgb(0xb8a888);

fn noise(seed: u64, i: u64) -> f32 {
    let mut z = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(i.wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(0x94D0_49BB_1331_11EB);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as f32) / ((1u64 << 24) as f32)
}

fn on_face(q: &[Pos2], u: f32, v: f32) -> Pos2 {
    q[0].lerp(q[1], u).lerp(q[3].lerp(q[2], u), v)
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// The grain of one face (long wavering lines along it) and the plank joint on the front.
fn grain(p: &Painter, q: &[Pos2], info: FacetInfo) {
    let seed = info.id as u64 + 7;
    for k in 0..7u64 {
        let v = (k as f32 + 0.5 + (noise(seed, k) - 0.5) * 0.6) / 7.0;
        let phase = noise(seed, 20 + k) * std::f32::consts::TAU;
        let line: Vec<Pos2> = (0..=8)
            .map(|j| {
                let u = j as f32 / 8.0;
                let wob = 0.025 * (u * 5.0 + phase).sin();
                on_face(q, 0.03 + 0.94 * u, (v + wob).clamp(0.02, 0.98))
            })
            .collect();
        p.add(Shape::line(
            line,
            Stroke::new(0.7, alpha(GRAIN, 60 + (noise(seed, 40 + k) * 50.0) as u8)),
        ));
    }
    if info.label == Some("FRONT") {
        let (a, b) = (on_face(q, 0.03, 0.5), on_face(q, 0.97, 0.5));
        p.line_segment([a, b], Stroke::new(1.0, alpha(JOINT, 170)));
    }
}

pub struct DarkTimber;

impl Skin for DarkTimber {
    fn palette(&self, _t: &Tokens) -> Vec<Color32> {
        vec![
            FACE_DARK.0,
            FACE_DARK.1,
            FACE_LIT.0,
            FACE_LIT.1,
            CHAMFER,
            TINT,
            TINT_LINE,
            RIM_LIGHT,
            RIM_DARK,
            GRAIN,
            JOINT,
            GOLD,
            GOLD_HOT,
            CUT_SHADOW,
            BUTTON.0,
            BUTTON.1,
            BUTTON_HOT.0,
            BUTTON_HOT.1,
            BUTTON_RIM_LIGHT,
            BUTTON_RIM_DARK,
            BUTTON_RIM_HOT,
            GLYPH,
            GLYPH_HOT,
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
            v.push(("engraving on a face", GOLD, face, 4.5));
        }
        for b in [BUTTON.0, BUTTON.1] {
            v.push(("arrow on a button", GLYPH, b, 4.5));
        }
        v
    }

    fn facet(&self, p: &Painter, pts: &[Pos2], lighting: f32, hot: bool, info: FacetInfo) {
        let face = info.label.is_some() && pts.len() == 4;
        let (mut light, mut dark) = (
            mix(FACE_DARK.0, FACE_LIT.0, lighting),
            mix(FACE_DARK.1, FACE_LIT.1, lighting),
        );
        if !face {
            light = mix(light, CHAMFER, 0.5);
            dark = mix(dark, CHAMFER, 0.15);
        }
        if hot {
            light = mix(light, TINT, 0.4);
            dark = mix(dark, TINT, 0.3);
        }
        let r = bounds(pts);
        gradient_fan(p, pts, |q| mix(light, dark, along_light(q, r)));
        if face {
            grain(p, pts, info);
        }
        if hot {
            let mut closed = pts.to_vec();
            closed.push(pts[0]);
            p.add(Shape::line(closed, Stroke::new(1.4, TINT_LINE)));
        } else {
            rim(p, pts, RIM_LIGHT, RIM_DARK, 1.0);
        }
    }

    fn engraving(&self, hot: bool, _t: &Tokens) -> Vec<(Vec2, Color32)> {
        vec![
            (vec2(-0.8, -0.8), CUT_SHADOW),
            (vec2(0.7, 0.7), alpha(GOLD, 70)),
            (Vec2::ZERO, if hot { GOLD_HOT } else { GOLD }),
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
        let (colours, rim_light) = if hot {
            (BUTTON_HOT, BUTTON_RIM_HOT)
        } else {
            (BUTTON, BUTTON_RIM_LIGHT)
        };
        glass_round(p, c, r, colours, (GLOSS, 34), (rim_light, BUTTON_RIM_DARK));
    }

    fn arrow_button(&self, p: &Painter, pts: &[Pos2], tris: &[[usize; 3]], hot: bool) {
        let (top, bottom) = if hot { BUTTON_HOT } else { BUTTON };
        let r = bounds(pts);
        gradient_tris(p, pts, tris, |q| mix(top, bottom, along_light(q, r)));
        let rim_light = if hot {
            BUTTON_RIM_HOT
        } else {
            BUTTON_RIM_LIGHT
        };
        rim(p, pts, rim_light, BUTTON_RIM_DARK, 1.0);
    }

    fn glyph(&self, p: &Painter, lines: &[Vec<Pos2>], hot: bool) {
        let colour = if hot { GLYPH_HOT } else { GLYPH };
        for line in lines {
            let shifted: Vec<Pos2> = line.iter().map(|q| *q + vec2(-0.5, -0.5)).collect();
            p.add(Shape::line(shifted, Stroke::new(1.6, BUTTON_RIM_DARK)));
            p.add(Shape::line(line.clone(), Stroke::new(1.6, colour)));
        }
    }
}

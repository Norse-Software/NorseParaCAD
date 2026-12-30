//! Grey cement: a matte concrete cube (aggregate speckle, a few hairline cracks, formwork boards
//! with tie holes on the front), words engraved into it, and dark grey glass buttons. Nothing in
//! it is brighter than `#a4a8ac`: on a screen that is dark everywhere else, a pale button is a
//! flash. The speckle is placed from the number of the face, in the face's own coordinates, so it
//! is the same every frame and turns with the cube.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, Vec2, vec2};

use super::obsidian::{BALL, BALL_RIM, X, Y, Z, along_light, bounds, glass_round, rgb, rim};
use super::skins::{FacetInfo, Skin, gradient_fan, gradient_tris, mix};
use crate::theme::Tokens;

// the faces, from the light corner (up left) to the dark corner: the pair of a face turned away
// from the light and the pair of a lit one
const FACE_DARK: (Color32, Color32) = (rgb(0x6a6e72), rgb(0x60646a));
const FACE_LIT: (Color32, Color32) = (rgb(0x7a7e82), rgb(0x6a6e72));
// the chamfers (edges and corners) catch more light, mostly up left
const CHAMFER: Color32 = rgb(0x9a9ea2);
// under the pointer: a cool ice-blue tint over the concrete
const TINT: Color32 = rgb(0x5aa0bc);
const TINT_LINE: Color32 = rgb(0x7fb4c8);
const RIM_LIGHT: Color32 = rgb(0x9a9ea2);
const RIM_DARK: Color32 = rgb(0x2a2d30);
// the texture
const SPECK_DARK: Color32 = rgb(0x2e3135);
const SPECK_LIGHT: Color32 = rgb(0x9ba0a4);
const CRACK: Color32 = rgb(0x2b2e31);
const BOARD_DARK: Color32 = rgb(0x2b2e31);
const BOARD_LIGHT: Color32 = rgb(0x8c9094);
// the engraving
const CUT_SHADOW: Color32 = rgb(0x1f2225);
const CUT_EDGE: Color32 = rgb(0xa0a4a8);
const GLYPH_INK: Color32 = rgb(0x0f1113);
const GLYPH_INK_HOT: Color32 = rgb(0x0c1e28);
// the glass buttons
const BUTTON: (Color32, Color32) = (rgb(0x2a2d31), rgb(0x1b1d20));
const BUTTON_HOT: (Color32, Color32) = (rgb(0x2d4a58), rgb(0x1b2c35));
const BUTTON_RIM_LIGHT: Color32 = rgb(0x5c6268);
const BUTTON_RIM_DARK: Color32 = rgb(0x0e0f11);
const BUTTON_RIM_HOT: Color32 = rgb(0x6aa0b8);
const GLYPH: Color32 = rgb(0x9aa4ae);
const GLYPH_HOT: Color32 = rgb(0xa8bac6);
const GLYPH_CUT: Color32 = rgb(0x0e0f11);
const GLOSS: Color32 = rgb(0x9aa4ac);

/// The most speckles on one face.
const SPECKLES: usize = 120;

/// A number from 0 to 1 that depends only on the two numbers given.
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

/// The place `(u, v)` (each 0 to 1) on a four-cornered face.
fn on_face(q: &[Pos2], u: f32, v: f32) -> Pos2 {
    let a = q[0].lerp(q[1], u);
    let b = q[3].lerp(q[2], u);
    a.lerp(b, v)
}

fn dot(mesh: &mut Mesh, at: Pos2, r: f32, colour: Color32) {
    let k = mesh.vertices.len() as u32;
    for d in [vec2(-r, 0.0), vec2(0.0, -r), vec2(r, 0.0), vec2(0.0, r)] {
        mesh.colored_vertex(at + d, colour);
    }
    mesh.add_triangle(k, k + 1, k + 2);
    mesh.add_triangle(k, k + 2, k + 3);
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// The aggregate, the cracks and (on the front) the formwork of one face.
fn texture(p: &Painter, q: &[Pos2], info: FacetInfo) {
    let seed = info.id as u64 + 1;
    let size = (q[0].distance(q[1]) + q[0].distance(q[3])) * 0.5;
    let r = (size / 70.0).clamp(0.35, 1.3);
    let mut mesh = Mesh::default();
    for i in 0..SPECKLES as u64 {
        let (u, v) = (
            0.03 + 0.94 * noise(seed, i * 4),
            0.03 + 0.94 * noise(seed, i * 4 + 1),
        );
        let big = noise(seed, i * 4 + 2);
        let dark = noise(seed, i * 4 + 3) < 0.6;
        let (c, a) = if dark {
            (SPECK_DARK, 70 + (big * 70.0) as u8)
        } else {
            (SPECK_LIGHT, 50 + (big * 50.0) as u8)
        };
        dot(
            &mut mesh,
            on_face(q, u, v),
            r * (0.6 + big * 0.9),
            with_alpha(c, a),
        );
    }
    p.add(Shape::mesh(mesh));
    // two hairline cracks, each a short wandering line
    for k in 0..2u64 {
        let s = seed * 31 + k;
        let (mut u, mut v) = (noise(s, 0) * 0.8 + 0.1, noise(s, 1) * 0.8 + 0.1);
        let mut heading = noise(s, 2) * std::f32::consts::TAU;
        let mut line = vec![on_face(q, u, v)];
        for j in 0..5u64 {
            heading += (noise(s, 10 + j) - 0.5) * 1.6;
            u = (u + heading.cos() * 0.07).clamp(0.02, 0.98);
            v = (v + heading.sin() * 0.07).clamp(0.02, 0.98);
            line.push(on_face(q, u, v));
        }
        p.add(Shape::line(line, Stroke::new(0.6, with_alpha(CRACK, 150))));
    }
    // the front keeps the marks of its formwork: two board joints and the tie holes
    if info.label == Some("FRONT") {
        for v in [0.2, 0.8] {
            let (a, b) = (on_face(q, 0.04, v), on_face(q, 0.96, v));
            p.line_segment([a, b], Stroke::new(0.8, with_alpha(BOARD_DARK, 130)));
            p.line_segment(
                [a + vec2(0.5, 0.7), b + vec2(0.5, 0.7)],
                Stroke::new(0.6, with_alpha(BOARD_LIGHT, 70)),
            );
        }
        for (u, v) in [(0.13, 0.2), (0.87, 0.2), (0.13, 0.8), (0.87, 0.8)] {
            let c = on_face(q, u, v);
            p.circle_filled(c, r * 1.8, with_alpha(BOARD_DARK, 150));
            p.circle_stroke(
                c + vec2(0.4, 0.5),
                r * 1.8,
                Stroke::new(0.5, with_alpha(BOARD_LIGHT, 70)),
            );
        }
    }
}

pub struct GreyCement;

impl Skin for GreyCement {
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
            SPECK_DARK,
            SPECK_LIGHT,
            CRACK,
            BOARD_DARK,
            BOARD_LIGHT,
            CUT_SHADOW,
            CUT_EDGE,
            GLYPH_INK,
            GLYPH_INK_HOT,
            BUTTON.0,
            BUTTON.1,
            BUTTON_HOT.0,
            BUTTON_HOT.1,
            BUTTON_RIM_LIGHT,
            BUTTON_RIM_DARK,
            BUTTON_RIM_HOT,
            GLYPH,
            GLYPH_HOT,
            GLYPH_CUT,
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
            v.push(("engraving on a face", GLYPH_INK, face, 3.0));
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
            // a chamfer: lighter than the faces it joins
            light = mix(light, CHAMFER, 0.55);
            dark = mix(dark, CHAMFER, 0.18);
        }
        if hot {
            light = mix(light, TINT, 0.4);
            dark = mix(dark, TINT, 0.3);
        }
        let r = bounds(pts);
        gradient_fan(p, pts, |q| mix(light, dark, along_light(q, r)));
        if face {
            texture(p, pts, info);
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
            // the shadow inside the cut, up left
            (vec2(-0.8, -0.8), CUT_SHADOW),
            // the light on the far lip of the cut, down right
            (vec2(0.8, 0.8), with_alpha(CUT_EDGE, 110)),
            (Vec2::ZERO, if hot { GLYPH_INK_HOT } else { GLYPH_INK }),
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
            p.add(Shape::line(shifted, Stroke::new(1.6, GLYPH_CUT)));
            p.add(Shape::line(line.clone(), Stroke::new(1.6, colour)));
        }
    }
}

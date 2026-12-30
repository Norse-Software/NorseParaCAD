//! Match the look: the cube and its buttons dressed like the rest of the interface, from the
//! theme's tokens, so it follows every look and the dark or the light mode. It is made the way
//! the cards and the ribbon are: flat fills of the surface colours (a facet a shade lighter the
//! more it faces the light), one hairline edge of the strong border on every facet and button,
//! the words in the app's font (medium, the small text size) with no engraving, the face or button
//! under the pointer in the soft accent with an accent edge, and a soft shadow under it all like a
//! popup's. In a light mode it is a pale cube with dark words; in a dark mode it is the raised
//! grey of the buttons, never brighter than `#d0d0d0` (on a screen that is dark everywhere else, a
//! white face is a flash).

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2, vec2};

use super::skins::{FacetInfo, Skin, circle_points, mix};
use crate::theme::{Tokens, mix as over, stroke};

/// The brightest a channel of a colour of the dark cube may be.
pub const DARK_CAP: u8 = 0xD0;
/// The brightest a channel of an axis may be in a dark mode: its letter is a step lighter.
const AXIS_CAP: u8 = 0xB4;

/// `c` scaled down until no channel is over `cap` (the hue stays).
fn calm(c: Color32, cap: u8) -> Color32 {
    let top = c.r().max(c.g()).max(c.b());
    if top <= cap {
        return c;
    }
    let k = f32::from(cap) / f32::from(top);
    let f = |v: u8| (f32::from(v) * k).floor() as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// Every colour of the cube in one look and mode.
#[derive(Debug, Clone, Copy)]
pub struct Colours {
    /// The fills turned away from the light and those facing it: (a face, a chamfer: the edges
    /// and corners between the faces, a step darker so the faces stand out).
    pub face_dark: (Color32, Color32),
    pub face_lit: (Color32, Color32),
    /// The face and the chamfer under the pointer: the soft accent.
    pub face_hot: (Color32, Color32),
    /// The words on the faces, and under the pointer.
    pub ink: Color32,
    pub ink_hot: Color32,
    /// The hairline round every facet and button.
    pub edge: Color32,
    /// The outline of a face or a button under the pointer.
    pub rim_hot: Color32,
    pub button: Color32,
    pub button_hot: Color32,
    pub glyph: Color32,
    pub glyph_hot: Color32,
    pub axes: [Color32; 3],
    pub ball: Color32,
    pub ball_rim: Color32,
    /// The soft shadow under the cube and a round button (the popups' shadow).
    pub drop: Color32,
}

impl Colours {
    /// The cube's colours for the interface's tokens.
    pub fn of(t: &Tokens) -> Colours {
        let accent = t.accent;
        if t.dark() {
            let c = |x: Color32| calm(x, DARK_CAP);
            Colours {
                face_dark: (t.raised, t.surface),
                face_lit: (t.hover, t.raised),
                face_hot: (over(accent, 0.30, t.raised), over(accent, 0.22, t.surface)),
                ink: c(t.text),
                ink_hot: c(t.text_strong),
                edge: c(t.border_strong),
                rim_hot: c(accent),
                button: t.raised,
                button_hot: over(accent, 0.30, t.raised),
                glyph: c(t.text_muted),
                glyph_hot: c(t.text),
                axes: [t.danger, t.success, t.info].map(|x| calm(x, AXIS_CAP)),
                ball: c(t.text_muted),
                ball_rim: t.base,
                drop: t.shadow_popup,
            }
        } else {
            Colours {
                face_dark: (t.surface, t.well),
                face_lit: (t.raised, t.surface),
                face_hot: (over(accent, 0.14, t.raised), over(accent, 0.20, t.surface)),
                ink: t.text,
                ink_hot: t.text_strong,
                edge: t.border_strong,
                rim_hot: accent,
                button: t.raised,
                button_hot: over(accent, 0.14, t.raised),
                glyph: t.text_muted,
                glyph_hot: t.text_strong,
                axes: [t.danger, t.success, t.info],
                ball: t.text_muted,
                ball_rim: t.raised,
                drop: t.shadow_popup,
            }
        }
    }

    /// Every colour, for the tests.
    pub fn all(&self) -> Vec<Color32> {
        let mut v = vec![
            self.face_dark.0,
            self.face_dark.1,
            self.face_lit.0,
            self.face_lit.1,
            self.face_hot.0,
            self.face_hot.1,
            self.ink,
            self.ink_hot,
            self.edge,
            self.rim_hot,
            self.button,
            self.button_hot,
            self.glyph,
            self.glyph_hot,
            self.ball,
            self.ball_rim,
        ];
        v.extend(self.axes);
        v
    }
}

/// The colours for what the painter's context is dressed in.
fn now(p: &Painter) -> Colours {
    Colours::of(&crate::theme::tokens(p.ctx()))
}

/// A closed hairline round `pts`.
fn outline(p: &Painter, pts: &[Pos2], s: Stroke) {
    p.add(Shape::closed_line(pts.to_vec(), s));
}

pub struct MatchLook;

impl Skin for MatchLook {
    fn palette(&self, t: &Tokens) -> Vec<Color32> {
        Colours::of(t).all()
    }

    fn contrast_pairs(&self, t: &Tokens) -> Vec<(&'static str, Color32, Color32, f64)> {
        let c = Colours::of(t);
        let mut v = Vec::new();
        for face in [c.face_dark.0, c.face_dark.1, c.face_lit.0, c.face_lit.1] {
            v.push(("word on a face", c.ink, face, 4.5));
        }
        for face in [c.face_hot.0, c.face_hot.1] {
            v.push(("word on the face under the pointer", c.ink_hot, face, 4.5));
        }
        v.push(("arrow on a button", c.glyph, c.button, 4.5));
        v.push((
            "arrow on the button under the pointer",
            c.glyph_hot,
            c.button_hot,
            4.5,
        ));
        v
    }

    fn app_font(&self) -> bool {
        true
    }

    fn backdrop(&self, p: &Painter, hull: &[Pos2]) {
        // a popup's soft shadow: the outline a little lower, twice, the outer one fainter
        let c = now(p);
        for (dy, grow, alpha) in [(2.5, 1.5, 0.45), (1.5, 0.5, 0.6)] {
            let mid = hull.iter().fold(Vec2::ZERO, |s, q| s + q.to_vec2()) / hull.len() as f32;
            let pts: Vec<Pos2> = hull
                .iter()
                .map(|q| {
                    let out = (q.to_vec2() - mid).normalized() * grow;
                    *q + out + vec2(0.0, dy)
                })
                .collect();
            p.add(Shape::convex_polygon(
                pts,
                c.drop.gamma_multiply(alpha),
                Stroke::NONE,
            ));
        }
    }

    fn facet(&self, p: &Painter, pts: &[Pos2], lighting: f32, hot: bool, info: FacetInfo) {
        let c = now(p);
        let face = info.label.is_some();
        let pick = |x: (Color32, Color32)| if face { x.0 } else { x.1 };
        let fill = if hot {
            pick(c.face_hot)
        } else {
            mix(pick(c.face_dark), pick(c.face_lit), lighting)
        };
        p.add(Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
        if hot {
            outline(p, pts, Stroke::new(1.5, c.rim_hot));
        } else {
            outline(p, pts, Stroke::new(stroke::HAIRLINE, c.edge));
        }
    }

    fn engraving(&self, hot: bool, t: &Tokens) -> Vec<(Vec2, Color32)> {
        let c = Colours::of(t);
        vec![(Vec2::ZERO, if hot { c.ink_hot } else { c.ink })]
    }

    fn axis(&self, k: usize, t: &Tokens) -> Color32 {
        Colours::of(t).axes[k.min(2)]
    }

    fn sphere(&self, p: &Painter, centre: Pos2, r: f32) {
        let c = now(p);
        p.circle_filled(centre, r, c.ball);
        p.circle_stroke(centre, r, Stroke::new(0.8, c.ball_rim));
    }

    fn dot(&self, t: &Tokens) -> Color32 {
        Colours::of(t).ball
    }

    fn round_button(&self, p: &Painter, centre: Pos2, r: f32, hot: bool) {
        let c = now(p);
        p.circle_filled(centre + vec2(0.0, 1.0), r + 0.5, c.drop.gamma_multiply(0.5));
        let fill = if hot { c.button_hot } else { c.button };
        let ring = circle_points(centre, r, 32);
        p.add(Shape::convex_polygon(ring.clone(), fill, Stroke::NONE));
        let edge = if hot {
            Stroke::new(1.5, c.rim_hot)
        } else {
            Stroke::new(stroke::HAIRLINE, c.edge)
        };
        outline(p, &ring, edge);
    }

    fn arrow_button(&self, p: &Painter, pts: &[Pos2], tris: &[[usize; 3]], hot: bool) {
        let c = now(p);
        let fill = if hot { c.button_hot } else { c.button };
        super::skins::gradient_tris(p, pts, tris, |_| fill);
        let edge = if hot {
            Stroke::new(1.5, c.rim_hot)
        } else {
            Stroke::new(stroke::HAIRLINE, c.edge)
        };
        outline(p, pts, edge);
    }

    fn glyph(&self, p: &Painter, lines: &[Vec<Pos2>], hot: bool) {
        let c = now(p);
        let colour = if hot { c.glyph_hot } else { c.glyph };
        for line in lines {
            p.add(Shape::line(line.clone(), Stroke::new(1.5, colour)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_keeps_the_hue_and_caps_every_channel() {
        let c = calm(Color32::from_rgb(0xFF, 0x78, 0x82), 0xB4);
        assert_eq!(c.r(), 0xB4);
        assert!(c.g() < c.b() && c.b() < c.r());
        let low = Color32::from_rgb(0x20, 0x30, 0x40);
        assert_eq!(calm(low, 0xD0), low);
    }
}

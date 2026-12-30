//! The axes at the cube's corner and in the corner of the view, and where their letters go: just
//! past the tip of their own arrow, turned aside or moved out when that place is under an arrow,
//! a head, the ball where the axes meet or another letter. The letters are painted last, each on
//! a small round card in the interface's colours, so nothing is ever drawn over them and they
//! read on any face of the cube and on any model.

use eframe::egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Vec2, vec2};

use super::skins::{CubeStyle, mix};
use crate::theme::{self, Tokens};

/// The names of the axes.
pub const NAMES: [&str; 3] = ["X", "Y", "Z"];

/// The size of the cube's axis letters and the radius of the card under each.
pub const CUBE_LETTER: f32 = theme::text::SMALL;
pub const CUBE_BADGE: f32 = 7.5;
/// The same for the triad in the corner of the view.
pub const TRIAD_LETTER: f32 = theme::text::CAPTION;
pub const TRIAD_BADGE: f32 = 6.5;
/// The least room between a letter's card and anything it must not touch.
pub const GAP: f32 = 1.5;

/// One axis as painted: its shaft, its head and the square its letter (with the card) takes.
#[derive(Debug, Clone, Copy)]
pub struct AxisMark {
    /// 0 x, 1 y, 2 z.
    pub k: usize,
    pub name: &'static str,
    pub shaft: [Pos2; 2],
    /// Half the width of the painted shaft.
    pub half_width: f32,
    /// The head, a triangle (all three points at the tip when the axis has none).
    pub head: [Pos2; 3],
    /// The square of the letter's card.
    pub letter: Rect,
}

impl AxisMark {
    /// The middle of the letter.
    pub fn centre(&self) -> Pos2 {
        self.letter.center()
    }
}

/// The colours of the cards and letters: the interface's own, or (for a style with colours of
/// its own, a dark glass, cement or wood) those of the same look's dark mode, which sit with it.
fn card_tokens(t: &Tokens, style: CubeStyle) -> Tokens {
    if style.follows_the_look() || t.dark() {
        *t
    } else {
        Tokens::of_dark(t.look, true)
    }
}

/// The colour of a letter's card.
pub fn card_fill(t: &Tokens, style: CubeStyle) -> Color32 {
    card_tokens(t, style)
        .overlay
        .gamma_multiply(theme::CARD_OPACITY)
}

/// The colour of an axis letter: the axis' own colour, moved towards the strongest text of the
/// look until it has 4.5:1 on its card (in a dark mode a step lighter, in a light one darker).
pub fn letter_colour(t: &Tokens, style: CubeStyle, axis: Color32) -> Color32 {
    let c = card_tokens(t, style);
    readable(axis, c.overlay, c.text, 4.5)
}

/// `ink` moved towards `toward` by the least share that gives `need`:1 on `ground`.
pub fn readable(ink: Color32, ground: Color32, toward: Color32, need: f64) -> Color32 {
    for i in 0..=20 {
        let c = mix(ink, toward, i as f32 / 20.0);
        if crate::crisp::contrast(c, ground) >= need {
            return c;
        }
    }
    toward
}

/// The app's font at `size`, in its medium weight when the window has it (as the ribbon's).
pub fn font(p: &Painter, size: f32) -> FontId {
    let medium = FontFamily::Name(crate::fonts::MEDIUM.into());
    let has = p
        .ctx()
        .fonts(|f| f.definitions().families.contains_key(&medium));
    FontId::new(
        size,
        if has {
            medium
        } else {
            FontFamily::Proportional
        },
    )
}

/// Paint the letters on their cards (after everything else).
pub fn paint_letters(
    p: &Painter,
    marks: &[AxisMark],
    size: f32,
    t: &Tokens,
    style: CubeStyle,
    axis: impl Fn(usize) -> Color32,
) {
    let c = card_tokens(t, style);
    let fill = card_fill(t, style);
    let edge = Stroke::new(theme::stroke::HAIRLINE, c.border_strong);
    let id = font(p, size);
    for m in marks {
        let r = m.letter.width() / 2.0 - 0.5;
        let centre = snap(p, m.centre());
        p.circle(centre, r, fill, edge);
        let ink = letter_colour(t, style, axis(m.k));
        let galley = p.layout_no_wrap(m.name.to_owned(), id.clone(), ink);
        // the middle of what is inked, not of the line (a capital sits high in its line)
        let mid = galley.mesh_bounds.center().to_vec2();
        p.galley(snap(p, centre - mid), galley, ink);
    }
}

/// A point on a whole physical pixel.
fn snap(p: &Painter, q: Pos2) -> Pos2 {
    let ppp = p.ctx().pixels_per_point();
    Pos2::new((q.x * ppp).round() / ppp, (q.y * ppp).round() / ppp)
}

/// Something a letter must keep clear of.
#[derive(Clone, Copy)]
pub enum Obstacle {
    /// A segment and half its width.
    Segment(Pos2, Pos2, f32),
    Triangle([Pos2; 3]),
    Circle(Pos2, f32),
}

impl Obstacle {
    fn clear_of(&self, r: Rect) -> bool {
        match *self {
            Obstacle::Segment(a, b, half) => segment_to_rect(a, b, r) >= half + GAP,
            Obstacle::Triangle(t) => !triangle_meets_rect(t, r.expand(GAP)),
            Obstacle::Circle(c, rad) => {
                let q = c.clamp(r.min, r.max);
                (q - c).length() >= rad + GAP
            }
        }
    }
}

/// Place each letter: past its own tip along its axis, else turned aside or moved further out,
/// the nearest place that touches no arrow, no other letter and nothing in `more`, and stays in
/// `bounds`; a place on something in `soft` costs its points of distance more (the cube, the
/// buttons round it: a letter goes beside them when it can). `centre` is where to put a letter of an axis
/// that points straight at the eye (it then goes out from there).
pub fn place(
    marks: &mut [AxisMark],
    badge: f32,
    more: &[Obstacle],
    soft: &[(Obstacle, f32)],
    bounds: Rect,
    centre: Pos2,
) {
    let mut fixed: Vec<Obstacle> = more.to_vec();
    for m in marks.iter() {
        fixed.push(Obstacle::Segment(m.shaft[0], m.shaft[1], m.half_width));
        if m.head[0] != m.head[1] {
            fixed.push(Obstacle::Triangle(m.head));
        }
    }
    // the longest first: a short axis can more easily go elsewhere
    let mut order: Vec<usize> = (0..marks.len()).collect();
    let len = |m: &AxisMark| (m.shaft[1] - m.shaft[0]).length();
    order.sort_by(|a, b| len(&marks[*b]).total_cmp(&len(&marks[*a])));
    let inner = bounds.shrink(2.0);
    let mut placed: Vec<Rect> = Vec::new();
    for i in order {
        let m = marks[i];
        let tip = m.head[0];
        let mut u = tip - m.shaft[0];
        if u.length() < 4.0 {
            u = tip - centre;
        }
        if u.length() < 1.0 {
            u = vec2(-1.0, -1.0);
        }
        let u = u.normalized();
        let mut best: Option<(f32, Rect)> = None;
        let mut fallback: Option<(f32, Rect)> = None;
        for di in 0..64 {
            let d = badge + GAP + di as f32 * 1.5;
            for ai in 0..=24 {
                // 0, +15, -15, +30 ... degrees
                let deg = ((ai + 1) / 2) as f32 * 15.0 * if ai % 2 == 1 { 1.0 } else { -1.0 };
                let mut cost = d + 0.12 * deg.abs();
                if best.is_some_and(|b| b.0 <= cost) {
                    continue;
                }
                let a = deg.to_radians();
                let dir = vec2(u.x * a.cos() - u.y * a.sin(), u.x * a.sin() + u.y * a.cos());
                let r = Rect::from_center_size(tip + dir * d, Vec2::splat(2.0 * badge));
                if !inner.contains_rect(r) {
                    continue;
                }
                cost += soft
                    .iter()
                    .filter(|(o, _)| !o.clear_of(r))
                    .map(|(_, c)| c)
                    .sum::<f32>();
                if best.is_some_and(|b| b.0 <= cost) {
                    continue;
                }
                if fallback.is_none_or(|f| f.0 > cost) {
                    fallback = Some((cost, r));
                }
                let clear = fixed.iter().all(|o| o.clear_of(r))
                    && placed.iter().all(|q| !q.expand(GAP).intersects(r));
                if clear {
                    best = Some((cost, r));
                }
            }
        }
        let r = best.or(fallback).map_or(
            Rect::from_center_size(tip + u * (badge + GAP), Vec2::splat(2.0 * badge)),
            |b| b.1,
        );
        marks[i].letter = r;
        placed.push(r);
    }
}

/// The distance from the segment `a b` to the rectangle `r` (0 when they meet).
pub fn segment_to_rect(a: Pos2, b: Pos2, r: Rect) -> f32 {
    if segment_meets_rect(a, b, r) {
        return 0.0;
    }
    let to_rect = |p: Pos2| (p.clamp(r.min, r.max) - p).length();
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    corners
        .iter()
        .map(|c| point_to_segment(*c, a, b))
        .chain([to_rect(a), to_rect(b)])
        .fold(f32::INFINITY, f32::min)
}

fn point_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 < 1e-9 {
        0.0
    } else {
        ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
    };
    (a + ab * t - p).length()
}

/// Whether the segment `a b` meets the rectangle `r` (Liang-Barsky clipping).
pub fn segment_meets_rect(a: Pos2, b: Pos2, r: Rect) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-d.x, a.x - r.min.x),
        (d.x, r.max.x - a.x),
        (-d.y, a.y - r.min.y),
        (d.y, r.max.y - a.y),
    ] {
        if p.abs() < 1e-9 {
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

/// Whether the triangle `t` and the rectangle `r` share a point.
pub fn triangle_meets_rect(t: [Pos2; 3], r: Rect) -> bool {
    if t.iter().any(|p| r.contains(*p)) {
        return true;
    }
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    if corners.iter().any(|c| in_triangle(t, *c)) {
        return true;
    }
    (0..3).any(|i| segment_meets_rect(t[i], t[(i + 1) % 3], r))
}

fn in_triangle(t: [Pos2; 3], p: Pos2) -> bool {
    let s = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn a_segment_through_a_box_meets_it_and_one_beside_it_does_not() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        assert!(segment_meets_rect(pos2(-5.0, 5.0), pos2(15.0, 5.0), r));
        assert!(!segment_meets_rect(pos2(-5.0, 12.0), pos2(15.0, 12.0), r));
        assert!((segment_to_rect(pos2(-5.0, 12.0), pos2(15.0, 12.0), r) - 2.0).abs() < 1e-4);
        let t = [pos2(-5.0, -5.0), pos2(20.0, -5.0), pos2(-5.0, 20.0)];
        assert!(triangle_meets_rect(t, r));
        let far = [pos2(30.0, 30.0), pos2(40.0, 30.0), pos2(30.0, 40.0)];
        assert!(!triangle_meets_rect(far, r));
    }
}

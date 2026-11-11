//! The icons this program needed and the old one did not have, drawn in the old one's manner.

use crate::{Cap, Cmd, Icon, Join, Op, Rgba, Stroke, tone};

pub mod builder {
    use super::*;

    /// A tone with an alpha, as the old drawing code writes a translucent face.
    pub fn alpha(c: Rgba, a: u8) -> Rgba {
        [c[0], c[1], c[2], a]
    }

    fn stroke(color: Rgba, width: f32, cap: Cap) -> Stroke {
        Stroke {
            color,
            width,
            cap,
            join: Join::Round,
            dash: None,
        }
    }

    pub fn path_of(pts: &[(f32, f32)], closed: bool) -> Vec<Cmd> {
        let mut v = Vec::with_capacity(pts.len() + 1);
        for (i, (x, y)) in pts.iter().enumerate() {
            v.push(if i == 0 {
                Cmd::Move(*x, *y)
            } else {
                Cmd::Line(*x, *y)
            });
        }
        if closed && let Some((x, y)) = pts.first() {
            v.push(Cmd::Line(*x, *y));
        }
        v
    }

    /// A translucent face with a silver outline: the old set's `_face`.
    pub fn face(pts: &[(f32, f32)], tone: Rgba, a: u8) -> Op {
        Op {
            path: path_of(pts, true),
            closed: true,
            fill: Some(alpha(tone, a)),
            stroke: Some(Stroke {
                color: tone::LINE,
                width: 1.5,
                cap: Cap::Square,
                join: Join::Round,
                dash: None,
            }),
        }
    }

    /// A face with no outline.
    pub fn fill(pts: &[(f32, f32)], tone: Rgba, a: u8) -> Op {
        Op {
            path: path_of(pts, true),
            closed: true,
            fill: Some(alpha(tone, a)),
            stroke: None,
        }
    }

    pub fn line(a: (f32, f32), b: (f32, f32), tone: Rgba, w: f32) -> Op {
        Op {
            path: path_of(&[a, b], false),
            closed: false,
            fill: None,
            stroke: Some(stroke(tone, w, Cap::Round)),
        }
    }

    pub fn dashed(a: (f32, f32), b: (f32, f32), tone: Rgba, w: f32) -> Op {
        let mut o = line(a, b, tone, w);
        if let Some(s) = o.stroke.as_mut() {
            s.dash = Some(vec![2.4 * w, 2.0 * w]);
        }
        o
    }

    pub fn poly(pts: &[(f32, f32)], tone: Rgba, w: f32) -> Op {
        Op {
            path: path_of(pts, false),
            closed: false,
            fill: None,
            stroke: Some(stroke(tone, w, Cap::Round)),
        }
    }

    /// A closed outline with no fill.
    pub fn outline(pts: &[(f32, f32)], tone: Rgba, w: f32) -> Op {
        Op {
            path: path_of(pts, true),
            closed: true,
            fill: None,
            stroke: Some(stroke(tone, w, Cap::Round)),
        }
    }

    pub fn rect(x: f32, y: f32, w: f32, h: f32, tone: Rgba, a: Option<u8>, line_w: f32) -> Op {
        Op {
            path: path_of(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true),
            closed: true,
            fill: a.map(|a| alpha(tone, a)),
            stroke: Some(stroke(tone::LINE, line_w, Cap::Square)),
        }
    }

    /// Four cubic curves round an ellipse, as Qt makes one.
    fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Cmd> {
        let (kx, ky) = (0.552_284_8 * rx, 0.552_284_8 * ry);
        vec![
            Cmd::Move(cx + rx, cy),
            Cmd::Cubic(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry),
            Cmd::Cubic(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy),
            Cmd::Cubic(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry),
            Cmd::Cubic(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy),
        ]
    }

    pub fn circle(cx: f32, cy: f32, r: f32, tone: Rgba, a: Option<u8>, w: f32) -> Op {
        ellipse(cx, cy, r, r, tone, a, w)
    }

    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, tone: Rgba, a: Option<u8>, w: f32) -> Op {
        Op {
            path: ellipse_path(cx, cy, rx, ry),
            closed: true,
            fill: a.map(|a| alpha(tone, a)),
            stroke: Some(stroke(
                if a.is_some() { tone::LINE } else { tone },
                w,
                Cap::Round,
            )),
        }
    }

    /// Two ellipses, one in the other, filled between: a ring.
    #[allow(clippy::too_many_arguments)]
    pub fn ring(
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        inner_rx: f32,
        inner_ry: f32,
        tone: Rgba,
        a: u8,
        w: f32,
    ) -> Op {
        let mut path = ellipse_path(cx, cy, rx, ry);
        path.extend(ellipse_path(cx, cy, inner_rx, inner_ry));
        Op {
            path,
            closed: true,
            fill: Some(alpha(tone, a)),
            stroke: Some(stroke(tone::LINE, w, Cap::Round)),
        }
    }

    /// A solid dot.
    pub fn dot(cx: f32, cy: f32, r: f32, tone: Rgba) -> Op {
        Op {
            path: ellipse_path(cx, cy, r, r),
            closed: true,
            fill: Some(tone),
            stroke: None,
        }
    }

    /// An arc of a circle from one angle to another (degrees; 0 is to the right and 90 is up).
    pub fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32, tone: Rgba, w: f32) -> Op {
        earc(cx, cy, r, r, from, to, tone, w)
    }

    /// An arc of an ellipse.
    #[allow(clippy::too_many_arguments)]
    pub fn earc(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32, tone: Rgba, w: f32) -> Op {
        let steps = ((to - from).abs() / 90.0).ceil().max(1.0) as usize;
        let step = (to - from) / steps as f32;
        let mut path = Vec::new();
        let a = from.to_radians();
        path.push(Cmd::Move(cx + rx * a.cos(), cy - ry * a.sin()));
        for i in 0..steps {
            let a0 = (from + step * i as f32).to_radians();
            let a1 = (from + step * (i + 1) as f32).to_radians();
            let k = 4.0 / 3.0 * ((a1 - a0) / 4.0).tan();
            let (x0, y0) = (cx + rx * a0.cos(), cy - ry * a0.sin());
            let (x1, y1) = (cx + rx * a1.cos(), cy - ry * a1.sin());
            // the slope of the curve at each end of this piece
            let t0 = (-rx * a0.sin(), -ry * a0.cos());
            let t1 = (-rx * a1.sin(), -ry * a1.cos());
            path.push(Cmd::Cubic(
                x0 + k * t0.0,
                y0 + k * t0.1,
                x1 - k * t1.0,
                y1 - k * t1.1,
                x1,
                y1,
            ));
        }
        Op {
            path,
            closed: false,
            fill: None,
            stroke: Some(stroke(tone, w, Cap::Round)),
        }
    }

    /// Any path, filled with a translucent tone and outlined in silver.
    pub fn shape(path: Vec<Cmd>, tone: Rgba, a: u8) -> Op {
        Op {
            path,
            closed: true,
            fill: Some(alpha(tone, a)),
            stroke: Some(Stroke {
                color: tone::LINE,
                width: 1.5,
                cap: Cap::Square,
                join: Join::Round,
                dash: None,
            }),
        }
    }

    /// A line with a head at its end, as the old set's `_arrow`.
    pub fn arrow(a: (f32, f32), b: (f32, f32), tone: Rgba, w: f32, head: f32) -> Vec<Op> {
        let ang = (b.1 - a.1).atan2(b.0 - a.0);
        let h = |d: f32| (b.0 - head * (ang + d).cos(), b.1 - head * (ang + d).sin());
        vec![
            line(a, b, tone, w),
            fill(&[b, h(-0.45), h(0.45)], tone, 255),
        ]
    }

    /// A little block seen from a corner: the old set's `_block`.
    pub fn block(x: f32, y: f32, w: f32, h: f32, depth: f32, top: Rgba, side: Rgba) -> Vec<Op> {
        vec![
            face(
                &[
                    (x, y + depth),
                    (x + w, y + depth),
                    (x + w, y + depth + h),
                    (x, y + depth + h),
                ],
                side,
                90,
            ),
            face(
                &[
                    (x, y + depth),
                    (x + depth, y),
                    (x + w + depth, y),
                    (x + w, y + depth),
                ],
                top,
                150,
            ),
            face(
                &[
                    (x + w, y + depth),
                    (x + w + depth, y),
                    (x + w + depth, y + h),
                    (x + w, y + depth + h),
                ],
                side,
                60,
            ),
        ]
    }
}

use builder::*;
use tone::{ACCENT, GREEN, LINE, RED, SOLID, WARM};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// A document page with its corner folded: the base of the file icons.
fn page(tone: Rgba) -> Vec<Op> {
    vec![
        face(
            &[
                (5.5, 3.0),
                (13.0, 3.0),
                (17.0, 7.0),
                (17.0, 21.0),
                (5.5, 21.0),
            ],
            tone,
            60,
        ),
        poly(&[(13.0, 3.0), (13.0, 7.0), (17.0, 7.0)], LINE, 1.5),
    ]
}

/// A small isometric block for assembly icons.
fn cube(cx: f32, cy: f32, s: f32, h: f32, top: Rgba, side: Rgba) -> Vec<Op> {
    let t = [
        (cx, cy - h - s * 0.5),
        (cx + s, cy - h),
        (cx, cy - h + s * 0.5),
        (cx - s, cy - h),
    ];
    let l = [
        (cx - s, cy - h),
        (cx, cy - h + s * 0.5),
        (cx, cy + s * 0.5),
        (cx - s, cy),
    ];
    let r = [
        (cx + s, cy - h),
        (cx, cy - h + s * 0.5),
        (cx, cy + s * 0.5),
        (cx + s, cy),
    ];
    vec![face(&l, side, 70), face(&r, side, 110), face(&t, top, 150)]
}

/// The new icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    // ---- part and sketch
    add(
        "cone",
        vec![
            face(&[(12.0, 3.5), (19.0, 17.5), (5.0, 17.5)], SOLID, 110),
            earc(12.0, 17.5, 7.0, 2.8, 180.0, 360.0, LINE, 1.5),
            earc(12.0, 17.5, 7.0, 2.8, 0.0, 180.0, ACCENT, 1.2),
        ],
    );
    add(
        "torus",
        vec![
            ring(12.0, 12.5, 9.0, 6.0, 4.0, 2.2, SOLID, 110, 1.5),
            earc(12.0, 12.5, 6.4, 4.0, 200.0, 340.0, ACCENT, 1.0),
        ],
    );
    add(
        "appearance",
        vec![
            circle(11.0, 12.0, 7.5, SOLID, Some(110), 1.5),
            arc(11.0, 12.0, 4.6, 110.0, 190.0, tone::LINE, 1.4),
            dot(16.8, 16.5, 2.1, WARM),
            dot(19.2, 11.0, 1.7, GREEN),
            dot(17.2, 6.4, 1.5, ACCENT),
        ],
    );
    add(
        "properties",
        vec![
            face(
                &[(4.5, 4.0), (19.5, 4.0), (19.5, 20.0), (4.5, 20.0)],
                SOLID,
                55,
            ),
            line((7.5, 8.5), (10.0, 8.5), ACCENT, 1.6),
            line((12.0, 8.5), (17.0, 8.5), LINE, 1.6),
            line((7.5, 12.0), (10.0, 12.0), ACCENT, 1.6),
            line((12.0, 12.0), (17.0, 12.0), LINE, 1.6),
            line((7.5, 15.5), (10.0, 15.5), ACCENT, 1.6),
            line((12.0, 15.5), (15.0, 15.5), LINE, 1.6),
        ],
    );
    add(
        "mass",
        vec![
            arc(12.0, 7.0, 3.2, 20.0, 160.0, LINE, 1.7),
            face(
                &[(7.5, 8.0), (16.5, 8.0), (20.0, 20.0), (4.0, 20.0)],
                SOLID,
                120,
            ),
            line((9.5, 14.0), (14.5, 14.0), tone::ACCENT, 1.5),
            line((12.0, 11.8), (12.0, 16.2), tone::ACCENT, 1.5),
        ],
    );
    add(
        "rule",
        vec![
            face(
                &[(8.0, 4.0), (13.0, 8.0), (8.0, 12.0), (3.0, 8.0)],
                WARM,
                90,
            ),
            outline(
                &[(14.5, 15.0), (21.0, 15.0), (21.0, 20.0), (14.5, 20.0)],
                LINE,
                1.5,
            ),
            poly(&[(8.0, 12.0), (8.0, 17.5), (13.0, 17.5)], ACCENT, 1.6),
            fill(&[(14.0, 17.5), (11.4, 16.0), (11.4, 19.0)], ACCENT, 255),
            line((13.0, 8.0), (18.0, 8.0), ACCENT, 1.6),
            line((18.0, 8.0), (18.0, 14.0), ACCENT, 1.6),
        ],
    );
    add(
        "project",
        vec![
            face(
                &[(3.5, 14.0), (12.0, 10.5), (20.5, 14.0), (12.0, 18.5)],
                SOLID,
                70,
            ),
            face(
                &[(7.0, 3.5), (13.0, 3.5), (13.0, 8.0), (7.0, 8.0)],
                ACCENT,
                100,
            ),
            dashed((7.0, 8.0), (9.4, 13.0), WARM, 1.4),
            dashed((13.0, 8.0), (13.0, 12.6), WARM, 1.4),
            line((9.4, 13.0), (13.0, 12.6), WARM, 2.0),
        ],
    );
    add(
        "construction",
        vec![
            dashed((4.0, 17.0), (20.0, 7.0), ACCENT, 1.7),
            dot(4.0, 17.0, 1.9, ACCENT),
            dot(20.0, 7.0, 1.9, ACCENT),
            dot(12.0, 12.0, 1.3, LINE),
        ],
    );
    add(
        "ellipse",
        vec![
            ellipse(12.0, 12.0, 9.0, 5.5, LINE, None, 1.7),
            dot(12.0, 12.0, 1.5, ACCENT),
            dot(21.0, 12.0, 1.5, ACCENT),
            dot(12.0, 6.5, 1.5, ACCENT),
        ],
    );

    // ---- assembly
    add("assembly", {
        let mut o = cube(8.0, 15.0, 5.0, 4.0, ACCENT, SOLID);
        o.extend(cube(16.0, 11.0, 5.0, 4.0, WARM, SOLID));
        o
    });
    add("place", {
        let mut o = cube(11.0, 18.0, 6.0, 4.5, ACCENT, SOLID);
        o.extend(arrow((11.0, 2.5), (11.0, 8.5), WARM, 1.9, 3.2));
        o.push(dot(19.0, 5.0, 2.6, GREEN));
        o.push(line((19.0, 3.4), (19.0, 6.6), tone::LINE, 1.3));
        o.push(line((17.4, 5.0), (20.6, 5.0), tone::LINE, 1.3));
        o
    });
    add("ground", {
        let mut o = cube(12.0, 12.0, 6.0, 4.5, ACCENT, SOLID);
        o.push(line((5.0, 20.5), (19.0, 20.5), LINE, 1.7));
        o.push(line((7.0, 22.5), (17.0, 22.5), ACCENT, 1.5));
        o
    });
    add(
        "interference",
        vec![
            face(
                &[(3.5, 5.5), (14.5, 5.5), (14.5, 16.5), (3.5, 16.5)],
                ACCENT,
                80,
            ),
            face(
                &[(9.5, 9.5), (20.5, 9.5), (20.5, 20.5), (9.5, 20.5)],
                SOLID,
                80,
            ),
            fill(
                &[(9.5, 9.5), (14.5, 9.5), (14.5, 16.5), (9.5, 16.5)],
                RED,
                190,
            ),
        ],
    );
    add(
        "bom",
        vec![
            face(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 20.0), (3.5, 20.0)],
                SOLID,
                50,
            ),
            fill(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 8.0), (3.5, 8.0)],
                WARM,
                130,
            ),
            line((9.0, 8.0), (9.0, 20.0), ACCENT, 1.2),
            line((3.5, 12.0), (20.5, 12.0), ACCENT, 1.2),
            line((3.5, 16.0), (20.5, 16.0), ACCENT, 1.2),
            dot(6.2, 10.0, 0.9, LINE),
            dot(6.2, 14.0, 0.9, LINE),
            dot(6.2, 18.0, 0.9, LINE),
        ],
    );

    // ---- looking
    add("orbit", {
        let mut o = vec![
            arc(12.0, 12.0, 8.0, 20.0, 160.0, LINE, 1.8),
            arc(12.0, 12.0, 8.0, 200.0, 340.0, LINE, 1.8),
            dot(12.0, 12.0, 2.4, ACCENT),
        ];
        o.push(fill(&[(20.2, 8.0), (20.9, 13.0), (16.0, 11.8)], LINE, 255));
        o.push(fill(&[(3.8, 16.0), (3.1, 11.0), (8.0, 12.2)], LINE, 255));
        o
    });
    add("pan", {
        let mut o = Vec::new();
        for (a, b) in [((12.0, 4.0), (12.0, 20.0)), ((4.0, 12.0), (20.0, 12.0))] {
            o.push(line(a, b, ACCENT, 1.7));
        }
        o.push(fill(&[(12.0, 2.5), (9.2, 6.2), (14.8, 6.2)], LINE, 255));
        o.push(fill(&[(12.0, 21.5), (9.2, 17.8), (14.8, 17.8)], LINE, 255));
        o.push(fill(&[(2.5, 12.0), (6.2, 9.2), (6.2, 14.8)], LINE, 255));
        o.push(fill(&[(21.5, 12.0), (17.8, 9.2), (17.8, 14.8)], LINE, 255));
        o
    });
    add(
        "zoom",
        vec![
            circle(10.0, 10.0, 6.5, SOLID, Some(80), 1.7),
            line((14.8, 14.8), (20.5, 20.5), LINE, 2.4),
            line((7.0, 10.0), (13.0, 10.0), WARM, 1.6),
            line((10.0, 7.0), (10.0, 13.0), WARM, 1.6),
        ],
    );
    add(
        "search",
        vec![
            circle(10.0, 10.0, 6.5, SOLID, Some(60), 1.7),
            line((14.8, 14.8), (20.5, 20.5), LINE, 2.4),
        ],
    );
    add(
        "eye",
        vec![
            earc(12.0, 17.0, 10.0, 10.5, 40.0, 140.0, LINE, 1.6),
            earc(12.0, 7.0, 10.0, 10.5, 220.0, 320.0, LINE, 1.6),
            circle(12.0, 12.0, 3.6, ACCENT, Some(130), 1.5),
            dot(12.0, 12.0, 1.4, LINE),
        ],
    );
    add(
        "eye_off",
        vec![
            earc(12.0, 17.0, 10.0, 10.5, 40.0, 140.0, ACCENT, 1.5),
            earc(12.0, 7.0, 10.0, 10.5, 220.0, 320.0, ACCENT, 1.5),
            circle(12.0, 12.0, 3.6, SOLID, Some(100), 1.4),
            line((4.0, 20.0), (20.0, 4.0), RED, 2.0),
        ],
    );
    add(
        "lock",
        vec![
            arc(12.0, 9.5, 4.2, 0.0, 180.0, LINE, 1.8),
            line((7.8, 9.5), (7.8, 11.0), LINE, 1.8),
            line((16.2, 9.5), (16.2, 11.0), LINE, 1.8),
            face(
                &[(5.5, 11.0), (18.5, 11.0), (18.5, 20.5), (5.5, 20.5)],
                WARM,
                120,
            ),
            dot(12.0, 15.0, 1.5, LINE),
            line((12.0, 15.5), (12.0, 18.0), LINE, 1.5),
        ],
    );

    // ---- drawing
    add("drawing", {
        let mut o = vec![
            face(
                &[(3.5, 3.5), (20.5, 3.5), (20.5, 20.5), (3.5, 20.5)],
                SOLID,
                45,
            ),
            outline(
                &[(6.0, 6.0), (18.0, 6.0), (18.0, 18.0), (6.0, 18.0)],
                ACCENT,
                1.0,
            ),
        ];
        o.push(face(
            &[(8.5, 8.5), (13.0, 8.5), (13.0, 13.0), (8.5, 13.0)],
            ACCENT,
            110,
        ));
        o.push(face(
            &[(13.0, 11.0), (16.0, 11.0), (16.0, 15.5), (13.0, 15.5)],
            SOLID,
            110,
        ));
        o.push(line((8.5, 15.5), (11.0, 15.5), ACCENT, 1.3));
        o
    });
    add(
        "view_base",
        vec![
            face(
                &[(5.0, 5.0), (19.0, 5.0), (19.0, 19.0), (5.0, 19.0)],
                SOLID,
                70,
            ),
            line((12.0, 8.5), (12.0, 15.5), WARM, 1.5),
            line((8.5, 12.0), (15.5, 12.0), WARM, 1.5),
        ],
    );
    add("view_projected", {
        let mut o = vec![
            face(
                &[(3.5, 8.0), (11.0, 8.0), (11.0, 19.0), (3.5, 19.0)],
                SOLID,
                90,
            ),
            face(
                &[(15.0, 8.0), (20.5, 8.0), (20.5, 19.0), (15.0, 19.0)],
                SOLID,
                50,
            ),
            dashed((11.0, 10.5), (15.0, 10.5), ACCENT, 1.3),
            dashed((11.0, 16.5), (15.0, 16.5), ACCENT, 1.3),
        ];
        o.extend(arrow((7.0, 5.5), (7.0, 7.0), WARM, 1.5, 2.0));
        o
    });
    add(
        "view_section",
        vec![
            face(
                &[(4.0, 6.0), (20.0, 6.0), (20.0, 19.0), (4.0, 19.0)],
                SOLID,
                70,
            ),
            line((7.0, 18.0), (11.0, 7.0), ACCENT, 1.1),
            line((11.0, 18.0), (15.0, 7.0), ACCENT, 1.1),
            line((15.0, 18.0), (19.0, 7.0), ACCENT, 1.1),
            dashed((12.0, 2.0), (12.0, 22.5), RED, 1.5),
            fill(&[(12.0, 2.0), (14.5, 4.5), (12.0, 4.5)], RED, 255),
            fill(&[(12.0, 22.5), (9.5, 20.0), (12.0, 20.0)], RED, 255),
        ],
    );
    add(
        "view_detail",
        vec![
            circle(9.0, 9.0, 5.2, SOLID, Some(70), 1.4),
            dashed((12.7, 12.7), (16.0, 16.0), ACCENT, 1.3),
            circle(16.0, 16.0, 5.4, ACCENT, Some(110), 1.6),
            dot(16.0, 16.0, 1.3, LINE),
        ],
    );
    add(
        "view_aux",
        vec![
            face(
                &[(3.5, 11.0), (11.0, 11.0), (11.0, 19.0), (3.5, 19.0)],
                SOLID,
                80,
            ),
            face(
                &[(13.5, 3.5), (20.5, 8.5), (16.0, 15.5), (9.0, 11.0)],
                ACCENT,
                90,
            ),
            dashed((11.0, 12.0), (14.0, 9.5), WARM, 1.3),
            dashed((11.0, 18.5), (17.0, 13.5), WARM, 1.3),
        ],
    );
    add("note", {
        let mut o = vec![
            face(
                &[(3.5, 11.0), (17.0, 11.0), (17.0, 20.0), (3.5, 20.0)],
                SOLID,
                60,
            ),
            line((6.0, 14.0), (14.5, 14.0), LINE, 1.4),
            line((6.0, 17.0), (12.0, 17.0), ACCENT, 1.4),
        ];
        o.extend(arrow((12.0, 11.0), (19.5, 4.5), WARM, 1.6, 3.0));
        o
    });
    add(
        "balloon",
        vec![
            circle(14.0, 9.0, 6.0, SOLID, Some(80), 1.6),
            poly(&[(12.2, 8.0), (14.4, 6.4), (14.4, 11.6)], LINE, 1.5),
            line((9.6, 13.6), (4.0, 20.0), ACCENT, 1.5),
            dot(4.0, 20.0, 1.4, WARM),
        ],
    );
    add(
        "parts_list",
        vec![
            face(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 20.0), (3.5, 20.0)],
                SOLID,
                40,
            ),
            fill(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 8.0), (3.5, 8.0)],
                ACCENT,
                120,
            ),
            line((3.5, 12.0), (20.5, 12.0), ACCENT, 1.1),
            line((3.5, 16.0), (20.5, 16.0), ACCENT, 1.1),
            line((8.5, 8.0), (8.5, 20.0), ACCENT, 1.1),
            line((14.0, 8.0), (14.0, 20.0), ACCENT, 1.1),
        ],
    );
    add("dim_angular", {
        let mut o = vec![
            line((4.0, 20.0), (20.0, 20.0), ACCENT, 1.5),
            line((4.0, 20.0), (17.0, 5.0), ACCENT, 1.5),
            arc(4.0, 20.0, 11.0, 0.0, 49.0, LINE, 1.7),
        ];
        o.push(fill(&[(15.0, 20.0), (18.4, 17.8), (18.4, 22.2)], LINE, 255));
        o
    });
    add("dim_radius", {
        let mut o = vec![
            circle(12.0, 12.0, 8.5, SOLID, Some(50), 1.5),
            dot(12.0, 12.0, 1.4, WARM),
        ];
        o.extend(arrow((12.0, 12.0), (18.0, 6.0), WARM, 1.6, 3.2));
        o
    });
    add("dim_diameter", {
        let mut o = vec![circle(12.0, 12.0, 8.5, SOLID, Some(50), 1.5)];
        o.push(line((6.0, 18.0), (18.0, 6.0), WARM, 1.6));
        o.push(fill(&[(5.0, 19.0), (9.0, 18.0), (6.0, 15.0)], WARM, 255));
        o.push(fill(&[(19.0, 5.0), (15.0, 6.0), (18.0, 9.0)], WARM, 255));
        o
    });
    add(
        "dim_ordinate",
        vec![
            line((4.0, 20.0), (4.0, 4.0), LINE, 1.6),
            line((4.0, 20.0), (20.0, 20.0), LINE, 1.6),
            line((4.0, 14.0), (9.0, 14.0), ACCENT, 1.2),
            line((9.0, 14.0), (12.0, 11.0), ACCENT, 1.2),
            line((12.0, 11.0), (20.0, 11.0), WARM, 1.5),
            line((4.0, 8.0), (9.0, 8.0), ACCENT, 1.2),
            line((9.0, 8.0), (12.0, 5.0), ACCENT, 1.2),
            line((12.0, 5.0), (17.0, 5.0), WARM, 1.5),
        ],
    );
    // ---- markup: centre marks, notes, stacks of dimensions, tables
    add(
        "centre_mark",
        vec![
            circle(12.0, 12.0, 7.0, SOLID, Some(40), 1.5),
            line((3.0, 12.0), (21.0, 12.0), WARM, 1.4),
            line((12.0, 3.0), (12.0, 21.0), WARM, 1.4),
        ],
    );
    add(
        "centre_marks_auto",
        vec![
            circle(7.5, 7.5, 4.0, SOLID, Some(40), 1.4),
            line((2.0, 7.5), (13.0, 7.5), WARM, 1.2),
            line((7.5, 2.0), (7.5, 13.0), WARM, 1.2),
            circle(16.5, 16.5, 4.0, SOLID, Some(40), 1.4),
            line((11.0, 16.5), (22.0, 16.5), WARM, 1.2),
            line((16.5, 11.0), (16.5, 22.0), WARM, 1.2),
        ],
    );
    add(
        "centre_line",
        vec![
            line((4.0, 6.0), (20.0, 6.0), SOLID, 1.6),
            line((4.0, 18.0), (20.0, 18.0), SOLID, 1.6),
            dashed((2.0, 12.0), (22.0, 12.0), WARM, 1.3),
        ],
    );
    add("hole_note", {
        let mut o = vec![circle(8.0, 16.0, 5.0, SOLID, Some(50), 1.5)];
        o.push(line((11.5, 12.5), (16.0, 8.0), ACCENT, 1.3));
        o.push(line((16.0, 8.0), (22.0, 8.0), ACCENT, 1.3));
        o.push(line((16.5, 4.5), (21.5, 4.5), WARM, 1.5));
        o
    });
    add("dim_chamfer", {
        let mut o = vec![outline(
            &[
                (4.0, 20.0),
                (20.0, 20.0),
                (20.0, 12.0),
                (12.0, 4.0),
                (4.0, 4.0),
            ],
            SOLID,
            1.6,
        )];
        o.extend(arrow((21.0, 3.0), (17.0, 7.0), WARM, 1.4, 3.0));
        o
    });
    // ---- symbols, tolerances and view options of a drawing
    add(
        "surface_texture",
        vec![
            line((2.0, 20.0), (22.0, 20.0), LINE, 1.4),
            line((5.0, 12.0), (9.0, 20.0), SOLID, 1.6),
            line((9.0, 20.0), (15.0, 6.0), SOLID, 1.6),
            line((15.0, 6.0), (21.0, 6.0), WARM, 1.5),
        ],
    );
    add("weld_symbol", {
        let mut o = vec![
            line((8.0, 12.0), (22.0, 12.0), SOLID, 1.6),
            line((8.0, 12.0), (3.0, 4.0), ACCENT, 1.4),
            face(&[(12.0, 12.0), (12.0, 19.0), (19.0, 12.0)], WARM, 120),
        ];
        o.extend(arrow((3.0, 4.0), (5.0, 7.0), ACCENT, 1.2, 2.5));
        o
    });
    add(
        "edge_symbol",
        vec![
            poly(&[(4.0, 5.0), (4.0, 19.0), (18.0, 19.0)], SOLID, 1.8),
            line((14.0, 6.0), (21.0, 6.0), WARM, 1.5),
            line((10.0, 12.0), (14.0, 16.0), ACCENT, 1.2),
        ],
    );
    add(
        "gdt_frame",
        vec![
            outline(
                &[(2.0, 7.0), (22.0, 7.0), (22.0, 17.0), (2.0, 17.0)],
                SOLID,
                1.6,
            ),
            line((8.0, 7.0), (8.0, 17.0), SOLID, 1.4),
            line((15.0, 7.0), (15.0, 17.0), SOLID, 1.4),
            circle(5.0, 12.0, 1.8, WARM, None, 1.3),
            line((10.0, 12.0), (13.0, 12.0), ACCENT, 1.3),
        ],
    );
    add("datum_feature", {
        let mut o = vec![
            outline(
                &[(9.0, 3.0), (21.0, 3.0), (21.0, 11.0), (9.0, 11.0)],
                SOLID,
                1.6,
            ),
            line((15.0, 11.0), (15.0, 17.0), ACCENT, 1.3),
            face(&[(11.5, 21.0), (18.5, 21.0), (15.0, 17.0)], WARM, 200),
            line((12.0, 7.0), (18.0, 7.0), ACCENT, 1.4),
        ];
        o.push(line((2.0, 21.0), (22.0, 21.0), LINE, 1.2));
        o
    });
    add(
        "datum_target",
        vec![
            circle(12.0, 9.0, 7.0, SOLID, Some(30), 1.6),
            line((5.0, 9.0), (19.0, 9.0), SOLID, 1.3),
            line((12.0, 16.0), (12.0, 19.0), ACCENT, 1.3),
            line((9.0, 19.0), (15.0, 23.0), WARM, 1.4),
            line((15.0, 19.0), (9.0, 23.0), WARM, 1.4),
        ],
    );
    add(
        "view_break",
        vec![
            face(
                &[(2.0, 8.0), (9.0, 8.0), (9.0, 16.0), (2.0, 16.0)],
                SOLID,
                90,
            ),
            face(
                &[(15.0, 8.0), (22.0, 8.0), (22.0, 16.0), (15.0, 16.0)],
                SOLID,
                90,
            ),
            poly(
                &[
                    (9.0, 5.0),
                    (9.0, 10.0),
                    (11.5, 12.0),
                    (7.5, 14.0),
                    (10.0, 16.0),
                    (10.0, 19.0),
                ],
                WARM,
                1.3,
            ),
            poly(
                &[
                    (15.0, 5.0),
                    (15.0, 10.0),
                    (17.5, 12.0),
                    (13.5, 14.0),
                    (16.0, 16.0),
                    (16.0, 19.0),
                ],
                WARM,
                1.3,
            ),
        ],
    );
    add(
        "view_crop",
        vec![
            face(
                &[(3.0, 6.0), (21.0, 6.0), (21.0, 18.0), (3.0, 18.0)],
                SOLID,
                40,
            ),
            dashed((6.0, 4.0), (18.0, 4.0), WARM, 1.5),
            dashed((18.0, 4.0), (18.0, 20.0), WARM, 1.5),
            dashed((18.0, 20.0), (6.0, 20.0), WARM, 1.5),
            dashed((6.0, 20.0), (6.0, 4.0), WARM, 1.5),
            circle(12.0, 12.0, 3.0, ACCENT, None, 1.4),
        ],
    );
    add(
        "view_brokenout",
        vec![
            face(
                &[(2.0, 5.0), (22.0, 5.0), (22.0, 19.0), (2.0, 19.0)],
                SOLID,
                70,
            ),
            face(
                &[(7.0, 8.0), (17.0, 8.0), (17.0, 16.0), (7.0, 16.0)],
                WARM,
                140,
            ),
            line((8.0, 15.0), (12.0, 9.0), LINE, 1.1),
            line((11.0, 15.0), (15.0, 9.0), LINE, 1.1),
            line((14.0, 15.0), (17.0, 10.5), LINE, 1.1),
        ],
    );
    add("view_shading", {
        let mut o = cube(12.0, 17.0, 8.0, 9.0, WARM, ACCENT);
        o.push(line((3.0, 20.5), (21.0, 20.5), LINE, 1.1));
        o
    });
    add("view_exploded", {
        let mut o = vec![
            face(
                &[(5.0, 15.0), (19.0, 15.0), (19.0, 21.0), (5.0, 21.0)],
                SOLID,
                80,
            ),
            face(
                &[(8.0, 2.0), (16.0, 2.0), (16.0, 8.0), (8.0, 8.0)],
                WARM,
                130,
            ),
            dashed((12.0, 9.0), (12.0, 14.0), ACCENT, 1.3),
        ];
        o.extend(arrow((20.0, 14.0), (20.0, 9.0), ACCENT, 1.2, 2.5));
        o
    });
    add(
        "dim_baseline",
        vec![
            line((4.0, 21.0), (4.0, 3.0), LINE, 1.6),
            line((4.0, 18.0), (11.0, 18.0), ACCENT, 1.4),
            line((4.0, 12.0), (16.0, 12.0), ACCENT, 1.4),
            line((4.0, 6.0), (21.0, 6.0), ACCENT, 1.4),
            line((11.0, 15.5), (11.0, 20.5), WARM, 1.3),
            line((16.0, 9.5), (16.0, 14.5), WARM, 1.3),
            line((21.0, 3.5), (21.0, 8.5), WARM, 1.3),
        ],
    );
    add(
        "dim_chain",
        vec![
            line((3.0, 12.0), (21.0, 12.0), ACCENT, 1.4),
            line((3.0, 7.0), (3.0, 17.0), WARM, 1.4),
            line((9.0, 7.0), (9.0, 17.0), WARM, 1.4),
            line((15.0, 7.0), (15.0, 17.0), WARM, 1.4),
            line((21.0, 7.0), (21.0, 17.0), WARM, 1.4),
        ],
    );
    add("table_holes", {
        let mut o = vec![
            face(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 20.0), (3.5, 20.0)],
                SOLID,
                40,
            ),
            fill(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 8.0), (3.5, 8.0)],
                ACCENT,
                120,
            ),
            line((10.0, 8.0), (10.0, 20.0), ACCENT, 1.1),
        ];
        o.push(circle(6.8, 12.0, 1.7, WARM, None, 1.2));
        o.push(circle(6.8, 16.5, 1.7, WARM, None, 1.2));
        o.push(line((13.0, 12.0), (18.0, 12.0), ACCENT, 1.1));
        o.push(line((13.0, 16.5), (18.0, 16.5), ACCENT, 1.1));
        o
    });
    add("table_revisions", {
        let mut o = vec![
            face(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 20.0), (3.5, 20.0)],
                SOLID,
                40,
            ),
            fill(
                &[(3.5, 16.0), (20.5, 16.0), (20.5, 20.0), (3.5, 20.0)],
                ACCENT,
                120,
            ),
            line((3.5, 12.0), (20.5, 12.0), ACCENT, 1.1),
            line((3.5, 8.0), (20.5, 8.0), ACCENT, 1.1),
        ];
        o.push(outline(&[(5.5, 11.0), (8.5, 11.0), (7.0, 8.8)], WARM, 1.2));
        o.push(line((11.0, 10.0), (18.0, 10.0), ACCENT, 1.1));
        o
    });
    add("table_custom", {
        let mut o = vec![
            face(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 20.0), (3.5, 20.0)],
                SOLID,
                40,
            ),
            line((3.5, 9.3), (20.5, 9.3), ACCENT, 1.1),
            line((3.5, 14.7), (20.5, 14.7), ACCENT, 1.1),
            line((9.2, 4.0), (9.2, 20.0), ACCENT, 1.1),
            line((14.8, 4.0), (14.8, 20.0), ACCENT, 1.1),
        ];
        o.push(fill(
            &[(15.0, 15.0), (20.3, 15.0), (20.3, 19.8), (15.0, 19.8)],
            WARM,
            140,
        ));
        o
    });

    // ---- files out
    let doc = |glyph: Vec<Op>, tab: Rgba| {
        let mut o = page(SOLID);
        o.extend(glyph);
        o.push(fill(
            &[
                (14.0, 16.5),
                (18.0, 16.5),
                (18.0, 14.0),
                (22.5, 18.0),
                (18.0, 22.0),
                (18.0, 19.5),
                (14.0, 19.5),
            ],
            tab,
            255,
        ));
        o
    };
    add(
        "export_pdf",
        doc(
            vec![fill(
                &[(5.5, 8.5), (13.0, 8.5), (13.0, 11.5), (5.5, 11.5)],
                RED,
                200,
            )],
            WARM,
        ),
    );
    add(
        "export_svg",
        doc(
            vec![
                earc(9.0, 13.0, 3.0, 3.2, 20.0, 160.0, ACCENT, 1.4),
                dot(6.0, 13.0, 1.2, LINE),
                dot(12.0, 13.0, 1.2, LINE),
            ],
            WARM,
        ),
    );
    add(
        "export_dxf",
        doc(
            vec![poly(
                &[(7.0, 15.0), (9.0, 9.5), (12.0, 13.0), (14.0, 8.0)],
                ACCENT,
                1.5,
            )],
            WARM,
        ),
    );
    add(
        "export_png",
        doc(
            vec![
                poly(
                    &[
                        (6.0, 15.5),
                        (9.0, 11.0),
                        (11.0, 13.5),
                        (12.5, 12.0),
                        (15.5, 15.5),
                    ],
                    ACCENT,
                    1.4,
                ),
                dot(7.5, 8.2, 1.2, WARM),
            ],
            WARM,
        ),
    );
    add(
        "picture",
        vec![
            face(
                &[(3.5, 5.5), (20.5, 5.5), (20.5, 18.5), (3.5, 18.5)],
                SOLID,
                70,
            ),
            poly(
                &[
                    (5.5, 16.0),
                    (9.5, 10.5),
                    (12.5, 14.0),
                    (14.5, 12.0),
                    (18.5, 16.0),
                ],
                ACCENT,
                1.5,
            ),
            dot(16.5, 8.8, 1.6, WARM),
        ],
    );

    // ---- cutting
    add(
        "cam",
        vec![
            face(
                &[(10.0, 3.0), (14.0, 3.0), (14.0, 9.0), (10.0, 9.0)],
                ACCENT,
                130,
            ),
            face(&[(11.0, 9.0), (13.0, 9.0), (12.0, 13.0)], SOLID, 200),
            face(
                &[(3.5, 17.5), (12.0, 14.5), (20.5, 17.5), (12.0, 21.0)],
                SOLID,
                70,
            ),
            dot(12.0, 13.2, 1.2, WARM),
        ],
    );
    add(
        "sheet",
        vec![
            face(
                &[(3.0, 12.5), (13.0, 7.0), (21.0, 10.5), (11.0, 16.5)],
                ACCENT,
                90,
            ),
            face(
                &[(3.0, 12.5), (11.0, 16.5), (11.0, 19.0), (3.0, 15.0)],
                SOLID,
                120,
            ),
            face(
                &[(11.0, 16.5), (21.0, 10.5), (21.0, 13.0), (11.0, 19.0)],
                SOLID,
                70,
            ),
        ],
    );
    add(
        "tool",
        vec![
            face(
                &[(9.5, 3.0), (14.5, 3.0), (14.5, 10.0), (9.5, 10.0)],
                ACCENT,
                100,
            ),
            face(
                &[
                    (10.5, 10.0),
                    (13.5, 10.0),
                    (13.5, 19.0),
                    (12.0, 21.0),
                    (10.5, 19.0),
                ],
                SOLID,
                190,
            ),
            line((10.5, 12.5), (13.5, 11.0), LINE, 1.1),
            line((10.5, 15.5), (13.5, 14.0), LINE, 1.1),
        ],
    );
    add("nest", {
        let mut o = vec![face(
            &[(3.0, 3.5), (21.0, 3.5), (21.0, 20.5), (3.0, 20.5)],
            SOLID,
            35,
        )];
        o.push(face(
            &[(5.0, 5.5), (12.0, 5.5), (12.0, 12.0), (5.0, 12.0)],
            ACCENT,
            110,
        ));
        o.push(circle(16.5, 9.0, 3.4, WARM, Some(110), 1.4));
        o.push(face(&[(5.0, 14.5), (10.0, 18.5), (5.0, 18.5)], ACCENT, 110));
        o.push(face(
            &[(12.5, 14.5), (19.0, 14.5), (19.0, 18.5), (12.5, 18.5)],
            ACCENT,
            80,
        ));
        o
    });
    add("toolpath", {
        let mut o = vec![
            poly(
                &[
                    (4.0, 18.0),
                    (4.0, 8.0),
                    (11.0, 5.0),
                    (19.0, 8.0),
                    (19.0, 16.0),
                ],
                LINE,
                1.7,
            ),
            dashed((4.0, 18.0), (9.0, 20.5), ACCENT, 1.3),
            dot(9.0, 20.5, 1.7, GREEN),
        ];
        o.push(fill(&[(19.0, 19.0), (16.6, 14.6), (21.4, 14.6)], LINE, 255));
        o
    });
    add(
        "gcode",
        vec![
            face(
                &[(4.0, 3.5), (20.0, 3.5), (20.0, 20.5), (4.0, 20.5)],
                SOLID,
                45,
            ),
            arc(11.0, 10.0, 3.4, 40.0, 320.0, WARM, 1.6),
            line((11.0, 10.0), (14.4, 10.0), WARM, 1.6),
            line((7.0, 16.0), (17.0, 16.0), ACCENT, 1.4),
            line((7.0, 18.5), (13.0, 18.5), ACCENT, 1.4),
        ],
    );

    // ---- the agent
    add(
        "agent",
        vec![
            line((12.0, 3.0), (12.0, 6.0), ACCENT, 1.6),
            dot(12.0, 3.0, 1.6, WARM),
            face(
                &[(5.0, 6.0), (19.0, 6.0), (19.0, 18.0), (5.0, 18.0)],
                ACCENT,
                80,
            ),
            dot(9.5, 11.0, 1.7, LINE),
            dot(14.5, 11.0, 1.7, LINE),
            line((9.0, 15.0), (15.0, 15.0), LINE, 1.5),
            line((3.0, 10.0), (3.0, 14.0), ACCENT, 1.8),
            line((21.0, 10.0), (21.0, 14.0), ACCENT, 1.8),
        ],
    );
    add(
        "stop",
        vec![
            face(
                &[
                    (8.5, 3.0),
                    (15.5, 3.0),
                    (21.0, 8.5),
                    (21.0, 15.5),
                    (15.5, 21.0),
                    (8.5, 21.0),
                    (3.0, 15.5),
                    (3.0, 8.5),
                ],
                RED,
                200,
            ),
            line((8.0, 12.0), (16.0, 12.0), LINE, 2.4),
        ],
    );
    add(
        "allow",
        vec![
            circle(12.0, 12.0, 8.5, GREEN, None, 1.8),
            poly(&[(7.5, 12.5), (10.8, 15.8), (16.8, 8.6)], GREEN, 2.2),
        ],
    );
    add(
        "refuse",
        vec![
            circle(12.0, 12.0, 8.5, RED, None, 1.8),
            line((6.0, 18.0), (18.0, 6.0), RED, 2.0),
        ],
    );
    add(
        "history",
        vec![
            circle(13.0, 12.0, 7.5, SOLID, Some(60), 1.6),
            poly(&[(13.0, 7.5), (13.0, 12.0), (16.0, 14.0)], LINE, 1.6),
            arc(13.0, 12.0, 10.5, 150.0, 230.0, ACCENT, 1.5),
            fill(&[(2.5, 13.5), (3.2, 8.5), (7.0, 11.6)], ACCENT, 255),
        ],
    );

    // ---- sheet metal and joining: for the industrial edition
    add(
        "sheet_base",
        vec![
            face(
                &[(3.0, 14.0), (12.0, 18.5), (12.0, 21.0), (3.0, 16.5)],
                SOLID,
                70,
            ),
            face(
                &[(21.0, 14.0), (12.0, 18.5), (12.0, 21.0), (21.0, 16.5)],
                SOLID,
                110,
            ),
            face(
                &[(3.0, 14.0), (12.0, 9.5), (21.0, 14.0), (12.0, 18.5)],
                SOLID,
                150,
            ),
            line((7.5, 11.8), (16.5, 16.3), WARM, 1.2),
        ],
    );
    add(
        "flange",
        vec![
            face(
                &[
                    (3.0, 14.5),
                    (15.5, 14.5),
                    (15.5, 3.5),
                    (19.5, 3.5),
                    (19.5, 20.5),
                    (3.0, 20.5),
                ],
                SOLID,
                110,
            ),
            dashed((15.5, 15.0), (19.5, 15.0), WARM, 1.4),
            line((15.5, 14.5), (19.5, 14.5), WARM, 1.8),
        ],
    );
    add(
        "hem",
        vec![
            face(
                &[(3.0, 15.5), (16.0, 15.5), (16.0, 19.5), (3.0, 19.5)],
                SOLID,
                110,
            ),
            face(
                &[
                    (16.0, 7.5),
                    (19.0, 9.0),
                    (20.5, 13.5),
                    (19.0, 18.0),
                    (16.0, 19.5),
                    (16.0, 15.5),
                    (17.5, 13.5),
                    (16.0, 11.5),
                ],
                SOLID,
                150,
            ),
            face(
                &[(6.0, 7.5), (16.0, 7.5), (16.0, 11.5), (6.0, 11.5)],
                SOLID,
                70,
            ),
            dashed((18.0, 8.0), (18.0, 19.0), WARM, 1.4),
        ],
    );
    add(
        "bend",
        vec![
            shape(
                vec![
                    Cmd::Move(3.0, 4.5),
                    Cmd::Line(11.0, 4.5),
                    Cmd::Cubic(15.9, 4.5, 19.5, 8.1, 19.5, 13.0),
                    Cmd::Line(19.5, 20.5),
                    Cmd::Line(15.5, 20.5),
                    Cmd::Line(15.5, 13.0),
                    Cmd::Cubic(15.5, 10.3, 13.7, 8.5, 11.0, 8.5),
                    Cmd::Line(3.0, 8.5),
                    Cmd::Line(3.0, 4.5),
                ],
                SOLID,
                110,
            ),
            dashed((13.0, 3.0), (13.0, 10.0), WARM, 1.3),
        ],
    );
    // animate: a strip of film with a play triangle
    add(
        "animate",
        vec![
            face(
                &[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)],
                SOLID,
                100,
            ),
            line((7.0, 5.0), (7.0, 19.0), LINE, 1.2),
            line((17.0, 5.0), (17.0, 19.0), LINE, 1.2),
            fill(&[(10.0, 8.0), (10.0, 16.0), (15.0, 12.0)], LINE, 255),
        ],
    );
    // render: a camera, its lens and the flash
    add(
        "render",
        vec![
            face(
                &[(3.0, 8.0), (21.0, 8.0), (21.0, 20.0), (3.0, 20.0)],
                SOLID,
                100,
            ),
            face(
                &[(8.0, 5.0), (14.0, 5.0), (15.0, 8.0), (7.0, 8.0)],
                SOLID,
                140,
            ),
            arc(12.0, 14.0, 3.6, 0.0, 360.0, LINE, 1.6),
            line((17.5, 10.5), (19.0, 10.5), LINE, 1.4),
        ],
    );
    // stress: a beam held in a wall with a load at its tip, warm where it is strained most
    add("stress", {
        let mut o = vec![
            face(
                &[(3.0, 4.0), (6.5, 4.0), (6.5, 20.0), (3.0, 20.0)],
                SOLID,
                150,
            ),
            face(
                &[(6.5, 8.5), (20.5, 8.5), (20.5, 12.5), (6.5, 12.5)],
                SOLID,
                100,
            ),
            fill(
                &[(6.5, 8.5), (11.5, 8.5), (11.5, 12.5), (6.5, 12.5)],
                WARM,
                220,
            ),
            line((6.5, 8.5), (20.5, 8.5), LINE, 1.2),
            line((6.5, 12.5), (20.5, 12.5), LINE, 1.2),
        ];
        o.extend(arrow((18.5, 14.0), (18.5, 20.5), ACCENT, 1.6, 2.4));
        o
    });
    add("unfold", {
        let mut o = vec![
            face(
                &[(3.0, 14.0), (21.0, 14.0), (21.0, 18.0), (3.0, 18.0)],
                SOLID,
                100,
            ),
            dashed((9.0, 12.5), (9.0, 19.5), WARM, 1.3),
            dashed((15.0, 12.5), (15.0, 19.5), WARM, 1.3),
            arc(12.0, 14.0, 6.0, 20.0, 160.0, LINE, 1.6),
        ];
        o.push(fill(&[(5.2, 11.6), (5.6, 16.0), (8.8, 12.4)], LINE, 255));
        o
    });
    add(
        "coil",
        vec![
            earc(12.0, 5.5, 7.5, 2.4, 0.0, 180.0, LINE, 1.6),
            earc(12.0, 10.0, 7.5, 2.4, 180.0, 360.0, LINE, 1.6),
            earc(12.0, 10.0, 7.5, 2.4, 0.0, 180.0, LINE, 1.6),
            earc(12.0, 14.5, 7.5, 2.4, 180.0, 360.0, LINE, 1.6),
            earc(12.0, 14.5, 7.5, 2.4, 0.0, 180.0, LINE, 1.6),
            earc(12.0, 19.0, 7.5, 2.4, 180.0, 360.0, LINE, 1.6),
        ],
    );
    add(
        "thread",
        vec![
            face(
                &[(8.0, 3.0), (16.0, 3.0), (16.0, 21.0), (8.0, 21.0)],
                SOLID,
                100,
            ),
            line((8.0, 8.0), (16.0, 5.0), LINE, 1.5),
            line((8.0, 12.0), (16.0, 9.0), LINE, 1.5),
            line((8.0, 16.0), (16.0, 13.0), LINE, 1.5),
            line((8.0, 20.0), (16.0, 17.0), LINE, 1.5),
        ],
    );
    // draft: a block whose sides lean out from the neutral plane
    add(
        "draft",
        vec![
            face(
                &[(7.0, 4.0), (17.0, 4.0), (20.0, 19.0), (4.0, 19.0)],
                SOLID,
                100,
            ),
            line((7.0, 4.0), (4.0, 19.0), LINE, 1.6),
            line((17.0, 4.0), (20.0, 19.0), LINE, 1.6),
            dashed((2.0, 19.0), (22.0, 19.0), WARM, 1.3),
            dashed((7.0, 4.0), (7.0, 19.0), ACCENT, 1.1),
        ],
    );
    // split: a block in two halves with the cutting plane between them
    add(
        "split",
        vec![
            face(
                &[(5.0, 3.5), (19.0, 3.5), (19.0, 9.5), (5.0, 9.5)],
                SOLID,
                100,
            ),
            face(
                &[(5.0, 14.5), (19.0, 14.5), (19.0, 20.5), (5.0, 20.5)],
                SOLID,
                100,
            ),
            dashed((2.0, 12.0), (22.0, 12.0), WARM, 1.5),
        ],
    );
    // thicken: a flat face and the slab it grows into
    add(
        "thicken",
        vec![
            face(
                &[(3.0, 19.0), (15.0, 19.0), (21.0, 15.0), (9.0, 15.0)],
                SOLID,
                100,
            ),
            dashed((3.0, 11.0), (15.0, 11.0), WARM, 1.3),
            dashed((15.0, 11.0), (21.0, 7.0), WARM, 1.3),
            dashed((21.0, 7.0), (9.0, 7.0), WARM, 1.3),
            dashed((9.0, 7.0), (3.0, 11.0), WARM, 1.3),
            line((12.0, 17.0), (12.0, 9.0), LINE, 1.6),
            line((12.0, 9.0), (9.8, 11.4), LINE, 1.6),
            line((12.0, 9.0), (14.2, 11.4), LINE, 1.6),
        ],
    );
    // combine: two blocks that overlap, the shared part marked
    add(
        "combine",
        vec![
            face(
                &[(3.0, 5.0), (14.0, 5.0), (14.0, 16.0), (3.0, 16.0)],
                SOLID,
                100,
            ),
            face(
                &[(10.0, 9.0), (21.0, 9.0), (21.0, 20.0), (10.0, 20.0)],
                ACCENT,
                140,
            ),
            dashed((10.0, 9.0), (14.0, 9.0), WARM, 1.4),
            dashed((14.0, 9.0), (14.0, 16.0), WARM, 1.4),
            dashed((14.0, 16.0), (10.0, 16.0), WARM, 1.4),
            dashed((10.0, 16.0), (10.0, 9.0), WARM, 1.4),
        ],
    );
    // the parts catalogue: a hex head bolt beside a nut seen from above
    add("catalogue", {
        let hex: Vec<(f32, f32)> = (0..6u8)
            .map(|i| {
                let a = (f32::from(i) * 60.0).to_radians();
                (17.0 + 4.6 * a.cos(), 16.5 + 4.6 * a.sin())
            })
            .collect();
        vec![
            face(
                &[(2.5, 3.0), (12.5, 3.0), (12.5, 7.5), (2.5, 7.5)],
                ACCENT,
                140,
            ),
            face(
                &[(5.0, 7.5), (10.0, 7.5), (10.0, 21.0), (5.0, 21.0)],
                SOLID,
                100,
            ),
            line((5.0, 12.0), (10.0, 10.5), LINE, 1.2),
            line((5.0, 15.5), (10.0, 14.0), LINE, 1.2),
            line((5.0, 19.0), (10.0, 17.5), LINE, 1.2),
            face(&hex, WARM, 130),
            ellipse(17.0, 16.5, 2.0, 2.0, LINE, None, 1.3),
        ]
    });
    add(
        "weld",
        vec![
            face(
                &[(3.0, 15.0), (11.0, 15.0), (11.0, 19.0), (3.0, 19.0)],
                SOLID,
                100,
            ),
            face(
                &[(13.0, 15.0), (21.0, 15.0), (21.0, 19.0), (13.0, 19.0)],
                SOLID,
                100,
            ),
            poly(
                &[
                    (9.5, 14.0),
                    (11.0, 11.0),
                    (12.0, 14.0),
                    (13.0, 11.0),
                    (14.5, 14.0),
                ],
                WARM,
                1.8,
            ),
            line((12.0, 3.5), (12.0, 8.5), LINE, 1.6),
            line((9.8, 5.0), (14.2, 5.0), LINE, 1.6),
        ],
    );

    // ---- the rest of an everyday window
    add("settings", {
        let mut pts = Vec::new();
        for k in 0..8 {
            let c = k as f32 * 45.0;
            for (d, r) in [(-13.0_f32, 7.0_f32), (-9.0, 9.8), (9.0, 9.8), (13.0, 7.0)] {
                let a = (c + d).to_radians();
                pts.push((12.0 + r * a.cos(), 12.0 + r * a.sin()));
            }
        }
        vec![
            face(&pts, SOLID, 100),
            circle(12.0, 12.0, 3.2, LINE, None, 1.6),
        ]
    });
    add(
        "help",
        vec![
            circle(12.0, 12.0, 9.0, ACCENT, None, 1.7),
            earc(12.0, 9.5, 2.6, 2.4, 20.0, 270.0, LINE, 1.8),
            line((12.0, 12.0), (12.0, 14.0), LINE, 1.8),
            dot(12.0, 17.0, 1.1, LINE),
        ],
    );
    add(
        "copy",
        vec![
            face(
                &[(4.0, 3.5), (13.0, 3.5), (13.0, 15.0), (4.0, 15.0)],
                SOLID,
                60,
            ),
            face(
                &[(9.0, 8.5), (18.0, 8.5), (18.0, 20.5), (9.0, 20.5)],
                ACCENT,
                90,
            ),
        ],
    );
    add(
        "cut",
        vec![
            line((8.0, 3.5), (15.5, 15.0), LINE, 1.7),
            line((16.0, 3.5), (8.5, 15.0), LINE, 1.7),
            circle(7.5, 18.0, 3.0, ACCENT, None, 1.7),
            circle(16.5, 18.0, 3.0, ACCENT, None, 1.7),
        ],
    );
    add(
        "paste",
        vec![
            face(
                &[(4.5, 5.0), (19.5, 5.0), (19.5, 21.0), (4.5, 21.0)],
                WARM,
                80,
            ),
            face(
                &[(8.5, 3.0), (15.5, 3.0), (15.5, 7.5), (8.5, 7.5)],
                ACCENT,
                160,
            ),
            face(
                &[(8.0, 11.0), (16.0, 11.0), (16.0, 19.0), (8.0, 19.0)],
                SOLID,
                90,
            ),
        ],
    );
    // ---- sculpt (F14.2)
    add(
        "sculpt_create",
        vec![
            shape(
                vec![
                    Cmd::Move(4.0, 15.0),
                    Cmd::Cubic(2.5, 8.0, 8.0, 4.0, 12.0, 5.0),
                    Cmd::Cubic(17.0, 5.0, 20.0, 9.0, 19.5, 14.0),
                    Cmd::Cubic(19.0, 19.0, 6.0, 20.0, 4.0, 15.0),
                ],
                SOLID,
                110,
            ),
            line((17.5, 2.5), (17.5, 8.5), GREEN, 1.8),
            line((14.5, 5.5), (20.5, 5.5), GREEN, 1.8),
        ],
    );
    add(
        "brush_draw",
        vec![
            poly(
                &[
                    (3.0, 17.0),
                    (8.0, 17.0),
                    (9.5, 12.0),
                    (12.0, 9.0),
                    (14.5, 12.0),
                    (16.0, 17.0),
                    (21.0, 17.0),
                ],
                LINE,
                1.7,
            ),
            fill(
                &[(3.0, 17.0), (21.0, 17.0), (21.0, 21.0), (3.0, 21.0)],
                SOLID,
                110,
            ),
            line((12.0, 7.0), (12.0, 2.5), ACCENT, 1.6),
            fill(&[(12.0, 2.0), (9.8, 5.0), (14.2, 5.0)], ACCENT, 255),
        ],
    );
    add(
        "brush_smooth",
        vec![
            poly(
                &[
                    (3.0, 8.0),
                    (5.0, 5.0),
                    (7.0, 8.0),
                    (9.0, 5.0),
                    (11.0, 8.0),
                    (13.0, 5.0),
                ],
                SOLID,
                1.5,
            ),
            line((13.0, 6.5), (21.0, 6.5), LINE, 1.7),
            earc(12.0, 17.0, 8.0, 3.0, 0.0, 180.0, ACCENT, 1.5),
            line((4.0, 17.0), (20.0, 17.0), LINE, 1.7),
        ],
    );
    add(
        "brush_pinch",
        vec![
            face(&[(3.0, 12.0), (9.5, 4.0), (9.5, 20.0)], SOLID, 100),
            face(&[(21.0, 12.0), (14.5, 4.0), (14.5, 20.0)], SOLID, 100),
            line((12.0, 3.5), (12.0, 20.5), WARM, 1.6),
            fill(&[(12.0, 12.0), (10.0, 10.0), (10.0, 14.0)], WARM, 255),
        ],
    );
    add("brush_inflate", {
        let mut o = vec![circle(12.0, 12.0, 5.0, SOLID, Some(120), 1.5)];
        o.extend(arrow((12.0, 6.0), (12.0, 2.0), ACCENT, 1.5, 2.6));
        o.extend(arrow((12.0, 18.0), (12.0, 22.0), ACCENT, 1.5, 2.6));
        o.extend(arrow((6.0, 12.0), (2.0, 12.0), ACCENT, 1.5, 2.6));
        o.extend(arrow((18.0, 12.0), (22.0, 12.0), ACCENT, 1.5, 2.6));
        o
    });
    add(
        "brush_flatten",
        vec![
            poly(
                &[
                    (3.0, 17.0),
                    (7.0, 17.0),
                    (9.0, 11.0),
                    (12.0, 8.0),
                    (15.0, 11.0),
                    (17.0, 17.0),
                    (21.0, 17.0),
                ],
                SOLID,
                1.5,
            ),
            line((3.0, 11.5), (21.0, 11.5), WARM, 1.7),
            fill(
                &[(3.0, 17.0), (21.0, 17.0), (21.0, 21.0), (3.0, 21.0)],
                SOLID,
                110,
            ),
        ],
    );
    add("brush_grab", {
        let mut o = vec![
            poly(&[(3.0, 18.0), (7.0, 18.0)], LINE, 1.7),
            poly(
                &[(7.0, 18.0), (9.0, 11.0), (12.0, 8.0), (15.0, 9.0)],
                LINE,
                1.7,
            ),
            poly(
                &[(15.0, 9.0), (17.0, 14.0), (17.0, 18.0), (21.0, 18.0)],
                LINE,
                1.7,
            ),
            dot(12.0, 8.0, 2.0, WARM),
        ];
        o.extend(arrow((12.0, 8.0), (20.0, 4.0), WARM, 1.5, 2.6));
        o
    });
    add(
        "brush_mask",
        vec![
            circle(12.0, 12.0, 8.5, SOLID, Some(60), 1.5),
            fill(
                &[
                    (12.0, 3.5),
                    (15.0, 4.2),
                    (17.8, 6.2),
                    (19.8, 9.0),
                    (20.5, 12.0),
                    (12.0, 12.0),
                ],
                ACCENT,
                200,
            ),
            line((5.5, 16.0), (9.0, 19.5), LINE, 1.3),
            line((8.5, 13.0), (12.5, 17.0), LINE, 1.3),
        ],
    );
    add(
        "sculpt_layers",
        vec![
            face(
                &[(3.0, 17.0), (12.0, 12.0), (21.0, 17.0), (12.0, 22.0)],
                SOLID,
                80,
            ),
            face(
                &[(3.0, 12.0), (12.0, 7.0), (21.0, 12.0), (12.0, 17.0)],
                SOLID,
                110,
            ),
            face(
                &[(3.0, 7.0), (12.0, 2.5), (21.0, 7.0), (12.0, 12.0)],
                ACCENT,
                160,
            ),
        ],
    );
    add(
        "heat_map",
        vec![
            fill(
                &[(3.0, 4.0), (9.0, 4.0), (9.0, 20.0), (3.0, 20.0)],
                ACCENT,
                230,
            ),
            fill(
                &[(9.0, 4.0), (13.0, 4.0), (13.0, 20.0), (9.0, 20.0)],
                GREEN,
                230,
            ),
            fill(
                &[(13.0, 4.0), (17.0, 4.0), (17.0, 20.0), (13.0, 20.0)],
                WARM,
                230,
            ),
            fill(
                &[(17.0, 4.0), (21.0, 4.0), (21.0, 20.0), (17.0, 20.0)],
                RED,
                230,
            ),
            outline(
                &[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)],
                LINE,
                1.4,
            ),
        ],
    );
    add("stretch_list", {
        let mut o = vec![
            line((3.0, 6.0), (10.0, 6.0), LINE, 1.5),
            line((3.0, 12.0), (10.0, 12.0), LINE, 1.5),
            line((3.0, 18.0), (10.0, 18.0), LINE, 1.5),
            dot(12.5, 6.0, 1.5, WARM),
            dot(12.5, 12.0, 1.5, WARM),
        ];
        o.extend(arrow((14.0, 18.0), (21.0, 18.0), WARM, 1.5, 2.6));
        o.extend(arrow((21.0, 18.0), (14.0, 18.0), WARM, 1.5, 2.6));
        o
    });
    add(
        "rebake",
        vec![
            face(
                &[(4.0, 12.0), (12.0, 8.0), (20.0, 12.0), (12.0, 16.0)],
                SOLID,
                120,
            ),
            earc(12.0, 12.0, 8.5, 8.5, 20.0, 160.0, WARM, 1.6),
            fill(&[(2.2, 7.5), (5.6, 5.4), (6.0, 9.6)], WARM, 255),
            line((4.0, 19.5), (20.0, 19.5), LINE, 1.6),
        ],
    );
    add("retarget", {
        let mut o = vec![
            circle(12.0, 12.0, 7.0, SOLID, None, 1.5),
            circle(12.0, 12.0, 3.0, SOLID, None, 1.5),
            dot(12.0, 12.0, 1.2, WARM),
            line((12.0, 2.5), (12.0, 6.0), LINE, 1.5),
            line((12.0, 18.0), (12.0, 21.5), LINE, 1.5),
            line((2.5, 12.0), (6.0, 12.0), LINE, 1.5),
            line((18.0, 12.0), (21.5, 12.0), LINE, 1.5),
        ];
        o.extend(arrow((21.0, 3.0), (15.0, 9.0), WARM, 1.4, 2.4));
        o
    });
    add(
        "loose_anchor",
        vec![
            circle(8.0, 8.0, 3.0, WARM, Some(200), 1.4),
            dashed((10.0, 10.5), (15.0, 15.0), LINE, 1.4),
            line((13.0, 20.0), (21.0, 20.0), LINE, 1.7),
            dot(17.0, 17.5, 1.6, RED),
            line((3.0, 20.0), (9.0, 20.0), LINE, 1.7),
        ],
    );
    add("resize_frame", {
        let mut o = vec![rect(6.0, 8.0, 10.0, 10.0, SOLID, Some(90), 1.5)];
        o.extend(arrow((15.0, 9.0), (21.0, 3.0), ACCENT, 1.5, 2.6));
        o.extend(arrow((7.0, 17.0), (3.0, 21.0), ACCENT, 1.5, 2.6));
        o
    });
    add("health_export", {
        let mut o = vec![
            face(
                &[
                    (10.0, 3.0),
                    (17.0, 5.5),
                    (17.0, 12.0),
                    (10.0, 17.5),
                    (3.0, 12.0),
                    (3.0, 5.5),
                ],
                SOLID,
                110,
            ),
            poly(&[(6.5, 10.0), (9.5, 13.0), (14.0, 7.0)], GREEN, 1.8),
        ];
        o.extend(arrow((15.0, 21.0), (22.0, 21.0), ACCENT, 1.5, 2.6));
        o
    });
    add(
        "warning",
        vec![
            face(&[(12.0, 3.5), (21.5, 20.0), (2.5, 20.0)], WARM, 160),
            line((12.0, 9.5), (12.0, 14.5), LINE, 1.9),
            dot(12.0, 17.2, 1.1, LINE),
        ],
    );
    v
}

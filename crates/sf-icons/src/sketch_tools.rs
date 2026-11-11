//! The icons of the sketch's edit tools, drawn in the manner of the others: trim, extend, split,
//! offset, rotate, scale and the elliptic arc. (Fillet, chamfer, mirror, the patterns, move,
//! copy and the ellipse have theirs already.)

use crate::new::builder::*;
use crate::tone::{ACCENT, LINE, SOLID, WARM};
use crate::{Icon, Op};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// The two wings of an arrow head whose tip is at `tip`, pointing along `dir` (screen space).
fn head(tip: (f32, f32), dir: (f32, f32), size: f32) -> Op {
    let len = dir.0.hypot(dir.1);
    let (dx, dy) = (dir.0 / len, dir.1 / len);
    let (px, py) = (-dy, dx);
    let wing = |s: f32| {
        (
            tip.0 - size * (dx + s * 0.6 * px),
            tip.1 - size * (dy + s * 0.6 * py),
        )
    };
    poly(&[wing(1.0), tip, wing(-1.0)], LINE, 1.7)
}

/// The sketch-tool icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    add(
        "sk_elliptic_arc",
        vec![
            earc(12.0, 12.0, 9.0, 5.5, -30.0, 200.0, LINE, 1.7),
            dot(19.8, 14.75, 1.6, ACCENT),
            dot(3.5, 13.9, 1.6, ACCENT),
            dot(12.0, 12.0, 1.2, WARM),
        ],
    );
    add(
        "sk_parabola",
        vec![
            poly(
                &[
                    (5.00, 13.88),
                    (6.50, 16.22),
                    (8.00, 18.00),
                    (9.50, 19.22),
                    (11.00, 19.88),
                    (12.00, 20.00),
                    (13.00, 19.88),
                    (14.50, 19.22),
                    (16.00, 18.00),
                    (17.50, 16.22),
                    (19.00, 13.88),
                ],
                LINE,
                1.7,
            ),
            dot(12.0, 20.0, 1.5, ACCENT),
            dot(12.0, 18.0, 1.3, WARM),
        ],
    );
    add(
        "sk_hyperbola",
        vec![
            dashed((4.0, 4.5), (20.0, 19.5), ACCENT, 1.0),
            dashed((4.0, 19.5), (20.0, 4.5), ACCENT, 1.0),
            poly(
                &[
                    (15.45, 4.38),
                    (13.63, 7.30),
                    (12.56, 9.45),
                    (12.14, 10.78),
                    (12.00, 12.00),
                    (12.14, 13.22),
                    (12.56, 14.55),
                    (13.63, 16.70),
                    (15.45, 19.62),
                ],
                LINE,
                1.7,
            ),
            dot(12.0, 12.0, 1.2, WARM),
        ],
    );
    add(
        "sk_trim",
        vec![
            line((12.0, 3.5), (12.0, 20.5), ACCENT, 1.7),
            line((3.5, 12.0), (12.0, 12.0), LINE, 1.9),
            dashed((12.0, 12.0), (20.5, 12.0), WARM, 1.6),
            dot(12.0, 12.0, 1.7, LINE),
        ],
    );
    add(
        "sk_extend",
        vec![
            line((19.5, 4.0), (19.5, 20.0), ACCENT, 1.9),
            line((3.5, 12.0), (11.0, 12.0), LINE, 1.9),
            dashed((11.0, 12.0), (18.5, 12.0), WARM, 1.6),
            dot(3.5, 12.0, 1.5, LINE),
        ],
    );
    add(
        "sk_split",
        vec![
            line((3.5, 12.0), (20.5, 12.0), LINE, 1.9),
            line((12.0, 4.0), (12.0, 8.5), ACCENT, 1.7),
            line((12.0, 15.5), (12.0, 20.0), ACCENT, 1.7),
            dot(12.0, 12.0, 2.4, WARM),
        ],
    );
    add(
        "sk_offset",
        vec![
            poly(&[(3.5, 3.5), (3.5, 20.5), (20.5, 20.5)], LINE, 1.9),
            poly(&[(9.0, 9.0), (9.0, 15.0), (15.0, 15.0)], ACCENT, 1.9),
        ],
    );
    add(
        "sk_rotate",
        vec![
            arc(12.0, 12.0, 8.5, 30.0, 300.0, LINE, 1.8),
            head((17.5, 18.6), (0.866, -0.5), 3.2),
            dot(12.0, 12.0, 2.0, ACCENT),
        ],
    );
    add(
        "sk_scale",
        vec![
            outline(
                &[(3.5, 4.0), (20.5, 4.0), (20.5, 21.0), (3.5, 21.0)],
                ACCENT,
                1.5,
            ),
            face(
                &[(3.5, 14.0), (11.0, 14.0), (11.0, 21.0), (3.5, 21.0)],
                SOLID,
                100,
            ),
            line((11.5, 13.5), (18.0, 7.0), LINE, 1.7),
            poly(&[(18.0, 11.5), (18.0, 7.0), (13.5, 7.0)], LINE, 1.7),
        ],
    );
    add(
        "sk_point",
        vec![
            line((12.0, 5.0), (12.0, 19.0), LINE, 1.8),
            line((5.0, 12.0), (19.0, 12.0), LINE, 1.8),
            dot(12.0, 12.0, 2.2, ACCENT),
        ],
    );
    // the slots: a straight one (rails and two round ends), and one bent round an arc
    let stadium = || -> Vec<Op> {
        vec![
            line((5.5, 6.0), (18.5, 6.0), LINE, 1.8),
            line((5.5, 14.0), (18.5, 14.0), LINE, 1.8),
            arc(5.5, 10.0, 4.0, 90.0, 270.0, LINE, 1.8),
            arc(18.5, 10.0, 4.0, -90.0, 90.0, LINE, 1.8),
        ]
    };
    add("sk_slot_overall", {
        let mut v = stadium();
        v.extend([
            line((1.5, 19.0), (22.5, 19.0), ACCENT, 1.5),
            line((1.5, 16.5), (1.5, 21.5), ACCENT, 1.5),
            line((22.5, 16.5), (22.5, 21.5), ACCENT, 1.5),
        ]);
        v
    });
    add("sk_slot_centre", {
        let mut v = stadium();
        v.extend([
            dashed((5.5, 10.0), (18.5, 10.0), WARM, 1.4),
            dot(12.0, 10.0, 1.9, ACCENT),
            dot(18.5, 10.0, 1.6, ACCENT),
        ]);
        v
    });
    let bent = || -> Vec<Op> {
        vec![
            arc(12.0, 21.0, 11.0, 30.0, 150.0, LINE, 1.8),
            arc(12.0, 21.0, 6.0, 30.0, 150.0, LINE, 1.8),
            // the round ends, away from the slot: 6.5 / 2 = 2.75 across the rails
            arc(
                12.0 + 8.5 * 0.866,
                21.0 - 8.5 * 0.5,
                2.5,
                -150.0,
                30.0,
                LINE,
                1.8,
            ),
            arc(
                12.0 - 8.5 * 0.866,
                21.0 - 8.5 * 0.5,
                2.5,
                150.0,
                330.0,
                LINE,
                1.8,
            ),
        ]
    };
    add("sk_slot_arc3", {
        let mut v = bent();
        v.extend([
            dot(12.0 + 8.5 * 0.866, 21.0 - 8.5 * 0.5, 1.6, ACCENT),
            dot(12.0 - 8.5 * 0.866, 21.0 - 8.5 * 0.5, 1.6, ACCENT),
            dot(12.0, 21.0 - 8.5, 1.6, WARM),
        ]);
        v
    });
    add("sk_slot_arc_centre", {
        let mut v = bent();
        v.extend([
            dashed(
                (12.0, 21.0),
                (12.0 + 8.5 * 0.866, 21.0 - 8.5 * 0.5),
                WARM,
                1.3,
            ),
            dashed(
                (12.0, 21.0),
                (12.0 - 8.5 * 0.866, 21.0 - 8.5 * 0.5),
                WARM,
                1.3,
            ),
            dot(12.0, 21.0, 1.9, ACCENT),
        ]);
        v
    });
    // Free Colour: a held line in the ink, a loose one in the accent
    add(
        "free_colour",
        vec![
            line((3.5, 18.0), (12.0, 18.0), LINE, 2.2),
            dot(3.5, 18.0, 1.8, LINE),
            dot(12.0, 18.0, 1.8, LINE),
            line((12.0, 18.0), (20.0, 6.0), ACCENT, 2.2),
            dot(20.0, 6.0, 2.0, ACCENT),
        ],
    );
    add(
        "sk_arc3",
        vec![
            arc(12.0, 17.0, 11.0, 35.0, 145.0, LINE, 1.8),
            dot(3.0, 10.5, 1.8, ACCENT),
            dot(21.0, 10.5, 1.8, ACCENT),
            dot(12.0, 6.0, 1.8, WARM),
        ],
    );
    add(
        "sk_arc_tangent",
        vec![
            line((2.5, 18.0), (11.0, 18.0), LINE, 1.9),
            arc(11.0, 10.0, 8.0, -90.0, 20.0, LINE, 1.9),
            dashed((11.0, 18.0), (11.0, 10.0), WARM, 1.4),
            dot(11.0, 18.0, 1.8, ACCENT),
            dot(18.5, 7.3, 1.8, ACCENT),
        ],
    );
    add(
        "sk_dim_angle",
        vec![
            line((4.0, 19.0), (20.0, 19.0), LINE, 1.8),
            line((4.0, 19.0), (17.0, 5.0), LINE, 1.8),
            arc(4.0, 19.0, 9.0, 0.0, 47.0, ACCENT, 1.6),
        ],
    );
    add(
        "sk_dim_radius",
        vec![
            circle(12.0, 12.0, 9.0, LINE, None, 1.8),
            line((12.0, 12.0), (18.4, 5.6), ACCENT, 1.8),
            dot(12.0, 12.0, 1.6, ACCENT),
        ],
    );
    add(
        "sk_dim_arclen",
        vec![
            arc(12.0, 21.0, 9.0, 40.0, 140.0, LINE, 1.8),
            arc(12.0, 21.0, 13.0, 40.0, 140.0, ACCENT, 1.5),
            line(
                (12.0 + 9.0 * 0.766, 21.0 - 9.0 * 0.643),
                (12.0 + 13.0 * 0.766, 21.0 - 13.0 * 0.643),
                ACCENT,
                1.0,
            ),
            line(
                (12.0 - 9.0 * 0.766, 21.0 - 9.0 * 0.643),
                (12.0 - 13.0 * 0.766, 21.0 - 13.0 * 0.643),
                ACCENT,
                1.0,
            ),
        ],
    );
    add(
        "sk_dim_sym",
        vec![
            dashed((12.0, 2.5), (12.0, 21.5), WARM, 1.6),
            line((5.0, 12.0), (19.0, 12.0), ACCENT, 1.8),
            dot(5.0, 12.0, 1.8, LINE),
            dot(19.0, 12.0, 1.8, LINE),
        ],
    );
    add(
        "sk_text",
        vec![
            line((5.0, 5.5), (19.0, 5.5), LINE, 2.0),
            line((12.0, 5.5), (12.0, 19.5), LINE, 2.0),
            line((8.5, 19.5), (15.5, 19.5), ACCENT, 1.6),
            dot(5.0, 5.5, 1.3, WARM),
            dot(19.0, 5.5, 1.3, WARM),
        ],
    );
    add(
        "sk_image",
        vec![
            outline(
                &[(3.5, 5.0), (20.5, 5.0), (20.5, 19.0), (3.5, 19.0)],
                LINE,
                1.6,
            ),
            poly(
                &[
                    (3.5, 17.0),
                    (9.0, 11.0),
                    (13.0, 15.0),
                    (16.0, 12.0),
                    (20.5, 16.5),
                ],
                ACCENT,
                1.6,
            ),
            dot(16.5, 8.5, 1.6, WARM),
        ],
    );
    add(
        "import_dxf",
        vec![
            outline(
                &[
                    (5.0, 3.5),
                    (14.0, 3.5),
                    (19.0, 8.5),
                    (19.0, 20.5),
                    (5.0, 20.5),
                ],
                LINE,
                1.6,
            ),
            poly(&[(14.0, 3.5), (14.0, 8.5), (19.0, 8.5)], LINE, 1.4),
            line((12.0, 10.5), (12.0, 17.0), ACCENT, 1.9),
            poly(&[(9.0, 14.0), (12.0, 17.0), (15.0, 14.0)], ACCENT, 1.9),
        ],
    );
    v
}

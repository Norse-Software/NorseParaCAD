//! The icons of the toolbar in the Print tab's 3D view: move, rotate, lay flat, scale, supports,
//! colour paint, cut view, check and the green return arrow.

use crate::new::builder::*;
use crate::tone::{ACCENT, GREEN, LINE, SOLID, WARM};
use crate::{Icon, Op};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// The print-tool icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    // move: arrows to the four sides from one point
    let mut ops = Vec::new();
    ops.extend(arrow((12.0, 12.0), (12.0, 3.0), LINE, 1.6, 3.2));
    ops.extend(arrow((12.0, 12.0), (12.0, 21.0), LINE, 1.6, 3.2));
    ops.extend(arrow((12.0, 12.0), (3.0, 12.0), LINE, 1.6, 3.2));
    ops.extend(arrow((12.0, 12.0), (21.0, 12.0), WARM, 1.6, 3.2));
    ops.push(dot(12.0, 12.0, 2.0, ACCENT));
    add("pt_move", ops);

    // rotate: a ring seen at an angle with an arrow head on it
    let mut ops = vec![
        earc(12.0, 13.0, 9.0, 4.5, 20.0, 340.0, LINE, 1.6),
        earc(12.0, 13.0, 9.0, 4.5, 200.0, 340.0, SOLID, 1.0),
    ];
    ops.push(fill(&[(21.0, 13.0), (17.5, 9.0), (24.0, 9.5)], WARM, 255));
    ops.push(dot(12.0, 13.0, 2.0, ACCENT));
    add("pt_rotate", ops);

    // lay flat: a tilted block with a face going down onto a plane
    add(
        "pt_layflat",
        vec![
            face(
                &[(2.0, 21.0), (14.0, 21.0), (22.0, 17.0), (10.0, 17.0)],
                SOLID,
                90,
            ),
            face(
                &[(5.0, 12.0), (11.0, 5.0), (19.0, 9.0), (13.0, 15.0)],
                ACCENT,
                110,
            ),
            line((12.0, 15.0), (12.0, 18.0), WARM, 1.6),
            fill(&[(12.0, 19.5), (10.0, 16.5), (14.0, 16.5)], WARM, 255),
        ],
    );

    // scale: a small square inside a larger one with an arrow between the corners
    let mut ops = vec![
        rect(3.0, 11.0, 10.0, 10.0, LINE, None, 1.6),
        rect(11.0, 3.0, 10.0, 10.0, ACCENT, Some(60), 1.2),
    ];
    ops.extend(arrow((9.0, 15.0), (16.0, 8.0), WARM, 1.6, 3.0));
    add("pt_scale", ops);

    // support: a leaning body held up by a post
    add(
        "pt_support",
        vec![
            line((3.0, 21.5), (21.0, 21.5), SOLID, 1.6),
            face(
                &[(4.0, 12.0), (20.0, 6.0), (21.0, 10.0), (5.0, 16.0)],
                ACCENT,
                120,
            ),
            line((9.0, 21.0), (9.0, 14.0), WARM, 2.0),
            line((15.0, 21.0), (15.0, 10.0), WARM, 2.0),
            dot(9.0, 14.0, 1.4, WARM),
            dot(15.0, 10.0, 1.4, WARM),
        ],
    );

    // paint: a brush stroke with a round tip
    add(
        "pt_paint",
        vec![
            line((4.0, 20.0), (13.0, 11.0), WARM, 2.4),
            face(
                &[(12.0, 12.0), (17.0, 3.0), (21.0, 7.0), (12.0, 12.0)],
                LINE,
                120,
            ),
            dot(5.0, 19.0, 2.4, GREEN),
            line((3.0, 22.0), (8.0, 22.0), GREEN, 1.4),
        ],
    );

    // cut view: a block cut open by a plane
    add(
        "pt_cut",
        vec![
            face(
                &[(3.0, 10.0), (12.0, 6.0), (21.0, 10.0), (12.0, 14.0)],
                WARM,
                120,
            ),
            face(
                &[(3.0, 10.0), (12.0, 14.0), (12.0, 21.0), (3.0, 17.0)],
                SOLID,
                100,
            ),
            face(
                &[(12.0, 14.0), (21.0, 10.0), (21.0, 17.0), (12.0, 21.0)],
                ACCENT,
                70,
            ),
            dashed((2.0, 12.0), (22.0, 12.0), WARM, 1.2),
        ],
    );

    // check: a tick in a shield-like outline
    add(
        "pt_check",
        vec![
            outline(
                &[
                    (12.0, 2.5),
                    (20.0, 5.5),
                    (19.0, 14.0),
                    (12.0, 21.5),
                    (5.0, 14.0),
                    (4.0, 5.5),
                ],
                LINE,
                1.6,
            ),
            poly(&[(8.0, 12.0), (11.0, 15.0), (16.5, 8.0)], GREEN, 2.0),
        ],
    );

    // return: the green arrow of the slicer's tool cards
    let mut ops = vec![poly(&[(19.0, 5.0), (19.0, 14.0), (7.0, 14.0)], GREEN, 2.0)];
    ops.push(fill(&[(3.0, 14.0), (9.0, 9.5), (9.0, 18.5)], GREEN, 255));
    add("pt_return", ops);
    v
}

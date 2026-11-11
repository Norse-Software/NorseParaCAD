//! The icons of the rib, emboss, face-function and scale buttons.

use crate::new::builder::*;
use crate::tone::{ACCENT, LINE, SOLID, WARM};
use crate::{Icon, Op};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// The icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    // rib: a floor between two walls with a thin web across the gap
    add(
        "rib",
        vec![
            face(
                &[(2.0, 4.0), (8.0, 4.0), (8.0, 20.0), (2.0, 20.0)],
                SOLID,
                100,
            ),
            face(
                &[(16.0, 4.0), (22.0, 4.0), (22.0, 20.0), (16.0, 20.0)],
                SOLID,
                100,
            ),
            face(
                &[(8.0, 16.0), (16.0, 16.0), (16.0, 20.0), (8.0, 20.0)],
                SOLID,
                100,
            ),
            face(
                &[(8.0, 9.0), (16.0, 9.0), (16.0, 16.0), (8.0, 16.0)],
                ACCENT,
                160,
            ),
            line((8.0, 9.0), (16.0, 9.0), WARM, 1.8),
        ],
    );
    // emboss: a plate with a raised bar
    add(
        "emboss",
        vec![
            face(
                &[(2.0, 14.0), (22.0, 14.0), (22.0, 20.0), (2.0, 20.0)],
                SOLID,
                100,
            ),
            face(
                &[(7.0, 8.0), (17.0, 8.0), (17.0, 14.0), (7.0, 14.0)],
                ACCENT,
                160,
            ),
            line((7.0, 8.0), (17.0, 8.0), LINE, 1.6),
            dashed((2.0, 14.0), (7.0, 14.0), WARM, 1.2),
            dashed((17.0, 14.0), (22.0, 14.0), WARM, 1.2),
        ],
    );
    // delete face: a block with one face drawn dashed, and the cross over it
    add(
        "face_delete",
        vec![
            face(
                &[(3.0, 8.0), (17.0, 8.0), (17.0, 21.0), (3.0, 21.0)],
                SOLID,
                100,
            ),
            dashed((3.0, 8.0), (9.0, 3.0), WARM, 1.4),
            dashed((9.0, 3.0), (21.0, 3.0), WARM, 1.4),
            dashed((21.0, 3.0), (17.0, 8.0), WARM, 1.4),
            line((8.0, 12.0), (14.0, 18.0), ACCENT, 2.0),
            line((14.0, 12.0), (8.0, 18.0), ACCENT, 2.0),
        ],
    );
    // move face: a block whose top slides up, with an arrow
    add(
        "face_move",
        vec![
            face(
                &[(3.0, 12.0), (17.0, 12.0), (17.0, 21.0), (3.0, 21.0)],
                SOLID,
                100,
            ),
            face(
                &[(3.0, 6.0), (17.0, 6.0), (17.0, 10.0), (3.0, 10.0)],
                ACCENT,
                160,
            ),
            line((20.0, 20.0), (20.0, 6.0), LINE, 1.6),
            line((20.0, 6.0), (18.0, 8.5), LINE, 1.6),
            line((20.0, 6.0), (22.0, 8.5), LINE, 1.6),
        ],
    );
    // replace face: two steps, the lower one dashed up to the higher
    add(
        "face_replace",
        vec![
            face(
                &[(2.0, 10.0), (11.0, 10.0), (11.0, 21.0), (2.0, 21.0)],
                SOLID,
                100,
            ),
            face(
                &[(11.0, 15.0), (22.0, 15.0), (22.0, 21.0), (11.0, 21.0)],
                SOLID,
                100,
            ),
            dashed((11.0, 10.0), (22.0, 10.0), WARM, 1.6),
            dashed((22.0, 10.0), (22.0, 15.0), WARM, 1.6),
            dot(16.5, 12.5, 2.0, ACCENT),
        ],
    );
    // split face: a block with its top cut by a line
    add(
        "face_split",
        vec![
            face(
                &[(3.0, 10.0), (17.0, 10.0), (17.0, 21.0), (3.0, 21.0)],
                SOLID,
                100,
            ),
            face(
                &[(3.0, 10.0), (9.0, 4.0), (23.0, 4.0), (17.0, 10.0)],
                ACCENT,
                120,
            ),
            line((10.0, 10.0), (16.0, 4.0), WARM, 2.0),
        ],
    );
    // scale: a small square inside a larger one with an arrow out to the corner
    add(
        "scale",
        vec![
            face(
                &[(3.0, 14.0), (10.0, 14.0), (10.0, 21.0), (3.0, 21.0)],
                SOLID,
                140,
            ),
            face(
                &[(3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (3.0, 21.0)],
                SOLID,
                50,
            ),
            line((10.0, 14.0), (20.0, 4.0), ACCENT, 1.8),
            line((20.0, 4.0), (15.5, 4.5), ACCENT, 1.8),
            line((20.0, 4.0), (19.5, 8.5), ACCENT, 1.8),
        ],
    );
    v
}

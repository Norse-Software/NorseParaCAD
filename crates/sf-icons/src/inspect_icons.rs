//! The icons of the shape-analysis buttons in the Inspect tab: draft, curvature, smallest radius
//! and wall thickness.

use crate::new::builder::*;
use crate::tone::{ACCENT, LINE, SOLID, WARM};
use crate::{Icon, Op};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// The inspect icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    // draft: a tapered wall seen from the side with the pull arrow and the angle at its foot
    add(
        "draft_check",
        vec![
            face(
                &[(5.0, 20.0), (19.0, 20.0), (16.0, 5.0), (8.0, 5.0)],
                SOLID,
                100,
            ),
            line((5.0, 20.0), (8.0, 5.0), LINE, 1.6),
            line((19.0, 20.0), (16.0, 5.0), LINE, 1.6),
            dashed((5.0, 20.0), (5.0, 5.0), WARM, 1.2),
            poly(&[(5.0, 14.5), (6.2, 14.7), (6.6, 13.8)], ACCENT, 1.6),
            line((12.0, 3.0), (12.0, 9.0), ACCENT, 1.4),
        ],
    );
    // curvature: a curved surface with stripes across it
    add(
        "curvature",
        vec![
            face(
                &[
                    (3.0, 17.0),
                    (8.0, 9.0),
                    (16.0, 6.0),
                    (21.0, 9.0),
                    (21.0, 17.0),
                    (12.0, 20.0),
                ],
                SOLID,
                90,
            ),
            line((7.0, 16.5), (10.0, 8.0), WARM, 1.4),
            line((11.0, 18.0), (14.0, 6.5), ACCENT, 1.4),
            line((15.5, 18.5), (18.0, 7.5), WARM, 1.4),
            poly(
                &[(3.0, 17.0), (8.0, 9.0), (16.0, 6.0), (21.0, 9.0)],
                LINE,
                1.4,
            ),
        ],
    );
    // smallest radius: a rounded corner with its radius drawn from the centre
    add(
        "min_radius",
        vec![
            line((4.0, 4.0), (4.0, 20.0), LINE, 1.8),
            line((4.0, 20.0), (20.0, 20.0), LINE, 1.8),
            arc(12.0, 12.0, 8.0, 90.0, 180.0, ACCENT, 2.0),
            line((12.0, 12.0), (5.5, 17.5), WARM, 1.4),
            dot(12.0, 12.0, 1.8, WARM),
        ],
    );
    // wall thickness: a wall seen from the side with the ray that measures it
    add(
        "wall_thickness",
        vec![
            face(
                &[(3.0, 8.0), (21.0, 8.0), (21.0, 16.0), (3.0, 16.0)],
                SOLID,
                100,
            ),
            line((3.0, 8.0), (21.0, 8.0), LINE, 1.6),
            line((3.0, 16.0), (21.0, 16.0), LINE, 1.6),
            line((12.0, 8.5), (12.0, 15.5), ACCENT, 1.6),
            line((10.0, 8.5), (14.0, 8.5), ACCENT, 1.2),
            line((10.0, 15.5), (14.0, 15.5), ACCENT, 1.2),
        ],
    );
    v
}

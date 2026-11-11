//! The icons of the work-geometry buttons: an axis, a point and a coordinate system.

use crate::new::builder::*;
use crate::tone::{ACCENT, LINE, SOLID, WARM};
use crate::{Icon, Op};

fn icon(ops: Vec<Op>) -> Icon {
    Icon { ops }
}

/// The work-geometry icons by name.
pub fn all() -> Vec<(&'static str, Icon)> {
    let mut v: Vec<(&'static str, Icon)> = Vec::new();
    let mut add = |name: &'static str, ops: Vec<Op>| v.push((name, icon(ops)));

    // a work axis: a long line through two marked points, dashed where it goes on
    add(
        "work_axis",
        vec![
            dashed((2.5, 21.5), (6.0, 18.0), WARM, 1.4),
            line((6.0, 18.0), (18.0, 6.0), LINE, 1.8),
            dashed((18.0, 6.0), (21.5, 2.5), WARM, 1.4),
            dot(6.0, 18.0, 2.0, ACCENT),
            dot(18.0, 6.0, 2.0, ACCENT),
        ],
    );
    // a work point: a marked point above a plane, with the cross that finds it
    add(
        "work_point",
        vec![
            face(
                &[(3.0, 20.0), (13.0, 20.0), (21.0, 14.0), (11.0, 14.0)],
                SOLID,
                70,
            ),
            line((12.0, 3.0), (12.0, 15.0), LINE, 1.4),
            line((6.0, 9.0), (18.0, 9.0), LINE, 1.4),
            dot(12.0, 9.0, 2.6, ACCENT),
        ],
    );
    // a coordinate system: three axes from one origin
    add(
        "ucs",
        vec![
            line((6.0, 18.0), (21.0, 18.0), LINE, 1.8),
            line((6.0, 18.0), (6.0, 3.0), LINE, 1.8),
            line((6.0, 18.0), (15.0, 9.5), WARM, 1.8),
            dot(6.0, 18.0, 2.2, ACCENT),
            dot(21.0, 18.0, 1.5, LINE),
            dot(6.0, 3.0, 1.5, LINE),
        ],
    );
    v
}

//! The solid of the tabs an overlapping corner adds to the legs of its flanges (see
//! `sf_sheet::CornerTab`): each is a box of the sheet thickness in the leg's plane, from the end of
//! the bend to the free edge, past the end of the flange along its edge. It is built in the frame
//! of its flange and turned with the leg, the way `flange_solid` builds the leg.

use sf_kernel::Shape;
use sf_sheet::{Direction, Layout};

use super::kernel;
use crate::error::{Built, fail};

/// The tab solids of corner `corner`, in the part's coordinates.
pub(super) fn tab_solids(layout: &Layout, corner: i64, t: f64, name: &str) -> Built<Vec<Shape>> {
    let mut out = Vec::new();
    for tab in layout.corner_tabs.iter().filter(|c| c.corner == corner) {
        let Some(p) = layout.placed.iter().find(|p| p.id == tab.flange) else {
            return fail(format!(
                "{name}: the flange {} is not in the part",
                tab.flange
            ));
        };
        // local x is sigma times the distance along the edge
        let xs = [p.sigma * tab.s_range[0], p.sigma * tab.s_range[1]];
        let (x0, x1) = (xs[0].min(xs[1]), xs[0].max(xs[1]));
        let (axis_z, angle) = match p.direction {
            Direction::Up => (p.radius, p.angle),
            Direction::Down => (-t - p.radius, -p.angle),
        };
        let axis_at = [0.0, 0.0, axis_z];
        let axis = [1.0, 0.0, 0.0];
        let leg = sf_kernel::box_shape(x1 - x0, p.length, t, [x0, 0.0, -t], false)
            .map_err(|e| kernel(name, e))?;
        let leg = sf_kernel::rotate(&leg, axis_at, axis, angle).map_err(|e| kernel(name, e))?;
        out.push(
            sf_kernel::place_frame(&leg, p.start.origin, p.start.w, p.start.u)
                .map_err(|e| kernel(name, e))?,
        );
    }
    Ok(out)
}

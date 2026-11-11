//! The print check (F16.2) of the bodies as they stand on the plate. It reuses the checks of
//! `sculpt.health` (`sf_sculpt::export`): the mesh health (closed, outward, crossings, tiny
//! triangles), the wall thickness and the overhangs. Overhangs depend on how the body is turned,
//! so they are measured on the placed mesh, with the plate (Z = 0) as the bed. On top: whether
//! each body is inside the plate and whether the footprints of two bodies overlap.
//!
//! Pure: it works on triangle meshes in plate coordinates.

use sf_sculpt::export::{Mesh, OverhangOptions, health, overhangs, wall_thickness};

use crate::model::{Plate, V3};
use crate::place::Placed;

/// The most triangles a body may have for its wall thickness to be measured (it costs the
/// square of the count); the same cap as `sculpt.health`.
pub const TRIANGLE_CAP: usize = 30_000;

/// Faces within this distance of the plate rest on it (they need no support), mm.
pub const BED_TOLERANCE: f64 = 1e-4;

/// Overhang that no support holds, or wall thinner than the limit, counts as "needs attention"
/// from this area up, mm2 (a hair of area on a rounded edge is not worth a warning).
pub const ATTENTION_AREA_MM2: f64 = 1.0;

/// The three levels of the print check's headline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Nothing to warn about.
    Ready,
    /// The print is possible but something should be looked at: overhang no support holds,
    /// supports that were not made, thin walls.
    NeedsAttention,
    /// A blocker (outside the plate, touching, open mesh, ...).
    Stopped,
}

impl Level {
    /// Blockers win over attention; attention wins over ready.
    pub fn of(blockers: usize, attention: usize) -> Level {
        if blockers > 0 {
            Level::Stopped
        } else if attention > 0 {
            Level::NeedsAttention
        } else {
            Level::Ready
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Ready => "ready",
            Level::NeedsAttention => "needs_attention",
            Level::Stopped => "stopped",
        }
    }
}

/// What the check is asked to look for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckOptions {
    /// The thinnest wall that prints, mm.
    pub min_wall: f64,
    /// The largest overhang that prints without support, degrees from the vertical.
    pub max_overhang_deg: f64,
}

impl Default for CheckOptions {
    fn default() -> Self {
        CheckOptions {
            min_wall: sf_sculpt::export::DEFAULT_MIN_WALL,
            max_overhang_deg: 45.0,
        }
    }
}

/// The check of one body.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyCheck {
    pub triangles: usize,
    pub watertight: bool,
    pub printable_mesh: bool,
    pub self_intersections: usize,
    /// Triangles with (next to) no area.
    pub tiny_triangles: usize,
    pub volume: f64,
    pub overhang_area: f64,
    pub overhang_triangles: usize,
    /// The steepest face among the overhang, degrees from the vertical (90 for a flat ceiling);
    /// None when nothing overhangs. Not the limit: that is the option.
    pub overhang_worst_deg: Option<f64>,
    /// The lowest place of the overhang (its centroid nearest the plate), if any.
    pub overhang_lowest: Option<V3>,
    /// None when the wall thickness was not measured (over the cap).
    pub wall: Option<Wall>,
    /// Inside the plate (footprint and height).
    pub on_plate: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    pub min: Option<f64>,
    pub thin_triangles: usize,
    pub thin_area: f64,
    /// The middle of the thinnest triangle.
    pub thinnest_at: Option<V3>,
}

fn tolerance(m: &Mesh) -> f64 {
    let diag = m.bounding_box().map_or(0.0, |(lo, hi)| {
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    });
    1e-9 * diag.max(1.0)
}

/// Check one body on the plate (`mesh` in plate coordinates).
pub fn check_body(mesh: &Mesh, placed: &Placed, plate: &Plate, opt: &CheckOptions) -> BodyCheck {
    let h = health(mesh, tolerance(mesh));
    let o = overhangs(
        mesh,
        &OverhangOptions {
            build_direction: [0.0, 0.0, 1.0],
            max_angle_deg: opt.max_overhang_deg,
            // on a raft the body's bottom rests on the raft
            bed_height: Some(placed.min[2]),
            bed_tolerance: BED_TOLERANCE,
        },
    );
    let overhang_lowest = o
        .triangles
        .iter()
        .map(|&t| mesh.centroid(t as usize))
        .min_by(|a, b| a[2].total_cmp(&b[2]));
    let overhang_worst_deg = o
        .triangles
        .iter()
        .filter_map(|&t| mesh.unit_normal(t as usize))
        .map(|n| (90.0 - (-n[2]).clamp(-1.0, 1.0).acos().to_degrees()).clamp(0.0, 90.0))
        .reduce(f64::max);
    let wall = (mesh.triangles.len() <= TRIANGLE_CAP).then(|| {
        let w = wall_thickness(mesh, opt.min_wall);
        let thin_area = w.thin.iter().map(|&t| mesh.triangle_area(t as usize)).sum();
        let thinnest_at = w
            .per_triangle
            .iter()
            .enumerate()
            .filter_map(|(t, v)| v.map(|x| (t, x)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, x)| *x < opt.min_wall)
            .map(|(t, _)| mesh.centroid(t));
        Wall {
            min: w.min,
            thin_triangles: w.thin.len(),
            thin_area,
            thinnest_at,
        }
    });
    let eps = 1e-6;
    let on_plate = placed.min[0] >= -eps
        && placed.min[1] >= -eps
        && placed.max[0] <= plate.width + eps
        && placed.max[1] <= plate.depth + eps
        && placed.max[2] <= plate.height + eps
        // a round bed: every point of the body is inside the circle
        && (plate.shape == crate::model::BedShape::Rectangle
            || mesh.points.iter().all(|p| plate.contains_xy(p[0], p[1])));
    BodyCheck {
        triangles: mesh.triangles.len(),
        watertight: h.watertight,
        printable_mesh: h.printable(),
        self_intersections: h.self_intersections,
        tiny_triangles: h.degenerate_triangles.len(),
        volume: h.volume,
        overhang_area: o.area,
        overhang_triangles: o.triangles.len(),
        overhang_worst_deg,
        overhang_lowest,
        wall,
        on_plate,
    }
}

/// The pairs of bodies (indices into `placed`) whose footprints overlap by more than a hair.
pub fn overlaps(placed: &[Placed]) -> Vec<(usize, usize)> {
    let eps = 1e-6;
    let mut out = Vec::new();
    for i in 0..placed.len() {
        for j in i + 1..placed.len() {
            let (a, b) = (&placed[i], &placed[j]);
            // bodies on different plates never meet
            if a.plan.plate != b.plan.plate {
                continue;
            }
            let apart = (0..2).any(|k| a.max[k] <= b.min[k] + eps || b.max[k] <= a.min[k] + eps);
            if !apart {
                out.push((i, j));
            }
        }
    }
    out
}

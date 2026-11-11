//! The supports in the print check (`print.check`): what stops the print and what the supports
//! leave of the overhang.
//!
//! * a support (or a brim or a raft) that reaches outside the build plate stops the print;
//! * supports that touch each other (closer than [`APART`]) stop it: the slicer finds
//!   conflicting paths there (seen in Bambu Studio);
//! * a support that comes nearer its own body than its gap, or touches another body (or a
//!   brim or raft that touches another body or a support), stops it;
//! * the overhang a support holds: every made support that holds the model up (not the flat
//!   kinds) covers, seen from above, the overhang within `reach` of its contacts (the hull of
//!   its contact points grown by `reach`, round corners as 48-gons). What is left of the
//!   overhang's area outside every such area is "not reached"; that is a note, as overhang is.
//!
//! Pure: meshes in plate coordinates.

use serde_json::{Value, json};
use sf_sculpt::export::{Mesh, OverhangOptions, overhangs};

use crate::check::BED_TOLERANCE;
use crate::model::{Plate, Recipe, Role};
use crate::place::Placed;
use crate::support::clearance::Model;
use crate::support::commands::{APART, build_all, touching};
use crate::support::geom::{self, V2};
use crate::support::interface::as_made;

/// How far from its contacts a support holds the overhang by default, mm (half the spacing of
/// the suggested fins).
pub const DEFAULT_REACH: f64 = 4.0;

/// What the supports of one body leave of its overhang.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    pub body: String,
    /// The supports that hold this body up (made, not flat).
    pub supports: usize,
    /// The overhang's area, mm2 (the faces' own area, not seen from above).
    pub overhang: f64,
    /// The part of it within reach of a support, mm2.
    pub covered: f64,
}

/// The supports' part of the check.
#[derive(Debug, Clone, Default)]
pub struct SupportCheck {
    /// What stops the print.
    pub issues: Vec<String>,
    pub cover: Vec<Cover>,
    pub json: Value,
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// The polygon's part on the left of a b (`left`) or on its right.
fn clip_half(poly: &[V2], a: V2, b: V2, left: bool) -> Vec<V2> {
    let side = |p: V2| {
        let o = geom::orient(a, b, p);
        if left { o } else { -o }
    };
    let n = poly.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            out.push(p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            let t = sp / (sp - sq);
            out.push(geom::add(p, geom::scale(geom::sub(q, p), t)));
        }
    }
    out
}

/// The convex polygon `piece` less the convex counter-clockwise `zone`, as convex pieces.
pub fn minus(piece: &[V2], zone: &[V2]) -> Vec<Vec<V2>> {
    let mut out = Vec::new();
    let mut rest = piece.to_vec();
    let n = zone.len();
    for i in 0..n {
        let (a, b) = (zone[i], zone[(i + 1) % n]);
        let outside = clip_half(&rest, a, b, false);
        if outside.len() >= 3 && geom::area(&outside).abs() > 1e-12 {
            out.push(outside);
        }
        rest = clip_half(&rest, a, b, true);
        if rest.len() < 3 {
            break;
        }
    }
    out
}

/// The area of the convex counter-clockwise polygon `poly` outside every one of `zones`.
pub fn uncovered(poly: &[V2], zones: &[Vec<V2>]) -> f64 {
    let mut pieces = vec![poly.to_vec()];
    for z in zones {
        if z.len() < 3 {
            continue;
        }
        pieces = pieces.iter().flat_map(|p| minus(p, z)).collect();
        if pieces.is_empty() {
            return 0.0;
        }
    }
    pieces.iter().map(|p| geom::area(p).abs()).sum()
}

/// The overhang of a placed body that `zones` cover (seen from above), and all of it, mm2.
pub fn covered_overhang(mesh: &Mesh, bed: f64, max_deg: f64, zones: &[Vec<V2>]) -> (f64, f64) {
    let o = overhangs(
        mesh,
        &OverhangOptions {
            build_direction: [0.0, 0.0, 1.0],
            max_angle_deg: max_deg,
            bed_height: Some(bed),
            bed_tolerance: BED_TOLERANCE,
        },
    );
    let mut covered = 0.0;
    for &t in &o.triangles {
        let t = t as usize;
        let c = mesh.corners(t);
        let flat = geom::ccw(c.iter().map(|p| [p[0], p[1]]).collect());
        let seen = geom::area(&flat).abs();
        if seen < 1e-12 {
            continue;
        }
        let left = uncovered(&flat, zones);
        covered += mesh.triangle_area(t) * (1.0 - (left / seen).clamp(0.0, 1.0));
    }
    (covered, o.area)
}

fn outside(m: &Mesh, plate: &Plate) -> Option<(V2, V2)> {
    let (lo, hi) = m.bounding_box()?;
    let eps = 1e-6;
    let out = lo[0] < -eps
        || lo[1] < -eps
        || hi[0] > plate.width + eps
        || hi[1] > plate.depth + eps
        || hi[2] > plate.height + eps
        || m.points.iter().any(|p| !plate.contains_xy(p[0], p[1]));
    out.then_some(([lo[0], lo[1]], [hi[0], hi[1]]))
}

/// The supports (and the brims and rafts in `extras`: body, name, mesh on the plate) of a
/// recipe in the print check.
#[allow(clippy::too_many_arguments)]
pub fn check_supports(
    recipe: &Recipe,
    bodies: &[(String, Mesh)],
    placed: &[Placed],
    extras: &[(String, String, Mesh)],
    plate: &Plate,
    max_overhang_deg: f64,
    reach: f64,
) -> SupportCheck {
    let mut out = SupportCheck::default();
    if recipe.supports.is_empty() && extras.is_empty() {
        out.json = json!({"count": 0});
        return out;
    }
    let made = build_all(recipe, bodies, placed);
    // the bodies as they stand
    let stand: Vec<(String, Mesh)> = placed
        .iter()
        .filter_map(|p| {
            let (_, m) = bodies.iter().find(|(n, _)| *n == p.plan.body)?;
            Some((p.plan.body.clone(), p.mesh(m)))
        })
        .collect();
    let models: Vec<(&str, Model)> = stand
        .iter()
        .map(|(n, m)| (n.as_str(), Model::new(m)))
        .collect();
    let mut list = Vec::new();
    let mut made_count = 0;
    for (sp, b) in &made {
        let Some(m) = &b.mesh else {
            continue;
        };
        made_count += 1;
        let kind = sp.kind.name().replace('_', " ");
        let gap = as_made(recipe, sp).gap;
        let mut v =
            json!({"id": sp.id, "type": sp.kind.name(), "body": sp.body, "gap_mm": r3(gap)});
        if let Some((lo, hi)) = outside(m, plate) {
            v["outside_plate"] = json!(true);
            out.issues.push(format!(
                "Support {} ({kind} under `{}`) reaches outside the build plate (x {:.1} to {:.1}, y {:.1} to {:.1}).",
                sp.id, sp.body, lo[0], hi[0], lo[1], hi[1]
            ));
        }
        if !sp.kind.flat()
            && let Some(c) = b.clearance
            && c < gap - 1e-6
        {
            v["too_close_mm"] = json!(r3(c));
            out.issues.push(format!(
                "Support {} ({kind}) comes within {c:.3} mm of `{}`, closer than its gap of {gap} mm.",
                sp.id, sp.body
            ));
        }
        let mut others = Vec::new();
        for (name, model) in &models {
            if *name == sp.body {
                continue;
            }
            if model.distance(m, APART) < APART {
                others.push(*name);
                out.issues.push(format!(
                    "Support {} ({kind} under `{}`) touches the body `{name}`.",
                    sp.id, sp.body
                ));
            }
        }
        v["touches_bodies"] = json!(others);
        for (body, name, e) in extras {
            if Model::new(e).distance(m, APART) < APART {
                out.issues.push(format!(
                    "Support {} ({kind} under `{}`) touches `{name}` of `{body}`.",
                    sp.id, sp.body
                ));
            }
        }
        list.push(v);
    }
    let touch = touching(&made);
    let mut pairs = Vec::new();
    for (k, (sp, _)) in made.iter().enumerate() {
        for &o in &touch[k] {
            if o > sp.id {
                pairs.push(json!([sp.id, o]));
                out.issues.push(format!(
                    "Supports {} and {o} touch (closer than {APART} mm): the slicer finds conflicting paths there.",
                    sp.id
                ));
            }
        }
    }
    let mut extra_list = Vec::new();
    for (body, name, e) in extras {
        let mut v = json!({"body": body, "name": name});
        if let Some((lo, hi)) = outside(e, plate) {
            v["outside_plate"] = json!(true);
            out.issues.push(format!(
                "`{name}` reaches outside the build plate (x {:.1} to {:.1}, y {:.1} to {:.1}).",
                lo[0], hi[0], lo[1], hi[1]
            ));
        }
        for (other, model) in &models {
            if *other == body.as_str() {
                continue;
            }
            if model.distance(e, APART) < APART {
                out.issues
                    .push(format!("`{name}` touches the body `{other}`."));
            }
        }
        extra_list.push(v);
    }
    // what the supports leave of each body's overhang
    for p in placed {
        if p.plan.role != Role::Model {
            continue;
        }
        let zones: Vec<Vec<V2>> = made
            .iter()
            .filter(|(sp, b)| sp.body == p.plan.body && !sp.kind.flat() && b.mesh.is_some())
            .filter(|(_, b)| !b.contacts.is_empty())
            .map(|(_, b)| {
                let pts: Vec<V2> = b.contacts.iter().map(|c| [c[0], c[1]]).collect();
                geom::rounded_hull(&pts, reach, crate::support::build::ROUND_SEGMENTS)
            })
            .collect();
        if zones.is_empty() {
            continue;
        }
        let Some((_, mesh)) = stand.iter().find(|(n, _)| *n == p.plan.body) else {
            continue;
        };
        let (covered, all) = covered_overhang(mesh, p.min[2], max_overhang_deg, &zones);
        out.cover.push(Cover {
            body: p.plan.body.clone(),
            supports: zones.len(),
            overhang: all,
            covered,
        });
    }
    out.json = json!({
        "count": recipe.supports.len(),
        "made": made_count,
        "touching": pairs,
        "reach_mm": reach,
        "supports": list,
        "brims_and_rafts": extra_list,
    });
    out
}

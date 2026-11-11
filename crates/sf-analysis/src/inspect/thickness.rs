//! Wall thickness of a body by ray casting: from sample points on every triangle of the
//! tessellated surface a ray goes **inward, against the outward normal**, and the distance to the
//! first surface it meets is the thickness there. A 10 mm plate gives 10 on its two big faces, a
//! shell of wall `t` gives `t`, a spherical shell of wall `t` gives `t` (within the tessellation's
//! deflection).
//!
//! This is a sampling check, the same idea as the print check's wall thickness (`sf-sculpt`),
//! but for the tessellation of a CAD body and with a bounding volume hierarchy instead of
//! testing every ray against every triangle: a thin spot between samples can be missed on a
//! coarse mesh (every triangle is split into up to 64 sample points to make that rarer), and
//! a wall that is not parallel to the one across from it is measured **along the normal**, not at
//! its smallest distance (a face at the thin end of a wedge reads a little thick). Rays that
//! meet nothing (an open surface) give no value.
//!
//! Bounded work: bodies over `max_triangles` are refused with a message, the number of rays
//! is limited by `max_samples`, and a time budget ends a run that takes too long.

use std::time::{Duration, Instant};

use super::ray::{Bvh, sample_points, triangle_area, triangle_normal};
use super::{Surface, V3, invalid};
use sf_core::command::CommandError;

/// The most triangles a body may have.
pub const DEFAULT_MAX_TRIANGLES: usize = 40_000;
pub const HARD_MAX_TRIANGLES: usize = 200_000;
/// The most rays cast for one body.
pub const DEFAULT_MAX_SAMPLES: usize = 60_000;
pub const HARD_MAX_SAMPLES: usize = 400_000;
/// Seconds before a run gives up.
pub const DEFAULT_SECONDS: f64 = 30.0;

pub struct Options {
    pub max_triangles: usize,
    pub max_samples: usize,
    pub seconds: f64,
    /// Only the body of this name.
    pub body: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            max_triangles: DEFAULT_MAX_TRIANGLES,
            max_samples: DEFAULT_MAX_SAMPLES,
            seconds: DEFAULT_SECONDS,
            body: None,
        }
    }
}

/// The thickness found on one face.
#[derive(Debug, Clone, Copy)]
pub struct FaceThickness {
    pub min: f64,
    pub max: f64,
    pub at_min: V3,
    pub at_max: V3,
    /// The area of the triangles whose thickness (the least of their samples) is a number.
    pub area: f64,
}

pub struct BodyThickness {
    pub name: String,
    pub triangles: usize,
    pub rays: usize,
    pub levels: u32,
    /// Rays that met nothing.
    pub misses: usize,
}

pub struct Thickness {
    pub bodies: Vec<BodyThickness>,
    pub faces: Vec<Option<FaceThickness>>,
    /// One value per triangle of the overlay (faces in order): the least over its samples.
    pub triangle_values: Vec<Option<f64>>,
    /// The area of each triangle, same order.
    pub triangle_areas: Vec<f64>,
}

/// Measure the wall thickness of the bodies of `surface`.
pub fn analyse(surface: &Surface, opt: &Options) -> Result<Thickness, CommandError> {
    let started = Instant::now();
    let limit = Duration::from_secs_f64(opt.seconds.max(1e-6));
    let nfaces = surface.faces.len();
    // triangle numbers in the overlay's order
    let mut first_tri = Vec::with_capacity(nfaces + 1);
    let mut total = 0;
    for f in &surface.faces {
        first_tri.push(total);
        total += f.uv.as_ref().map_or(0, |m| m.triangles.len());
    }
    first_tri.push(total);
    let mut out = Thickness {
        bodies: Vec::new(),
        faces: vec![None; nfaces],
        triangle_values: vec![None; total],
        triangle_areas: vec![0.0; total],
    };
    let chosen: Vec<&(String, std::ops::Range<usize>)> = match &opt.body {
        Some(name) => {
            let b: Vec<_> = surface.bodies.iter().filter(|(n, _)| n == name).collect();
            if b.is_empty() {
                let names: Vec<&str> = surface.bodies.iter().map(|(n, _)| n.as_str()).collect();
                return Err(CommandError::new(
                    "unknown_body",
                    format!("The part has no body called `{name}`."),
                )
                .with_hint(format!("Bodies: {}.", names.join(", "))));
            }
            b
        }
        None => surface.bodies.iter().collect(),
    };
    for (name, faces) in chosen {
        let ntri = first_tri[faces.end] - first_tri[faces.start];
        if ntri > opt.max_triangles {
            return Err(CommandError::new(
                "too_big",
                format!(
                    "Body `{name}` has {ntri} triangles; the thickness check takes up to {}.",
                    opt.max_triangles
                ),
            )
            .with_hint(format!(
                "Give `max_triangles` a larger number (up to {HARD_MAX_TRIANGLES}), or check a simpler body."
            )));
        }
        // the body's triangles, and the face and place of each
        let mut tris: Vec<[V3; 3]> = Vec::with_capacity(ntri);
        let mut face_of: Vec<usize> = Vec::with_capacity(ntri);
        // the number of each triangle in the overlay's list
        let mut ids: Vec<usize> = Vec::with_capacity(ntri);
        for fi in faces.clone() {
            let Some(m) = &surface.faces[fi].uv else {
                continue;
            };
            for (place, t) in m.triangles.iter().enumerate() {
                tris.push(t.map(|k| m.nodes[k as usize].point));
                face_of.push(fi);
                ids.push(first_tri[fi] + place);
            }
        }
        // 4^levels sample points on each triangle, as many as the budget of rays allows
        let mut levels = 0u32;
        while levels < 3 && tris.len() * 4usize.pow(levels + 1) <= opt.max_samples {
            levels += 1;
        }
        let bvh = Bvh::new(&tris);
        let mut diag = 1.0f64;
        if let Some(bb) = surface.part.shape.bounding_box().ok().flatten() {
            diag = super::len(super::sub(bb.max, bb.min)).max(1e-9);
        }
        let t_min = 1e-7 * diag;
        let (mut rays, mut misses) = (0usize, 0usize);
        for (k, tri) in tris.iter().enumerate() {
            if k % 256 == 0 && started.elapsed() > limit {
                return Err(CommandError::new(
                    "too_slow",
                    format!(
                        "The thickness check took more than {} seconds and was stopped.",
                        opt.seconds
                    ),
                )
                .with_hint("Check one `body`, or give `max_samples` a smaller number."));
            }
            let Some(n) = triangle_normal(tri) else {
                continue;
            };
            let d = [-n[0], -n[1], -n[2]];
            let mut least: Option<(f64, V3)> = None;
            for p in sample_points(tri, levels) {
                rays += 1;
                match bvh.nearest(p, d, t_min, Some(k)) {
                    Some((t, _)) => {
                        if least.is_none_or(|l| t < l.0) {
                            least = Some((t, p));
                        }
                    }
                    None => misses += 1,
                }
            }
            let fi = face_of[k];
            let id = ids[k];
            out.triangle_areas[id] = triangle_area(tri);
            if let Some((t, at)) = least {
                out.triangle_values[id] = Some(t);
                let area = out.triangle_areas[id];
                let e = out.faces[fi].get_or_insert(FaceThickness {
                    min: t,
                    max: t,
                    at_min: at,
                    at_max: at,
                    area: 0.0,
                });
                e.area += area;
                if t < e.min {
                    e.min = t;
                    e.at_min = at;
                }
                if t > e.max {
                    e.max = t;
                    e.at_max = at;
                }
            }
        }
        out.bodies.push(BodyThickness {
            name: name.clone(),
            triangles: tris.len(),
            rays,
            levels,
            misses,
        });
    }
    if out.bodies.is_empty() {
        return Err(invalid("There is nothing to measure."));
    }
    Ok(out)
}

use serde_json::Value;

use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};
use sf_kernel::sweeps::{Continuity, LoftOptions};

/// How a loft leaves its first section or arrives at its last.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EndCondition {
    /// Wherever the blend takes it.
    Free,
    /// Square to the section's plane.
    Normal,
    /// Along a direction of the part (a unit vector; not in the section's plane).
    Tangent([f64; 3]),
}

/// A direction typed for a tangent end: an axis word (`x`, `-y`, `z` ...) or three numbers
/// (`1, 0, 1`). `None` when it is neither or has no length.
pub fn parse_direction(text: &str) -> Option<[f64; 3]> {
    let t = text.trim().to_ascii_lowercase();
    let v = match t.as_str() {
        "x" | "+x" => [1.0, 0.0, 0.0],
        "-x" => [-1.0, 0.0, 0.0],
        "y" | "+y" => [0.0, 1.0, 0.0],
        "-y" => [0.0, -1.0, 0.0],
        "z" | "+z" => [0.0, 0.0, 1.0],
        "-z" => [0.0, 0.0, -1.0],
        _ => {
            let n: Vec<f64> = t
                .trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|p| p.trim().parse::<f64>())
                .collect::<Result<_, _>>()
                .ok()?;
            if n.len() != 3 || n.iter().any(|x| !x.is_finite()) {
                return None;
            }
            [n[0], n[1], n[2]]
        }
    };
    let l = dot(v, v).sqrt();
    (l > 1e-9).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where along the blend the guide section of an end condition stands (0 is the end section, 1
/// its neighbour).
pub const GUIDE_SHARE: f64 = 0.2;

fn add(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    add(a, b, -1.0)
}

/// Where the middle of the blend from `p0` to `p1` is at `t` (0 to 1) when it leaves `p0` along
/// `d0` and reaches `p1` along `d1` (unit vectors, `None` for a free end), each pulled by its
/// weight: a cubic with both ends set (the Hermite curve, end tangents weight x the gap), a
/// parabola with one (its middle control point weight x half the gap along the set end), the
/// straight line with none.
pub fn blend_point(
    p0: [f64; 3],
    p1: [f64; 3],
    d0: Option<([f64; 3], f64)>,
    d1: Option<([f64; 3], f64)>,
    t: f64,
) -> [f64; 3] {
    let gap = dot(sub(p1, p0), sub(p1, p0)).sqrt();
    match (d0, d1) {
        (Some((a, w0)), Some((b, w1))) => {
            let (t2, t3) = (t * t, t * t * t);
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            let mut out = [0.0; 3];
            for k in 0..3 {
                out[k] = h00 * p0[k] + h10 * gap * w0 * a[k] + h01 * p1[k] + h11 * gap * w1 * b[k];
            }
            out
        }
        (Some((a, w)), None) => {
            let q = add(p0, a, gap * w / 2.0);
            quadratic(p0, q, p1, t)
        }
        (None, Some((b, w))) => {
            let q = add(p1, b, -gap * w / 2.0);
            quadratic(p0, q, p1, t)
        }
        (None, None) => add(p0, sub(p1, p0), t),
    }
}

fn quadratic(p0: [f64; 3], q: [f64; 3], p1: [f64; 3], t: f64) -> [f64; 3] {
    let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
    [
        a * p0[0] + b * q[0] + c * p1[0],
        a * p0[1] + b * q[1] + c * p1[1],
        a * p0[2] + b * q[2] + c * p1[2],
    ]
}

/// The way the skin runs at an end: `normal` is the plane's normal turned towards `towards` (the
/// neighbouring section, seen from the end), a tangent direction is turned the same way. Refused
/// when the direction lies in the section's plane (the skin could not leave it).
pub fn end_direction(
    condition: EndCondition,
    normal: [f64; 3],
    towards: [f64; 3],
) -> Result<Option<[f64; 3]>, String> {
    let d = match condition {
        EndCondition::Free => return Ok(None),
        EndCondition::Normal => normal,
        EndCondition::Tangent(d) => d,
    };
    let l = dot(normal, normal).sqrt().max(1e-12);
    let across = dot(d, normal) / l;
    if across.abs() < 0.05 {
        return Err(
            "the direction lies in the plane of the sketch, so the skin cannot leave it; \
                    pick a direction that points out of the sketch"
                .into(),
        );
    }
    let sign = if dot(d, towards) < 0.0 { -1.0 } else { 1.0 };
    Ok(Some([d[0] * sign, d[1] * sign, d[2] * sign]))
}

fn centre_of(shape: &sf_kernel::Shape) -> Option<[f64; 3]> {
    let b = shape.bounding_box().ok()??;
    Some([
        (b.min[0] + b.max[0]) / 2.0,
        (b.min[1] + b.max[1]) / 2.0,
        (b.min[2] + b.max[2]) / 2.0,
    ])
}

fn condition_of(name: &str, f: &Fields, which: &str) -> Built<EndCondition> {
    match text(f, which, "free").as_str() {
        "free" | "" => Ok(EndCondition::Free),
        "normal" => Ok(EndCondition::Normal),
        "tangent" => {
            let key = format!("{which}_direction");
            let typed = text(f, &key, "");
            match parse_direction(&typed) {
                Some(d) => Ok(EndCondition::Tangent(d)),
                None if typed.trim().is_empty() => fail(format!(
                    "{name}: a tangent {which} needs `{key}`, the direction the skin runs in there (x, -z or 1, 0, 1)"
                )),
                None => fail(format!(
                    "{name}: `{key}` is `{typed}`; write an axis (x, -y, z) or three numbers (1, 0, 1)"
                )),
            }
        }
        other => fail(format!(
            "{name}: unknown {which} condition `{other}`; use free, normal or tangent"
        )),
    }
}

/// The sections with a guide section put next to the first and the last when they have an end
/// condition: a copy of the end section moved a little the way the skin is to run there, so that
/// the blend through the sections leaves (and reaches) the end in that direction. The kernel's
/// loft has no end conditions of its own; this is how they are made.
fn with_end_conditions(
    name: &str,
    f: &Fields,
    ctx: &BuildContext,
    mut profiles: Vec<sf_kernel::Shape>,
    planes: &[[f64; 3]],
    ruled: bool,
    rails: &str,
) -> Built<Vec<sf_kernel::Shape>> {
    let start = condition_of(name, f, "start")?;
    let end = condition_of(name, f, "end")?;
    if start == EndCondition::Free && end == EndCondition::Free {
        return Ok(profiles);
    }
    if ruled {
        return fail(format!(
            "{name}: a loft that is straight between the sketches cannot also leave or reach a sketch in a set direction; untick straight or set the ends to free"
        ));
    }
    if rails != "none" {
        return fail(format!(
            "{name}: the rails already say where the skin runs; set the ends to free for a loft along rails"
        ));
    }
    let weight = |key: &str| -> Built<f64> {
        let w = ctx.evaluate(&text(f, key, "1"), &format!("{name} {key}"))?;
        if !(w > 0.0 && w <= 4.0) {
            return fail(format!(
                "{name}: `{key}` is {w}; it is how strongly the end direction pulls, above 0 and at most 4"
            ));
        }
        Ok(w)
    };
    let centres: Vec<[f64; 3]> = profiles
        .iter()
        .map(|p| centre_of(p).unwrap_or([0.0; 3]))
        .collect();
    let n = profiles.len();
    let wrap = |e: sf_kernel::KernelError| FeatureError(format!("{name}: {e}"));
    let d0 = end_direction(start, planes[0], sub(centres[1], centres[0]))
        .map_err(|e| FeatureError(format!("{name}: at the start, {e}")))?;
    let d1 = end_direction(end, planes[n - 1], sub(centres[n - 1], centres[n - 2]))
        .map_err(|e| FeatureError(format!("{name}: at the end, {e}")))?;
    let d0 = match d0 {
        Some(d) => Some((d, weight("start_weight")?)),
        None => None,
    };
    let d1 = match d1 {
        Some(d) => Some((d, weight("end_weight")?)),
        None => None,
    };
    // the guide sections: a copy of the end section put where the blend of the middles is a
    // little way along (with two sections the blend runs between them; with more, each end's
    // blend runs to its neighbour, the far end of it free)
    let (mut first, mut last) = (None, None);
    if d0.is_some() {
        let far = if n == 2 { d1 } else { None };
        let at = blend_point(centres[0], centres[1], d0, far, GUIDE_SHARE);
        first = Some(sf_kernel::translate(&profiles[0], sub(at, centres[0])).map_err(wrap)?);
    }
    if d1.is_some() {
        let near = if n == 2 { d0 } else { None };
        let at = blend_point(centres[n - 2], centres[n - 1], near, d1, 1.0 - GUIDE_SHARE);
        last = Some(sf_kernel::translate(&profiles[n - 1], sub(at, centres[n - 1])).map_err(wrap)?);
    }
    if let Some(g) = last {
        profiles.insert(n - 1, g);
    }
    if let Some(g) = first {
        profiles.insert(1, g);
    }
    Ok(profiles)
}

/// Blend between two or more sketch profiles, smooth to the chosen continuity, or along one or
/// two rails (the kernel's sweep of the sections along the first rail; see `sf_kernel::sweeps`).
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let sections: Vec<i64> = f
        .get("sections")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect())
        .unwrap_or_default();
    let mut profiles = Vec::new();
    for id in &sections {
        let Some(sketch) = ctx.sketches.get(id) else {
            return fail(format!("{name}: one of its sections is missing"));
        };
        // a section with nothing closed in it says so without the feature's name,
        // as the old program's message did
        profiles.push(sf_profile::sketch_profile(sketch, None)?);
    }
    if profiles.len() < 2 {
        return fail(format!("{name}: pick at least two sections"));
    }
    let solid = flag(f, "closed", true);
    let ruled = flag(f, "ruled", false);
    let wrap = |e: sf_kernel::KernelError| FeatureError(format!("{name}: {e}"));
    let rails = text(f, "rails", "none");
    let planes: Vec<[f64; 3]> = sections
        .iter()
        .map(|id| {
            ctx.sketches
                .get(id)
                .map_or([0.0, 0.0, 1.0], |s| s.plane.normal)
        })
        .collect();
    let profiles = with_end_conditions(name, f, ctx, profiles, &planes, ruled, &rails)?;
    let refs: Vec<&sf_kernel::Shape> = profiles.iter().collect();
    let continuity = text(f, "continuity", "c2");
    let smoothing = flag(f, "smoothing", false);
    let tool = match rails.as_str() {
        "none" if continuity == "c2" && !smoothing => {
            sf_kernel::loft(&refs, solid, ruled).map_err(wrap)?
        }
        "none" => {
            let Some(c) = Continuity::parse(&continuity) else {
                return fail(format!(
                    "{name}: unknown continuity `{continuity}`; use c2, c1 or c0"
                ));
            };
            let options = LoftOptions {
                solid,
                ruled,
                continuity: c,
                smoothing,
                ..LoftOptions::default()
            };
            sf_kernel::sweeps::loft_with(&refs, options).map_err(wrap)?
        }
        "one" | "two" => {
            if ruled {
                return fail(format!(
                    "{name}: a loft along rails follows the rails between the sections, so it cannot also be straight between them; untick straight"
                ));
            }
            let rail = |key: &str, which: &str, ctx: &BuildContext| -> Built<sf_kernel::Shape> {
                let id = int(f, key, 0);
                if id == 0 {
                    return fail(format!("{name}: pick the sketch of the {which} rail"));
                }
                if sections.contains(&id) {
                    return fail(format!(
                        "{name}: the {which} rail is one of the sections; draw the rail in a sketch of its own"
                    ));
                }
                ctx.path_wire(id, name)
            };
            let r1 = rail("rail1", "first", ctx)?;
            let r2 = if rails == "two" {
                Some(rail("rail2", "second", ctx)?)
            } else {
                None
            };
            sf_kernel::sweeps::rail_loft(&refs, &r1, r2.as_ref(), solid).map_err(wrap)?
        }
        other => {
            return fail(format!(
                "{name}: unknown rails `{other}`; use none, one or two"
            ));
        }
    };
    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}

#[cfg(test)]
mod tests {
    use super::{EndCondition, blend_point, end_direction, parse_direction};

    fn slope(
        p0: [f64; 3],
        p1: [f64; 3],
        d0: Option<([f64; 3], f64)>,
        d1: Option<([f64; 3], f64)>,
        t: f64,
    ) -> [f64; 3] {
        let h = 1e-6;
        let (a, b) = (
            blend_point(p0, p1, d0, d1, t),
            blend_point(p0, p1, d0, d1, t + h),
        );
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l, (b[2] - a[2]) / l]
    }

    #[test]
    fn the_blend_leaves_and_reaches_its_ends_in_the_set_directions() {
        let (p0, p1) = ([0.0, 0.0, 0.0], [15.0, 0.0, 30.0]);
        let up = Some(([0.0, 0.0, 1.0], 1.0));
        for (d0, d1) in [(up, up), (up, None)] {
            let s = slope(p0, p1, d0, d1, 0.0);
            assert!(s[0].abs() < 1e-4 && (s[2] - 1.0).abs() < 1e-4, "{s:?}");
            let e = blend_point(p0, p1, d0, d1, 1.0);
            assert!((e[0] - 15.0).abs() < 1e-12 && (e[2] - 30.0).abs() < 1e-12);
        }
        let s = slope(p0, p1, None, up, 1.0 - 1e-5);
        assert!(s[0].abs() < 1e-3, "{s:?}");
        // free at both ends: the straight line
        let m = blend_point(p0, p1, None, None, 0.5);
        assert_eq!(m, [7.5, 0.0, 15.0]);
    }

    #[test]
    fn directions_are_read_turned_to_the_next_section_and_refused_in_the_plane() {
        assert_eq!(parse_direction("-Y"), Some([0.0, -1.0, 0.0]));
        let d = parse_direction("[3, 0, 4]").unwrap();
        assert!((d[0] - 0.6).abs() < 1e-12 && (d[2] - 0.8).abs() < 1e-12);
        assert!(parse_direction("0, 0, 0").is_none());
        assert!(parse_direction("up").is_none());
        let n = [0.0, 0.0, 1.0];
        let down = end_direction(EndCondition::Normal, [0.0, 0.0, -1.0], [0.0, 0.0, 5.0]);
        assert_eq!(down, Ok(Some(n)));
        assert_eq!(end_direction(EndCondition::Free, n, n), Ok(None));
        assert!(end_direction(EndCondition::Tangent([1.0, 0.0, 0.0]), n, n).is_err());
    }
}

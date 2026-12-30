//! Emboss and engrave: the closed loops of a sketch are projected, along the sketch normal, onto
//! one face of the body and raised from it (emboss) or sunk into it (engrave) by a depth. The
//! depth is measured along the face's own normal, so on a curved face the relief follows the
//! surface. Only the picked face is worked on, and the relief stops at that face's edges.
//!
//! With `wrap` the loops are not projected but rolled round a cylindrical face: a width across the
//! cylinder's axis becomes the same length of arc, so lettering keeps its size all the way round
//! instead of being squeezed towards the sides.

use sf_kernel::{BoolOp, Shape};

use super::Header;
use super::extrude::face_of;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};
use crate::profiles::{ProfileSelection, resolve_profile};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The layer on the picked face: `depth` thick, on the side of the face's outward normal when
/// `outward`, else on the inside.
fn layer(name: &str, face: &Shape, depth: f64, outward: bool) -> Built<Shape> {
    let n = sf_kernel::face_outward_normal(face)?;
    let from = face.centre()?;
    let fb = face.bounding_box()?;
    for offset in [depth, -depth] {
        let slab = sf_kernel::surface::thicken(face, offset)
            .map_err(|e| FeatureError(format!("{name}: the face cannot be given a layer: {e}")))?;
        let c = slab.centre()?;
        let side = dot([c[0] - from[0], c[1] - from[1], c[2] - from[2]], n);
        let outward_layer = if side.abs() > 1e-6 * depth.max(1.0) {
            // a flat or a shallow layer has its centre off the face by about half its depth
            side > 0.0
        } else {
            // a closed round face has its centre on its axis, in the middle of either layer: an
            // outward layer is the one that reaches past the box of the face
            match (slab.bounding_box()?, fb) {
                (Some(sb), Some(fb)) => (0..3).any(|k| {
                    sb.max[k] > fb.max[k] + 0.5 * depth || sb.min[k] < fb.min[k] - 0.5 * depth
                }),
                _ => false,
            }
        };
        if outward_layer == outward {
            return Ok(slab);
        }
    }
    fail(format!(
        "{name}: the layer on that face could not be placed on the side wanted"
    ))
}

/// The relief of a profile wrapped round a cylindrical face: each loop of the sketch is rolled onto
/// the cylinder (a width across the axis becomes the same length of arc), given the depth along
/// the cylinder's radius, and kept within the face.
fn wrapped(
    name: &str,
    profile: &Shape,
    plane: &sf_sketch::Plane,
    face: &Shape,
    depth: f64,
    raised: bool,
) -> Built<Shape> {
    let sf_kernel::SurfaceGeometry::Cylinder {
        origin,
        axis,
        radius,
    } = face.surface_geometry()?
    else {
        return fail(format!(
            "{name}: wrapping needs a round (cylindrical) face; use projection on other faces"
        ));
    };
    let n = plane.normal;
    let a_len = dot(axis, axis).sqrt();
    if a_len < 1e-12 || (dot(n, axis) / a_len).abs() > 1e-6 {
        return fail(format!(
            "{name}: to wrap, draw the sketch on a plane parallel to the cylinder's axis"
        ));
    }
    // the side of the cylinder that faces the sketch plane
    let off = dot(
        std::array::from_fn::<f64, 3, _>(|k| plane.origin[k] - origin[k]),
        n,
    );
    let toward = if off < 0.0 { n.map(|c| -c) } else { n };
    let cylinder = sf_kernel::wrap::Cylinder {
        origin,
        axis,
        radius,
        toward,
    };
    let mut slabs = Vec::new();
    for flat in profile.faces()? {
        let looks = sf_kernel::face_outward_normal(&flat)?;
        let first = dot(looks, toward) < 0.0;
        // the kernel checks that the rolled face keeps the flat face's area; turned the wrong way
        // round it does not, and the other way is tried
        let mut rolled = None;
        let mut why = String::new();
        for reverse in [first, !first] {
            match sf_kernel::wrap::wrap_on_cylinder(&flat, &cylinder, reverse) {
                Ok(w) => {
                    rolled = Some(w);
                    break;
                }
                Err(e) => why = e.to_string(),
            }
        }
        let Some(rolled) = rolled else {
            return fail(format!(
                "{name}: the profile cannot be wrapped round the cylinder: {why}"
            ));
        };
        slabs.push(rolled);
    }
    if slabs.is_empty() {
        return fail(format!("{name}: the sketch has no closed loops to wrap"));
    }
    // each rolled face given its depth, outwards (away from the axis) or inwards
    let layer = layer(name, face, depth, raised)?;
    let mut pieces = Vec::new();
    for rolled in &slabs {
        let mut kept = None;
        for offset in [depth, -depth] {
            let slab = sf_kernel::surface::thicken(rolled, offset).map_err(|e| {
                FeatureError(format!(
                    "{name}: the wrapped profile cannot be given a depth: {e}"
                ))
            })?;
            let part = sf_kernel::combine(&slab, &layer, BoolOp::Intersect)
                .unwrap_or_else(|_| Shape::null());
            if !part.is_null() && part.properties().is_ok_and(|p| p.volume > 1e-9) {
                kept = Some(part);
                break;
            }
        }
        match kept {
            Some(k) => pieces.push(k),
            None => {
                return fail(format!(
                    "{name}: the wrapped profile does not lie on the face; move the sketch along the axis onto it"
                ));
            }
        }
    }
    Ok(if pieces.len() == 1 {
        pieces.remove(0)
    } else {
        sf_kernel::compound(&pieces.iter().collect::<Vec<_>>())
    })
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let depth = ctx.evaluate(&text(f, "depth", "1"), &format!("{name} depth"))?;
    if depth <= 0.0 {
        return fail(format!("{name}: the depth must be positive"));
    }
    let raised = match text(f, "mode", "emboss").as_str() {
        "emboss" => true,
        "engrave" => false,
        other => {
            return fail(format!(
                "{name}: unknown mode `{other}`; use emboss or engrave"
            ));
        }
    };
    let profiles = ProfileSelection::from_json(f.get("profiles"));
    let (profile, plane) = resolve_profile(ctx, &profiles, name, int(f, "sketch_id", 0))?;
    let face = face_of(head, f, ctx, "face_ref", "face to work on")?;
    let owner = ctx.require_body(name, Some(&face))?;
    if flag(f, "wrap", false) {
        let relief = wrapped(name, &profile, &plane, &face, depth, raised)?;
        return finish(head, ctx, owner, relief, raised);
    }

    // the stretch along the sketch normal the profile is carried over: from the sketch plane to the
    // middle of the face's box and a little past it. For a flat face that is the face; for a round
    // one it is the side that faces the sketch, not the far side
    let n = plane.normal;
    let margin = depth * 1.1 + 0.1;
    let middle = {
        let bb = face
            .bounding_box()?
            .ok_or_else(|| FeatureError(format!("{name}: the face is empty")))?;
        let c: [f64; 3] = std::array::from_fn(|k| 0.5 * (bb.min[k] + bb.max[k]));
        dot(
            std::array::from_fn::<f64, 3, _>(|k| c[k] - plane.origin[k]),
            n,
        )
    };
    let (mut lo, mut hi) = (middle.min(0.0), middle.max(0.0));
    if middle.abs() < margin {
        lo -= margin;
        hi += margin;
    } else if middle > 0.0 {
        hi += margin;
    } else {
        lo -= margin;
    }
    let back = sf_kernel::translate(&profile, n.map(|c| c * lo))?;
    let prism = sf_kernel::extrude(&back, n, hi - lo)?;
    let layer = layer(name, &face, depth, raised)?;
    // nothing in common is an error of the kernel's ("removed all material"): say what it means
    let relief =
        sf_kernel::combine(&prism, &layer, BoolOp::Intersect).unwrap_or_else(|_| Shape::null());
    if relief.is_null() || relief.properties().map_or(true, |p| p.volume < 1e-9) {
        return fail(format!(
            "{name}: the profile does not lie over the face - it is projected along the sketch's normal onto the face, so draw it on a plane parallel to the face or in front of it"
        ));
    }
    finish(head, ctx, owner, relief, raised)
}

/// The relief joined to the body that owns the face, or cut from it.
fn finish(
    head: &Header,
    ctx: &mut BuildContext,
    owner: usize,
    relief: Shape,
    raised: bool,
) -> Built {
    let name = head.name;
    let op = if raised { BoolOp::Join } else { BoolOp::Cut };
    let made = sf_kernel::combine(&ctx.bodies[owner].shape, &relief, op)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    if made.is_null() || made.properties().map_or(true, |p| p.volume < 1e-9) {
        return fail(format!("{name}: nothing is left of the body"));
    }
    ctx.tools
        .insert(head.id, (relief, crate::context::Operation::Join));
    ctx.bodies[owner].shape = made;
    Ok(())
}

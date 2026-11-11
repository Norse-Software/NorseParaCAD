//! Plastic-part features: a screw boss (with a hole, optional gussets and draft), a rest (a small
//! standoff, round or square), a cantilever snap hook, a lip and its matching groove along a
//! face loop, and a vent (an array of slots through a wall).
//!
//! Everything is parametric and has a formula for its volume (see the tests): a boss is a frustum
//! less the hole's frustum, plus the gussets; a snap hook is a beam `t x L` with a hook of
//! `H x H / tan(angle) / 2` across the width; a lip is `height x width x` the length of its
//! centre line.

use serde_json::json;
use sf_kernel::{BoolOp, Shape, SurfaceType};

use super::Header;
use super::extrude::{face_of, through_all_reach};
use super::hole::drill_direction;
use super::v3::{V3, volume};
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};

/// The points a sketch marks: the centres of its circles and its point entities, with its plane.
fn marks(ctx: &BuildContext, name: &str, f: &Fields) -> Built<(sf_sketch::Plane, Vec<(f64, f64)>)> {
    let Some(sk) = ctx.sketches.get(&int(f, "sketch_id", 0)) else {
        return fail(format!("{name}: its sketch is missing or suppressed"));
    };
    let list: Vec<(f64, f64)> = sk
        .entities
        .values()
        .filter(|e| e.kind == "point" || (e.kind == "circle" && !e.construction))
        .filter_map(|e| sk.points.get(e.points.first()?))
        .map(|p| (p.x, p.y))
        .collect();
    if list.is_empty() {
        return fail(format!(
            "{name}: mark the places in the sketch with points or circles"
        ));
    }
    Ok((sk.plane.clone(), list))
}

fn positive(ctx: &BuildContext, name: &str, f: &Fields, key: &str, default: &str) -> Built<f64> {
    let v = ctx.evaluate(&text(f, key, default), &format!("{name} {key}"))?;
    if v <= 0.0 {
        return fail(format!(
            "{name}: the {} must be positive",
            key.replace('_', " ")
        ));
    }
    Ok(v)
}

fn not_negative(
    ctx: &BuildContext,
    name: &str,
    f: &Fields,
    key: &str,
    default: &str,
) -> Built<f64> {
    let v = ctx.evaluate(&text(f, key, default), &format!("{name} {key}"))?;
    if v < 0.0 {
        return fail(format!(
            "{name}: the {} cannot be negative",
            key.replace('_', " ")
        ));
    }
    Ok(v)
}

/// The tool placed at a mark: standing on the plane, growing along the normal (or against it).
fn stand(tool: &Shape, plane: &sf_sketch::Plane, at: (f64, f64), flip: bool) -> Built<Shape> {
    let origin = plane.to_3d(at.0, at.1);
    let z = if flip {
        plane.normal.map(|c| -c)
    } else {
        plane.normal
    };
    Ok(sf_kernel::place_frame(tool, origin, z, plane.xdir)?)
}

/// A cone between two radii, or a cylinder when they are the same.
fn tube(r1: f64, r2: f64, height: f64, origin: V3, axis: V3) -> Built<Shape> {
    if (r1 - r2).abs() < 1e-9 {
        Ok(sf_kernel::cylinder(r1, height, origin, axis)?)
    } else {
        Ok(sf_kernel::cone(r1, r2, height, origin, axis)?)
    }
}

fn turn(tool: Shape, angle: f64) -> Built<Shape> {
    if angle.abs() < 1e-9 {
        return Ok(tool);
    }
    Ok(sf_kernel::rotate(&tool, [0.0; 3], [0.0, 0.0, 1.0], angle)?)
}

fn fuse(list: &[Shape]) -> Built<Shape> {
    let refs: Vec<&Shape> = list.iter().collect();
    sf_kernel::fuse_all(&refs).ok_or_else(|| FeatureError("nothing was made".to_owned()))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    match text(f, "kind", "boss").as_str() {
        "boss" => boss(head, f, ctx),
        "rest" => rest(head, f, ctx),
        "snap_hook" => snap_hook(head, f, ctx),
        "lip" => lip_or_groove(head, f, ctx, true),
        "groove" => lip_or_groove(head, f, ctx, false),
        "vent" => vent(head, f, ctx),
        other => fail(format!(
            "{}: unknown kind `{other}`; use boss, rest, snap_hook, lip, groove or vent",
            head.name
        )),
    }
}

// ------------------------------------------------------------------ boss

fn boss(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let (plane, spots) = marks(ctx, name, f)?;
    let od = positive(ctx, name, f, "outer_diameter", "8")?;
    let hd = not_negative(ctx, name, f, "hole_diameter", "3")?;
    let h = positive(ctx, name, f, "height", "10")?;
    let hole_depth = not_negative(ctx, name, f, "hole_depth", "0")?;
    let hole_depth = if hole_depth == 0.0 { h } else { hole_depth };
    let draft = ctx.evaluate(&text(f, "draft", "0"), &format!("{name} draft"))?;
    let count = ctx.evaluate(&text(f, "gussets", "0"), &format!("{name} gussets"))?;
    let angle = ctx.evaluate(&text(f, "angle", "0"), &format!("{name} angle"))?;
    if !(0.0..=10.0).contains(&draft) {
        return fail(format!(
            "{name}: the draft must be between 0 and 10 degrees"
        ));
    }
    if hd >= od {
        return fail(format!(
            "{name}: the hole ({hd}) must be smaller than the boss ({od})"
        ));
    }
    let tan = draft.to_radians().tan();
    let (r_base, r_top) = (od / 2.0, od / 2.0 - h * tan);
    let (hr_top, hr_end) = (hd / 2.0, hd / 2.0 - hole_depth * tan);
    if hd > 0.0 && (hr_end <= 0.05 || r_top <= hr_top + 0.2) {
        return fail(format!(
            "{name}: with this draft the wall of the boss or the hole closes up - use less draft, a shorter boss or a smaller hole"
        ));
    }
    if r_top <= 0.2 {
        return fail(format!(
            "{name}: with this draft the boss closes up before its top"
        ));
    }
    let gussets = count.round().max(0.0) as usize;
    if !(0.0..=12.0).contains(&count) {
        return fail(format!(
            "{name}: the number of gussets must be from 0 to 12"
        ));
    }
    let (gt, gh, gl) = if gussets > 0 {
        let gt = positive(ctx, name, f, "gusset_thickness", "1.5")?;
        let gh = not_negative(ctx, name, f, "gusset_height", "0")?;
        let gh = if gh == 0.0 { h } else { gh };
        let gl = not_negative(ctx, name, f, "gusset_length", "0")?;
        let gl = if gl == 0.0 { gh } else { gl };
        if gh > h + 1e-9 {
            return fail(format!(
                "{name}: the gussets ({gh}) cannot be taller than the boss ({h})"
            ));
        }
        (gt, gh, gl)
    } else {
        (0.0, 0.0, 0.0)
    };
    let flip = flag(f, "flip", false);

    let mut tools = Vec::new();
    let mut extra_cuts = Vec::new();
    for at in spots {
        let mut solid = tube(r_base, r_top, h, [0.0; 3], [0.0, 0.0, 1.0])?;
        // gussets: triangles in the plane through the axis, `gt` thick, starting inside the wall
        let wall_in = r_base - (r_base - hr_top).max(0.0) / 2.0;
        for k in 0..gussets {
            let pts: Vec<V3> = [
                [wall_in, 0.0],
                [r_base + gl, 0.0],
                [r_base, gh],
                [wall_in, gh],
            ]
            .iter()
            .map(|p| [p[0], 0.0, p[1]])
            .collect();
            let tri = sf_kernel::polygon_face(&pts)?;
            let slab = sf_kernel::extrude(&tri, [0.0, 1.0, 0.0], gt)?;
            let slab = sf_kernel::translate(&slab, [0.0, -gt / 2.0, 0.0])?;
            let slab = turn(slab, 360.0 * k as f64 / gussets as f64)?;
            solid = sf_kernel::combine(&solid, &slab, BoolOp::Join)?;
        }
        if hd > 0.0 {
            let depth = hole_depth.min(h);
            let end = hr_top - depth * tan;
            let bore = tube(hr_top, end, depth, [0.0, 0.0, h], [0.0, 0.0, -1.0])?;
            solid = sf_kernel::combine(&solid, &bore, BoolOp::Cut)?;
            if hole_depth > h + 1e-9 {
                // the hole goes on down into the part under the boss
                let below = hole_depth - h;
                let r0 = hr_top - h * tan;
                let r1 = hr_end;
                let cont = tube(r0, r1, below, [0.0; 3], [0.0, 0.0, -1.0])?;
                extra_cuts.push(stand(&turn(cont, angle)?, &plane, at, flip)?);
            }
        }
        tools.push(stand(&turn(solid, angle)?, &plane, at, flip)?);
    }
    let n = tools.len();
    let tool = fuse(&tools)?;
    let added = volume(&tool);
    ctx.reports.push((
        head.id,
        json!({
            "kind": "boss",
            "count": n,
            "volume": added,
            "outer_diameter": od, "hole_diameter": hd, "height": h, "draft": draft,
            "gussets": gussets, "gusset_thickness": gt, "gusset_height": gh,
            "wall": (od - hd) / 2.0,
        }),
    ));
    ctx.apply(tool, Operation::Join, head.id, "", "")?;
    if !extra_cuts.is_empty() {
        let cut = fuse(&extra_cuts)?;
        ctx.apply(cut, Operation::Cut, head.id, "", "")?;
    }
    Ok(())
}

// ------------------------------------------------------------------ rest

fn rest(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let (plane, spots) = marks(ctx, name, f)?;
    let size = positive(ctx, name, f, "size", "6")?;
    let h = positive(ctx, name, f, "height", "2")?;
    let draft = ctx.evaluate(&text(f, "draft", "0"), &format!("{name} draft"))?;
    let angle = ctx.evaluate(&text(f, "angle", "0"), &format!("{name} angle"))?;
    if !(0.0..=10.0).contains(&draft) {
        return fail(format!(
            "{name}: the draft must be between 0 and 10 degrees"
        ));
    }
    let tan = draft.to_radians().tan();
    let top = size - 2.0 * h * tan;
    if top <= 0.2 {
        return fail(format!(
            "{name}: with this draft the rest closes up before its top"
        ));
    }
    let round = match text(f, "shape", "round").as_str() {
        "round" => true,
        "square" => false,
        other => {
            return fail(format!(
                "{name}: unknown shape `{other}`; use round or square"
            ));
        }
    };
    let flip = flag(f, "flip", false);
    let mut tools = Vec::new();
    for at in spots {
        let solid = if round {
            tube(size / 2.0, top / 2.0, h, [0.0; 3], [0.0, 0.0, 1.0])?
        } else {
            let s = size / 2.0;
            let face =
                sf_kernel::polygon_face(&[[-s, -s, 0.0], [s, -s, 0.0], [s, s, 0.0], [-s, s, 0.0]])?;
            sf_kernel::extrude_tapered(&face, [0.0, 0.0, 1.0], h, -draft)?
        };
        tools.push(stand(&turn(solid, angle)?, &plane, at, flip)?);
    }
    let n = tools.len();
    let tool = fuse(&tools)?;
    ctx.reports.push((
        head.id,
        json!({
            "kind": "rest", "count": n, "volume": volume(&tool),
            "shape": if round { "round" } else { "square" },
            "size": size, "height": h, "draft": draft,
        }),
    ));
    ctx.apply(tool, Operation::Join, head.id, "", "")
}

// ------------------------------------------------------------------ snap hook

/// The strain at the root of a rectangular cantilever bent by `deflection` at its tip, in percent:
/// `1.5 * t * y / L^2`.
pub fn cantilever_strain_percent(thickness: f64, deflection: f64, length: f64) -> f64 {
    150.0 * thickness * deflection / (length * length)
}

fn snap_hook(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let (plane, spots) = marks(ctx, name, f)?;
    let l = positive(ctx, name, f, "length", "12")?;
    let t = positive(ctx, name, f, "thickness", "1.5")?;
    let w = positive(ctx, name, f, "width", "6")?;
    let hook = positive(ctx, name, f, "hook_height", "1")?;
    let alpha = positive(ctx, name, f, "hook_angle", "30")?;
    let angle = ctx.evaluate(&text(f, "angle", "0"), &format!("{name} angle"))?;
    if alpha >= 89.0 {
        return fail(format!(
            "{name}: the lead-in angle must be less than 89 degrees"
        ));
    }
    let ramp = hook / alpha.to_radians().tan();
    if ramp >= l - 0.2 {
        return fail(format!(
            "{name}: the lead-in ramp ({ramp:.2} long) is as long as the beam ({l}) - use a steeper angle, a smaller hook or a longer beam"
        ));
    }
    let lh = l - ramp;
    // the side view: the beam, the hook's flat back at `lh` and its ramp up to the tip
    let pts: Vec<V3> = [
        [0.0, 0.0],
        [t, 0.0],
        [t, lh],
        [t + hook, lh],
        [t, l],
        [0.0, l],
    ]
    .iter()
    .map(|p| [p[0], 0.0, p[1]])
    .collect();
    let flip = flag(f, "flip", false);
    let mut tools = Vec::new();
    for at in spots {
        let side = sf_kernel::polygon_face(&pts)?;
        let solid = sf_kernel::extrude(&side, [0.0, 1.0, 0.0], w)?;
        let solid = sf_kernel::translate(&solid, [0.0, -w / 2.0, 0.0])?;
        tools.push(stand(&turn(solid, angle)?, &plane, at, flip)?);
    }
    let n = tools.len();
    let tool = fuse(&tools)?;
    ctx.reports.push((
        head.id,
        json!({
            "kind": "snap_hook", "count": n, "volume": volume(&tool),
            "length": l, "thickness": t, "width": w, "hook_height": hook, "hook_angle": alpha,
            "ramp_length": ramp,
            // bending the beam back by the hook height to let the mating part pass
            "strain_percent": cantilever_strain_percent(t, hook, l),
        }),
    ));
    ctx.apply(tool, Operation::Join, head.id, "", "")
}

// ------------------------------------------------------------------ lip and groove

/// The face a planar face's outer boundary makes when taken in by `d`.
fn inset(face: &Shape, d: f64) -> Built<Shape> {
    let outer = sf_kernel::outer_wire(face)?;
    if d.abs() < 1e-9 {
        return Ok(sf_kernel::face_of_wire(&outer)?);
    }
    let mut best: Option<(f64, Shape)> = None;
    for sign in [d, -d] {
        let Ok(w) = sf_kernel::offset_wire(&outer, sign) else {
            continue;
        };
        let w = w
            .subs(sf_kernel::Kind::Wire)
            .ok()
            .and_then(|l| l.into_iter().next())
            .unwrap_or(w);
        let Ok(fc) = sf_kernel::face_of_wire(&w) else {
            continue;
        };
        let Ok(a) = fc.properties().map(|p| p.area) else {
            continue;
        };
        if best.as_ref().is_none_or(|(ba, _)| a < *ba) {
            best = Some((a, fc));
        }
    }
    best.map(|(_, s)| s)
        .ok_or_else(|| FeatureError("the face cannot be taken in by that much".to_owned()))
}

fn lip_or_groove(head: &Header, f: &Fields, ctx: &mut BuildContext, lip: bool) -> Built {
    let name = head.name;
    let face = face_of(head, f, ctx, "face_ref", "face the lip or groove follows")?;
    if face.surface_type()? != SurfaceType::Plane {
        return fail(format!("{name}: the face must be flat"));
    }
    let owner = ctx.require_body(name, Some(&face))?;
    let n = sf_kernel::face_outward_normal(&face)?;
    let d0 = positive(ctx, name, f, "inset", "1")?;
    let w = positive(ctx, name, f, "width", "1.2")?;
    let h = positive(ctx, name, f, "height", "1")?;
    let c = not_negative(ctx, name, f, "clearance", "0.1")?;
    // a lip's walls, or a groove's (a little wider and deeper)
    let (outer_d, inner_d, depth) = if lip {
        (d0, d0 + w, h)
    } else {
        (d0 - c, d0 + w + c, h + c)
    };
    if outer_d < 0.0 {
        return fail(format!(
            "{name}: the clearance ({c}) is more than the distance from the edge ({d0})"
        ));
    }
    // the loop cannot be taken in further than half the narrower side of the face
    let mut dims = face.bounding_box()?.map_or([0.0; 3], |b| b.size());
    dims.sort_by(f64::total_cmp);
    if inner_d >= dims[1] / 2.0 - 1e-6 {
        return fail(format!(
            "{name}: the lip or groove does not fit inside the face - use a narrower width or a smaller distance from the edge"
        ));
    }
    let a = inset(&face, outer_d).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let b = inset(&face, inner_d).map_err(|e| {
        FeatureError(format!(
            "{name}: the width does not fit inside the face - use a narrower lip or a smaller distance from the edge ({e})"
        ))
    })?;
    let dir = if lip { n } else { n.map(|x| -x) };
    let ring_outer = sf_kernel::extrude(&a, dir, depth)?;
    let ring_inner = sf_kernel::extrude(&b, dir, depth)?;
    let ring = sf_kernel::combine(&ring_outer, &ring_inner, BoolOp::Cut)
        .map_err(|e| FeatureError(format!("{name}: the lip or groove came out empty: {e}")))?;
    let v = volume(&ring);
    if v < 1e-9 {
        return fail(format!("{name}: the width does not fit inside the face"));
    }
    let area = |s: &Shape| s.properties().map_or(0.0, |p| p.area);
    ctx.reports.push((
        head.id,
        json!({
            "kind": if lip { "lip" } else { "groove" },
            "volume": v,
            "width": if lip { w } else { w + 2.0 * c },
            "depth": depth,
            "length": (area(&a) - area(&b)) / (if lip { w } else { w + 2.0 * c }),
            "inset": d0, "clearance": c,
        }),
    ));
    let op = if lip { Operation::Join } else { Operation::Cut };
    let target = ctx.bodies[owner].name.clone();
    ctx.apply(ring, op, head.id, &target, "")
}

// ------------------------------------------------------------------ vent

/// The area of a slot `length` long overall and `width` wide, with round ends or square.
pub fn slot_area(length: f64, width: f64, round_ends: bool) -> f64 {
    if round_ends {
        length * width - width * width * (1.0 - std::f64::consts::FRAC_PI_4)
    } else {
        length * width
    }
}

fn vent(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let (plane, spots) = marks(ctx, name, f)?;
    let l = positive(ctx, name, f, "slot_length", "12")?;
    let w = positive(ctx, name, f, "slot_width", "2")?;
    let cols = ctx.evaluate(&text(f, "count", "5"), &format!("{name} count"))?;
    let rows = ctx.evaluate(&text(f, "rows", "1"), &format!("{name} rows"))?;
    let pitch = positive(ctx, name, f, "pitch", "4")?;
    let row_pitch = positive(ctx, name, f, "row_pitch", "16")?;
    let angle = ctx.evaluate(&text(f, "angle", "0"), &format!("{name} angle"))?;
    let depth = not_negative(ctx, name, f, "depth", "0")?;
    let round = flag(f, "round_ends", true);
    if !(1.0..=100.0).contains(&cols) || !(1.0..=100.0).contains(&rows) {
        return fail(format!(
            "{name}: the number of slots in a row and of rows must be from 1 to 100"
        ));
    }
    let (cols, rows) = (cols.round() as usize, rows.round() as usize);
    if cols > 1 && pitch <= w + 1e-6 {
        return fail(format!(
            "{name}: the pitch ({pitch}) must be more than the slot width ({w}), or the slots run together"
        ));
    }
    if rows > 1 && row_pitch <= l + 1e-6 {
        return fail(format!(
            "{name}: the row pitch ({row_pitch}) must be more than the slot length ({l}), or the rows run together"
        ));
    }
    if round && l < w {
        return fail(format!(
            "{name}: a slot with round ends cannot be shorter ({l}) than it is wide ({w})"
        ));
    }
    let drill = drill_direction(&body, &plane, flag(f, "flip", false))?;
    let reach = through_all_reach(Some(&body), &plane)?;
    let (total, back) = if depth == 0.0 {
        (reach * 2.0, reach)
    } else {
        (depth, 0.0)
    };
    let mut slots = Vec::new();
    for at in spots {
        let origin = plane.to_3d(at.0, at.1);
        let start: V3 = std::array::from_fn(|i| origin[i] - drill[i] * back);
        for i in 0..rows {
            for j in 0..cols {
                // slots stand side by side across their width, rows follow each other along it
                let v = (j as f64 - (cols as f64 - 1.0) / 2.0) * pitch;
                let u = (i as f64 - (rows as f64 - 1.0) / 2.0) * row_pitch;
                let mut slot = if round {
                    let body_len = (l - w).max(1e-3);
                    let mid = sf_kernel::box_shape(
                        body_len,
                        w,
                        total,
                        [-body_len / 2.0, -w / 2.0, 0.0],
                        false,
                    )?;
                    let a = sf_kernel::cylinder(
                        w / 2.0,
                        total,
                        [-body_len / 2.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0],
                    )?;
                    let b = sf_kernel::cylinder(
                        w / 2.0,
                        total,
                        [body_len / 2.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0],
                    )?;
                    let m = sf_kernel::combine(&mid, &a, BoolOp::Join)?;
                    sf_kernel::combine(&m, &b, BoolOp::Join)?
                } else {
                    sf_kernel::box_shape(l, w, total, [-l / 2.0, -w / 2.0, 0.0], false)?
                };
                slot = sf_kernel::translate(&slot, [u, v, 0.0])?;
                slot = turn(slot, angle)?;
                slots.push(sf_kernel::place_frame(&slot, start, drill, plane.xdir)?);
            }
        }
    }
    let n = slots.len();
    let tool = sf_kernel::compound(&slots.iter().collect::<Vec<_>>());
    let before = volume(&body);
    ctx.apply(tool, Operation::Cut, head.id, "", "")?;
    let after = ctx.shape().map_or(0.0, |s| volume(&s));
    ctx.reports.push((
        head.id,
        json!({
            "kind": "vent", "slots": n, "removed_volume": before - after,
            "slot_area": slot_area(l, w, round),
            "open_area": slot_area(l, w, round) * n as f64,
        }),
    ));
    Ok(())
}

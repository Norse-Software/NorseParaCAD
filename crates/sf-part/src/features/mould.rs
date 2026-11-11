//! Mould split: a block round the part is cut by the parting plane into the cavity half (on the
//! side the plane's normal points to, pulled along it) and the core half (the other side, pulled
//! against it), each with the part's impression cut out. The impression can be made larger by the
//! shrink factor, and an optional sprue (a cylinder) is cut from the cavity half down to the
//! parting plane. The faces of the part are checked for draft against their pull direction:
//! **draft = 90 degrees - angle(outward normal, pull)** (the same as the draft analysis), a face
//! with less than the minimum is reported as low draft, one that faces against its pull as an
//! undercut.
//!
//! The parting can also be a surface (a surface body, a face, or a stepped or curved line drawn
//! in a sketch) and a runner can be cut along a sketched path: see `mould_parting`.

use serde_json::{Value, json};
use sf_kernel::BoolOp;

use super::Header;
use super::mould_parting;
use super::v3::{V3, add, dot, keep_side, mul, sub, unit, volume};
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

/// How close a gate's end must come to the impression to count as reaching the part.
fn eps_gate(size: f64) -> f64 {
    1e-6 * size.max(1.0)
}

/// The draft angle of a face with outward normal `normal` for the pull `pull`, in degrees.
pub fn draft_deg(normal: V3, pull: V3) -> f64 {
    let (Some(n), Some(p)) = (unit(normal), unit(pull)) else {
        return f64::NAN;
    };
    90.0 - dot(n, p).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Which half of the mould a face of the part belongs to, from its signed distances to the plane.
fn side_of(lo: f64, hi: f64, eps: f64) -> &'static str {
    if hi <= eps && lo >= -eps {
        "parting"
    } else if lo >= -eps {
        "cavity"
    } else if hi <= eps {
        "core"
    } else {
        "crosses"
    }
}

/// A half comes out of the kernel as several solids when its pieces only touch (a stepped
/// parting surface cuts the block into two that share a face) or when part of it hangs free of
/// the rest. Pieces that touch are fused into one. What still hangs free of the biggest piece but
/// sits on the other half goes to that half: a part that is open at the parting plane (a shell,
/// a lid) has its inside as part of the block, and on the cavity side that inside is cut off from
/// the rest by the walls of the impression; it is the core's pin, and stands on the core. Pieces
/// that touch nothing stay where they are (they are separate). Returns how many were moved.
fn rehome(from: &mut sf_kernel::Shape, to: &mut sf_kernel::Shape, eps: f64) -> usize {
    let Ok(mut parts) = from.solids() else {
        return 0;
    };
    // (a half is a handful of pieces; a shape in dust is left as the kernel made it)
    if parts.len() < 2 || parts.len() > 12 {
        return 0;
    }
    parts.sort_by(|a, b| volume(b).total_cmp(&volume(a)));
    let whole = |t: &sf_kernel::Shape, pieces: usize| {
        t.is_valid() && t.solids().is_ok_and(|s| s.len() == pieces)
    };
    let touches = |a: &sf_kernel::Shape, b: &sf_kernel::Shape| {
        sf_kernel::distance_between(a, b).is_ok_and(|d| d <= eps)
    };
    // fuse what touches the biggest piece, until nothing more does
    let mut main = parts.remove(0);
    let mut changed = true;
    while changed {
        changed = false;
        let mut k = 0;
        while k < parts.len() {
            if touches(&main, &parts[k])
                && let Ok(j) = sf_kernel::combine(&main, &parts[k], BoolOp::Join)
                && whole(&j, 1)
            {
                main = j;
                parts.remove(k);
                changed = true;
            } else {
                k += 1;
            }
        }
    }
    // what hangs free of it and sits on the other half goes there
    let mut target = to.clone();
    let mut target_pieces = target.solids().map_or(0, |s| s.len());
    let (mut moved, mut kept) = (0, Vec::new());
    for p in parts {
        if touches(&p, &target)
            && let Ok(t) = sf_kernel::combine(&target, &p, BoolOp::Join)
            && whole(&t, target_pieces)
        {
            target = t;
            target_pieces = target.solids().map_or(0, |s| s.len());
            moved += 1;
        } else {
            kept.push(p);
        }
    }
    // what stays is put back with the rest, as separate solids
    for p in kept {
        match sf_kernel::combine(&main, &p, BoolOp::Join) {
            Ok(r) => main = r,
            // cannot be put back together: leave both halves as the kernel made them
            Err(_) => return 0,
        }
    }
    *from = main;
    if moved > 0 {
        *to = target;
    }
    moved
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let plane_name = text(f, "plane", "XY");
    let Some(plane) = ctx.planes.get(&plane_name).cloned() else {
        return fail(format!(
            "{name}: there is no plane called `{plane_name}`; use XY, XZ, YZ or the name of a work plane"
        ));
    };
    let offset = ctx.evaluate(&text(f, "offset", "0"), &format!("{name} offset"))?;
    let margin = ctx.evaluate(&text(f, "margin", "10"), &format!("{name} margin"))?;
    let shrink = ctx.evaluate(&text(f, "shrink", "0"), &format!("{name} shrink"))?;
    let min_draft = ctx.evaluate(&text(f, "min_draft", "1"), &format!("{name} minimum draft"))?;
    let sprue = ctx.evaluate(
        &text(f, "sprue_diameter", "0"),
        &format!("{name} sprue diameter"),
    )?;
    if margin <= 0.0 {
        return fail(format!(
            "{name}: the margin round the part must be positive"
        ));
    }
    if !(0.0..0.2).contains(&shrink) {
        return fail(format!(
            "{name}: the shrink is a fraction from 0 to 0.2 (0.005 is half a percent)"
        ));
    }
    if sprue < 0.0 {
        return fail(format!("{name}: the sprue diameter cannot be negative"));
    }
    let keep_part = crate::fields::flag(f, "keep_part", true);
    let n = unit(plane.normal)
        .ok_or_else(|| FeatureError(format!("{name}: that plane has no direction")))?;
    let point: V3 = add(plane.origin, mul(n, offset));

    let wanted = text(f, "body_name", "");
    let at = if wanted.is_empty() {
        ctx.bodies.iter().position(crate::Body::valid)
    } else {
        ctx.body_named(&wanted).filter(|&i| ctx.bodies[i].valid())
    }
    .ok_or_else(|| {
        FeatureError(if wanted.is_empty() {
            format!("{name}: there is no body to make a mould for")
        } else {
            format!("{name}: there is no body called `{wanted}`")
        })
    })?;
    let part = ctx.bodies[at].shape.clone();
    let bb = part
        .bounding_box()?
        .ok_or_else(|| FeatureError(format!("{name}: the body is empty")))?;
    let signed = |p: V3| dot(sub(p, point), n);
    let corners = |b: &sf_kernel::BBox| -> (f64, f64) {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let d = signed([x, y, z]);
                    lo = lo.min(d);
                    hi = hi.max(d);
                }
            }
        }
        (lo, hi)
    };
    let (lo, hi) = corners(&bb);
    let size = (0..3)
        .map(|k| bb.max[k] - bb.min[k])
        .fold(0.0_f64, f64::max);
    let tiny = 1e-6 * size.max(1.0);
    let surface_mode = text(f, "parting", "plane") != "plane";
    if !surface_mode && (hi < -tiny || lo > tiny) {
        return fail(format!(
            "{name}: the parting plane {plane_name} at offset {offset} does not touch the part - put it through or against the part"
        ));
    }

    // the impression: the part, larger by the shrink
    let centre: V3 = std::array::from_fn(|k| 0.5 * (bb.min[k] + bb.max[k]));
    let impression = if shrink > 0.0 {
        sf_kernel::scale(&part, 1.0 + shrink, centre)?
    } else {
        part.clone()
    };
    let ib = impression
        .bounding_box()?
        .ok_or_else(|| FeatureError(format!("{name}: the body is empty")))?;
    let dims = [0, 1, 2].map(|k| ib.max[k] - ib.min[k] + 2.0 * margin);
    let origin = [0, 1, 2].map(|k| ib.min[k] - margin);
    let block = sf_kernel::box_shape(dims[0], dims[1], dims[2], origin, false)?;
    let hollow = sf_kernel::combine(&block, &impression, BoolOp::Cut).map_err(|e| {
        FeatureError(format!(
            "{name}: the impression could not be cut from the block: {e}"
        ))
    })?;
    let big = 2.0 * (dims[0] + dims[1] + dims[2]) + 100.0;
    let block_size = dims.iter().fold(0.0_f64, |a, &b| a.max(b));
    let parting = mould_parting::parting(head, f, ctx, n, &block, block_size)?;
    let (mut cavity, mut core) = match &parting {
        None => (
            keep_side(&hollow, point, n, big)?,
            keep_side(&hollow, point, mul(n, -1.0), big)?,
        ),
        Some(p) => {
            // (an empty half comes back as an error from the kernel: it is told below)
            let cavity = sf_kernel::combine(&hollow, &p.above, BoolOp::Intersect)
                .unwrap_or_else(|_| sf_kernel::Shape::null());
            let core = sf_kernel::combine(&hollow, &p.above, BoolOp::Cut)
                .unwrap_or_else(|_| sf_kernel::Shape::null());
            let (vh, vc, vk) = (volume(&hollow), volume(&cavity), volume(&core));
            if vc < 1e-9 * vh.max(1.0) || vk < 1e-9 * vh.max(1.0) {
                return fail(format!(
                    "{name}: the parting surface does not pass through the mould block, so one half would be empty; put it through the part"
                ));
            }
            if (vc + vk - vh).abs() > 1e-6 * vh.max(1.0) || !cavity.is_valid() || !core.is_valid() {
                return fail(format!(
                    "{name}: the two halves do not add up to the block ({vc:.3} + {vk:.3} is not {vh:.3}); the parting surface must be one sheet that every line along the pull crosses once"
                ));
            }
            (cavity, core)
        }
    };

    // the halves as parted, for telling which half a face of the part is in
    let halves = (cavity.clone(), core.clone());
    // the cuts the cooling channels keep clear of: the sprue, the runner and the gates
    let mut avoid: Vec<(String, sf_kernel::Shape)> = Vec::new();
    // the sprue: from the top of the cavity half down to the parting plane (or surface)
    if sprue > 0.0 {
        let at_point: V3 =
            mould_parting::point3(f, "sprue_at", ctx, &format!("{name} sprue position"))?
                .unwrap_or(centre);
        // onto the parting plane
        let foot = sub(at_point, mul(n, signed(at_point)));
        let (_, top) = corners(&block.bounding_box()?.unwrap_or(bb));
        if top <= 0.0 {
            return fail(format!(
                "{name}: the cavity half is empty, so there is nothing to cut a sprue in"
            ));
        }
        let pin = match &parting {
            None => sf_kernel::cylinder(sprue / 2.0, top + 1.0, foot, n)?,
            Some(p) => {
                // all the way through, then only what is on the cavity side of the surface
                let long = sf_kernel::cylinder(sprue / 2.0, 2.0 * big, sub(foot, mul(n, big)), n)?;
                sf_kernel::combine(&long, &p.above, BoolOp::Intersect)?
            }
        };
        cavity = sf_kernel::combine(&cavity, &pin, BoolOp::Cut)
            .map_err(|e| FeatureError(format!("{name}: the sprue could not be cut: {e}")))?;
        avoid.push(("the sprue".to_owned(), pin));
    }

    // the draft of every face of the part against its pull
    let eps = 1e-6 * size.max(1.0);
    let faces = part.faces()?;
    let mut counts = [0usize; 3];
    let mut areas = [0.0_f64; 3];
    let mut worst = f64::MAX;
    let mut problems: Vec<Value> = Vec::new();
    for (k, face) in faces.iter().enumerate() {
        let Ok(normal) = sf_kernel::face_outward_normal(face) else {
            continue;
        };
        let Ok(Some(fb)) = face.bounding_box() else {
            continue;
        };
        let (flo, fhi) = corners(&fb);
        let side = match &parting {
            None => side_of(flo, fhi, eps),
            Some(p) => mould_parting::face_side(face, p, &halves.0, &halves.1, size),
        };
        let d = match side {
            "cavity" | "parting" => draft_deg(normal, n),
            "core" => draft_deg(normal, mul(n, -1.0)),
            // a face over both halves can only be pulled out of one: the worse of the two
            _ => {
                let d = draft_deg(normal, n);
                d.min(-d)
            }
        };
        if side == "parting" {
            continue;
        }
        let status = if d >= min_draft - 1e-9 {
            0
        } else if d >= 0.0 {
            1
        } else {
            2
        };
        let area = face.area().unwrap_or(0.0);
        counts[status] += 1;
        areas[status] += area;
        worst = worst.min(d);
        if status > 0 || side == "crosses" {
            let word = ["ok", "low_draft", "undercut"][status];
            problems.push(json!({
                "face": k,
                "side": side,
                "draft": d,
                "area": area,
                "status": word,
                "curved": face.surface_type().ok() != Some(sf_kernel::SurfaceType::Plane),
            }));
        }
    }
    // the runner, its gates and the cooling channels: cut from both halves, never from the part
    let cut_both = |tool: &sf_kernel::Shape,
                    cavity: &mut sf_kernel::Shape,
                    core: &mut sf_kernel::Shape,
                    what: &str|
     -> Built {
        let kernel = |e: sf_kernel::KernelError| {
            FeatureError(format!("{name}: the {what} could not be cut: {e}"))
        };
        *cavity = sf_kernel::combine(cavity, tool, BoolOp::Cut).map_err(kernel)?;
        *core = sf_kernel::combine(core, tool, BoolOp::Cut).map_err(kernel)?;
        Ok(())
    };
    let mut runner_report = Value::Null;
    let mut gate_report = Value::Null;
    let runner = mould_parting::runner(name, f, ctx, n)?;
    if let Some(runner) = &runner {
        let (c0, k0) = (volume(&cavity), volume(&core));
        for (k, tool) in runner.tools.iter().enumerate() {
            cut_both(tool, &mut cavity, &mut core, "runner")?;
            avoid.push((
                if k == 0 {
                    "the runner".to_owned()
                } else {
                    format!("branch {k}")
                },
                tool.clone(),
            ));
        }
        let (in_cavity, in_core) = (c0 - volume(&cavity), k0 - volume(&core));
        if in_cavity + in_core < 1e-9 {
            return fail(format!(
                "{name}: the runner does not reach the mould block; draw its path on the parting face, from the sprue to the part"
            ));
        }
        runner_report = json!({
            "shape": text(f, "runner_shape", "round"),
            "size": ctx.evaluate(&text(f, "runner_size", "6"), "runner size")?,
            "area": runner.area,
            "length": runner.length,
            "branches": runner.branch_lengths.len(),
            "branch_area": runner.branch_area,
            "branch_lengths": runner.branch_lengths,
            "total_length": runner.length + runner.branch_lengths.iter().sum::<f64>(),
            "nominal_volume": runner.nominal_volume(),
            "volume_cavity": in_cavity,
            "volume_core": in_core,
        });
        // the gates, at the ends of the branches (or of the runner)
        let gates = mould_parting::gates(
            name,
            f,
            ctx,
            n,
            &runner.gate_points,
            &runner.gate_from,
            &impression,
            big,
            size,
        )?;
        if !gates.is_empty() {
            let (c1, k1) = (volume(&cavity), volume(&core));
            let mut reach = Vec::new();
            for (k, g) in gates.iter().enumerate() {
                reach.push(
                    sf_kernel::distance_between(&g.tool, &impression)
                        .is_ok_and(|d| d <= eps_gate(size)),
                );
                cut_both(&g.tool, &mut cavity, &mut core, "gate")?;
                avoid.push((format!("gate {}", k + 1), g.tool.clone()));
            }
            let auto = gates.iter().any(|g| g.touch_length.is_some());
            gate_report = json!({
                "style": text(f, "gate_style", "none"),
                "count": gates.len(),
                "length_auto": auto,
                "lengths": gates.iter().map(|g| g.length).collect::<Vec<_>>(),
                "touch_lengths": gates.iter().map(|g| g.touch_length).collect::<Vec<_>>(),
                "length_rule": if auto {
                    "each gate runs along its axis from the end of its runner until the whole end of the gate has reached the part (on a flat face square to the axis: the distance to it); touch_lengths say where it first touches"
                } else {
                    "the gate length given"
                },
                "nominal_volume_each": gates[0].nominal_volume,
                "nominal_volume": gates.iter().map(|g| g.nominal_volume).sum::<f64>(),
                "volume_cut": c1 + k1 - volume(&cavity) - volume(&core),
                "reaches_part": reach,
            });
        }
    } else if text(f, "gate_style", "none") != "none" {
        return fail(format!(
            "{name}: gates sit at the end of a runner; pick the runner path (`runner_sketch`) too"
        ));
    } else if f
        .get("runner_branches")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
    {
        return fail(format!(
            "{name}: branches leave the main runner; pick the main runner path (`runner_sketch`) too"
        ));
    }
    // the cooling channels, straight or linked
    let mut cooling_report = Value::Null;
    let block_box = sf_kernel::BBox {
        min: origin,
        max: [0, 1, 2].map(|k| origin[k] + dims[k]),
    };
    if let Some(cool) = mould_parting::cooling(
        name,
        f,
        ctx,
        n,
        &block_box,
        &ib,
        point[0] * n[0] + point[1] * n[1] + point[2] * n[2],
        &avoid,
    )? {
        let (c0, k0) = (volume(&cavity), volume(&core));
        for tool in &cool.tools {
            cut_both(tool, &mut cavity, &mut core, "cooling channel")?;
        }
        // how near each channel comes to the cavity, against the wall rule
        let d = cool.diameter;
        let mut warnings = Vec::new();
        let mut channels = Vec::new();
        let (axis, across) = (["x", "y", "z"][cool.axis], ["x", "y", "z"][cool.across]);
        for c in &cool.channels {
            let tool = &cool.tools[c.tool];
            let clear = sf_kernel::distance_between(tool, &impression).unwrap_or(f64::NAN);
            let reaches = clear <= eps_gate(size);
            if clear < d - 1e-6 * d.max(1.0) {
                warnings.push(format!(
                    "cooling channel {} in the {} half is {clear:.3} mm from the cavity, less than one channel diameter ({d} mm) of steel{}",
                    c.number,
                    c.half,
                    if reaches { "; it cuts into the part" } else { "" }
                ));
            }
            channels.push(json!({
                "half": c.half, "channel": c.number,
                "axis": axis, "across_axis": across,
                "at": c.at, "planned": c.planned, "level": c.level,
                "moved": (c.at - c.planned).abs() > 1e-9,
                "clearance_to_cavity": clear,
                "reaches_part": reaches,
            }));
        }
        cooling_report = json!({
            "diameter": d,
            "offset": ctx.evaluate(&text(f, "cooling_offset", "8"), "cooling offset")?,
            "count_per_half": ctx.evaluate(&text(f, "cooling_count", "2"), "cooling count")?.round(),
            "linked": crate::fields::flag(f, "cooling_link", false),
            "drills": cool.tools.len(),
            "nominal_volume": cool.nominal,
            "volume_cut": c0 + k0 - volume(&cavity) - volume(&core),
            "channels": channels,
            "moved": cool.moved,
            "wall_rule": mould_parting::COOLING_WALL_RULE,
            "warnings": warnings,
        });
    }
    // the inside of a part that is open at the parting plane stands on the other half
    let pins_to_core = rehome(&mut cavity, &mut core, eps_gate(size));
    let pins_to_cavity = rehome(&mut core, &mut cavity, eps_gate(size));
    let cavity_volume = volume(&cavity);
    let core_volume = volume(&core);
    if cavity_volume < 1e-9 && core_volume < 1e-9 {
        return fail(format!("{name}: the mould came out empty"));
    }
    ctx.reports.push((
        head.id,
        json!({
            "plane": plane_name, "offset": offset, "pull_direction": n,
            "parting": parting.as_ref().map_or("plane", |p| p.kind.as_str()),
            "runner": runner_report, "gates": gate_report, "cooling": cooling_report,
            "margin": margin, "shrink": shrink, "min_draft": min_draft,
            "block_volume": dims[0] * dims[1] * dims[2],
            "part_volume": volume(&part),
            "impression_volume": volume(&impression),
            "cavity_volume": cavity_volume, "core_volume": core_volume,
            "sprue_diameter": sprue,
            "pieces_moved_to_core": pins_to_core,
            "pieces_moved_to_cavity": pins_to_cavity,
            "faces_ok": counts[0], "faces_low_draft": counts[1], "faces_undercut": counts[2],
            "area_ok": areas[0], "area_low_draft": areas[1], "area_undercut": areas[2],
            "worst_draft": if worst == f64::MAX { Value::Null } else { json!(worst) },
            "problem_faces": problems,
        }),
    ));

    if !keep_part {
        ctx.bodies.remove(at);
    }
    let cavity_name = format!("{name} Cavity");
    let core_name = format!("{name} Core");
    if cavity_volume > 1e-9 {
        ctx.apply(cavity, Operation::NewBody, head.id, "", &cavity_name)?;
    }
    if core_volume > 1e-9 {
        ctx.apply(core, Operation::NewBody, head.id, "", &core_name)?;
    }
    Ok(())
}

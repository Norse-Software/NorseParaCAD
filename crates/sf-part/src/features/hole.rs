use sf_kernel::{BoolOp, Shape};
use sf_sketch::Plane;

use super::Header;
use super::extrude::through_all_reach;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, int, text};
use crate::planes::distance_to;

/// Which way a hole should be drilled: into the material by default. Sketch
/// planes can sit on either side of a body - the bottom face of a box has its
/// normal pointing away from the solid - so the direction is picked from the
/// geometry, not from the plane's normal. `flip` reverses whatever that is.
pub(super) fn drill_direction(shape: &Shape, plane: &Plane, flip: bool) -> Built<[f64; 3]> {
    let n = plane.normal;
    let mut direction = n.map(|c| -c);
    if let Some(b) = shape.bounding_box()? {
        let (mut above, mut below) = (0.0, 0.0);
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let o = distance_to(plane, [x, y, z]);
                    if o > 0.0 {
                        above += o;
                    } else if o < 0.0 {
                        below -= o;
                    }
                }
            }
        }
        if above > below {
            direction = n;
        }
    }
    Ok(if flip {
        direction.map(|c| -c)
    } else {
        direction
    })
}

/// The turn that takes the Z axis to `to`, as an axis and an angle in degrees.
fn turn_z_to(to: [f64; 3]) -> Option<([f64; 3], f64)> {
    let dot = to[2].clamp(-1.0, 1.0);
    if dot > 1.0 - 1e-12 {
        return None;
    }
    if dot < -1.0 + 1e-12 {
        return Some(([1.0, 0.0, 0.0], 180.0));
    }
    let axis = [-to[1], to[0], 0.0];
    Some((axis, dot.acos().to_degrees()))
}

/// The groove of an internal thread, along `drill` from `base`: the ridge of the thread's profile
/// carried round the hole, starting a pitch before the surface so that it begins at the surface and
/// ending `length` in. It starts a little inside the hole so that it joins the drill's cylinder.
fn thread_groove(
    thread: &sf_standards::Thread,
    hole_radius: f64,
    length: f64,
    base: [f64; 3],
    drill: [f64; 3],
    (left, starts): (bool, u32),
) -> Built<Shape> {
    let p = thread.profile();
    let overlap = 0.05 * thread.pitch;
    let r_in = hole_radius - overlap;
    let width_at = |r: f64| p.w_in + (p.w_out - p.w_in) * (r - p.r_in) / (p.r_out - p.r_in);
    // the groove is the same trapezoid, from the inside of the hole out to the major diameter
    let r_start = r_in.min(p.r_in);
    let total = length + thread.pitch - p.w_in / 2.0;
    let mut groove = super::thread::helical_groove(thread.pitch, starts, left, |lead| {
        sf_kernel::thread_ridge(r_start, p.r_out, width_at(r_start), p.w_out, lead, total)
    })?;
    groove = sf_kernel::translate(&groove, [0.0, 0.0, -thread.pitch])?;
    if let Some((axis, angle)) = turn_z_to(drill) {
        groove = sf_kernel::rotate(&groove, [0.0; 3], axis, angle)?;
    }
    Ok(sf_kernel::translate(&groove, base)?)
}

/// Where the holes go and which way they are drilled: the plane they start on, a point on it for
/// each hole and the drill's direction.
struct Placed {
    plane: Plane,
    bases: Vec<[f64; 3]>,
    drill: [f64; 3],
}

fn place(head: &Header, f: &Fields, ctx: &mut BuildContext, body: &Shape) -> Built<Placed> {
    let name = head.name;
    let placement = text(f, "placement", "circles");
    if placement == "circles" || placement == "sketch_points" {
        let Some(sketch) = ctx.sketches.get(&int(f, "sketch_id", 0)) else {
            return fail(format!("{name}: its sketch is missing or suppressed"));
        };
        let wanted = if placement == "circles" {
            "circle"
        } else {
            "point"
        };
        let centres: Vec<(f64, f64)> = sketch
            .entities
            .values()
            .filter(|e| e.kind == wanted && !e.construction)
            .filter_map(|e| sketch.points.get(e.points.first()?))
            .map(|p| (p.x, p.y))
            .collect();
        if centres.is_empty() {
            return fail(if placement == "circles" {
                format!("{name}: place circles in the sketch to mark hole centres")
            } else {
                format!("{name}: place points in the sketch to mark hole centres")
            });
        }
        let plane = sketch.plane.clone();
        let drill = drill_direction(body, &plane, flag(f, "flip", false))?;
        let bases = centres.iter().map(|(x, y)| plane.to_3d(*x, *y)).collect();
        return Ok(Placed {
            plane,
            bases,
            drill,
        });
    }
    if placement != "two_edges" && placement != "work_point" {
        return fail(format!(
            "{name}: unknown placement `{placement}`; use circles, sketch_points, two_edges or work_point"
        ));
    }
    let face = super::extrude::face_of(head, f, ctx, "face_ref", "face the hole starts on")?;
    let sf_kernel::SurfaceGeometry::Plane { origin, xdir, .. } = face.surface_geometry()? else {
        return fail(format!("{name}: the face the hole starts on must be flat"));
    };
    let out = sf_kernel::face_outward_normal(&face)?;
    let plane = Plane::new(origin, out, xdir, "hole face")
        .map_err(|e| crate::error::FeatureError(format!("{name}: {e}")))?;
    let flip = flag(f, "flip", false);
    let drill = if flip { out } else { out.map(|c| -c) };
    let on_plane = |p: [f64; 3]| {
        let d = distance_to(&plane, p);
        [0, 1, 2].map(|i| p[i] - plane.normal[i] * d)
    };
    let base = if placement == "work_point" {
        let wanted = text(f, "point", "");
        let Some(p) = ctx.work.points.get(wanted.trim()).copied() else {
            let known: Vec<&str> = ctx.work.points.keys().map(String::as_str).collect();
            return fail(format!(
                "{name}: there is no work point `{}` (there are: {})",
                wanted.trim(),
                if known.is_empty() {
                    "none".to_owned()
                } else {
                    known.join(", ")
                }
            ));
        };
        on_plane(p)
    } else {
        let mut rows = Vec::new();
        for (key, dkey, what) in [
            ("edge1_ref", "distance1", "first edge"),
            ("edge2_ref", "distance2", "second edge"),
        ] {
            let edge = crate::workgeo::rebind(head, f, ctx, key, &format!("the {what}"))?;
            let distance = ctx.evaluate(&text(f, dkey, "10"), &format!("{name} {dkey}"))?;
            if !matches!(edge.curve_type()?, sf_kernel::CurveType::Line) {
                return fail(format!("{name}: the {what} must be straight"));
            }
            let Some((p, t)) = sf_kernel::edge_start(&edge) else {
                return fail(format!("{name}: the {what} is not an edge"));
            };
            rows.push((on_plane(p), t, distance, what));
        }
        let inside = face.interior_point()?.map_or_else(|| face.centre(), Ok)?;
        two_edge_centre(name, &plane, &rows, on_plane(inside))?
    };
    if !face.contains_point(base)? {
        return fail(format!(
            "{name}: the centre ({:.3}, {:.3}, {:.3}) is not on the face; check the distances",
            base[0], base[1], base[2]
        ));
    }
    Ok(Placed {
        plane,
        bases: vec![base],
        drill,
    })
}

/// The point in `plane` that lies `distance` from each of the two edge lines (each given by a
/// point on it, its direction, the distance and a word for it), on the side of `inside`.
fn two_edge_centre(
    name: &str,
    plane: &Plane,
    rows: &[([f64; 3], [f64; 3], f64, &str)],
    inside: [f64; 3],
) -> Built<[f64; 3]> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let n = plane.normal;
    let (ex, ey) = (plane.xdir, plane.ydir());
    // each edge gives one line in the plane's own coordinates: m . X = c
    let mut eq = Vec::new();
    for (p, t, distance, what) in rows {
        let along = dot(*t, n);
        let t = [0, 1, 2].map(|i| t[i] - n[i] * along);
        let len = dot(t, t).sqrt();
        if len < 1e-9 {
            return fail(format!(
                "{name}: the {what} stands square to the face, so there is no distance to it in the face"
            ));
        }
        let t = t.map(|c| c / len);
        // square to the edge in the face, pointing into the face
        let mut m = [
            n[1] * t[2] - n[2] * t[1],
            n[2] * t[0] - n[0] * t[2],
            n[0] * t[1] - n[1] * t[0],
        ];
        if dot(m, [0, 1, 2].map(|i| inside[i] - p[i])) < 0.0 {
            m = m.map(|c| -c);
        }
        let (mx, my) = (dot(m, ex), dot(m, ey));
        let off = [0, 1, 2].map(|i| p[i] - plane.origin[i]);
        eq.push((mx, my, distance + dot(m, off)));
    }
    let det = eq[0].0 * eq[1].1 - eq[0].1 * eq[1].0;
    if det.abs() < 1e-9 {
        return fail(format!(
            "{name}: the two edges run the same way, so they do not fix a point; pick two that meet at an angle"
        ));
    }
    let u = (eq[0].2 * eq[1].1 - eq[0].1 * eq[1].2) / det;
    let v = (eq[0].0 * eq[1].2 - eq[0].2 * eq[1].0) / det;
    Ok(plane.to_3d(u, v))
}

/// The clearance hole of a thread from the tables: the shop drills of the inch sizes for a
/// unified thread, the metric rule (ISO 273) for any other.
pub(crate) fn clearance_diameter(t: &sf_standards::Thread, fit: sf_standards::Fit) -> f64 {
    sf_standards::inch::clearance_hole_inch(t, fit)
        .unwrap_or_else(|| sf_standards::clearance_hole(t.major, fit))
}

/// What a screw head asks of the hole for this thread: the inch tables for a unified thread, the
/// metric ones for any other.
fn head_recess_for(h: sf_standards::Head, t: &sf_standards::Thread) -> Option<(f64, f64, f64)> {
    sf_standards::inch::head_recess_inch(h, t).or_else(|| sf_standards::head_recess(h, t.major))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let Placed {
        plane,
        bases,
        drill,
    } = place(head, f, ctx, &body)?;

    // a thread from the tables decides the sizes
    let designation = text(f, "standard", "");
    let thread = if designation.trim().is_empty() {
        None
    } else {
        match sf_standards::Thread::find(designation.trim()) {
            Some(t) => Some(t),
            None => {
                return fail(format!(
                    "{name}: `{designation}` is not a thread in the tables (see thread.list)"
                ));
            }
        }
    };
    let tapped = text(f, "purpose", "clearance") == "tapped";
    let mut dia = ctx.evaluate(&text(f, "diameter", "5"), &format!("{name} diameter"))?;
    let mut recess: Option<(String, f64, f64, f64)> = None;
    if let Some(t) = &thread {
        if tapped {
            dia = t.tap_drill;
        } else {
            let fit = match text(f, "fit", "medium").as_str() {
                "close" => sf_standards::Fit::Close,
                "coarse" => sf_standards::Fit::Coarse,
                _ => sf_standards::Fit::Medium,
            };
            dia = clearance_diameter(t, fit);
            let head_kind = match text(f, "head", "none").as_str() {
                "socket_cap" => Some((sf_standards::Head::SocketCap, "counterbore")),
                "countersunk" => Some((sf_standards::Head::Countersunk, "countersink")),
                _ => None,
            };
            if let Some((h, kind)) = head_kind {
                let Some((d, depth, angle)) = head_recess_for(h, t) else {
                    return fail(format!(
                        "{name}: the tables have no recess for a screw head of {}",
                        t.designation
                    ));
                };
                recess = Some((kind.to_owned(), d, depth, angle));
            }
        }
    }
    if dia <= 0.0 {
        return fail(format!("{name}: diameter must be positive"));
    }

    let reach = through_all_reach(Some(&body), &plane)?;
    let through = flag(f, "through", true);

    // a conical hole: the wall leans in by the taper angle, the diameter is where it starts
    let taper = ctx.evaluate(&text(f, "taper", "0"), &format!("{name} taper"))?;
    if !(0.0..45.0).contains(&taper) {
        return fail(format!(
            "{name}: the taper must be from 0 up to 45 degrees, not {taper}"
        ));
    }
    if taper > 0.0 && thread.is_some() && tapped {
        return fail(format!(
            "{name}: a tapped hole cannot also be tapered; leave the taper at 0"
        ));
    }
    let slope = taper.to_radians().tan();
    let radius = dia / 2.0;

    // the half angle of a twist drill's point, for a blind hole that ends in one
    let point_tan = if !through && flag(f, "drill_point", false) {
        let angle = ctx.evaluate(
            &text(f, "point_angle", "118"),
            &format!("{name} point angle"),
        )?;
        if !(angle > 0.0 && angle < 180.0) {
            return fail(format!(
                "{name}: the drill point angle must be between 0 and 180 degrees, not {angle}"
            ));
        }
        Some((angle / 2.0).to_radians().tan())
    } else {
        None
    };
    // the hand and the starts of a tapped hole's thread (checked even when it is only noted)
    let hand = if thread.is_some() && tapped {
        Some(super::thread::hand_and_starts(name, f, ctx)?)
    } else {
        None
    };

    // `depth` is how long the drilled part (full diameter, or the cone of a tapered hole) is from
    // where it starts, `back` how far before the surface it starts
    let (depth, back) = if through {
        if slope == 0.0 {
            (reach * 2.0, reach)
        } else {
            // a tapered hole is only as long as the part, or it would close up on the way
            let (near, far) = extent_along(&body, &plane, drill)?;
            let back = near + 1.0;
            if radius - (far + 1.0) * slope <= 0.0 {
                return fail(format!(
                    "{name}: with a taper of {taper} degrees the hole closes up {:.3} mm in, before it gets through; make the taper smaller or the hole wider",
                    radius / slope
                ));
            }
            (back + far + 1.0, back)
        }
    } else {
        let asked = ctx.evaluate(&text(f, "depth", "10"), &format!("{name} depth"))?;
        if asked <= 0.0 {
            return fail(format!("{name}: depth must be positive"));
        }
        let depth = match point_tan {
            // the point's height depends on the diameter at the bottom: d + (r - d s) / t = depth
            Some(t) if text(f, "depth_to", "shoulder") == "tip" => {
                let d = (asked - radius / t) / (1.0 - slope / t);
                if d <= 0.0 {
                    return fail(format!(
                        "{name}: a depth of {asked} to the tip leaves no room for the full diameter: the drill point alone is {:.3} deep",
                        radius / t
                    ));
                }
                d
            }
            _ => asked,
        };
        if radius - depth * slope <= 0.0 {
            return fail(format!(
                "{name}: with a taper of {taper} degrees the hole closes up {:.3} mm in, before its depth",
                radius / slope
            ));
        }
        (depth, 0.0)
    };
    // the drill point at the bottom, of the diameter there
    let point = point_tan.map(|t| (radius - depth * slope) / t);

    let hole_type = recess
        .as_ref()
        .map_or_else(|| text(f, "hole_type", "simple"), |r| r.0.clone());
    let mut tools = Vec::new();
    for &base in &bases {
        // a through hole starts well clear of the body on the near side
        let start = [0, 1, 2].map(|i| base[i] - drill[i] * back);
        let mut tool = if slope == 0.0 {
            sf_kernel::cylinder(radius, depth, start, drill)?
        } else {
            sf_kernel::cone(
                radius + back * slope,
                radius - (depth - back) * slope,
                depth,
                start,
                drill,
            )?
        };
        if let Some(h) = point {
            let bottom = [0, 1, 2].map(|i| base[i] + drill[i] * depth);
            let cone = sf_kernel::cone(radius - depth * slope, 0.0, h, bottom, drill)?;
            tool = sf_kernel::boolean(&tool, &cone, BoolOp::Join)?;
        }

        // The head recess overlaps the shaft, so it is fused into one solid:
        // a compound of overlapping tools cuts unreliably.
        let head_solid = match hole_type.as_str() {
            "counterbore" => {
                let (cbd, cbz) = match &recess {
                    Some((_, d, depth, _)) => (*d, *depth),
                    None => (
                        ctx.evaluate(
                            &text(f, "cb_diameter", "10"),
                            &format!("{name} c'bore diameter"),
                        )?,
                        ctx.evaluate(&text(f, "cb_depth", "4"), &format!("{name} c'bore depth"))?,
                    ),
                };
                if cbd > dia && cbz > 0.0 {
                    Some(sf_kernel::cylinder(cbd / 2.0, cbz, base, drill)?)
                } else {
                    None
                }
            }
            "countersink" => {
                let (cbd, ang) = match &recess {
                    Some((_, d, _, angle)) => (*d, *angle),
                    None => (
                        ctx.evaluate(
                            &text(f, "cb_diameter", "10"),
                            &format!("{name} c'sink diameter"),
                        )?,
                        ctx.evaluate(&text(f, "cs_angle", "90"), &format!("{name} c'sink angle"))?,
                    ),
                };
                if cbd > dia && 0.0 < ang && ang < 180.0 {
                    let h = (cbd - dia) / 2.0 / (ang / 2.0).to_radians().tan();
                    Some(sf_kernel::cone(
                        cbd / 2.0,
                        dia / 2.0,
                        h.max(1e-3),
                        base,
                        drill,
                    )?)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(h) = head_solid {
            tool = sf_kernel::boolean(&tool, &h, BoolOp::Join)?;
        }
        if let (Some(t), true, true) = (&thread, tapped, flag(f, "modelled", false)) {
            // as far as the hole goes unless told: the whole way through a through hole
            let blank = text(f, "thread_length", "");
            let length = if blank.trim().is_empty() {
                if flag(f, "through", true) {
                    reach
                } else {
                    depth
                }
            } else {
                ctx.evaluate(&blank, &format!("{name} thread length"))?
            };
            if length <= 0.0 {
                return fail(format!("{name}: the thread length must be positive"));
            }
            let groove = thread_groove(
                t,
                dia / 2.0,
                length,
                base,
                drill,
                hand.unwrap_or((false, 1)),
            )?;
            tool = sf_kernel::boolean(&tool, &groove, BoolOp::Join)?;
        }
        tools.push(tool);
    }

    // separate holes do not touch, so a compound is fine here
    let combined = if tools.len() > 1 {
        sf_kernel::compound(&tools.iter().collect::<Vec<_>>())
    } else {
        tools.remove(0)
    };
    ctx.apply(combined, Operation::Cut, head.id, "", "")?;

    // a tapped hole whose thread is not cut is noted as a cosmetic thread at each centre
    if let (Some(t), Some((left, starts)), false) = (&thread, hand, flag(f, "modelled", false)) {
        let blank = text(f, "thread_length", "");
        let asked = if blank.trim().is_empty() {
            None
        } else {
            Some(ctx.evaluate(&blank, &format!("{name} thread length"))?)
        };
        let mut noted = Vec::new();
        if let Some(part) = ctx.shape() {
            for base in &bases {
                // the wall the drill left: where the hole really runs in the part
                let Some((lo, hi)) = drilled_wall(&part, *base, drill, dia / 2.0) else {
                    continue;
                };
                let length = asked.map_or(hi - lo, |a| a.min(hi - lo));
                if length <= 0.0 {
                    continue;
                }
                let thread = crate::cosmetic::CosmeticThread {
                    designation: t.designation.clone(),
                    start: [0, 1, 2].map(|i| base[i] + drill[i] * lo),
                    axis: drill,
                    length,
                    face_radius: dia / 2.0,
                    line_radius: t.major / 2.0,
                    internal: true,
                    pitch: t.pitch,
                    left_hand: left,
                    starts,
                };
                noted.push(thread.to_json());
            }
        }
        if !noted.is_empty() {
            ctx.reports.push((
                head.id,
                serde_json::json!({ crate::cosmetic::REPORT_KEY: noted }),
            ));
        }
    }
    Ok(())
}

/// How far the body reaches before the plane and past it along `drill` (both 0 or more), from
/// the corners of its box.
fn extent_along(body: &Shape, plane: &Plane, drill: [f64; 3]) -> Built<(f64, f64)> {
    let (mut near, mut far) = (0.0_f64, 0.0_f64);
    if let Some(b) = body.bounding_box()? {
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let t = (0..3)
                        .map(|i| ([x, y, z][i] - plane.origin[i]) * drill[i])
                        .sum::<f64>();
                    near = near.max(-t);
                    far = far.max(t);
                }
            }
        }
    }
    Ok((near, far))
}

/// Where the round wall of a drilled hole of `radius` lies along `drill` from `base` (its axis
/// through `base`): from the nearest to the farthest end of the cylinders of that size on that
/// axis, measured from `base`. `None` when the part has no such wall.
fn drilled_wall(part: &Shape, base: [f64; 3], drill: [f64; 3], radius: f64) -> Option<(f64, f64)> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for face in part.faces().ok()? {
        let Ok(sf_kernel::SurfaceGeometry::Cylinder {
            origin,
            axis,
            radius: r,
        }) = face.surface_geometry()
        else {
            continue;
        };
        let n = dot(axis, axis).sqrt();
        if (r - radius).abs() > 1e-6 || n < 1e-12 || (dot(axis, drill) / n).abs() < 1.0 - 1e-6 {
            continue;
        }
        // the face's axis must be the hole's: the offset of its origin square to the drill
        let off = [0, 1, 2].map(|i| origin[i] - base[i]);
        let along = dot(off, drill);
        let square = [0, 1, 2].map(|i| off[i] - drill[i] * along);
        if dot(square, square).sqrt() > 1e-5 {
            continue;
        }
        let Ok(Some(b)) = face.bounding_box() else {
            continue;
        };
        // the box's corners along the axis: exact for a hole along X, Y or Z, a little long for
        // a slanted one
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let t = dot([x - base[0], y - base[1], z - base[2]], drill);
                    lo = lo.min(t);
                    hi = hi.max(t);
                }
            }
        }
    }
    (lo < hi).then_some((lo, hi))
}

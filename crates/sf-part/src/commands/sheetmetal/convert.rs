//! `feature.convert_to_sheet_metal`: turn the solid of a part into a sheet-metal part. Three kinds
//! of solid are read; anything else is refused with the reason, and the part is left as it was.
//!
//! * **A plain box** (a cuboid with its edges along x, y and z): a tray of the same outer size, a
//!   floor inset by `r + t` and four walls bent up (or down for an open bottom).
//! * **A prism standing on XY** (an extrusion along z) whose outline is a convex polygon with
//!   straight sides: the same tray for that outline, a wall on every side; the seam `corner_gap`
//!   is cut at the corners that are right angles (the others are left as the bends leave them).
//! * **A bent profile**: a prism along x or y whose cross-section is a strip of one thickness folded
//!   at sharp corners (an L, a U channel, a Z, a hat). The longest wall that lies flat (parallel to
//!   XY) becomes the base, the walls on either side of it flanges, each further wall a flange on
//!   the one before. The bends get the inner radius `r`; every flat wall keeps both its faces where
//!   the solid had them, so only the sharp corners are rounded.
//!
//! Curved faces are refused: a rolled or drawn shape (a tube, a cylinder with a flange) is not a
//! flat sheet bent along straight lines, which is what the sheet-metal model holds.

use sf_kernel::Shape;

use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ConvertInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The sheet thickness in mm. Left out: the sheet defined with sheetmetal.define, or for a bent
    /// profile the thickness of its strip.
    thickness: Option<Expr>,
    /// The inner bend radius. The sheet's, or the thickness, when left out.
    radius: Option<Expr>,
    /// The material (steel, stainless, aluminium, copper, brass). Only with `thickness`.
    material: Option<String>,
    /// For a tray: the open face, `top` (the floor is the bottom face and the walls rise) or
    /// `bottom`. `top` when left out. Not used for a bent profile.
    open_face: Option<String>,
    /// For a tray: the width of the seam ripped open at each right-angled corner, in mm. 0 (the
    /// default) closes the corners: the walls meet. Not used for a bent profile.
    corner_gap: Option<Expr>,
}

type P = [f64; 2];

/// The numbers of the sheet: the thickness as given (an expression), its value, the radius and
/// the corner gap.
struct Sheet {
    thickness: Expr,
    t: f64,
    r: f64,
    gap: f64,
}

/// The thickness, given or defined, as an expression; `None` when neither.
fn known_thickness(
    session: &mut Session,
    doc: &str,
    i: &ConvertInput,
) -> Result<Option<Expr>, CommandError> {
    if let Some(t) = &i.thickness {
        return Ok(Some(t.clone()));
    }
    let model = &session.document_mut(Some(doc))?.model;
    Ok(
        match model.get("sheetmetal").and_then(|d| d.get("thickness")) {
            Some(Value::String(t)) => Some(Expr::of(t)),
            Some(v) if v.is_number() => Some(Expr::of(&v.to_string())),
            _ => None,
        },
    )
}

fn sheet_numbers(
    session: &mut Session,
    doc: &str,
    i: &ConvertInput,
    thickness: Expr,
) -> Result<Sheet, CommandError> {
    let (_, entry) = session.entry(Some(doc))?;
    let scope = scope_of(&entry.doc.model);
    let eval = evaluator(&scope);
    let t = eval(&thickness.0, "thickness").map_err(invalid)?;
    let r = match &i.radius {
        Some(r) => eval(&r.0, "radius").map_err(invalid)?,
        None => match entry
            .doc
            .model
            .get("sheetmetal")
            .and_then(|d| d.get("radius"))
        {
            Some(Value::String(x)) if i.thickness.is_none() => {
                eval(x, "radius").map_err(invalid)?
            }
            Some(v) if v.is_number() && i.thickness.is_none() => v.as_f64().unwrap_or(t),
            _ => t,
        },
    };
    let gap = match &i.corner_gap {
        Some(g) => eval(&g.0, "corner gap").map_err(invalid)?,
        None => 0.0,
    };
    if t.is_nan() || r.is_nan() || t <= 0.0 || r < 0.0 {
        return Err(invalid(format!(
            "The thickness must be above 0 and the radius 0 or more, got {t} and {r}."
        )));
    }
    Ok(Sheet {
        thickness,
        t,
        r,
        gap,
    })
}

fn unsupported(why: String) -> CommandError {
    CommandError::new("cannot_convert", why).with_hint(
        "Supported: one body that is a plain box (a cuboid along x, y and z), a prism standing on XY with a convex outline of straight sides (both become a tray: a floor and a wall on every side), or a bent profile: a prism along x or y whose section is a strip of one thickness folded at sharp corners (an L, U, Z or hat; the longest flat wall becomes the base). Curved faces (tubes, cylinders with a flange: rolled or drawn shapes) and holes are not converted: build such a part from a base and flanges.",
    )
}

pub(super) fn convert(session: &mut Session, i: ConvertInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let open = i
        .open_face
        .clone()
        .unwrap_or_else(|| "top".to_owned())
        .trim()
        .to_ascii_lowercase();
    if open != "top" && open != "bottom" {
        return Err(CommandError::new(
            "invalid_input",
            format!("The open face is `top` or `bottom`, found `{open}`."),
        ));
    }
    let (_, built) = rebuilt(session, Some(&doc))?;
    let live: Vec<&crate::context::Body> = built.bodies.iter().filter(|b| b.valid()).collect();
    let [body] = live.as_slice() else {
        return Err(unsupported(format!(
            "The part has {} bodies; conversion needs exactly one.",
            live.len()
        )));
    };
    let shape = body.shape.clone();
    let props = shape
        .properties()
        .map_err(|e| unsupported(format!("The body could not be measured: {e}")))?;
    let Some(bb) = props.bbox else {
        return Err(unsupported("The body has no size.".to_owned()));
    };
    let size = bb.size();
    let box_volume = size[0] * size[1] * size[2];
    let is_box = props.solids == 1
        && props.faces == 6
        && (props.volume - box_volume).abs() <= 1e-6 * box_volume.max(1.0);
    let known = known_thickness(session, &doc, &i)?;
    let known_t = match &known {
        Some(t) => Some(sheet_numbers(session, &doc, &i, t.clone())?.t),
        None => None,
    };
    let flat_plate = known_t.is_some_and(|t| (size[2] - t).abs() <= 1e-6 * t.max(1.0));
    if is_box && !flat_plate {
        let outline = vec![
            [bb.min[0], bb.min[1]],
            [bb.max[0], bb.min[1]],
            [bb.max[0], bb.max[1]],
            [bb.min[0], bb.max[1]],
        ];
        return tray(
            session,
            &doc,
            &i,
            known,
            &open,
            &outline,
            [bb.min[2], bb.max[2]],
            size,
            "box",
        );
    }
    if props.solids != 1 {
        return Err(unsupported(format!(
            "The body is not a plain box: it is {} solids.",
            props.solids
        )));
    }
    let faces = flat_faces(&shape)?;
    // the extent from the faces' corners (the bounding box is a little bigger: it holds the
    // kernel's tolerance)
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for q in faces.iter().flat_map(|f| f.points.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    if !lo[0].is_finite() {
        return Err(unsupported("The body has no corners to read.".to_owned()));
    }
    for axis in [0usize, 1] {
        if let Some(section) = prism_section(&faces, axis, lo[axis], hi[axis]) {
            let length = hi[axis] - lo[axis];
            if (geom_area(&section) * length - props.volume).abs() > 1e-6 * props.volume.max(1.0) {
                continue;
            }
            return profile(
                session,
                &doc,
                &i,
                known,
                &section,
                axis,
                [lo[axis], hi[axis]],
            );
        }
    }
    if let Some(section) = prism_section(&faces, 2, lo[2], hi[2]) {
        let height = hi[2] - lo[2];
        if (geom_area(&section) * height - props.volume).abs() <= 1e-6 * props.volume.max(1.0) {
            if !convex(&section) {
                return Err(unsupported(
                    "The body is not a plain box: it is a prism standing on XY, but its outline is not convex (a wall at an inner corner would run into its neighbour).".to_owned(),
                ));
            }
            return tray(
                session,
                &doc,
                &i,
                known,
                &open,
                &section,
                [lo[2], hi[2]],
                size,
                "prism",
            );
        }
    }
    Err(unsupported(format!(
        "The body is not a plain box, a prism with a convex outline or a bent profile: it has {} faces and a volume of {:.3} where its bounding box holds {:.3}, and it is not an extrusion with flat faces along x, y or z.",
        props.faces, props.volume, box_volume
    )))
}

// ------------------------------------------------------------------ reading the solid

/// A flat face: its unit normal and the points of its wires.
struct FlatFace {
    normal: [f64; 3],
    points: Vec<[f64; 3]>,
}

fn flat_faces(shape: &Shape) -> Result<Vec<FlatFace>, CommandError> {
    let faces = shape
        .faces()
        .map_err(|e| unsupported(format!("The faces of the body could not be read: {e}")))?;
    let mut out = Vec::with_capacity(faces.len());
    for f in &faces {
        let plane = f
            .face_plane()
            .map_err(|e| unsupported(format!("A face of the body could not be read: {e}")))?;
        let Some(plane) = plane else {
            return Err(unsupported(
                "The body is not a plain box and has curved faces: a rolled or drawn shape (a tube, a cylinder with a flange, a rounded bend) is not a flat sheet bent along straight lines, so it is not converted.".to_owned(),
            ));
        };
        let n = plane.normal;
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
        let points = sf_kernel::wire_loops(f, false)
            .map_err(|e| unsupported(format!("A face of the body could not be read: {e}")))?
            .into_iter()
            .flatten()
            .collect();
        out.push(FlatFace {
            normal: [n[0] / l, n[1] / l, n[2] / l],
            points,
        });
    }
    Ok(out)
}

/// The two coordinates of the section plane square to `axis`: for x (y, z), for y (x, z), for z
/// (x, y).
fn section_axes(axis: usize) -> [usize; 2] {
    match axis {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

/// The cross-section of the body if it is a prism along `axis` from `lo` to `hi`: every face either
/// square to the axis at one of its ends, or parallel to it and running its whole length. The
/// section is the closed polygon its side faces make, counter-clockwise in the section's
/// coordinates (see [`section_axes`]), without points in the middle of straight sides.
fn prism_section(faces: &[FlatFace], axis: usize, lo: f64, hi: f64) -> Option<Vec<P>> {
    let tol = 1e-6 * (1.0 + lo.abs().max(hi.abs()));
    let [ia, ib] = section_axes(axis);
    let mut segments: Vec<[P; 2]> = Vec::new();
    for f in faces {
        let along = f.normal[axis].abs();
        if along > 1.0 - 1e-9 {
            // an end face: it must lie at one of the ends
            let at = f.points.first()?[axis];
            if (at - lo).abs() > tol && (at - hi).abs() > tol {
                return None;
            }
            continue;
        }
        if along > 1e-9 {
            return None;
        }
        // a side face: its points are at the two ends only
        if f.points
            .iter()
            .any(|p| (p[axis] - lo).abs() > tol && (p[axis] - hi).abs() > tol)
        {
            return None;
        }
        // the line it makes in the section, and its two extreme points along it
        let d = [-f.normal[ib], f.normal[ia]];
        let pts: Vec<P> = f.points.iter().map(|p| [p[ia], p[ib]]).collect();
        let key = |p: &P| p[0] * d[0] + p[1] * d[1];
        let a = pts
            .iter()
            .copied()
            .min_by(|p, q| key(p).total_cmp(&key(q)))?;
        let b = pts
            .iter()
            .copied()
            .max_by(|p, q| key(p).total_cmp(&key(q)))?;
        if dist(a, b) <= tol {
            return None;
        }
        segments.push([a, b]);
    }
    chain(&segments, tol)
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// One closed loop from the segments, or `None` when they make no loop or more than one.
fn chain(segments: &[[P; 2]], tol: f64) -> Option<Vec<P>> {
    let first = segments.first()?;
    let mut used = vec![false; segments.len()];
    used[0] = true;
    let mut loop_pts = vec![first[0]];
    let mut at = first[1];
    while dist(at, loop_pts[0]) > tol {
        loop_pts.push(at);
        let k = (0..segments.len()).find(|&k| {
            !used[k] && (dist(segments[k][0], at) <= tol || dist(segments[k][1], at) <= tol)
        })?;
        used[k] = true;
        at = if dist(segments[k][0], at) <= tol {
            segments[k][1]
        } else {
            segments[k][0]
        };
    }
    if used.iter().any(|u| !u) {
        return None;
    }
    let tidy = drop_straight(&loop_pts);
    if tidy.len() < 3 {
        return None;
    }
    Some(if geom_signed_area(&tidy) < 0.0 {
        tidy.into_iter().rev().collect()
    } else {
        tidy
    })
}

/// The polygon without the points where it runs straight on.
fn drop_straight(p: &[P]) -> Vec<P> {
    let n = p.len();
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let (a, b, c) = (p[(k + n - 1) % n], p[k], p[(k + 1) % n]);
        let (u, v) = (unit(a, b), unit(b, c));
        if cross(u, v).abs() > 1e-9 || dot(u, v) < 0.0 {
            out.push(b);
        }
    }
    out
}

fn geom_signed_area(p: &[P]) -> f64 {
    sf_sheet::signed_area(p)
}

fn geom_area(p: &[P]) -> f64 {
    geom_signed_area(p).abs()
}

fn unit(a: P, b: P) -> P {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]).max(1e-300);
    [d[0] / l, d[1] / l]
}

fn cross(u: P, v: P) -> f64 {
    u[0] * v[1] - u[1] * v[0]
}

fn dot(u: P, v: P) -> f64 {
    u[0] * v[0] + u[1] * v[1]
}

/// Counter-clockwise and convex: every turn is to the left.
fn convex(p: &[P]) -> bool {
    let n = p.len();
    (0..n).all(|k| {
        cross(
            unit(p[k], p[(k + 1) % n]),
            unit(p[(k + 1) % n], p[(k + 2) % n]),
        ) > 1e-9
    })
}

// ------------------------------------------------------------------ the tray

/// A tray: the floor is the outline inset by `r + t`, with a wall on every side.
#[allow(clippy::too_many_arguments)]
fn tray(
    session: &mut Session,
    doc: &str,
    i: &ConvertInput,
    known: Option<Expr>,
    open: &str,
    outline: &[P],
    z: [f64; 2],
    size: [f64; 3],
    shape: &str,
) -> CommandResult {
    let Some(thickness) = known else {
        return Err(
            CommandError::new("no_sheet_defined", "The sheet is not defined yet.")
                .with_hint("Give `thickness`, or define the sheet with sheetmetal.define."),
        );
    };
    let Sheet {
        thickness,
        t,
        r,
        gap,
    } = sheet_numbers(session, doc, i, thickness)?;
    let inset = r + t;
    let floor = inset_polygon(outline, inset).ok_or_else(|| {
        invalid(if shape == "box" {
            format!(
                "The box is {} x {} mm in plan: with a thickness of {t} and a radius of {r} the walls take {inset} mm on each side and leave nothing for the floor.",
                size[0], size[1]
            )
        } else {
            format!(
                "The outline is too small: with a thickness of {t} and a radius of {r} the walls take {inset} mm on each side and leave nothing for the floor."
            )
        })
    })?;
    let height = z[1] - z[0];
    let wall = height - t - r;
    if wall <= 1e-9 {
        return Err(invalid(format!(
            "The {shape} is {height} mm high: it must be higher than the thickness plus the radius ({}) to have walls.",
            t + r
        )));
    }
    let up = open == "top";
    let z0 = if up { z[0] } else { z[1] - t };
    let n = floor.len();
    // the seam goes at the right-angled corners: corner k + 1 is between edges k and k + 1
    let square: Vec<bool> = (0..n)
        .map(|k| {
            let (a, b, c) = (outline[k], outline[(k + 1) % n], outline[(k + 2) % n]);
            dot(unit(a, b), unit(b, c)).abs() < 1e-9
        })
        .collect();
    let mut walls: Vec<(i64, i64)> = Vec::new();
    let made = with_rollback(session, doc, |session, ids| {
        let k_factor = keep_k(session, doc, i)?;
        let material = material_of(session, doc, i)?;
        let base = add_base(
            session,
            input(json!({
                "doc": doc,
                "points": floor,
                "z": z0,
                "thickness": thickness.0,
                "radius": r.to_string(),
                "k_factor": k_factor,
                "material": material,
            }))?,
        )?;
        ids.push(base.value["feature"].as_i64().unwrap_or(0));
        let mut flanges = Vec::new();
        for edge in 0..n {
            let f = add_flange(
                session,
                input(json!({
                    "doc": doc,
                    "edge": {"index": edge},
                    "length": wall.to_string(),
                    "angle": "90",
                    "radius": r.to_string(),
                    "direction": if up { "up" } else { "down" },
                }))?,
            )?;
            let id = f.value["feature"].as_i64().unwrap_or(0);
            flanges.push(id);
            ids.push(id);
        }
        if gap > 0.0 {
            for k in 0..n {
                if !square[k] {
                    continue;
                }
                let c = add_corner(
                    session,
                    input(json!({
                        "doc": doc,
                        "flange1": flanges[k],
                        "flange2": flanges[(k + 1) % n],
                        "kind": "open",
                        "gap": gap.to_string(),
                    }))?,
                )?;
                ids.push(c.value["feature"].as_i64().unwrap_or(0));
                walls.push((flanges[k], flanges[(k + 1) % n]));
            }
        }
        Ok(())
    })?;
    let skipped = if gap > 0.0 {
        square.iter().filter(|s| !**s).count()
    } else {
        0
    };
    Ok(Output::new(json!({
        "doc": doc, "features": made.features, "suppressed": made.suppressed,
        "shape": shape,
        "thickness": t, "radius": r, "wall_leg": wall, "open_face": open,
        "corner_gap": gap,
        "corners_not_square": skipped,
        "outer_size": size,
    })))
}

/// The polygon (counter-clockwise, convex) with every side moved in by `d`; `None` when a side
/// vanishes or turns round.
fn inset_polygon(p: &[P], d: f64) -> Option<Vec<P>> {
    let n = p.len();
    // side k moved in: a point on it and its direction
    let sides: Vec<(P, P)> = (0..n)
        .map(|k| {
            let u = unit(p[k], p[(k + 1) % n]);
            let inward = [-u[1], u[0]];
            ([p[k][0] + d * inward[0], p[k][1] + d * inward[1]], u)
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        // corner k is where side k - 1 meets side k
        let (a, u) = sides[(k + n - 1) % n];
        let (b, v) = sides[k];
        let den = cross(u, v);
        if den.abs() < 1e-12 {
            return None;
        }
        let s = cross([b[0] - a[0], b[1] - a[1]], v) / den;
        out.push([a[0] + s * u[0], a[1] + s * u[1]]);
    }
    for k in 0..n {
        let (q0, q1) = (out[k], out[(k + 1) % n]);
        let (p0, p1) = (p[k], p[(k + 1) % n]);
        if dist(q0, q1) <= 1e-9 || dot(unit(q0, q1), unit(p0, p1)) < 1.0 - 1e-9 {
            return None;
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ the bent profile

/// The strip a bent profile's section is: the centre line's corners, the direction of every wall,
/// and at every bend the corner on its inner side.
struct Strip {
    t: f64,
    /// The wall directions, one per wall.
    dirs: Vec<P>,
    /// The corners of the centre line, from the middle of one end cap to the other: wall j runs
    /// from `centre[j]` to `centre[j + 1]`.
    centre: Vec<P>,
    /// At bend j (between wall j - 1 and wall j, j = 1 ..): the inner corner and the turn: the
    /// angle in degrees and whether it turns left.
    inner: Vec<P>,
    angle: Vec<f64>,
    left: Vec<bool>,
}

/// Read the section as a strip of thickness `t` (or of the thickness of its end caps when `t` is
/// not known).
fn strip(p: &[P], t: Option<f64>) -> Option<Strip> {
    let n = p.len();
    if n < 4 || !n.is_multiple_of(2) {
        return None;
    }
    let edge = |k: usize| (p[k % n], p[(k + 1) % n]);
    let len = |k: usize| {
        let (a, b) = edge(k);
        dist(a, b)
    };
    let dir = |k: usize| {
        let (a, b) = edge(k);
        unit(a, b)
    };
    let scale = p
        .iter()
        .fold(1.0_f64, |m, q| m.max(q[0].abs()).max(q[1].abs()));
    let tol = 1e-6 * scale;
    // a cap: square to both neighbours, which run opposite ways
    let mut caps: Vec<usize> = (0..n)
        .filter(|&k| {
            let (u, a, b) = (dir(k), dir(k + n - 1), dir(k + 1));
            dot(u, a).abs() < 1e-9 && dot(u, b).abs() < 1e-9 && dot(a, b) < -1.0 + 1e-9
        })
        .filter(|&k| t.is_none_or(|t| (len(k) - t).abs() <= tol))
        .collect();
    caps.sort_by(|a, b| len(*a).total_cmp(&len(*b)));
    let k_walls = (n - 2) / 2;
    for (x, &c1) in caps.iter().enumerate() {
        for &c2 in &caps[x + 1..] {
            if (c2 + n - c1) % n != k_walls + 1 || (len(c1) - len(c2)).abs() > tol {
                continue;
            }
            let th = len(c1);
            // chain A runs from c1 + 1 to c2 - 1, chain B from c2 + 1 to c1 - 1 (backwards to A)
            let a: Vec<usize> = (1..=k_walls).map(|j| (c1 + j) % n).collect();
            let b: Vec<usize> = (1..=k_walls).map(|j| (c2 + j) % n).collect();
            let ok = (0..k_walls).all(|j| {
                let (ea, eb) = (a[j], b[k_walls - 1 - j]);
                let (ua, ub) = (dir(ea), dir(eb));
                if dot(ua, ub) > -1.0 + 1e-9 {
                    return false;
                }
                // the distance between the two lines
                let (pa, _) = edge(ea);
                let (pb, _) = edge(eb);
                (cross(ua, [pb[0] - pa[0], pb[1] - pa[1]]).abs() - th).abs() <= tol
            });
            if !ok {
                continue;
            }
            // the corners of A (a_0 .. a_k) and of B (b_0 .. b_k); a_j faces b_(k - j)
            let av: Vec<P> = (0..=k_walls).map(|j| p[(c1 + 1 + j) % n]).collect();
            let bv: Vec<P> = (0..=k_walls).map(|j| p[(c2 + 1 + j) % n]).collect();
            let mid = |j: usize| {
                let (q, r) = (av[j], bv[k_walls - j]);
                [(q[0] + r[0]) / 2.0, (q[1] + r[1]) / 2.0]
            };
            let dirs: Vec<P> = a.iter().map(|&e| dir(e)).collect();
            let mut inner = Vec::new();
            let mut angle = Vec::new();
            let mut left = Vec::new();
            for j in 1..k_walls {
                let (u0, u1) = (dirs[j - 1], dirs[j]);
                let towards = [u1[0] - u0[0], u1[1] - u0[1]];
                let m = mid(j);
                let (q, r) = (av[j], bv[k_walls - j]);
                let side = |c: P| dot([c[0] - m[0], c[1] - m[1]], towards);
                inner.push(if side(q) > side(r) { q } else { r });
                angle.push(dot(u0, u1).clamp(-1.0, 1.0).acos().to_degrees());
                left.push(cross(u0, u1) > 0.0);
            }
            return Some(Strip {
                t: th,
                dirs,
                centre: (0..=k_walls).map(mid).collect(),
                inner,
                angle,
                left,
            });
        }
    }
    None
}

/// A bent profile: the longest flat wall is the base, the others flanges on it and on each other.
#[allow(clippy::too_many_lines)]
fn profile(
    session: &mut Session,
    doc: &str,
    i: &ConvertInput,
    known: Option<Expr>,
    section: &[P],
    axis: usize,
    along: [f64; 2],
) -> CommandResult {
    let known_t = match &known {
        Some(t) => Some(sheet_numbers(session, doc, i, t.clone())?.t),
        None => None,
    };
    let Some(s) = strip(section, known_t) else {
        return Err(unsupported(match known_t {
            Some(t) => format!(
                "The body is not a plain box: it is a prism along {}, but its section is not a strip {t} mm thick folded at sharp corners.",
                ["x", "y"][axis]
            ),
            None => format!(
                "The body is not a plain box: it is a prism along {}, but its section is not a strip of one thickness folded at sharp corners.",
                ["x", "y"][axis]
            ),
        }));
    };
    let thickness = known.unwrap_or_else(|| Expr::of(&s.t.to_string()));
    let Sheet {
        thickness, t, r, ..
    } = sheet_numbers(session, doc, i, thickness)?;
    let walls = s.dirs.len();
    // the straight part of every wall, along its direction: from the end of the bend before it to
    // the start of the bend after it (or the end cap)
    let setback = |j: usize| r * (s.angle[j - 1].to_radians() / 2.0).tan();
    let mut range: Vec<[f64; 2]> = Vec::with_capacity(walls);
    for j in 0..walls {
        let u = s.dirs[j];
        let start = if j == 0 {
            dot(s.centre[0], u)
        } else {
            dot(s.inner[j - 1], u) + setback(j)
        };
        let end = if j + 1 == walls {
            dot(s.centre[walls], u)
        } else {
            dot(s.inner[j], u) - setback(j + 1)
        };
        if end - start <= 1e-9 {
            return Err(invalid(format!(
                "Wall {} of the profile is too short for bends of radius {r}: nothing straight is left of it ({:.3} mm).",
                j + 1,
                end - start
            )));
        }
        range.push([start, end]);
    }
    // the base: the longest wall that lies flat
    let Some(b) = (0..walls)
        .filter(|&j| s.dirs[j][1].abs() < 1e-9)
        .max_by(|&x, &y| (range[x][1] - range[x][0]).total_cmp(&(range[y][1] - range[y][0])))
    else {
        return Err(unsupported(
            "The body is a bent profile, but none of its walls lies flat (parallel to XY): the base of a sheet-metal part is flat on XY. Turn the part so one wall lies flat.".to_owned(),
        ));
    };
    let ua = s.dirs[b][0];
    // the base wall's underside: the lower of its two lines
    // the base wall's underside: half a thickness below its centre line
    let z0 = s.centre[b][1] - t / 2.0;
    let a_of = |x: f64| ua * x;
    let (a_lo, a_hi) = {
        let (p, q) = (a_of(range[b][0]), a_of(range[b][1]));
        (p.min(q), p.max(q))
    };
    // plan points: x and y from the axis coordinate and the section's first coordinate
    let plan = |x: f64, a: f64| if axis == 0 { [x, a] } else { [a, x] };
    let [x_lo, x_hi] = along;
    let points = vec![
        plan(x_lo, a_lo),
        plan(x_hi, a_lo),
        plan(x_hi, a_hi),
        plan(x_lo, a_hi),
    ];
    // the edge at a section coordinate: edge 0 is at a_lo, edge 2 at a_hi
    let edge_at = |a: f64| {
        if (a - a_lo).abs() < (a - a_hi).abs() {
            0
        } else {
            2
        }
    };
    let end_edge = edge_at(a_of(range[b][1]));
    let start_edge = edge_at(a_of(range[b][0]));
    let up_of = |bend: usize| s.left[bend - 1] == (ua > 0.0);
    let mut table: Vec<Value> = Vec::new();
    let made = with_rollback(session, doc, |session, ids| {
        let k_factor = keep_k(session, doc, i)?;
        let material = material_of(session, doc, i)?;
        let base = add_base(
            session,
            input(json!({
                "doc": doc,
                "points": points,
                "z": z0,
                "thickness": thickness.0,
                "radius": r.to_string(),
                "k_factor": k_factor,
                "material": material,
            }))?,
        )?;
        ids.push(base.value["feature"].as_i64().unwrap_or(0));
        // forward: walls b + 1 .. on the end edge; backward: walls b - 1 .. 0 on the start edge
        let forward: Vec<(usize, usize)> = (b + 1..walls).map(|j| (j, j)).collect();
        let backward: Vec<(usize, usize)> = (0..b).rev().map(|j| (j, j + 1)).collect();
        for (chain, edge) in [(forward, end_edge), (backward, start_edge)] {
            let mut parent: Option<i64> = None;
            for (wall, bend) in chain {
                let angle = s.angle[bend - 1];
                let leg = range[wall][1] - range[wall][0];
                let direction = if up_of(bend) { "up" } else { "down" };
                let mut args = json!({
                    "doc": doc,
                    "length": leg.to_string(),
                    "angle": angle.to_string(),
                    "radius": r.to_string(),
                    "direction": direction,
                });
                match parent {
                    Some(p) => args["parent"] = json!(p),
                    None => args["edge"] = json!({"index": edge}),
                }
                let f = add_flange(session, input(args)?)?;
                let id = f.value["feature"].as_i64().unwrap_or(0);
                ids.push(id);
                parent = Some(id);
                table.push(json!({
                    "flange": id, "wall": wall + 1, "angle": angle, "direction": direction,
                    "leg": leg,
                }));
            }
        }
        Ok(())
    })?;
    Ok(Output::new(json!({
        "doc": doc, "features": made.features, "suppressed": made.suppressed,
        "shape": "profile",
        "axis": if axis == 0 { "x" } else { "y" },
        "thickness": t, "radius": r,
        "walls": walls,
        "base_wall": b + 1,
        "base_points": points,
        "base_z": z0,
        "flanges": table,
    })))
}

// ------------------------------------------------------------------ shared

/// An input of a command, from JSON (so a new optional field there needs no change here).
fn input<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, CommandError> {
    serde_json::from_value(v).map_err(|e| invalid(format!("internal input: {e}")))
}

/// The K-factor to keep: the defined sheet's when no thickness is given.
fn keep_k(session: &mut Session, doc: &str, i: &ConvertInput) -> Result<Value, CommandError> {
    if i.thickness.is_some() {
        return Ok(Value::Null);
    }
    let model = &session.document_mut(Some(doc))?.model;
    Ok(
        match model.get("sheetmetal").and_then(|d| d.get("k_factor")) {
            Some(Value::String(k)) => json!(k),
            Some(v) if v.is_number() => json!(v.to_string()),
            _ => Value::Null,
        },
    )
}

/// The material: given, or the defined sheet's.
fn material_of(session: &mut Session, doc: &str, i: &ConvertInput) -> Result<Value, CommandError> {
    if let Some(m) = &i.material {
        return Ok(json!(m));
    }
    let model = &session.document_mut(Some(doc))?.model;
    Ok(
        match model.get("sheetmetal").and_then(|d| d.get("material")) {
            Some(Value::String(m)) => json!(m),
            _ => Value::Null,
        },
    )
}

struct Made {
    features: Vec<i64>,
    suppressed: Vec<i64>,
}

/// Suppress the solid-making features, run `build` (which adds the sheet-metal features and
/// lists their ids), and put the part back as it was when it fails.
fn with_rollback(
    session: &mut Session,
    doc: &str,
    build: impl FnOnce(&mut Session, &mut Vec<i64>) -> Result<(), CommandError>,
) -> Result<Made, CommandError> {
    // the solid-making features go; sketches and work features stay
    let suppressed: Vec<i64> = {
        let model = &mut session.document_mut(Some(doc))?.model;
        let mut out = Vec::new();
        for f in features_mut(model).iter_mut() {
            if matches!(
                feature_type(f),
                "sketch" | "workplane" | "work_axis" | "work_point" | "ucs"
            ) || f.get("suppressed").and_then(Value::as_bool) == Some(true)
            {
                continue;
            }
            if let Some(o) = f.as_object_mut() {
                o.insert("suppressed".into(), json!(true));
                out.push(feature_id(f));
            }
        }
        out
    };
    let old_sheet = session
        .document_mut(Some(doc))?
        .model
        .get("sheetmetal")
        .cloned();
    let mut ids = Vec::new();
    match build(session, &mut ids) {
        Ok(()) => Ok(Made {
            features: ids,
            suppressed,
        }),
        Err(e) => {
            let model = &mut session.document_mut(Some(doc))?.model;
            let list = features_mut(model);
            list.retain(|f| {
                !matches!(
                    feature_type(f),
                    "sheet_base" | "sheet_flange" | "sheet_corner"
                ) || suppressed.contains(&feature_id(f))
            });
            for f in list.iter_mut() {
                if suppressed.contains(&feature_id(f))
                    && let Some(o) = f.as_object_mut()
                {
                    o.insert("suppressed".into(), json!(false));
                }
            }
            match old_sheet {
                Some(d) => {
                    model.insert("sheetmetal".into(), d);
                }
                None => {
                    model.remove("sheetmetal");
                }
            }
            Err(e)
        }
    }
}

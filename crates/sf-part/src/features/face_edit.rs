//! Face functions on a solid: delete a face and heal the gap, move a face along its normal (the
//! faces around it extended or trimmed to meet it, a round face given a new radius), turn a flat
//! face about a straight edge in its plane, replace a flat face by another face (flat, round or
//! free-form), split a face (flat or curved) along a sketch or a plane.

use sf_kernel::{BoolOp, Shape, SurfaceGeometry};

use super::Header;
use super::extrude::face_of;
use super::modify::picked_faces;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}

/// The faces that share an edge with face number `at` of the body.
fn neighbours(body: &Shape, at: usize) -> Built<Vec<usize>> {
    let table = body.edge_faces()?;
    let mut out = Vec::new();
    for faces in table {
        if faces.contains(&at) {
            for g in faces {
                if g != at && !out.contains(&g) {
                    out.push(g);
                }
            }
        }
    }
    Ok(out)
}

/// A flat face's outward unit normal.
fn flat_normal(name: &str, face: &Shape) -> Built<[f64; 3]> {
    match face.surface_geometry()? {
        SurfaceGeometry::Plane { .. } => Ok(sf_kernel::face_outward_normal(face)?),
        _ => fail(format!(
            "{name}: only flat faces can be moved; use Delete Face for a round one, or Move Body for the whole part"
        )),
    }
}

/// Whether face number `at` is flat and every face around it stands at right angles to it (the
/// end of a box, boss or pocket, or a round wall about the same axis): then moving it is adding or
/// taking away the prism it sweeps.
fn square_ended(body: &Shape, at: usize) -> Built<bool> {
    let faces = body.faces()?;
    let SurfaceGeometry::Plane { .. } = faces[at].surface_geometry()? else {
        return Ok(false);
    };
    let n = sf_kernel::face_outward_normal(&faces[at])?;
    for g in neighbours(body, at)? {
        let ok = match faces[g].surface_geometry()? {
            SurfaceGeometry::Plane { normal, .. } => dot(normal, n).abs() < 1e-6,
            SurfaceGeometry::Cylinder { axis, .. } => dot(axis, n).abs() > 1.0 - 1e-6,
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Move one face `by` millimetres along its outward normal (negative: into the part). A flat face
/// whose neighbours all stand at right angles to it gains or loses the prism it sweeps (exact);
/// any other face (a flat face between sloping walls, a round face, which then gets a new radius)
/// is offset with the faces around it extended or trimmed to meet it.
fn move_face(name: &str, body: &Shape, at: usize, by: f64) -> Built<Shape> {
    if by.abs() < 1e-9 {
        return Ok(body.clone());
    }
    let faces = body.faces()?;
    let face = &faces[at];
    let before = volume(body);
    if square_ended(body, at)? {
        let n = sf_kernel::face_outward_normal(face)?;
        let prism = sf_kernel::extrude(face, n, by)?;
        let made = if by > 0.0 {
            sf_kernel::combine(body, &prism, BoolOp::Join)?
        } else {
            sf_kernel::combine(body, &prism, BoolOp::Cut)?
        };
        let area = face.area()?;
        let want = before + by * area;
        if made.is_null() || (volume(&made) - want).abs() > 1e-6 * want.abs().max(1.0) {
            return fail(format!(
                "{name}: the face cannot be moved that far - it would run through the part or leave nothing"
            ));
        }
        return Ok(made);
    }
    let made = sf_kernel::surface::offset_faces(body, &[at], &[by]).map_err(|e| {
        FeatureError(format!(
            "{name}: {e}; a smaller distance may work, or delete the face instead"
        ))
    })?;
    // out of the part adds material, into it takes some away
    let after = volume(&made);
    if (by > 0.0 && after <= before) || (by < 0.0 && after >= before) {
        return fail(format!(
            "{name}: the faces around that face cannot follow it that far - it would run through the part or leave nothing"
        ));
    }
    Ok(made)
}

/// The part of a curve that lies on the face, so that only the picked face is cut and not the
/// faces beside it that the curve also runs over: the curve splits a copy of the face, and the
/// edges that two of the pieces share are the part that crosses it. Empty when it does not cross.
fn clipped_to(curve: &Shape, face: &Shape) -> Vec<Shape> {
    let Ok(pieces) = sf_kernel::split_face(face, &[curve]) else {
        return Vec::new();
    };
    let (Ok(edges), Ok(table)) = (pieces.edges(), pieces.edge_faces()) else {
        return Vec::new();
    };
    edges
        .into_iter()
        .zip(table)
        .filter(|(_, faces)| faces.len() == 2)
        .map(|(e, _)| e)
        .collect()
}

fn delete(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let (owner, numbers, _) = picked_faces(head, f, ctx)?;
    let made = sf_kernel::surface::delete_faces(&ctx.bodies[owner].shape, &numbers)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}

fn move_faces(head: &Header, f: &Fields, ctx: &mut BuildContext, replace: bool) -> Built {
    let name = head.name;
    let (owner, _, faces) = picked_faces(head, f, ctx)?;
    let mut body = ctx.bodies[owner].shape.clone();
    // a shift along the normal (move, or replace by a parallel flat face), or a face to lie on
    let mut work: Vec<(Shape, Result<f64, Shape>)> = Vec::new();
    if replace {
        let target = face_of(head, f, ctx, "target_ref", "face to replace with")?;
        let parallel = match target.surface_geometry()? {
            SurfaceGeometry::Plane {
                normal: tn,
                origin: to,
                ..
            } => Some((tn, to)),
            _ => None,
        };
        for face in &faces {
            let n = flat_normal(name, face)?;
            match parallel {
                Some((tn, to)) if dot(n, tn).abs() > 1.0 - 1e-6 => {
                    let c = face.centre()?;
                    let by = dot([to[0] - c[0], to[1] - c[1], to[2] - c[2]], n);
                    work.push((face.clone(), Ok(by)));
                }
                _ => work.push((face.clone(), Err(target.clone()))),
            }
        }
    } else {
        let d = ctx.evaluate(&text(f, "distance", "1"), &format!("{name} distance"))?;
        work = faces.into_iter().map(|g| (g, Ok(d))).collect();
    }
    // one face at a time: each is found again in the body the last one left, by itself or by a
    // face in the same place
    while let Some((face, how)) = work.pop() {
        let at = body
            .faces()?
            .iter()
            .position(|g| g.same_as(&face))
            .or_else(|| {
                let c = face.centre().ok()?;
                body.faces().ok()?.iter().position(|g| {
                    g.centre()
                        .is_ok_and(|m| (0..3).all(|k| (m[k] - c[k]).abs() < 1e-6))
                })
            })
            .ok_or_else(|| {
                FeatureError(format!(
                    "{name}: a picked face was changed by an earlier move"
                ))
            })?;
        body = match how {
            Ok(by) => move_face(name, &body, at, by)?,
            Err(target) => sf_kernel::surface::replace_face_by(&body, at, &target)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?,
        };
    }
    ctx.bodies[owner].shape = body;
    Ok(())
}

/// Turn flat faces by `angle` degrees about a straight edge lying in their plane (`axis_ref`): a
/// positive angle lifts the far side out of the part (adds material), a negative one sinks it.
/// The faces around them are extended or trimmed to meet the turned face.
fn rotate(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let (owner, numbers, faces) = picked_faces(head, f, ctx)?;
    if faces.len() > 1 {
        return fail(format!(
            "{name}: turn one face at a time (each turns about its own edge)"
        ));
    }
    let angle = ctx.evaluate(&text(f, "angle", "5"), &format!("{name} angle"))?;
    if angle.abs() < 1e-9 {
        return Ok(());
    }
    if angle.abs() >= 89.0 {
        return fail(format!(
            "{name}: the angle must be less than 89 degrees either way"
        ));
    }
    let edge = crate::workgeo::rebind(head, f, ctx, "axis_ref", "the edge to turn about")?;
    let g = edge.edge_geometry()?;
    if g.kind != sf_kernel::EdgeKind::Line {
        return fail(format!("{name}: the edge to turn about must be straight"));
    }
    let p0 = g.first;
    let t = {
        let d = [g.last[0] - p0[0], g.last[1] - p0[1], g.last[2] - p0[2]];
        let l = dot(d, d).sqrt();
        if l < 1e-9 {
            return fail(format!("{name}: the edge to turn about has no length"));
        }
        d.map(|c| c / l)
    };
    let mut body = ctx.bodies[owner].shape.clone();
    for (face, at) in faces.iter().zip(&numbers) {
        let n = flat_normal(name, face)?;
        let SurfaceGeometry::Plane { origin, .. } = face.surface_geometry()? else {
            return fail(format!("{name}: only a flat face can be turned"));
        };
        let off = |p: [f64; 3]| dot([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], n);
        if dot(t, n).abs() > 1e-6 || off(p0).abs() > 1e-6 || off(g.last).abs() > 1e-6 {
            return fail(format!(
                "{name}: the edge to turn about must lie in the plane of the face (an edge of the face, for example)"
            ));
        }
        // the pull runs in the face, square to the edge, towards the face's middle
        let c = face.interior_point()?.unwrap_or(face.centre()?);
        let w = [c[0] - p0[0], c[1] - p0[1], c[2] - p0[2]];
        let along = dot(w, t);
        let mut pull = [
            w[0] - along * t[0],
            w[1] - along * t[1],
            w[2] - along * t[2],
        ];
        let l = dot(pull, pull).sqrt();
        if l < 1e-9 {
            return fail(format!(
                "{name}: the edge to turn about runs through the middle of the face; pick an edge to one side"
            ));
        }
        pull = pull.map(|x| x / l);
        // a draft about the plane through the edge, square to the pull, tilts the face about the
        // edge; a positive draft takes material away, so the sign is turned
        body = sf_kernel::draft(&body, &[*at], pull, -angle, p0, pull)
            .map_err(|e| FeatureError(format!("{name}: the face cannot be turned: {e}")))?;
    }
    ctx.bodies[owner].shape = body;
    Ok(())
}

fn split(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let (owner, _, faces) = picked_faces(head, f, ctx)?;
    let body = ctx.bodies[owner].shape.clone();
    let before_faces = body.faces()?.len();
    let mut cutters: Vec<Shape> = Vec::new();
    let mut pieces_on = Vec::new();
    for face in &faces {
        let SurfaceGeometry::Plane {
            normal: fnormal,
            origin: forigin,
            ..
        } = face.surface_geometry()?
        else {
            cutters.extend(curved_cut(head, f, ctx, &body, face)?);
            pieces_on.push(face.clone());
            continue;
        };
        let reach = body.bounding_box()?.map_or(100.0, |b| {
            2.0 * (0..3)
                .map(|k| (b.max[k] - b.min[k]).powi(2))
                .sum::<f64>()
                .sqrt()
                + 10.0
        });
        if text(f, "by", "sketch") == "plane" {
            let plane_name = text(f, "plane", "XY");
            let Some(plane) = ctx.planes.get(&plane_name).cloned() else {
                return fail(format!(
                    "{name}: there is no plane called `{plane_name}`; use XY, XZ, YZ or the name of a work plane"
                ));
            };
            let offset = ctx.evaluate(&text(f, "offset", "0"), &format!("{name} offset"))?;
            let pn = plane.normal;
            let pl = dot(pn, pn).sqrt();
            let pn = pn.map(|c| c / pl);
            let po: [f64; 3] = std::array::from_fn(|k| plane.origin[k] + pn[k] * offset);
            let dir = [
                fnormal[1] * pn[2] - fnormal[2] * pn[1],
                fnormal[2] * pn[0] - fnormal[0] * pn[2],
                fnormal[0] * pn[1] - fnormal[1] * pn[0],
            ];
            let dl = dot(dir, dir).sqrt();
            if dl < 1e-6 {
                return fail(format!(
                    "{name}: the plane is parallel to the face, so it does not cut it"
                ));
            }
            let dir = dir.map(|c| c / dl);
            // a point on both planes: p = a*fnormal + b*pn with the two plane equations
            let d1 = dot(fnormal, forigin);
            let d2 = dot(pn, po);
            let c = dot(fnormal, pn);
            let den = 1.0 - c * c;
            let a = (d1 - d2 * c) / den;
            let b = (d2 - d1 * c) / den;
            let p: [f64; 3] = std::array::from_fn(|k| a * fnormal[k] + b * pn[k]);
            let from: [f64; 3] = std::array::from_fn(|k| p[k] - dir[k] * reach);
            let to: [f64; 3] = std::array::from_fn(|k| p[k] + dir[k] * reach);
            cutters.extend(clipped_to(&sf_kernel::line_edge(from, to)?, face));
        } else {
            let id = int(f, "sketch_id", 0);
            let Some(sketch) = ctx.sketches.get(&id) else {
                return fail(format!(
                    "{name}: pick the sketch whose curves split the face"
                ));
            };
            let sn = sketch.plane.normal;
            let sl = dot(sn, sn).sqrt();
            let sn = sn.map(|c| c / sl);
            if dot(sn, fnormal).abs() < 1.0 - 1e-6 {
                return fail(format!(
                    "{name}: the sketch must lie in a plane parallel to the face (or on it); its curves are carried onto the face along the sketch normal"
                ));
            }
            let wire = sf_profile::sketch_path_wire(sketch)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
            let t = dot(
                std::array::from_fn::<f64, 3, _>(|k| forigin[k] - sketch.plane.origin[k]),
                fnormal,
            ) / dot(sn, fnormal);
            let carried = sf_kernel::translate(&wire, sn.map(|c| c * t))?;
            cutters.extend(clipped_to(&carried, face));
        }
        pieces_on.push(face.clone());
    }
    let refs: Vec<&Shape> = cutters.iter().collect();
    if refs.is_empty() {
        return fail(format!(
            "{name}: the curve does not cross the face from edge to edge, so it does not split it"
        ));
    }
    let made =
        sf_kernel::split_face(&body, &refs).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let solid = made
        .solids()?
        .into_iter()
        .max_by(|a, b| volume(a).total_cmp(&volume(b)))
        .ok_or_else(|| FeatureError(format!("{name}: splitting left nothing")))?;
    if solid.faces()?.len() <= before_faces {
        return fail(format!(
            "{name}: the curve does not cross the face from edge to edge, so it does not split it"
        ));
    }
    if (volume(&solid) - volume(&body)).abs() > 1e-6 * volume(&body).max(1.0) {
        return fail(format!("{name}: splitting changed the volume"));
    }
    ctx.bodies[owner].shape = solid;
    Ok(())
}

/// Where a plane or the curves of a sketch (carried along the sketch's normal) cross a curved
/// face: edges lying on the face, which split it.
fn curved_cut(
    head: &Header,
    f: &Fields,
    ctx: &BuildContext,
    body: &Shape,
    face: &Shape,
) -> Built<Vec<Shape>> {
    let name = head.name;
    let reach = body.bounding_box()?.map_or(100.0, |b| {
        2.0 * (0..3)
            .map(|k| (b.max[k] - b.min[k]).powi(2))
            .sum::<f64>()
            .sqrt()
            + 10.0
    });
    let tool = if text(f, "by", "sketch") == "plane" {
        let plane_name = text(f, "plane", "XY");
        let Some(plane) = ctx.planes.get(&plane_name).cloned() else {
            return fail(format!(
                "{name}: there is no plane called `{plane_name}`; use XY, XZ, YZ or the name of a work plane"
            ));
        };
        let offset = ctx.evaluate(&text(f, "offset", "0"), &format!("{name} offset"))?;
        let pn = plane.normal;
        let pl = dot(pn, pn).sqrt();
        let pn = pn.map(|c| c / pl);
        let po: [f64; 3] = std::array::from_fn(|k| plane.origin[k] + pn[k] * offset);
        // a square of the plane, larger than the part, round the point nearest the face
        let c = face.centre()?;
        let d = dot([c[0] - po[0], c[1] - po[1], c[2] - po[2]], pn);
        let at: [f64; 3] = std::array::from_fn(|k| c[k] - d * pn[k]);
        let any = if pn[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = {
            let x = [
                pn[1] * any[2] - pn[2] * any[1],
                pn[2] * any[0] - pn[0] * any[2],
                pn[0] * any[1] - pn[1] * any[0],
            ];
            let l = dot(x, x).sqrt();
            x.map(|q| q / l)
        };
        let v = [
            pn[1] * u[2] - pn[2] * u[1],
            pn[2] * u[0] - pn[0] * u[2],
            pn[0] * u[1] - pn[1] * u[0],
        ];
        let corner = |a: f64, b: f64| -> [f64; 3] {
            std::array::from_fn(|k| at[k] + a * reach * u[k] + b * reach * v[k])
        };
        sf_kernel::polygon_face(&[
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ])?
    } else {
        let id = int(f, "sketch_id", 0);
        let Some(sketch) = ctx.sketches.get(&id) else {
            return fail(format!(
                "{name}: pick the sketch whose curves split the face"
            ));
        };
        let sn = sketch.plane.normal;
        let sl = dot(sn, sn).sqrt();
        let sn = sn.map(|c| c / sl);
        let wire = sf_profile::sketch_path_wire(sketch)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        // the curves swept along the sketch's normal, through the whole part both ways
        let start = sf_kernel::translate(&wire, sn.map(|c| -c * reach))?;
        sf_kernel::extrude(&start, sn, 2.0 * reach)?
    };
    let edges = sf_kernel::surface::face_section(face, &tool)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    Ok(edges.edges()?)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    match text(f, "kind", "delete").as_str() {
        "delete" => delete(head, f, ctx),
        "move" => move_faces(head, f, ctx, false),
        "replace" => move_faces(head, f, ctx, true),
        "split" => split(head, f, ctx),
        "rotate" => rotate(head, f, ctx),
        other => fail(format!(
            "{}: unknown face function `{other}`; use delete, move, rotate, replace or split",
            head.name
        )),
    }
}

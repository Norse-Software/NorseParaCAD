//! A simplified model of an assembly: one body that stands in for it, to hand to someone who needs
//! the outside and not the inside (a bigger assembly, a supplier, a picture).
//!
//! * `shell`: every drawn component where it sits, fused into one body; the voids closed in by the
//!   parts are filled (only the outer skin of each solid is kept) and the round holes up to
//!   `hole_limit` across are filled too (their faces taken away, the faces around grown to close
//!   them).
//! * `hull`: the convex hull of all of it, the smallest convex body around it (as a band stretched
//!   round it would be), with flat faces.
//! * `box`: the box around all of it.
//!
//! The result is saved as a new part file (its body kept beside it as a BREP file the part
//! imports), or kept as the level of detail `Simplified model` of the assembly itself, which is
//! drawn instead of the components while it is active. The parts list is not changed by it.

use std::collections::{HashMap, HashSet};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{Kind, Shape, SurfaceGeometry};

use crate::commands::{assembly_id, built, effect, invalid, placed_parts, settle};

const MODULE: &str = "assembly";
/// The name of the level of detail a simplified model is kept as in the assembly.
pub const LOD_NAME: &str = "Simplified model";

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n < 1e-15 { a } else { a.map(|c| c / n) }
}

// ------------------------------------------------------------------ holes

/// Whether there is material of the body at a point: a small ball there shares volume with it.
fn material_at(shape: &Shape, at: V3, r: f64) -> bool {
    let Ok(ball) = sf_kernel::sphere(r.max(1e-3), at) else {
        return true;
    };
    // nothing in common is an error of its own ("removed all material"): no material there
    sf_kernel::boolean(shape, &ball, sf_kernel::BoolOp::Intersect)
        .ok()
        .and_then(|s| s.properties().ok())
        .is_some_and(|p| p.volume > 1e-9)
}

/// The round holes of a body up to `limit` across, each as the faces to take away (by number in
/// `shape.faces()`): the hole's cylindrical face, and the bottom of a blind hole (a small face that
/// touches nothing else). A cylinder is a hole when there is no material on its axis halfway
/// along it, as there is in a shaft.
pub fn small_holes(shape: &Shape, limit: f64) -> Vec<Vec<usize>> {
    let Ok(faces) = shape.faces() else {
        return Vec::new();
    };
    let edge_faces = shape.edge_faces().unwrap_or_default();
    let mut out = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    for (i, f) in faces.iter().enumerate() {
        if taken.contains(&i) {
            continue;
        }
        let Ok(SurfaceGeometry::Cylinder {
            origin,
            axis,
            radius,
        }) = f.surface_geometry()
        else {
            continue;
        };
        if 2.0 * radius > limit + 1e-9 {
            continue;
        }
        let Ok(c) = f.centre() else { continue };
        let a = unit(axis);
        let on_axis = {
            let t = dot(sub(c, origin), a);
            [0, 1, 2].map(|k| origin[k] + a[k] * t)
        };
        if material_at(shape, on_axis, radius * 0.25) {
            continue; // material on the axis: a shaft or a boss
        }
        // the faces of the same hole: the others on the same cylinder (a hole split in two
        // halves), and a small face that touches only the hole (the bottom of a blind one)
        let mut group = vec![i];
        for (j, g) in faces.iter().enumerate() {
            if j == i || taken.contains(&j) {
                continue;
            }
            if let Ok(SurfaceGeometry::Cylinder {
                origin: o2,
                axis: a2,
                radius: r2,
            }) = g.surface_geometry()
                && (r2 - radius).abs() < 1e-7
                && dot(unit(a2), a).abs() > 1.0 - 1e-9
                && norm(cross(sub(o2, origin), a)) < 1e-6
            {
                group.push(j);
            }
        }
        let neighbours = |set: &[usize]| -> Vec<usize> {
            let mut n = Vec::new();
            for ef in &edge_faces {
                if ef.iter().any(|x| set.contains(x)) {
                    for x in ef {
                        if !set.contains(x) && !n.contains(x) {
                            n.push(*x);
                        }
                    }
                }
            }
            n
        };
        for j in neighbours(&group) {
            // a face all of whose edges border the hole (or itself) is its bottom
            let own: Vec<usize> = edge_faces
                .iter()
                .enumerate()
                .filter(|(_, ef)| ef.contains(&j))
                .map(|(e, _)| e)
                .collect();
            let closed_in = !own.is_empty()
                && own
                    .iter()
                    .all(|e| edge_faces[*e].iter().all(|x| *x == j || group.contains(x)));
            let small = faces[j]
                .area()
                .is_ok_and(|a| a <= std::f64::consts::PI * radius * radius * 1.01 + 1e-6);
            if closed_in && small {
                group.push(j);
            }
        }
        taken.extend(group.iter().copied());
        out.push(group);
    }
    out
}

/// The body with the holes taken away. Tried all at once, and when that fails one at a time
/// (each found again on the body as it then is); returns the body and how many were filled.
pub fn fill_holes(shape: &Shape, holes: &[Vec<usize>]) -> (Shape, usize) {
    if holes.is_empty() {
        return (shape.clone(), 0);
    }
    let all: Vec<usize> = holes.iter().flatten().copied().collect();
    let grew = |before: &Shape, after: &Shape| {
        let v = |s: &Shape| s.properties().map_or(0.0, |p| p.volume);
        after.is_valid() && v(after) > v(before) - 1e-6
    };
    if let Ok(done) = sf_kernel::surface::delete_faces(shape, &all)
        && grew(shape, &done)
    {
        return (done, holes.len());
    }
    // one at a time, by where the hole is, as the numbers change with every hole filled
    let key = |s: &Shape, g: &[usize]| -> Option<[i64; 4]> {
        let f = s.faces().ok()?.get(*g.first()?)?.clone();
        let c = f.centre().ok()?;
        let r = match f.surface_geometry().ok()? {
            SurfaceGeometry::Cylinder { radius, .. } => radius,
            _ => 0.0,
        };
        Some([c[0], c[1], c[2], r].map(|x| (x * 1e4).round() as i64))
    };
    let limit = holes
        .iter()
        .filter_map(|g| {
            let f = shape.faces().ok()?.get(*g.first()?)?.clone();
            match f.surface_geometry().ok()? {
                SurfaceGeometry::Cylinder { radius, .. } => Some(2.0 * radius),
                _ => None,
            }
        })
        .fold(0.0, f64::max);
    let mut cur = shape.clone();
    let mut failed: HashSet<[i64; 4]> = HashSet::new();
    let mut filled = 0;
    for _ in 0..holes.len() * 2 + 2 {
        let now = small_holes(&cur, limit);
        let Some(g) = now
            .iter()
            .find(|g| key(&cur, g).is_some_and(|k| !failed.contains(&k)))
        else {
            break;
        };
        match sf_kernel::surface::delete_faces(&cur, g) {
            Ok(next) if grew(&cur, &next) => {
                cur = next;
                filled += 1;
            }
            _ => {
                if let Some(k) = key(&cur, g) {
                    failed.insert(k);
                }
            }
        }
    }
    (cur, filled)
}

/// Each solid with only its outer skin: the voids closed inside it are filled. Returns the body
/// and how many voids there were.
pub fn fill_voids(shape: &Shape) -> (Shape, usize) {
    let Ok(solids) = shape.solids() else {
        return (shape.clone(), 0);
    };
    let mut voids = 0;
    let mut out = Vec::new();
    for s in &solids {
        let shells = s.subs(Kind::Shell).unwrap_or_default();
        if shells.len() <= 1 {
            out.push(s.clone());
            continue;
        }
        // the outer skin is the one with the biggest box
        let size = |sh: &Shape| {
            sh.bounding_box().ok().flatten().map_or(0.0, |b| {
                (0..3).map(|k| b.max[k] - b.min[k]).product::<f64>()
            })
        };
        let outer = shells
            .iter()
            .max_by(|a, b| size(a).total_cmp(&size(b)))
            .cloned();
        match outer.and_then(|o| sf_kernel::surface::solid_of(&o).ok()) {
            Some(full) => {
                voids += shells.len() - 1;
                out.push(full);
            }
            None => out.push(s.clone()),
        }
    }
    let refs: Vec<&Shape> = out.iter().collect();
    let body = if refs.len() == 1 {
        out[0].clone()
    } else {
        sf_kernel::compound(&refs)
    };
    (body, voids)
}

// ------------------------------------------------------------------ the hull

/// The points of a body: its corners and the nodes of its surface mesh (for the round faces).
fn points_of(shape: &Shape) -> Vec<V3> {
    let mut pts: Vec<V3> = Vec::new();
    if let Ok(vs) = shape.vertices() {
        for v in vs {
            if let Ok(c) = v.centre() {
                pts.push(c);
            }
        }
    }
    if let Ok(m) = sf_kernel::mesh::mesh_data(shape, None) {
        for f in m.faces.iter().flatten() {
            for p in f.positions.chunks(3) {
                if p.len() == 3 {
                    pts.push([p[0], p[1], p[2]]);
                }
            }
        }
    }
    let mut seen = HashSet::new();
    pts.retain(|p| seen.insert(p.map(|x| (x * 1e5).round() as i64)));
    pts
}

/// The convex hull of points, as triangles (by point number) facing out.
pub fn hull_triangles(pts: &[V3]) -> Option<Vec<[usize; 3]>> {
    let n = pts.len();
    if n < 4 {
        return None;
    }
    let size = {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        norm(sub(hi, lo)).max(1e-9)
    };
    let eps = size * 1e-9;
    // a first tetrahedron: two far points, the farthest from their line, the farthest from
    // their plane
    let a = 0;
    let b =
        (0..n).max_by(|&i, &j| norm(sub(pts[i], pts[a])).total_cmp(&norm(sub(pts[j], pts[a]))))?;
    let line = unit(sub(pts[b], pts[a]));
    let off = |i: usize| norm(cross(sub(pts[i], pts[a]), line));
    let c = (0..n).max_by(|&i, &j| off(i).total_cmp(&off(j)))?;
    if off(c) < eps {
        return None;
    }
    let normal = unit(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])));
    let height = |i: usize| dot(sub(pts[i], pts[a]), normal);
    let d = (0..n).max_by(|&i, &j| height(i).abs().total_cmp(&height(j).abs()))?;
    if height(d).abs() < eps {
        return None;
    }
    let inside = [0, 1, 2].map(|k| (pts[a][k] + pts[b][k] + pts[c][k] + pts[d][k]) / 4.0);
    let orient = |t: [usize; 3]| -> [usize; 3] {
        let nrm = cross(sub(pts[t[1]], pts[t[0]]), sub(pts[t[2]], pts[t[0]]));
        if dot(nrm, sub(pts[t[0]], inside)) < 0.0 {
            [t[0], t[2], t[1]]
        } else {
            t
        }
    };
    let mut tris: Vec<[usize; 3]> = vec![
        orient([a, b, c]),
        orient([a, b, d]),
        orient([a, c, d]),
        orient([b, c, d]),
    ];
    let outside = |t: &[usize; 3], p: V3| {
        let nrm = cross(sub(pts[t[1]], pts[t[0]]), sub(pts[t[2]], pts[t[0]]));
        let l = norm(nrm);
        l > 0.0 && dot(nrm, sub(p, pts[t[0]])) / l > eps
    };
    for (i, p) in pts.iter().enumerate() {
        if [a, b, c, d].contains(&i) {
            continue;
        }
        let visible: Vec<bool> = tris.iter().map(|t| outside(t, *p)).collect();
        if !visible.iter().any(|v| *v) {
            continue;
        }
        let mut edges: HashSet<(usize, usize)> = HashSet::new();
        for (t, v) in tris.iter().zip(&visible) {
            if *v {
                for k in 0..3 {
                    edges.insert((t[k], t[(k + 1) % 3]));
                }
            }
        }
        let horizon: Vec<(usize, usize)> = edges
            .iter()
            .filter(|(x, y)| !edges.contains(&(*y, *x)))
            .copied()
            .collect();
        let mut kept: Vec<[usize; 3]> = tris
            .iter()
            .zip(&visible)
            .filter(|(_, v)| !**v)
            .map(|(t, _)| *t)
            .collect();
        for (x, y) in horizon {
            kept.push([x, y, i]);
        }
        tris = kept;
    }
    Some(tris)
}

/// The convex hull of a body as a solid with flat faces: the triangles of one plane joined into
/// one face.
pub fn hull_of(shape: &Shape) -> Option<Shape> {
    let pts = points_of(shape);
    let tris = hull_triangles(&pts)?;
    // group by plane
    let mut planes: Vec<(V3, f64, Vec<usize>)> = Vec::new();
    for t in &tris {
        let nrm = unit(cross(sub(pts[t[1]], pts[t[0]]), sub(pts[t[2]], pts[t[0]])));
        let off = dot(nrm, pts[t[0]]);
        let found = planes
            .iter_mut()
            .find(|(n, o, _)| dot(*n, nrm) > 1.0 - 1e-9 && (o - off).abs() < 1e-6);
        match found {
            Some((_, _, list)) => {
                for k in t {
                    if !list.contains(k) {
                        list.push(*k);
                    }
                }
            }
            None => planes.push((nrm, off, t.to_vec())),
        }
    }
    let mut faces = Vec::new();
    for (nrm, _, list) in &planes {
        let centre = {
            let mut c = [0.0; 3];
            for i in list {
                for k in 0..3 {
                    c[k] += pts[*i][k] / list.len() as f64;
                }
            }
            c
        };
        let x = unit(sub(pts[list[0]], centre));
        let y = cross(*nrm, x);
        let mut ring: Vec<(f64, V3)> = list
            .iter()
            .map(|i| {
                let d = sub(pts[*i], centre);
                (dot(d, y).atan2(dot(d, x)), pts[*i])
            })
            .collect();
        ring.sort_by(|p, q| p.0.total_cmp(&q.0));
        // the corners only: points on a straight run between two others are left out
        let mut corners: Vec<V3> = Vec::new();
        let m = ring.len();
        for k in 0..m {
            let (p0, p1, p2) = (ring[(k + m - 1) % m].1, ring[k].1, ring[(k + 1) % m].1);
            if norm(cross(sub(p1, p0), sub(p2, p1))) > 1e-9 * norm(sub(p2, p0)).max(1e-9) {
                corners.push(p1);
            }
        }
        if corners.len() >= 3 {
            faces.push(sf_kernel::polygon_face(&corners).ok()?);
        }
    }
    let refs: Vec<&Shape> = faces.iter().collect();
    let shell = sf_kernel::surface::stitch(&sf_kernel::compound(&refs), 1e-6).ok()?;
    sf_kernel::surface::solid_of(&shell).ok()
}

/// What a simplified model is made as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The fused outside: voids and the small holes filled.
    Shell,
    /// The convex hull.
    Hull,
    /// The box around it all.
    Box,
}

/// The simplified body of some placed bodies, and what was filled.
pub fn simplify(
    bodies: &[Shape],
    mode: Mode,
    hole_limit: f64,
) -> Result<(Shape, usize, usize), String> {
    let refs: Vec<&Shape> = bodies.iter().collect();
    if refs.is_empty() {
        return Err("there is nothing drawn to simplify".to_owned());
    }
    let all = sf_kernel::compound(&refs);
    match mode {
        Mode::Box => crate::reps::box_of(&all)
            .map(|b| (b, 0, 0))
            .ok_or_else(|| "it has no size".to_owned()),
        Mode::Hull => hull_of(&all)
            .map(|h| (h, 0, 0))
            .ok_or_else(|| "its convex hull could not be made (it is flat)".to_owned()),
        Mode::Shell => {
            let fused = sf_kernel::fuse_all(&refs).ok_or("the components could not be fused")?;
            let (whole, voids) = fill_voids(&fused);
            let holes = if hole_limit > 0.0 {
                small_holes(&whole, hole_limit)
            } else {
                Vec::new()
            };
            let (done, filled) = fill_holes(&whole, &holes);
            Ok((done, voids, filled))
        }
    }
}

// ------------------------------------------------------------------ the command

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SimplifyInput {
    doc: Option<String>,
    /// `shell` (the fused outside, voids and small holes filled), `hull` (the convex hull) or
    /// `box` (the box around it all).
    mode: Mode,
    /// `shell` only: round holes up to this diameter (mm) are filled; 0 leaves every hole. 10 when
    /// left out.
    hole_limit: Option<f64>,
    /// Save it as a new part file (in the project folder; `.sforge` added), its body beside it as
    /// a BREP file of the same name. Left out: kept in the assembly as the level of detail
    /// `Simplified model`, made active.
    path: Option<String>,
    /// With `path`: allow replacing files that are there already.
    #[serde(default)]
    overwrite: bool,
}

fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}

fn run(session: &mut Session, i: SimplifyInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let limit = i.hole_limit.unwrap_or(crate::reps::SIMPLIFIED_HOLE_LIMIT);
    if !limit.is_finite() || limit < 0.0 {
        return Err(invalid("`hole_limit` is a diameter in mm, 0 or more."));
    }
    let (_, b) = built(session, Some(&doc))?;
    let parts: Vec<Shape> = placed_parts(&b).into_iter().map(|(_, _, s)| s).collect();
    let before: f64 = parts.iter().map(volume).sum();
    let (body, voids, filled) = simplify(&parts, i.mode, limit).map_err(|why| {
        CommandError::new(
            "cannot_simplify",
            format!("The assembly cannot be simplified: {why}."),
        )
        .with_hint("Place and show at least one component with a body.")
    })?;
    let after = volume(&body);
    let mut out = json!({
        "mode": i.mode, "hole_limit": limit, "volume_before": before, "volume": after,
        "voids_filled": voids, "holes_filled": filled,
        "faces": body.faces().map_or(0, |f| f.len()),
    });
    if let Some(bb) = body.bounding_box().ok().flatten() {
        out["bbox"] = json!({"min": bb.min, "max": bb.max});
    }
    match &i.path {
        // a preview says what would be saved, and writes nothing
        Some(p) if session.previewing() => {
            out["path"] = json!(p);
            Ok(Output::new(out))
        }
        Some(p) => {
            let target = sf_io::sforge::with_extension(&session.resolve_path(p, true)?);
            let brep = target.with_extension("brep");
            for f in [&target, &brep] {
                if f.exists() && !i.overwrite {
                    return Err(CommandError::new(
                        "file_exists",
                        format!("{} is there already.", f.display()),
                    )
                    .with_hint("Give another path, or overwrite: true."));
                }
            }
            sf_kernel::io::write_brep(&body, &brep).map_err(|e| {
                CommandError::new("save_failed", format!("{}: {e}", brep.display()))
            })?;
            let Some(reg) = session.registry() else {
                return Err(CommandError::new(
                    "no_registry",
                    "Saving the simplified model makes a part with the part commands, and this session has none attached.",
                ));
            };
            let title = target.file_stem().map_or_else(
                || "Simplified".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
            let made = reg.run(session, "part.new", json!({"title": title}))?;
            let pid = made.value["doc"].as_str().unwrap_or_default().to_owned();
            let step = (|| -> Result<(), CommandError> {
                let name = brep
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                reg.run(
                    session,
                    "feature.add_import",
                    json!({"doc": pid, "path": name, "body_name": "Simplified"}),
                )?;
                reg.run(
                    session,
                    "document.save",
                    json!({"doc": pid, "path": target.to_string_lossy(), "overwrite": true}),
                )?;
                Ok(())
            })();
            session.close_document(&pid);
            session.set_active(&doc)?;
            step?;
            out["path"] = json!(target.display().to_string());
            out["brep"] = json!(brep.display().to_string());
            Ok(Output::new(out))
        }
        None => {
            keep_as_lod(session, &doc, &body)?;
            let b = settle(session, &doc)?;
            out["lod"] = json!(LOD_NAME);
            Ok(effect(&b, out))
        }
    }
}

/// Keep a simplified body as the level of detail `Simplified model` (made active): kept in the
/// file as BREP text, so it opens again without being made again.
fn keep_as_lod(session: &mut Session, doc: &str, body: &Shape) -> Result<(), CommandError> {
    let text = body
        .to_brep()
        .map_err(|e| CommandError::new("save_failed", e.to_string()))?;
    let model = &mut session.document_mut(Some(doc))?.model;
    let mut r = model
        .get("representations")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut lods = r
        .get("lods")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    lods.retain(|v| v["name"].as_str() != Some(LOD_NAME));
    lods.push(json!({"name": LOD_NAME, "components": {}, "whole": text}));
    r.insert("lods".into(), Value::Array(lods));
    let mut act = r
        .get("active")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    act.insert("lod".into(), json!(LOD_NAME));
    r.insert("active".into(), Value::Object(act));
    model.insert("representations".into(), Value::Object(r));
    Ok(())
}

/// The body that stands for the whole assembly in the active level of detail, when it has one.
pub fn whole_of(
    model: &serde_json::Map<String, Value>,
    cache: &mut HashMap<u64, Shape>,
) -> Option<Shape> {
    let name = crate::reps::active(model, crate::reps::RepKind::Lod);
    let r = model.get("representations")?;
    let l = r["lods"]
        .as_array()?
        .iter()
        .find(|v| v["name"].as_str() == Some(name.as_str()))?;
    let text = l.get("whole")?.as_str()?;
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    };
    if let Some(s) = cache.get(&key) {
        return Some(s.clone());
    }
    let s = Shape::from_brep(text).ok()?;
    cache.insert(key, s.clone());
    Some(s)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.simplify", CommandKind::Write,
        "Make one simplified body that stands in for the assembly: `shell` fuses every drawn component, fills the voids closed in by the parts and the round holes up to `hole_limit` across (10 mm when left out, 0 for none); `hull` is the convex hull; `box` the box around it all. With `path` it is saved as a new part file (its body beside it as a BREP file); without, it is kept in the assembly as the level of detail `Simplified model` and made active (drawn instead of the components). Says the volume before and after. The parts list does not change. Example: {\"mode\": \"shell\", \"hole_limit\": 8}",
        run);
    r.mark_writes_files("assembly.simplify");
}

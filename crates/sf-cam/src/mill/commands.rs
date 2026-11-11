//! The machining commands (`cam.setup`, `cam.add_tool`, `cam.add_operation`, `cam.toolpath`,
//! `cam.post`, `cam.simulate` ...). They work on a part: what they keep is the part's
//! `extra/machining.json` (so undo, redo, save and open carry it); what they work out (the work
//! coordinates, the stock, the moves) comes from the part as it is rebuilt.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{EdgeKind, Kind, Shape, SurfaceType};
use sf_naming::{RefKind, RefSet};
use sf_part::Rebuilt;
use sf_part::commands::{FaceFilter, FeatureRef, PartShape, Pick, part_id, rebuilt, resolve_faces};
use sf_sketch::Sketch;

use super::geom::{self, P2, Seg};
use super::model::{KINDS, Machining, Operation, PostSettings};
use super::plan::{Context, Planned, SketchGeom, Stock, plan_all};
use super::post::{DIALECTS, Header, post};
use super::program::{Block, Motion, P3, Step, Totals, expand, round};
use super::sim::{HeightMap, simulate};
use super::tools::{self, Tool};

const MODULE: &str = "cam";

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn cannot(m: impl Into<String>) -> CommandError {
    CommandError::new("cannot_machine", m)
}

// ------------------------------------------------------------------ the work coordinates

/// The work coordinate system: zero and the three axes, in the part's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub o: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub z: [f64; 3],
}

fn d3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A number with at most `places` decimals and no trailing zeros (`90`, `0.707`, `-1`).
fn round_text(x: f64, places: i32) -> String {
    let k = 10f64.powi(places);
    let r = (x * k).round() / k;
    // no "-0"
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r}")
}

fn unit3(a: [f64; 3]) -> [f64; 3] {
    let l = d3(a, a).sqrt().max(1e-15);
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Frame {
    pub fn world() -> Frame {
        Frame {
            o: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
            z: [0.0, 0.0, 1.0],
        }
    }

    fn from_plane(o: [f64; 3], normal: [f64; 3], xdir: [f64; 3]) -> Frame {
        let z = unit3(normal);
        let x = unit3(xdir);
        Frame {
            o,
            x,
            y: cross3(z, x),
            z,
        }
    }

    pub fn to_local(&self, p: [f64; 3]) -> P3 {
        let v = [p[0] - self.o[0], p[1] - self.o[1], p[2] - self.o[2]];
        [d3(v, self.x), d3(v, self.y), d3(v, self.z)]
    }

    pub fn to_world(&self, l: P3) -> [f64; 3] {
        [0, 1, 2].map(|k| self.o[k] + self.x[k] * l[0] + self.y[k] * l[1] + self.z[k] * l[2])
    }
}

// ------------------------------------------------------------------ the part, read for machining

/// Triangles of a part, in its own coordinates.
type Tris = Rc<Vec<[[f64; 3]; 3]>>;

#[derive(Default)]
struct MillCache {
    tris: HashMap<String, (u64, Tris)>,
}

/// The part's surface as triangles (in its own coordinates), meshed once for each state.
fn triangles(s: &mut Session, id: &str, built: &Rebuilt) -> Rc<Vec<[[f64; 3]; 3]>> {
    let generation = s.entry(Some(id)).map(|e| e.1.generation).unwrap_or(0);
    if let Some((g, t)) = s.ext::<MillCache>().tris.get(id)
        && *g == generation
    {
        return Rc::clone(t);
    }
    let mut tris = Vec::new();
    for b in built.bodies.iter().filter(|b| b.valid()) {
        if let Ok(m) = sf_kernel::mesh::mesh_data(&b.shape, Some(0.02)) {
            for f in m.faces.iter().flatten() {
                tris.extend(f.triangles());
            }
        }
    }
    let t = Rc::new(tris);
    s.ext::<MillCache>()
        .tris
        .insert(id.to_owned(), (generation, Rc::clone(&t)));
    t
}

/// Everything machining needs to know about the part as it is now.
pub struct Part {
    pub id: String,
    pub m: Machining,
    pub frame: Frame,
    pub stock: Option<Stock>,
    pub part_top: Option<f64>,
    pub tris_local: Vec<[[f64; 3]; 3]>,
    pub built: Rc<Rebuilt>,
}

fn resolve_frame(
    m: &Machining,
    built: &Rebuilt,
    tris: &[[[f64; 3]; 3]],
) -> Result<Frame, CommandError> {
    let o = &m.setup.origin;
    let unknown = |what: &str, names: Vec<String>| {
        CommandError::new(
            "unknown_origin",
            format!("There is no {what} for the work zero `{o}`."),
        )
        .with_hint(if names.is_empty() {
            "Use `stock` or `stock_centre`.".to_owned()
        } else {
            format!("Those there are: {}.", names.join(", "))
        })
    };
    if o == "stock" || o == "stock_centre" {
        let w = Frame::world();
        let Some((lo, hi)) = bounds(tris, &w) else {
            return Ok(w);
        };
        let s = &m.setup;
        let origin = if o == "stock" {
            [
                lo[0] - s.stock_side,
                lo[1] - s.stock_side,
                hi[2] + s.stock_top,
            ]
        } else {
            [
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                hi[2] + s.stock_top,
            ]
        };
        return Ok(Frame { o: origin, ..w });
    }
    if let Some(name) = o.strip_prefix("plane:") {
        let p = built
            .planes
            .get(name)
            .ok_or_else(|| unknown("plane", built.planes.keys().cloned().collect()))?;
        return Ok(Frame::from_plane(p.origin, p.normal, p.xdir));
    }
    if let Some(name) = o.strip_prefix("ucs:") {
        let u = built.work.ucs.get(name).ok_or_else(|| {
            unknown(
                "coordinate system",
                built.work.ucs.keys().cloned().collect(),
            )
        })?;
        return Ok(Frame {
            o: u.origin,
            x: unit3(u.x),
            y: unit3(u.y),
            z: unit3(u.z),
        });
    }
    if let Some(id) = o.strip_prefix("sketch:") {
        let s = id
            .parse::<i64>()
            .ok()
            .and_then(|i| built.sketches.get(&i))
            .or_else(|| built.sketches.values().find(|s| s.name == id))
            .ok_or_else(|| {
                unknown(
                    "sketch",
                    built
                        .sketches
                        .iter()
                        .map(|(k, s)| format!("{k} ({})", s.name))
                        .collect(),
                )
            })?;
        return Ok(Frame::from_plane(
            s.plane.origin,
            s.plane.normal,
            s.plane.xdir,
        ));
    }
    Err(invalid(format!(
        "`{o}` is not a work zero: use stock, stock_centre, plane:<name>, sketch:<id> or ucs:<name>"
    )))
}

fn bounds(tris: &[[[f64; 3]; 3]], f: &Frame) -> Option<(P3, P3)> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for t in tris {
        for p in t {
            let l = f.to_local(*p);
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(l[k]);
            }
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

fn read_part(s: &mut Session, doc: Option<&str>) -> Result<Part, CommandError> {
    let id = part_id(s, doc)?;
    let m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    let (_, built) = rebuilt(s, Some(&id))?;
    let tris = triangles(s, &id, &built);
    let frame = resolve_frame(&m, &built, &tris)?;
    let tris_local: Vec<[[f64; 3]; 3]> =
        tris.iter().map(|t| t.map(|p| frame.to_local(p))).collect();
    let b = bounds(&tris, &frame);
    let st = &m.setup;
    let stock = b.map(|(lo, hi)| Stock {
        min: [
            lo[0] - st.stock_side,
            lo[1] - st.stock_side,
            lo[2] - st.stock_bottom,
        ],
        max: [
            hi[0] + st.stock_side,
            hi[1] + st.stock_side,
            hi[2] + st.stock_top,
        ],
    });
    Ok(Part {
        id,
        m,
        frame,
        stock,
        part_top: b.map(|(_, hi)| hi[2]),
        tris_local,
        built,
    })
}

/// A sketch's curves in the work coordinates, joined into closed loops and open runs.
pub fn sketch_geom(sk: &Sketch, frame: &Frame) -> Result<SketchGeom, String> {
    let plane = &sk.plane;
    let nz = d3(unit3(plane.normal), frame.z);
    if nz.abs() < 1.0 - 1e-6 {
        // say which way it is turned, so a sketch on a side face is told from a slight tilt
        let tilt = nz.abs().clamp(0.0, 1.0).acos().to_degrees();
        let n = unit3(plane.normal);
        return Err(format!(
            "the sketch `{}` is not parallel to the XY plane of the work coordinates: its plane is tilted {}° from it (normal {}, {}, {}). Milling here is 2.5D, so draw it on a face or plane the tool looks straight down on",
            sk.name,
            round_text(tilt, 1),
            round_text(n[0], 3),
            round_text(n[1], 3),
            round_text(n[2], 3)
        ));
    }
    let mirrored = nz < 0.0;
    let to2 = |u: f64, v: f64| -> P2 {
        let l = frame.to_local(plane.to_3d(u, v));
        [l[0], l[1]]
    };
    let z = frame.to_local(plane.origin)[2];
    let mut segs: Vec<Seg> = Vec::new();
    let mut loops: Vec<Vec<Seg>> = Vec::new();
    let mut points: Vec<P2> = Vec::new();
    for e in sk.entities.values().filter(|e| !e.construction) {
        let pt = |i: usize| e.points.get(i).and_then(|p| sk.points.get(p));
        match e.kind.as_str() {
            "line" => {
                if let (Some(a), Some(b)) = (pt(0), pt(1)) {
                    let (a, b) = (to2(a.x, a.y), to2(b.x, b.y));
                    if geom::dist(a, b) > 1e-9 {
                        segs.push(Seg::line(a, b));
                    }
                }
            }
            "circle" => {
                if let Some(c) = pt(0)
                    && e.radius > 1e-9
                {
                    let c = to2(c.x, c.y);
                    loops.push(vec![Seg::circle(c, e.radius)]);
                    points.push(c);
                }
            }
            "arc" => {
                if let (Some(c), Some(a), Some(b)) = (pt(0), pt(1), pt(2)) {
                    let (c, a, b) = (to2(c.x, c.y), to2(a.x, a.y), to2(b.x, b.y));
                    segs.push(Seg::arc_through(c, a, b, e.ccw != mirrored));
                }
            }
            "point" => {
                if let Some(p) = pt(0) {
                    points.push(to2(p.x, p.y));
                }
            }
            _ => {
                // other curves (splines, ellipses, conics) as short lines 0.01 mm from the curve
                let Some(edge) = sf_profile::sketch_edge(sk, e.id) else {
                    continue;
                };
                let Ok(runs) = sf_kernel::mesh::edge_lines(&edge, 0.01) else {
                    continue;
                };
                let is_closed = matches!(e.kind.as_str(), "ellipse");
                let mut run: Vec<Seg> = Vec::new();
                for line in runs {
                    for w in line.windows(2) {
                        let (a, b) = (frame.to_local(w[0]), frame.to_local(w[1]));
                        if geom::dist([a[0], a[1]], [b[0], b[1]]) > 1e-9 {
                            run.push(Seg::line([a[0], a[1]], [b[0], b[1]]));
                        }
                    }
                }
                if is_closed && !run.is_empty() {
                    loops.push(run);
                } else {
                    segs.extend(run);
                }
            }
        }
    }
    let (closed, open) = chain(segs);
    loops.extend(closed);
    Ok(SketchGeom {
        name: sk.name.clone(),
        z,
        loops,
        open,
        points,
        ..SketchGeom::default()
    })
}

/// Join pieces end to end (turning them round as needed) into closed loops and open runs.
pub fn chain(mut segs: Vec<Seg>) -> (Vec<Vec<Seg>>, Vec<Vec<Seg>>) {
    let tol = 1e-5;
    let (mut loops, mut open) = (Vec::new(), Vec::new());
    while let Some(first) = segs.pop() {
        let mut run = vec![first];
        // on from the end
        loop {
            let end = run[run.len() - 1].end();
            if geom::dist(end, run[0].start()) < tol && run.len() > 1 {
                break;
            }
            let Some(k) = segs
                .iter()
                .position(|s| geom::dist(s.start(), end) < tol || geom::dist(s.end(), end) < tol)
            else {
                break;
            };
            let s = segs.swap_remove(k);
            run.push(if geom::dist(s.start(), end) < tol {
                s
            } else {
                s.reversed()
            });
        }
        let closed = run.len() > 1 && geom::dist(run[run.len() - 1].end(), run[0].start()) < tol
            || run.len() == 1 && geom::dist(run[0].end(), run[0].start()) < tol;
        if !closed {
            // back from the start
            loop {
                let start = run[0].start();
                let Some(k) = segs.iter().position(|s| {
                    geom::dist(s.end(), start) < tol || geom::dist(s.start(), start) < tol
                }) else {
                    break;
                };
                let s = segs.swap_remove(k);
                run.insert(
                    0,
                    if geom::dist(s.end(), start) < tol {
                        s
                    } else {
                        s.reversed()
                    },
                );
            }
            open.push(run);
        } else {
            loops.push(run);
        }
    }
    (loops, open)
}

fn geometry_for(p: &Part, op: &Operation) -> Result<Option<SketchGeom>, String> {
    if !op.faces.is_empty() {
        return face_geom(p, op).map(Some);
    }
    let Some(id) = op.sketch else {
        return Ok(None);
    };
    let sk = p.built.sketches.get(&id).ok_or_else(|| {
        format!(
            "the sketch with id {id} is not in the part any more (or it does not build): pick another one"
        )
    })?;
    sketch_geom(sk, &p.frame).map(Some)
}

/// One edge of a face boundary as pieces in the work coordinates: a line stays a line, a circle
/// an arc (or a whole circle), anything else short lines 0.01 mm from the curve.
fn edge_pieces(edge: &Shape, frame: &Frame) -> Vec<Seg> {
    let flat = |q: [f64; 3]| -> P2 {
        let l = frame.to_local(q);
        [l[0], l[1]]
    };
    let Ok(mut g) = edge.edge_geometry() else {
        return vec![];
    };
    let polyline = |samples: &[[f64; 3]]| -> Vec<Seg> {
        samples
            .windows(2)
            .filter_map(|w| {
                let (a, b) = (flat(w[0]), flat(w[1]));
                (geom::dist(a, b) > 1e-9).then(|| Seg::line(a, b))
            })
            .collect()
    };
    match g.kind {
        EdgeKind::Line => {
            let (a, b) = (flat(g.first), flat(g.last));
            if geom::dist(a, b) > 1e-9 {
                return vec![Seg::line(a, b)];
            }
            vec![]
        }
        EdgeKind::Circle if d3(unit3(g.axis), frame.z).abs() > 1.0 - 1e-6 => {
            let (c, a, b) = (flat(g.centre), flat(g.first), flat(g.last));
            if geom::dist(a, b) < 1e-7 {
                return vec![Seg::circle(c, g.radius)];
            }
            // which way round it runs: the way a point in the middle of it lies
            let mid = g.samples.get(g.samples.len() / 2).map(|q| flat(*q));
            let ccw = match mid {
                Some(m) => geom::cross(geom::sub(m, a), geom::sub(b, m)) > 0.0,
                None => d3(unit3(g.axis), frame.z) > 0.0,
            };
            vec![Seg::arc_through(c, a, b, ccw)]
        }
        _ => {
            if let Ok(fine) = edge.edge_geometry_within(0.01) {
                g = fine;
            }
            if g.samples.len() >= 2 {
                polyline(&g.samples)
            } else {
                polyline(&[g.first, g.last])
            }
        }
    }
}

/// The normal of a flat face pointing out of the material (the plane's own normal when the face
/// cannot be asked).
fn outward_normal(face: &Shape, plane_normal: [f64; 3]) -> [f64; 3] {
    face.interior_point()
        .ok()
        .flatten()
        .and_then(|q| face.face_project(q).ok())
        .and_then(|pr| face.face_normal_at(pr.u, pr.v).ok())
        .filter(|n| d3(*n, *n) > 1e-12)
        .map_or(unit3(plane_normal), unit3)
}

/// The work zeros that would look straight at a face whose outward normal is `n`: the part's
/// planes and sketches lying the same way.
fn origins_facing(p: &Part, n: [f64; 3]) -> Vec<String> {
    let mut out: Vec<String> = p
        .built
        .planes
        .iter()
        .filter(|(_, pl)| d3(unit3(pl.normal), n) > 1.0 - 1e-6)
        .map(|(name, _)| format!("plane:{name}"))
        .collect();
    out.extend(
        p.built
            .sketches
            .iter()
            .filter(|(_, s)| d3(unit3(s.plane.normal), n) > 1.0 - 1e-6)
            .map(|(id, _)| format!("sketch:{id}")),
    );
    out.truncate(3);
    out
}

/// Whether two pieces are the same curve (either way round).
fn same_piece(a: &Seg, b: &Seg) -> bool {
    let tol = 1e-5;
    let ends = |s: &Seg, t: &Seg| {
        geom::dist(s.start(), t.start()) < tol && geom::dist(s.end(), t.end()) < tol
            || geom::dist(s.start(), t.end()) < tol && geom::dist(s.end(), t.start()) < tol
    };
    match (*a, *b) {
        (Seg::Line { .. }, Seg::Line { .. }) => ends(a, b),
        (Seg::Arc { c, r, .. }, Seg::Arc { c: c2, r: r2, .. }) => {
            geom::dist(c, c2) < tol
                && (r - r2).abs() < tol
                && ends(a, b)
                && geom::dist(a.at(0.5), b.at(0.5)) < tol
        }
        _ => false,
    }
}

/// The outlines of faces lying side by side at one height made into the outline of the region
/// they cover together: a line lying along another is split where the other ends, and every
/// piece two faces share (the edge between them) goes, so it is not cut.
pub fn merge_pieces(pieces: Vec<Seg>) -> Vec<Seg> {
    let tol = 1e-5;
    // split lines where another line lying on them ends
    let ends: Vec<P2> = pieces
        .iter()
        .filter(|s| matches!(s, Seg::Line { .. }))
        .flat_map(|s| [s.start(), s.end()])
        .collect();
    let mut split: Vec<Seg> = Vec::new();
    for s in pieces {
        let Seg::Line { a, b } = s else {
            split.push(s);
            continue;
        };
        let len = geom::dist(a, b);
        let u = geom::scale(geom::sub(b, a), 1.0 / len);
        let mut ts: Vec<f64> = ends
            .iter()
            .filter(|q| geom::cross(u, geom::sub(**q, a)).abs() < tol)
            .map(|q| geom::dot(u, geom::sub(*q, a)))
            .filter(|t| *t > tol && *t < len - tol)
            .collect();
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|x, y| (*x - *y).abs() < tol);
        let mut from = a;
        for t in ts {
            let to = geom::add(a, geom::scale(u, t));
            split.push(Seg::line(from, to));
            from = to;
        }
        split.push(Seg::line(from, b));
    }
    // a piece two faces have in common is gone, both times
    let mut gone = vec![false; split.len()];
    for i in 0..split.len() {
        if gone[i] {
            continue;
        }
        if let Some(j) =
            (i + 1..split.len()).find(|&j| !gone[j] && same_piece(&split[i], &split[j]))
        {
            gone[i] = true;
            gone[j] = true;
        }
    }
    split
        .into_iter()
        .zip(gone)
        .filter_map(|(s, g)| (!g).then_some(s))
        .collect()
}

/// How many of the other loops each loop lies inside (outlines are even, holes odd).
fn nesting(loops: &[Vec<Seg>]) -> Vec<usize> {
    loops
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let q = l[0].at(0.5);
            loops
                .iter()
                .enumerate()
                .filter(|(j, o)| {
                    *j != i && geom::winding(o, q) != 0 && geom::area(o).abs() > geom::area(l).abs()
                })
                .count()
        })
        .collect()
}

/// The faces an operation was told to take, as geometry in the work coordinates: one geometry for
/// each height the faces lie at (highest first), with the faces at that height that touch merged
/// into one region (outlines and holes as closed loops; a contour takes the outlines only). The
/// faces must be flat and look straight along the work Z axis.
fn face_geom(p: &Part, op: &Operation) -> Result<SketchGeom, String> {
    if !matches!(
        op.kind.as_str(),
        "pocket" | "contour" | "trace" | "trochoidal" | "adaptive"
    ) {
        return Err(format!(
            "picked faces can be machined by a pocket, an adaptive clearing, a contour, a trace or a trochoidal slot, not by {}",
            op.kind
        ));
    }
    let shape = p
        .built
        .shape()
        .ok_or_else(|| "the part has no solid, so there are no faces to machine".to_owned())?;
    let mut set = RefSet::from_json(&op.faces);
    let (found, lost) = set.resolve_all(&shape).map_err(|e| e.to_string())?;
    if found.is_empty() || !lost.is_empty() {
        return Err(format!(
            "{} of the {} picked faces cannot be found in the part any more (it changed): pick them again",
            lost.len().max(1),
            op.faces.len()
        ));
    }
    let outlines_only = op.kind == "contour";
    // the pieces of every face's outline and holes, by height: (z, pieces, faces)
    let mut heights: Vec<(f64, Vec<Seg>, usize)> = Vec::new();
    for face in &found {
        let kind = face.surface_type().map_err(|e| e.to_string())?;
        let plane = if kind == SurfaceType::Plane {
            face.face_plane().map_err(|e| e.to_string())?
        } else {
            None
        };
        let Some(plane) = plane else {
            return Err(format!(
                "a picked face is not flat (it is a {}): only flat faces can be machined; pick a flat face or use a sketch",
                kind.as_str()
            ));
        };
        let n = outward_normal(face, plane.normal);
        let nz = d3(n, p.frame.z);
        if nz < 1.0 - 1e-6 {
            let tilt = nz.clamp(-1.0, 1.0).acos().to_degrees();
            let turn = match origins_facing(p, n).as_slice() {
                [] => "add a work plane that lies on the face (for example through three of its corners) and set the work zero in Machine Setup to it, so the work Z looks straight at the face".to_owned(),
                names => format!(
                    "set the work zero in Machine Setup to {}, which looks straight at it",
                    names.join(" or ")
                ),
            };
            if nz <= -1.0 + 1e-6 {
                return Err(format!(
                    "a picked face looks down, away from the tool (it is tilted 180° from the XY plane of the work coordinates): the tool cannot reach it from above. To machine it, turn the part over: {turn}"
                ));
            }
            return Err(format!(
                "a picked face is tilted {}° from the XY plane of the work coordinates. Milling here is 2.5D, so pick a face the tool looks straight down on, or turn the work coordinates to this face: {turn}",
                round_text(tilt, 1)
            ));
        }
        let h = p.frame.to_local(plane.origin)[2];
        let mut pieces = Vec::new();
        for wire in face.subs(Kind::Wire).map_err(|e| e.to_string())? {
            let segs: Vec<Seg> = sf_kernel::wire_edges(&wire)
                .iter()
                .flat_map(|e| edge_pieces(e, &p.frame))
                .collect();
            let (closed, open) = chain(segs.clone());
            if closed.len() != 1 || !open.is_empty() {
                return Err(
                    "the outline of a picked face does not close into one loop, so it cannot be machined"
                        .to_owned(),
                );
            }
            pieces.extend(segs);
        }
        match heights.iter_mut().find(|(z, _, _)| (*z - h).abs() <= 1e-4) {
            Some((_, all, n)) => {
                all.extend(pieces);
                *n += 1;
            }
            None => heights.push((h, pieces, 1)),
        }
    }
    // (the planner cuts them highest first, whatever order they were picked in)
    let mut out: Vec<SketchGeom> = Vec::new();
    for (z, pieces, n) in heights {
        let (loops, open) = chain(merge_pieces(pieces));
        if !open.is_empty() {
            return Err(format!(
                "the outlines of the picked faces at z={} do not close into loops once the edges they share are taken out, so they cannot be machined",
                round_text(z, 3)
            ));
        }
        let mut loops: Vec<Vec<Seg>> = loops.into_iter().map(geom::tidy).collect();
        loops.retain(|l| !l.is_empty());
        if outlines_only {
            let depth = nesting(&loops);
            loops = loops
                .into_iter()
                .zip(depth)
                .filter_map(|(l, d)| d.is_multiple_of(2).then_some(l))
                .collect();
        }
        out.push(SketchGeom {
            name: if n == 1 {
                format!("the picked face at z={}", round_text(z, 3))
            } else {
                format!("the {n} picked faces at z={}", round_text(z, 3))
            },
            z,
            loops,
            ..SketchGeom::default()
        });
    }
    if out.len() == 1 {
        let mut one = out.remove(0);
        one.name = if found.len() == 1 {
            "the picked face".to_owned()
        } else {
            "the picked faces".to_owned()
        };
        return Ok(one);
    }
    Ok(SketchGeom {
        name: "the picked faces".to_owned(),
        z: out.iter().map(|g| g.z).fold(f64::MIN, f64::max),
        loops: out.iter().flat_map(|g| g.loops.clone()).collect(),
        heights: out,
        ..SketchGeom::default()
    })
}

/// The faces of a pick as references the operation keeps.
fn face_refs(p: &Part, picks: &[Pick<FaceFilter>]) -> Result<Vec<Value>, CommandError> {
    let Some(part) = PartShape::new(&p.built)? else {
        return Err(cannot("The part has no body, so there is no face to pick."));
    };
    let numbers = resolve_faces(&part, picks)?;
    let faces: Vec<Shape> = numbers.iter().map(|&n| part.face_pool[n].clone()).collect();
    let mut set = RefSet::new();
    set.capture_from(&part.shape, RefKind::Face, &faces)
        .map_err(|e| cannot(e.to_string()))?;
    Ok(set.to_json())
}

/// What the operation takes its geometry from, after `apply`: `faces` replace the sketch (an empty
/// list clears them), a sketch replaces the faces.
fn set_geometry(p: &Part, op: &mut Operation, f: &OpFields) -> Result<(), CommandError> {
    match &f.faces {
        Some(picks) if !picks.is_empty() => {
            if f.sketch.is_some() {
                return Err(invalid("Give `sketch` or `faces`, not both."));
            }
            op.faces = face_refs(p, picks)?;
            op.sketch = None;
        }
        Some(_) => op.faces.clear(),
        None if f.sketch.is_some() => op.faces.clear(),
        None => {}
    }
    Ok(())
}

/// The part's height map on a grid over the stock.
fn part_map(p: &Part, cell: f64) -> Option<HeightMap> {
    let st = p.stock?;
    let mut hm = HeightMap::new(
        st.min[0],
        st.min[1],
        st.max[0],
        st.max[1],
        cell,
        f64::NEG_INFINITY,
    );
    hm.add_triangles(&p.tris_local);
    Some(hm)
}

fn default_cell(p: &Part) -> f64 {
    p.stock.map_or(0.5, |s| {
        let span = (s.max[0] - s.min[0]).max(s.max[1] - s.min[1]);
        (span / 400.0).clamp(0.05, 2.0)
    })
}

/// The part's height map made never to lie below its surface, for waterline passes: cells half
/// the finest resolution asked for.
fn safe_map(p: &Part, ops: &[Operation]) -> Option<HeightMap> {
    let cell = ops
        .iter()
        .filter(|o| o.kind == "waterline" && !o.suppressed)
        .map(|o| 0.5 * o.resolution.max(0.02))
        .reduce(f64::min)?
        .clamp(0.02, 1.0);
    let st = p.stock?;
    let mut hm = HeightMap::new(
        st.min[0],
        st.min[1],
        st.max[0],
        st.max[1],
        cell,
        f64::NEG_INFINITY,
    );
    hm.add_triangles_safe(&p.tris_local);
    Some(hm)
}

fn plan_part(p: &Part, ops: &[Operation], map: Option<&HeightMap>) -> Planned {
    let safe = safe_map(p, ops);
    let ctx = Context {
        setup: &p.m.setup,
        stock: p.stock,
        part_top: p.part_top,
        part: map,
        part_safe: safe.as_ref(),
        cl_cache: Default::default(),
        adaptive_cache: Default::default(),
        material: Default::default(),
    };
    plan_all(ops, &p.m.tools, &ctx, &|op| geometry_for(p, op))
}

fn needs_map(ops: &[Operation]) -> bool {
    ops.iter().any(|o| o.kind == "parallel" && !o.suppressed)
}

// ------------------------------------------------------------------ inputs

/// An operation, by its id (a number) or its name.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum OpRef {
    Id(i64),
    Name(String),
}

fn find_op(m: &Machining, r: &OpRef) -> Result<usize, CommandError> {
    m.operations
        .iter()
        .position(|o| match r {
            OpRef::Id(i) => o.id == *i,
            OpRef::Name(n) => &o.name == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = m
                .operations
                .iter()
                .map(|o| format!("{} ({})", o.id, o.name))
                .collect();
            CommandError::new(
                "unknown_operation",
                "There is no such operation in the part.",
            )
            .with_hint(if names.is_empty() {
                "The part has no operations yet: add one with cam.add_operation.".to_owned()
            } else {
                format!("The operations are: {}.", names.join(", "))
            })
        })
}

/// The fields of an operation; what is not given stays as it was (or the default).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct OpFields {
    /// face, pocket, contour, drill, trace, parallel, waterline, trochoidal or adaptive.
    pub kind: Option<String>,
    pub name: Option<String>,
    /// The tool number (T1 ...) in the part's tool table.
    pub tool: Option<u32>,
    /// The sketch the geometry comes from: its id or name.
    pub sketch: Option<FeatureRef>,
    /// Instead of a sketch (pocket, adaptive, contour, trace, trochoidal): faces of the part, each by
    /// `{"index": n}`, `{"near": [x, y, z]}` or `{"where": {...}}` as in model.faces. The faces must
    /// be flat and look straight along the work Z axis (for a tilted face, set the work zero to a
    /// plane or sketch on it). Faces at several heights are cut one height after the other, highest
    /// first, each from its own height; faces at one height that touch are one region, the edges
    /// they share not cut. A pocket takes each region's outline with its holes as islands; a
    /// contour its outline only; a trace every outline and hole. The operation keeps references
    /// that find the faces again after the part changes. An empty list clears them.
    pub faces: Option<Vec<Pick<FaceFilter>>>,
    /// With faces: cut down to each face from the top of the stock above it (pick the floor of a
    /// pocket and it is cut out), so `top` and `depth` are not used.
    pub down_to_face: Option<bool>,
    /// Start height in the work coordinates; leave out for the sketch's plane (facing: the stock top).
    pub top: Option<f64>,
    /// How deep below the top, mm (facing: leave out to go down to the top of the part).
    pub depth: Option<f64>,
    /// Most taken in one pass downwards, mm (0: all at once).
    pub stepdown: Option<f64>,
    /// Sideways step between passes, mm (0: 40 % of the tool for a pocket, 70 % for facing).
    pub stepover: Option<f64>,
    /// Stock to leave on the walls, mm.
    pub leave: Option<f64>,
    /// A finishing pass at the wall when something is left.
    pub finish: Option<bool>,
    /// Contour: outside or inside.
    pub side: Option<String>,
    /// climb or conventional.
    pub direction: Option<String>,
    /// Radius of the lead-in and lead-out arcs, mm (0: none).
    pub lead_in: Option<f64>,
    /// Contour: number of tabs, their width and height (mm).
    pub tabs: Option<u32>,
    pub tab_width: Option<f64>,
    pub tab_height: Option<f64>,
    /// Drilling: drill (G81) or peck (G83).
    pub cycle: Option<String>,
    /// Drilling: depth of each peck, mm (0: the tool's diameter).
    pub peck: Option<f64>,
    /// Parallel and waterline: step along a row and the height map's spacing, mm.
    pub resolution: Option<f64>,
    pub suppressed: Option<bool>,
    /// Pocket, contour and trace: how the tool gets down to each level: plunge (straight down),
    /// helix or ramp. A contour helix is tangent to the path at its start, on the waste side; a
    /// contour or trace ramp runs along the end of the path and arrives on its start.
    pub entry: Option<String>,
    /// Pocket, adaptive, contour, trace and trochoidal: the angle a helix or ramp goes down at, degrees (more
    /// than 0, at most 45; default 3).
    pub entry_angle: Option<f64>,
    /// Pocket, contour and trace: diameter of the circle the tool's centre follows on a helix, mm
    /// (0: half the tool; at most the tool's diameter).
    pub helix_diameter: Option<f64>,
    /// Waterline: the highest scallop wanted on a steep wall, mm (with stepdown 0 it sets the
    /// stepdown).
    pub scallop: Option<f64>,
    /// Trochoidal: the width of the slot, mm (more than the tool, at most twice it).
    pub slot_width: Option<f64>,
    /// Trochoidal: the most of the tool's edge in the material at once, degrees (below 180).
    pub engagement: Option<f64>,
    /// Adaptive: the smallest radius the path turns on, mm (0: half the tool's radius). `stepover`
    /// is the most engagement (the area taken per mm of path, 0: 15 % of the tool); `entry`
    /// opens the pocket (helix or plunge and a circle, or a ramp slot); `finish` takes the last
    /// bite of inside corners (no stock left) or runs a finishing pass (stock left).
    pub turn_radius: Option<f64>,
}

fn sketch_id(s: &Session, doc: &str, r: &FeatureRef) -> Result<i64, CommandError> {
    let (_, entry) = s.entry(Some(doc))?;
    let list = sf_part::commands::features(&entry.doc.model);
    let at = sf_part::commands::find(list, r)?;
    let f = &list[at];
    if sf_part::commands::feature_type(f) != "sketch" {
        return Err(CommandError::new(
            "not_a_sketch",
            format!("`{r}` is not a sketch: the geometry of an operation comes from a sketch"),
        ));
    }
    Ok(sf_part::commands::feature_id(f))
}

fn nonneg(what: &str, v: Option<f64>) -> Result<(), CommandError> {
    match v {
        Some(x) if !(x.is_finite() && x >= 0.0) => {
            Err(invalid(format!("{what} must be 0 or more.")))
        }
        _ => Ok(()),
    }
}

fn apply(op: &mut Operation, f: &OpFields, sketch: Option<i64>) -> Result<(), CommandError> {
    if let Some(k) = &f.kind {
        if !KINDS.contains(&k.as_str()) {
            return Err(invalid(format!(
                "`{k}` is not an operation: use face, pocket, contour, drill, trace, parallel, waterline, trochoidal or adaptive."
            )));
        }
        op.kind = k.clone();
    }
    for (what, v) in [
        ("depth", f.depth),
        ("stepdown", f.stepdown),
        ("stepover", f.stepover),
        ("leave", f.leave),
        ("lead_in", f.lead_in),
        ("tab_width", f.tab_width),
        ("tab_height", f.tab_height),
        ("peck", f.peck),
        ("resolution", f.resolution),
        ("helix_diameter", f.helix_diameter),
        ("scallop", f.scallop),
        ("slot_width", f.slot_width),
        ("turn_radius", f.turn_radius),
    ] {
        nonneg(what, v)?;
    }
    if let Some(e) = &f.entry
        && !super::model::ENTRIES.contains(&e.as_str())
    {
        return Err(invalid(format!(
            "`{e}` is not a way in: use plunge, helix or ramp."
        )));
    }
    if let Some(a) = f.entry_angle
        && !(a.is_finite() && a > 0.0 && a <= 45.0)
    {
        return Err(invalid(
            "entry_angle must be more than 0 and at most 45 degrees.",
        ));
    }
    if let Some(a) = f.engagement
        && !(a.is_finite() && a > 0.0 && a < 180.0)
    {
        return Err(invalid(
            "engagement must be more than 0 and less than 180 degrees (180 is a full-width slot).",
        ));
    }
    if let Some(t) = f.top
        && !t.is_finite()
    {
        return Err(invalid("top must be a number."));
    }
    if let Some(s) = &f.side
        && s != "inside"
        && s != "outside"
    {
        return Err(invalid(format!(
            "`{s}` is not a side: use outside or inside."
        )));
    }
    if let Some(d) = &f.direction
        && d != "climb"
        && d != "conventional"
    {
        return Err(invalid(format!(
            "`{d}` is not a direction: use climb or conventional."
        )));
    }
    if let Some(c) = &f.cycle
        && c != "drill"
        && c != "peck"
    {
        return Err(invalid(format!(
            "`{c}` is not a drilling cycle: use drill or peck."
        )));
    }
    macro_rules! set {
        ($($f:ident),*) => { $( if let Some(v) = f.$f.clone() { op.$f = v; } )* };
    }
    set!(
        name,
        tool,
        stepdown,
        stepover,
        leave,
        finish,
        side,
        direction,
        lead_in,
        tabs,
        tab_width,
        tab_height,
        cycle,
        peck,
        resolution,
        suppressed,
        down_to_face,
        entry,
        entry_angle,
        helix_diameter,
        scallop,
        slot_width,
        engagement,
        turn_radius
    );
    if f.depth.is_some() {
        op.depth = f.depth;
    }
    if f.top.is_some() {
        op.top = f.top;
    }
    if let Some(id) = sketch {
        op.sketch = Some(id);
    }
    Ok(())
}

// ------------------------------------------------------------------ what is said

fn frame_json(f: &Frame) -> Value {
    json!({"origin": f.o, "x": f.x, "y": f.y, "z": f.z})
}

fn stock_json(s: Option<Stock>) -> Value {
    s.map_or(Value::Null, |s| {
        json!({"min": s.min, "max": s.max,
               "size": [s.max[0] - s.min[0], s.max[1] - s.min[1], s.max[2] - s.min[2]]})
    })
}

fn tool_json(t: &Tool, m: &Machining) -> Value {
    let sp = t.speeds(&m.setup.material, m.setup.max_rpm);
    let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
    v["label"] = json!(t.label());
    v["speeds"] = json!({"rpm": round(sp.rpm, 1), "feed": round(sp.feed, 1), "plunge_feed": round(sp.plunge, 1),
                         "material": m.setup.material});
    v
}

fn steps_of(blocks: &[Block], start: P3, rapid: f64) -> Vec<Step> {
    expand(blocks, start, rapid)
}

/// The planned operations: facts, time, warnings, and the error of any that cannot be made.
fn ops_json(p: &Part, planned: &Planned) -> (Vec<Value>, Totals) {
    let rapid = p.m.setup.rapid_rate;
    let mut all = Totals::default();
    let mut at = planned.start;
    let mut out = Vec::new();
    for op in &p.m.operations {
        let mut v = serde_json::to_value(op).unwrap_or(Value::Null);
        if op.suppressed {
            v["status"] = json!("left out");
            out.push(v);
            continue;
        }
        match planned.ops.iter().find(|r| match r {
            Ok(x) => x.id == op.id,
            Err((id, _, _)) => *id == op.id,
        }) {
            Some(Ok(x)) => {
                let steps = steps_of(&x.blocks, at, rapid);
                if let Some(last) = steps.last() {
                    at = last.mv.to;
                }
                let t = Totals::of(&steps, rapid);
                all.cut_length += t.cut_length;
                all.rapid_length += t.rapid_length;
                all.cut_time += t.cut_time;
                all.rapid_time += t.rapid_time;
                v["status"] = json!("ok");
                v["facts"] = Value::Object(x.facts.clone());
                v["totals"] = t.json();
                v["warnings"] = json!(x.warnings);
            }
            Some(Err((_, _, m))) => {
                v["status"] = json!("error");
                v["error"] = json!(m);
            }
            None => {}
        }
        out.push(v);
    }
    (out, all)
}

fn summary(p: &Part) -> Value {
    let map = needs_map(&p.m.operations)
        .then(|| part_map(p, default_cell(p)))
        .flatten();
    let planned = plan_part(p, &p.m.operations, map.as_ref());
    let (ops, totals) = ops_json(p, &planned);
    let tools: Vec<Value> = p.m.tools.iter().map(|t| tool_json(t, &p.m)).collect();
    json!({"doc": p.id, "setup": p.m.setup, "frame": frame_json(&p.frame), "stock": stock_json(p.stock),
           "part_top": p.part_top, "tools": tools, "operations": ops, "totals": totals.json(),
           "post": p.m.post})
}

fn store(s: &mut Session, id: &str, m: &Machining) -> Result<(), CommandError> {
    m.write(s.document_mut(Some(id))?);
    Ok(())
}

// ------------------------------------------------------------------ setup

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetupInput {
    doc: Option<String>,
    /// Work offset 54 to 59 (G54 ... G59).
    wcs: Option<u32>,
    /// Where zero is: stock, stock_centre, plane:<name>, sketch:<id or name>, ucs:<name>.
    origin: Option<String>,
    /// Stock beyond the part at the sides, above and below (mm).
    stock_side: Option<f64>,
    stock_top: Option<f64>,
    stock_bottom: Option<f64>,
    /// Rapids between operations this far above the stock (mm).
    clearance: Option<f64>,
    /// Between passes this far above the top of the cut (mm).
    retract: Option<f64>,
    /// Rapid speed for the time estimate (mm/min).
    rapid_rate: Option<f64>,
    /// aluminium, steel, plastic or wood (picks the tools' cutting data).
    material: Option<String>,
    max_rpm: Option<f64>,
}

fn setup(s: &mut Session, i: SetupInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let mut m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    if let Some(w) = i.wcs {
        if !(54..=59).contains(&w) {
            return Err(invalid(format!("G{w} is not a work offset: use 54 to 59.")));
        }
        m.setup.wcs = w;
    }
    for (what, v) in [
        ("stock_side", i.stock_side),
        ("stock_top", i.stock_top),
        ("stock_bottom", i.stock_bottom),
        ("clearance", i.clearance),
        ("retract", i.retract),
    ] {
        nonneg(what, v)?;
    }
    for (what, v) in [("rapid_rate", i.rapid_rate), ("max_rpm", i.max_rpm)] {
        if let Some(x) = v
            && !(x.is_finite() && x > 0.0)
        {
            return Err(invalid(format!("{what} must be more than 0.")));
        }
    }
    if let Some(o) = i.origin {
        m.setup.origin = o;
    }
    macro_rules! set {
        ($($f:ident),*) => { $( if let Some(v) = i.$f { m.setup.$f = v; } )* };
    }
    set!(
        stock_side,
        stock_top,
        stock_bottom,
        clearance,
        retract,
        rapid_rate,
        max_rpm
    );
    if let Some(mat) = i.material {
        m.setup.material = mat.to_lowercase();
    }
    // the origin must resolve before it is kept
    let (_, built) = rebuilt(s, Some(&id))?;
    let tris = triangles(s, &id, &built);
    resolve_frame(&m, &built, &tris)?;
    store(s, &id, &m)?;
    let p = read_part(s, Some(&id))?;
    Ok(Output::new(summary(&p)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn machining(s: &mut Session, i: DocInput) -> CommandResult {
    let p = read_part(s, i.doc.as_deref())?;
    Ok(Output::new(summary(&p)))
}

// ------------------------------------------------------------------ tools

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LibraryInput {
    /// Not needed (the library is the person's, not a part's); taken so a window can send it.
    #[allow(dead_code)]
    doc: Option<String>,
    /// The library file (default: tools.json in the settings folder).
    library: Option<String>,
}

fn library_file(path: Option<&str>) -> PathBuf {
    path.map_or_else(tools::library_path, PathBuf::from)
}

fn tool_library(_: &mut Session, i: LibraryInput) -> CommandResult {
    let path = library_file(i.library.as_deref());
    let list = tools::library(&path).map_err(|e| CommandError::new("file_error", e))?;
    let m = Machining::default();
    Ok(Output::new(json!({"library": path.display().to_string(),
        "tools": list.iter().map(|t| tool_json(t, &m)).collect::<Vec<_>>()})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddToolInput {
    doc: Option<String>,
    /// A tool of the library by name, copied into the part.
    from_library: Option<String>,
    /// Or the tool itself: number, name, kind (flat, ball, drill, chamfer), diameter, flutes,
    /// flute_length, stickout, holder_diameter, tip_angle, cutting [{material, surface_speed,
    /// chip_load}], rpm, feed, plunge_feed.
    tool: Option<Value>,
    /// The pocket it goes in (T1 ...); a tool there already is replaced.
    number: Option<u32>,
    library: Option<String>,
}

fn add_tool(s: &mut Session, i: AddToolInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let mut m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    let mut t = match (&i.from_library, &i.tool) {
        (Some(name), None) => {
            let path = library_file(i.library.as_deref());
            let list = tools::library(&path).map_err(|e| CommandError::new("file_error", e))?;
            list.into_iter().find(|t| &t.name == name).ok_or_else(|| {
                CommandError::new(
                    "unknown_tool",
                    format!("There is no tool `{name}` in the library."),
                )
                .with_hint("cam.tool_library lists them.")
            })?
        }
        (None, Some(v)) => {
            let mut base = serde_json::to_value(Tool::default()).unwrap_or(json!({}));
            if let (Some(b), Some(o)) = (base.as_object_mut(), v.as_object()) {
                if !o.contains_key("cutting")
                    && let Some(k) = o.get("kind").and_then(Value::as_str)
                {
                    b.insert(
                        "cutting".into(),
                        serde_json::to_value(tools::default_cutting(k)).unwrap_or(json!([])),
                    );
                }
                for (k, x) in o {
                    b.insert(k.clone(), x.clone());
                }
            }
            serde_json::from_value::<Tool>(base)
                .map_err(|e| invalid(format!("The tool cannot be read: {e}")))?
        }
        _ => {
            return Err(invalid(
                "Give `from_library` (a name) or `tool` (its fields), one of them.",
            ));
        }
    };
    if let Some(n) = i.number {
        t.number = n;
    }
    if t.number == 0 {
        return Err(invalid("Tool numbers start at 1."));
    }
    if let Some(p) = t.problem() {
        return Err(invalid(format!("This tool cannot be used: {p}.")));
    }
    match m.tools.iter_mut().find(|x| x.number == t.number) {
        Some(slot) => *slot = t.clone(),
        None => m.tools.push(t.clone()),
    }
    m.tools.sort_by_key(|t| t.number);
    store(s, &id, &m)?;
    Ok(Output::new(json!({"doc": id, "tool": tool_json(&t, &m),
        "tools": m.tools.iter().map(|t| tool_json(t, &m)).collect::<Vec<_>>()})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveToolInput {
    doc: Option<String>,
    number: u32,
}

fn remove_tool(s: &mut Session, i: RemoveToolInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let mut m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    if let Some(o) = m.operations.iter().find(|o| o.tool == i.number) {
        return Err(cannot(format!(
            "T{} is used by {}: give that operation another tool first",
            i.number, o.name
        )));
    }
    let before = m.tools.len();
    m.tools.retain(|t| t.number != i.number);
    if m.tools.len() == before {
        return Err(CommandError::new(
            "unknown_tool",
            format!("There is no T{} in the part.", i.number),
        ));
    }
    store(s, &id, &m)?;
    Ok(Output::new(json!({"doc": id, "removed": i.number})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveToolInput {
    doc: Option<String>,
    /// The tool of the part (its number) to keep in the library.
    number: u32,
    library: Option<String>,
}

fn save_tool(s: &mut Session, i: SaveToolInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    let t = m.tool(i.number).ok_or_else(|| {
        CommandError::new(
            "unknown_tool",
            format!("There is no T{} in the part.", i.number),
        )
    })?;
    if t.name.trim().is_empty() {
        return Err(invalid(
            "Give the tool a name first: the library finds tools by name.",
        ));
    }
    let path = library_file(i.library.as_deref());
    let n = tools::save_to_library(&path, t).map_err(|e| CommandError::new("file_error", e))?;
    Ok(Output::new(
        json!({"library": path.display().to_string(), "saved": t.name, "own_tools": n}),
    ))
}

// ------------------------------------------------------------------ operations

#[derive(Deserialize, JsonSchema)]
struct AddOpInput {
    doc: Option<String>,
    #[serde(flatten)]
    fields: OpFields,
}

/// Plan one operation on its own, to say at once what is wrong.
fn check_op(p: &Part, op: &Operation) -> Result<Value, CommandError> {
    let map = (op.kind == "parallel")
        .then(|| part_map(p, op.resolution.max(0.05)))
        .flatten();
    let planned = plan_part(p, std::slice::from_ref(op), map.as_ref());
    match planned.ops.first() {
        Some(Ok(x)) => {
            let t = Totals::of(
                &steps_of(&x.blocks, planned.start, p.m.setup.rapid_rate),
                p.m.setup.rapid_rate,
            );
            Ok(json!({"facts": x.facts, "totals": t.json(), "warnings": x.warnings}))
        }
        Some(Err((_, _, m))) => Err(cannot(format!("{} cannot be made: {m}", op.name))),
        None => Ok(json!({})),
    }
}

fn add_operation(s: &mut Session, i: AddOpInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let sketch = i
        .fields
        .sketch
        .as_ref()
        .map(|r| sketch_id(s, &id, r))
        .transpose()?;
    let mut p = read_part(s, Some(&id))?;
    let mut op = Operation {
        kind: i.fields.kind.clone().ok_or_else(|| {
            invalid("Give `kind`: face, pocket, contour, drill, trace, parallel, waterline, trochoidal or adaptive.")
        })?,
        ..Operation::default()
    };
    apply(&mut op, &i.fields, sketch)?;
    if op.kind == "adaptive" && i.fields.entry.is_none() {
        // a pocket cleared by constant engagement opens with a helix, not by plunging into it
        op.entry = "helix".into();
    }
    set_geometry(&p, &mut op, &i.fields)?;
    if i.fields.tool.is_none() {
        op.tool = p.m.tools.first().map_or(1, |t| t.number);
    }
    if op.name.is_empty() {
        op.name = p.m.unique_name(&op.kind);
    }
    if p.m.operations.iter().any(|o| o.name == op.name) {
        return Err(invalid(format!(
            "There is an operation called `{}` already.",
            op.name
        )));
    }
    op.id = p.m.new_id();
    let report = check_op(&p, &op)?;
    p.m.operations.push(op.clone());
    store(s, &id, &p.m)?;
    let mut out = Output::new(json!({"doc": id, "operation": op, "plan": report}));
    for w in report["warnings"].as_array().into_iter().flatten() {
        if let Some(w) = w.as_str() {
            out = out.with_warning(w);
        }
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
struct SetOpInput {
    doc: Option<String>,
    /// The operation: id or name.
    operation: OpRef,
    #[serde(flatten)]
    fields: OpFields,
}

fn set_operation(s: &mut Session, i: SetOpInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let sketch = i
        .fields
        .sketch
        .as_ref()
        .map(|r| sketch_id(s, &id, r))
        .transpose()?;
    let mut p = read_part(s, Some(&id))?;
    let k = find_op(&p.m, &i.operation)?;
    let mut op = p.m.operations[k].clone();
    apply(&mut op, &i.fields, sketch)?;
    set_geometry(&p, &mut op, &i.fields)?;
    if p.m
        .operations
        .iter()
        .enumerate()
        .any(|(j, o)| j != k && o.name == op.name)
    {
        return Err(invalid(format!(
            "There is an operation called `{}` already.",
            op.name
        )));
    }
    let report = if op.suppressed {
        json!({})
    } else {
        check_op(&p, &op)?
    };
    p.m.operations[k] = op.clone();
    store(s, &id, &p.m)?;
    Ok(Output::new(
        json!({"doc": id, "operation": op, "plan": report}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveOpInput {
    doc: Option<String>,
    operation: OpRef,
}

fn remove_operation(s: &mut Session, i: RemoveOpInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let mut m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    let k = find_op(&m, &i.operation)?;
    let gone = m.operations.remove(k);
    store(s, &id, &m)?;
    Ok(Output::new(json!({"doc": id, "removed": gone.name})))
}

// ------------------------------------------------------------------ toolpath, post, simulation

#[derive(Deserialize, JsonSchema)]
struct ToolpathInput {
    doc: Option<String>,
    /// Only this operation.
    operation: Option<OpRef>,
    /// An operation not kept yet (the fields of cam.add_operation), planned to look at it.
    preview: Option<OpFields>,
    /// `paths` (default): the moves as lines in the part's coordinates for drawing; `moves`: also
    /// every move in the work coordinates.
    detail: Option<String>,
}

/// Runs of moves of one kind, as points in the part's coordinates.
fn paths_json(steps: &[Step], frame: &Frame) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut kind = None;
    let mut pts: Vec<[f64; 3]> = Vec::new();
    for s in steps {
        let k = if s.mv.motion == Motion::Rapid {
            "rapid"
        } else {
            "feed"
        };
        if kind != Some(k) {
            if pts.len() >= 2 {
                out.push(json!({"kind": kind, "points": pts}));
            }
            pts = vec![frame.to_world(s.from)];
            kind = Some(k);
        }
        for p in s.points().into_iter().skip(1) {
            pts.push(frame.to_world(p).map(|x| round(x, 5)));
        }
    }
    if pts.len() >= 2 {
        out.push(json!({"kind": kind, "points": pts}));
    }
    out
}

fn moves_json(steps: &[Step]) -> Vec<Value> {
    steps
        .iter()
        .map(|s| {
            let mut v = json!({"motion": if s.mv.motion == Motion::Rapid {"rapid"} else {"feed"},
                               "from": s.from, "to": s.mv.to, "feed": s.mv.feed});
            if let Some((c, ccw)) = s.mv.arc {
                v["centre"] = json!(c);
                v["ccw"] = json!(ccw);
            }
            v
        })
        .collect()
}

fn toolpath(s: &mut Session, i: ToolpathInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let sketch = i
        .preview
        .as_ref()
        .and_then(|f| f.sketch.as_ref())
        .map(|r| sketch_id(s, &id, r))
        .transpose()?;
    let p = read_part(s, Some(&id))?;
    let ops: Vec<Operation> = match (&i.preview, &i.operation) {
        (Some(f), _) => {
            let mut op = Operation {
                kind: f.kind.clone().unwrap_or_else(|| "pocket".into()),
                id: -1,
                name: "Preview".into(),
                ..Operation::default()
            };
            if f.tool.is_none() {
                op.tool = p.m.tools.first().map_or(1, |t| t.number);
            }
            apply(&mut op, f, sketch)?;
            set_geometry(&p, &mut op, f)?;
            op.suppressed = false;
            vec![op]
        }
        (None, Some(r)) => vec![p.m.operations[find_op(&p.m, r)?].clone()],
        (None, None) => p.m.operations.clone(),
    };
    let map = needs_map(&ops)
        .then(|| part_map(&p, default_cell(&p)))
        .flatten();
    let planned = plan_part(&p, &ops, map.as_ref());
    let rapid = p.m.setup.rapid_rate;
    let steps = steps_of(&planned.blocks, planned.start, rapid);
    let totals = Totals::of(&steps, rapid);
    let errors: Vec<Value> = planned
        .ops
        .iter()
        .filter_map(|r| r.as_ref().err())
        .map(|(id, name, m)| json!({"operation": id, "name": name, "error": m}))
        .collect();
    let mut out = json!({"doc": id, "totals": totals.json(), "paths": paths_json(&steps, &p.frame),
        "operations": planned.ops.iter().filter_map(|r| r.as_ref().ok()).map(|x|
            json!({"id": x.id, "name": x.name, "kind": x.kind, "tool": x.tool, "facts": x.facts, "warnings": x.warnings}))
            .collect::<Vec<_>>(),
        "errors": errors, "frame": frame_json(&p.frame), "stock": stock_json(p.stock),
        "preview": i.preview.is_some()});
    if i.detail.as_deref() == Some("moves") {
        out["moves"] = json!(moves_json(&steps));
    }
    let mut o = Output::new(out);
    if let Some(e) = errors.first() {
        o = o.with_warning(format!(
            "{} cannot be made: {}",
            e["name"].as_str().unwrap_or("An operation"),
            e["error"].as_str().unwrap_or("")
        ));
    }
    Ok(o)
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
struct PostFields {
    /// generic, grbl, mach3, linuxcnc or marlin.
    dialect: Option<String>,
    /// mm (G21) or inch (G20).
    units: Option<String>,
    /// N10, N20 ... in front of every line.
    line_numbers: Option<bool>,
    /// Comments with the operation names and tools.
    comments: Option<bool>,
    /// Arcs as G2/G3 (I, J); false writes them as short lines.
    arcs: Option<bool>,
    program_number: Option<u32>,
}

fn post_settings(base: &PostSettings, f: &PostFields) -> Result<PostSettings, CommandError> {
    let mut s = base.clone();
    if let Some(d) = &f.dialect {
        let d = d.to_lowercase();
        if !DIALECTS.contains(&d.as_str()) {
            return Err(invalid(format!(
                "`{d}` is not a dialect: use generic, grbl, mach3, linuxcnc or marlin."
            )));
        }
        s.dialect = d;
    }
    if let Some(u) = &f.units {
        if u != "mm" && u != "inch" {
            return Err(invalid(format!("`{u}` is not a unit: use mm or inch.")));
        }
        s.units = u.clone();
    }
    if let Some(x) = f.line_numbers {
        s.line_numbers = x;
    }
    if let Some(x) = f.comments {
        s.comments = x;
    }
    if let Some(x) = f.arcs {
        s.arcs = x;
    }
    if let Some(x) = f.program_number {
        s.program_number = x;
    }
    Ok(s)
}

/// The whole program as text, or why it cannot be written.
fn gcode(p: &Part, settings: &PostSettings) -> Result<(String, Totals, usize), CommandError> {
    if p.m.operations.iter().all(|o| o.suppressed) {
        return Err(cannot(
            "there is nothing to machine: add an operation with cam.add_operation first",
        ));
    }
    let map = needs_map(&p.m.operations)
        .then(|| part_map(p, default_cell(p)))
        .flatten();
    let planned = plan_part(p, &p.m.operations, map.as_ref());
    if let Some((_, name, m)) = planned.ops.iter().find_map(|r| r.as_ref().err()) {
        return Err(cannot(format!(
            "{name} cannot be made ({m}), so no program is written: fix it or leave it out"
        )));
    }
    let steps = steps_of(&planned.blocks, planned.start, p.m.setup.rapid_rate);
    let totals = Totals::of(&steps, p.m.setup.rapid_rate);
    let stock = p
        .stock
        .map(|s| {
            format!(
                "Stock {} x {} x {} mm",
                super::plan::nice(s.max[0] - s.min[0]),
                super::plan::nice(s.max[1] - s.min[1]),
                super::plan::nice(s.max[2] - s.min[2])
            )
        })
        .unwrap_or_default();
    let mut lines = vec![format!(
        "Work offset G{}, zero at {}",
        p.m.setup.wcs, p.m.setup.origin
    )];
    if !stock.is_empty() {
        lines.push(stock);
    }
    for t in &p.m.tools {
        if p.m
            .operations
            .iter()
            .any(|o| o.tool == t.number && !o.suppressed)
        {
            lines.push(format!("T{}: {}", t.number, t.label()));
        }
    }
    lines.push(format!("Estimated time {:.1} min", totals.time()));
    let clearance = p.stock.map_or(0.0, |s| s.max[2]) + p.m.setup.clearance;
    let title = s_title(p);
    let text = post(
        &planned.blocks,
        settings,
        &Header {
            title,
            wcs: p.m.setup.wcs,
            clearance,
            rapid: p.m.setup.rapid_rate,
            lines,
        },
    )
    .map_err(invalid)?;
    Ok((text, totals, steps.len()))
}

fn s_title(p: &Part) -> String {
    format!("Part {}", p.id)
}

#[derive(Deserialize, JsonSchema)]
struct PostInput {
    doc: Option<String>,
    #[serde(flatten)]
    fields: PostFields,
}

fn post_cmd(s: &mut Session, i: PostInput) -> CommandResult {
    let p = read_part(s, i.doc.as_deref())?;
    let settings = post_settings(&p.m.post, &i.fields)?;
    let (text, totals, moves) = gcode(&p, &settings)?;
    Ok(Output::new(
        json!({"doc": p.id, "dialect": settings.dialect, "units": settings.units,
        "lines": text.lines().count(), "moves": moves, "totals": totals.json(), "text": text}),
    ))
}

fn set_post(s: &mut Session, i: PostInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let mut m = Machining::read(&s.entry(Some(&id))?.1.doc)?;
    m.post = post_settings(&m.post, &i.fields)?;
    store(s, &id, &m)?;
    Ok(Output::new(json!({"doc": id, "post": m.post})))
}

#[derive(Deserialize, JsonSchema)]
struct ExportInput {
    doc: Option<String>,
    /// The file, inside the project folder (.nc is added when it has no extension).
    path: String,
    #[serde(default)]
    overwrite: bool,
    #[serde(flatten)]
    fields: PostFields,
}

fn export_gcode(s: &mut Session, i: ExportInput) -> CommandResult {
    let mut target = s.resolve_path(&i.path, true)?;
    if target.extension().is_none() {
        target.set_extension("nc");
    }
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let p = read_part(s, i.doc.as_deref())?;
    let settings = post_settings(&p.m.post, &i.fields)?;
    let (text, totals, _) = gcode(&p, &settings)?;
    std::fs::write(&target, &text).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    Ok(Output::new(
        json!({"path": target.display().to_string(), "lines": text.lines().count(),
        "dialect": settings.dialect, "totals": totals.json()}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SimInput {
    doc: Option<String>,
    /// Size of a cell of the height map, mm (default: the stock's longer side / 400).
    cell: Option<f64>,
    /// How far below the part counts as a gouge, mm (default 0.01).
    tolerance: Option<f64>,
    /// Add a small picture of the result: heights as shades, gouges marked.
    image: Option<bool>,
}

fn simulate_cmd(s: &mut Session, i: SimInput) -> CommandResult {
    let p = read_part(s, i.doc.as_deref())?;
    let st = p
        .stock
        .ok_or_else(|| cannot("the part has no solid, so there is no stock to cut"))?;
    let cell = i.cell.unwrap_or_else(|| default_cell(&p));
    if !(cell.is_finite() && cell >= 0.01) {
        return Err(invalid("cell must be 0.01 mm or more."));
    }
    let cells = ((st.max[0] - st.min[0]) / cell) * ((st.max[1] - st.min[1]) / cell);
    if cells > 4.0e6 {
        return Err(invalid(format!(
            "a {cell} mm cell makes {cells:.0} cells: use a bigger cell (at most 4 million)"
        )));
    }
    let part = part_map(&p, cell).ok_or_else(|| cannot("the part has no solid to compare with"))?;
    let map = needs_map(&p.m.operations).then_some(&part);
    let planned = plan_part(&p, &p.m.operations, map);
    if let Some((_, name, m)) = planned.ops.iter().find_map(|r| r.as_ref().err()) {
        return Err(cannot(format!("{name} cannot be made: {m}")));
    }
    let rapid = p.m.setup.rapid_rate;
    // which tool makes each move: the tool changes in the blocks say
    let mut steps: Vec<(Step, &Tool)> = Vec::new();
    let mut at = planned.start;
    let mut tool: Option<&Tool> = None;
    for b in &planned.blocks {
        if let Block::Tool { number, .. } = b {
            tool = p.m.tool(*number);
            continue;
        }
        let ss = expand(std::slice::from_ref(b), at, rapid);
        if let Some(l) = ss.last() {
            at = l.mv.to;
        }
        if let Some(t) = tool {
            steps.extend(ss.into_iter().map(|x| (x, t)));
        }
    }
    let mut stock = HeightMap::new(st.min[0], st.min[1], st.max[0], st.max[1], cell, st.max[2]);
    let only: Vec<Step> = steps.iter().map(|x| x.0).collect();
    let totals = Totals::of(&only, rapid);
    let rep = simulate(&mut stock, Some(&part), &steps, i.tolerance.unwrap_or(0.01));
    // Every cut below the part's top is a gouge when the model is a plain block there: the part
    // model then does not contain the cuts the program makes (a pocket that is meant).
    let model_lacks_cuts = rep.gouges > 0
        && rep.cut_below_top > 0.0
        && rep.gouge_volume >= 0.99 * rep.cut_below_top
        && rep.gouge_volume <= 1.01 * rep.cut_below_top;
    let mut out = json!({"doc": p.id, "cell": cell, "grid": [stock.nx, stock.ny],
        "removed_volume": round(rep.removed_volume, 3),
        "gouge_volume": round(rep.gouge_volume, 3), "cut_below_top": round(rep.cut_below_top, 3),
        "model_lacks_cuts": model_lacks_cuts,
        "gouges": rep.gouges, "worst_gouge": round(rep.worst_gouge, 4), "first_gouge": rep.first_gouge,
        "holder_collisions": rep.holder_hits, "rapid_collisions": rep.rapid_hits,
        "lowest": round(rep.min_height, 4), "totals": totals.json(),
        "stock_volume": round((st.max[0]-st.min[0])*(st.max[1]-st.min[1])*(st.max[2]-st.min[2]), 3),
        "ok": rep.gouges == 0 && rep.holder_hits == 0 && rep.rapid_hits == 0});
    if i.image.unwrap_or(false) {
        out["image"] = image_json(&stock, &part, i.tolerance.unwrap_or(0.01), st);
    }
    let mut o = Output::new(out);
    if model_lacks_cuts {
        o = o.with_warning(
            "The part model does not contain these cuts; compare with a part that has them",
        );
    } else if rep.gouges > 0 {
        o = o.with_warning(format!(
            "The tool cuts into the part in {} cells, {:.3} mm at worst: check the depths and the sketch",
            rep.gouges, rep.worst_gouge
        ));
    }
    if let Some(m) = rep.first_problem {
        o = o.with_warning(m);
    }
    Ok(o)
}

/// The cut stock as a small picture: one shade per cell (darker deeper), 255 where it gouges.
fn image_json(stock: &HeightMap, part: &HeightMap, tol: f64, st: Stock) -> Value {
    let k = stock.nx.max(stock.ny).div_ceil(160).max(1);
    let (w, h) = (stock.nx.div_ceil(k), stock.ny.div_ceil(k));
    let span = (st.max[2] - st.min[2]).max(1e-6);
    let mut shades = Vec::with_capacity(w * h);
    let mut marks = Vec::new();
    for j in (0..h).rev() {
        for i in 0..w {
            let (si, sj) = ((i * k).min(stock.nx - 1), (j * k).min(stock.ny - 1));
            let z = stock.at(si, sj);
            let q = part.at(si, sj);
            let shade = (((z - st.min[2]) / span).clamp(0.0, 1.0) * 220.0) as u32 + 20;
            shades.push(shade.min(240));
            if q.is_finite() && z < q - tol {
                marks.push(json!([i, h - 1 - j]));
            }
        }
    }
    json!({"width": w, "height": h, "shades": shades, "gouges": marks})
}

// ------------------------------------------------------------------ registry

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "cam.setup", CommandKind::Write,
        "Set how a part is machined: the work offset (`wcs` 54 to 59 for G54 ... G59), where zero is (`origin`: `stock` the top front left corner of the stock, `stock_centre`, `plane:XY`, `sketch:<id>` or `ucs:<name>`), the stock round the part (`stock_side`, `stock_top`, `stock_bottom`, mm), the safe heights (`clearance` above the stock between operations, `retract` above the cut between passes), the rapid speed for the time estimate and the material (aluminium, steel, plastic, wood), which picks every tool's speed and feed. Kept in the part; undo takes it back. Example: {\"wcs\": 54, \"origin\": \"stock\", \"stock_side\": 2, \"clearance\": 10, \"material\": \"aluminium\"}.",
        setup);
    r.add(MODULE, "cam.machining", CommandKind::Read,
        "Report the machining of a part: the setup, the work coordinates (zero and axes in the part's coordinates), the stock, the tools with the speed and feeds they run at (n = 1000 vc / (pi D), F = n z fz), every operation with what its plan found (passes, levels, holes, length) and its time, and the error of any operation that cannot be made. Changes nothing. Example: {}.",
        machining);
    r.add(MODULE, "cam.tool_library", CommandKind::Read,
        "List the tool library: the starter tools (flat and ball end mills, a drill, a chamfer mill) and the person's own (tools.json in the settings folder, or `library`). Each with its kind, diameter, flutes, lengths, holder and cutting data per material. Example: {}.",
        tool_library);
    r.add(MODULE, "cam.add_tool", CommandKind::Write,
        "Put a tool in the part's tool table: one of the library by name (`from_library`) or one described (`tool`: kind flat, ball, drill or chamfer, diameter, flutes, flute_length, stickout, holder_diameter, tip_angle, cutting data or rpm/feed by hand). `number` is its pocket (T1 ...); a tool there already is replaced. Example: {\"from_library\": \"6 mm flat end mill\", \"number\": 1}.",
        add_tool);
    r.add(MODULE, "cam.remove_tool", CommandKind::Write,
        "Take a tool out of the part's tool table. A tool an operation uses is refused. Example: {\"number\": 2}.",
        remove_tool);
    r.mark_destructive("cam.remove_tool");
    r.add(MODULE, "cam.save_tool", CommandKind::Session,
        "Keep a tool of the part in the person's own tool library (tools.json in the settings folder, or `library`), replacing one of the same name, so other parts can use it. Example: {\"number\": 1}.",
        save_tool);
    r.mark_writes_files("cam.save_tool");
    r.add(MODULE, "cam.add_operation", CommandKind::Write,
        "Add a milling operation to the part, made in order after the others. `kind`: `face` (the top of the stock flat, in rows), `pocket` (the inside of the closed loops of a `sketch` cleared, loops inside loops left standing as islands, in offset passes `stepover` apart, innermost first, with `leave` and a `finish` pass), `contour` (round each loop `outside` or `inside`, with `tabs`, `lead_in` arcs, `leave`), `drill` (a hole at every circle centre and point of the sketch, `drill` G81 or `peck` G83), `adaptive` (the same area cleared along a spiral that keeps the tool's sideways cut at or below `stepover`, never a full-width slot, with `turn_radius` for the smoothness of the turns; default stepover 15 percent of the tool), `trace` (the tool centre along the sketch's curves) or `parallel` (3D finishing rows over the part's top surface with a ball or flat end mill). The tool radius is taken off by offsetting the curves exactly (arcs stay arcs). Depth in levels of `stepdown`. Climb milling unless `direction` is conventional. An operation that cannot be made is refused with the reason. Example: {\"kind\": \"pocket\", \"sketch\": \"Sketch1\", \"tool\": 1, \"depth\": 5, \"stepdown\": 2, \"stepover\": 2.4}.",
        add_operation);
    r.add(MODULE, "cam.set_operation", CommandKind::Write,
        "Change an operation (by id or name): any field of cam.add_operation, or `suppressed` to leave it out of the program. Example: {\"operation\": \"Pocket 1\", \"stepover\": 1.5}.",
        set_operation);
    r.add(
        MODULE,
        "cam.remove_operation",
        CommandKind::Write,
        "Take an operation out of the part. Example: {\"operation\": \"Pocket 1\"}.",
        remove_operation,
    );
    r.mark_destructive("cam.remove_operation");
    r.add(MODULE, "cam.toolpath", CommandKind::Read,
        "Plan the toolpath: every operation (or one, or a `preview` of one not kept yet) as runs of `rapid` and `feed` moves in the part's coordinates to draw, with the lengths and the time (cut length / feed + rapid length / rapid speed) and what each plan found. `detail: moves` adds every move in the work coordinates (arcs with their centre). Changes nothing. Example: {\"operation\": \"Pocket 1\"}.",
        toolpath);
    r.add(MODULE, "cam.post", CommandKind::Read,
        "Write the program as G-code text without saving it: `dialect` generic (RS-274), grbl, mach3, linuxcnc or marlin, `units` mm (G21) or inch (G20), `line_numbers`, `comments`, `arcs` (G2/G3 with I and J from the arc's start; false writes short lines). The part's post settings are the default. Changes nothing. Example: {\"dialect\": \"grbl\", \"units\": \"mm\"}.",
        post_cmd);
    r.add(MODULE, "cam.set_post", CommandKind::Write,
        "Keep the post settings in the part (dialect, units, line numbers, comments, arcs, program number), so cam.post and cam.export_gcode use them. Example: {\"dialect\": \"linuxcnc\", \"line_numbers\": true}.",
        set_post);
    r.add(MODULE, "cam.export_gcode", CommandKind::Session,
        "Write the program as a G-code file inside the project folder (`.nc` is added when the name has none), with the post settings of the part or those given. A part with an operation that cannot be made is refused. The file says it has not been tried on a machine. Example: {\"path\": \"bracket.nc\", \"dialect\": \"grbl\"}.",
        export_gcode);
    r.mark_writes_files("cam.export_gcode");
    r.add(MODULE, "cam.simulate", CommandKind::Read,
        "Simulate the program on the stock with a height map (a column of material per cell, lowered wherever the tool's shape passes): the volume removed, gouges (cells cut below the part by more than `tolerance`), holder collisions (stock above the stickout within the holder's diameter), rapid moves through material, the time, and with `image` a small picture of the result. Sees what is visible from above only. Changes nothing. Example: {\"cell\": 0.25}.",
        simulate_cmd);
}

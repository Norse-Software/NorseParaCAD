//! Which components share space (`assembly.interference`), and which of that is a thread in its
//! hole. A noted thread is a plain cylinder of the major diameter on the screw and a plain hole of
//! the tapping drill in the part it goes into, so a screw where it belongs always shares the ring
//! between the two diameters with its hole. That ring is listed apart, with the thread named. What
//! lies outside it (a screw that bottoms, a head sunk in the plate, a shank too thick for its hole)
//! is a collision and stays one.
//!
//! A thread is taken for one only when a file says it is there: on both parts (and then the two
//! must be the same thread), or on one of them with the other of the size that thread has (a hole
//! of the tapping drill, a shank of the major diameter). Two plain cylinders of such sizes are a
//! collision, with a note of what they look like.

use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{BoolOp, Shape, SurfaceGeometry};
use sf_standards::Thread;

use crate::bolt_hole::{Axis, cross, dot};
use crate::commands::{Built, built, placed_parts};
use crate::model::Occurrence;
use crate::part_threads::{CutThread, PartThreads};
use crate::pattern::flipped;
use crate::placement::V3;
use crate::rebuild::component_path;

/// Axes nearer than this (mm) and turned less than this (radians) are one axis.
const SAME_AXIS: f64 = 0.02;
const SAME_TURN: f64 = 1e-3;
/// How far past the length a file gives a thread its run-out and the chamfers at its ends may
/// reach, in pitches.
const RUN_OUT: f64 = 1.5;
/// How far from the sizes of the table a hole or a shank may be and still be that thread's, in
/// pitches (a hole is drilled a little wide, a bolt rolled a little thin).
const SLACK: f64 = 0.1;
const THIN: f64 = 0.3;
/// How much a pipe thread that tapers changes in diameter for each mm along it, half of it.
const TAPER: f64 = 1.0 / 32.0;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InterferenceInput {
    doc: Option<String>,
    /// Overlaps smaller than this many cubic millimetres are ignored. 0.001 when left out.
    tolerance_mm3: Option<f64>,
}

fn sub(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// A threaded or a round piece of a component, where it stands: along its axis from `lo` to `hi`.
#[derive(Debug, Clone)]
struct Piece {
    axis: Axis,
    lo: f64,
    hi: f64,
    radius: f64,
    hollow: bool,
    /// The thread the file says is there: its row in the tables, hand and starts.
    thread: Option<(Thread, bool, u32)>,
}

impl Piece {
    /// Where `other` runs along this piece's axis, when the two are on one axis.
    fn shared(&self, other: &Piece) -> Option<(f64, f64)> {
        let d = other.axis.dir;
        if self.axis.off(other.axis.origin) > SAME_AXIS || norm(cross(self.axis.dir, d)) > SAME_TURN
        {
            return None;
        }
        let (p, q) = (
            self.axis.t(other.axis.at(other.lo)),
            self.axis.t(other.axis.at(other.hi)),
        );
        Some((p.min(q), p.max(q)))
    }

    fn callout(&self) -> String {
        self.thread.as_ref().map_or_else(String::new, |t| {
            let mut s = t.0.designation.clone();
            if t.2 > 1 {
                s.push_str(&format!(" ({} starts)", t.2));
            }
            if t.1 {
                s.push_str(" LH");
            }
            s
        })
    }
}

/// The round faces of a placed body: cylinders, and whether they are the wall of a hole.
fn rounds(shape: &Shape) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for face in shape.faces().unwrap_or_default() {
        let Ok(SurfaceGeometry::Cylinder {
            origin,
            axis,
            radius,
        }) = face.surface_geometry()
        else {
            continue;
        };
        let n = norm(axis);
        if n < 1e-12 {
            continue;
        }
        let axis = Axis {
            origin,
            dir: axis.map(|c| c / n),
        };
        let Ok([u0, u1, v0, v1]) = face.face_uv_bounds() else {
            continue;
        };
        let Ok(e) = face.face_eval(0.5 * (u0 + u1), 0.5 * (v0 + v1)) else {
            continue;
        };
        let d = sub(e.point, origin);
        let away = sub(d, axis.dir.map(|c| c * dot(d, axis.dir)));
        let points = sf_kernel::mesh::edge_lines(&face, 0.01).unwrap_or_default();
        let (lo, hi) = points
            .iter()
            .flatten()
            .map(|p| axis.t(*p))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
                (lo.min(t), hi.max(t))
            });
        if !lo.is_finite() || hi - lo < 1e-6 {
            continue;
        }
        let piece = Piece {
            axis,
            lo,
            hi,
            radius,
            hollow: dot(e.normal, away) < 0.0,
            thread: None,
        };
        // the halves of a split face, and the crests of a cut thread, are one piece
        let known = out.iter_mut().find_map(|p| {
            if p.hollow != piece.hollow || (p.radius - radius).abs() > 1e-6 {
                return None;
            }
            let (lo, hi) = p.shared(&piece)?;
            (lo <= p.hi + 8.0 && hi >= p.lo - 8.0).then_some((p, lo, hi))
        });
        match known {
            Some((p, lo, hi)) => {
                p.lo = p.lo.min(lo);
                p.hi = p.hi.max(hi);
            }
            None => out.push(piece),
        }
    }
    out
}

/// Whether a hole of this diameter is one the thread is cut in.
pub(crate) fn tapped(t: &Thread, across: f64) -> bool {
    let wide = t.tap_drill.max(t.minor_internal()) + SLACK * t.pitch;
    (t.minor_internal() - SLACK * t.pitch..=wide).contains(&across)
}

/// Whether a shank of this diameter is one the thread is on.
pub(crate) fn threaded(t: &Thread, across: f64) -> bool {
    (t.major - THIN * t.pitch..=t.major + 0.02 * t.pitch).contains(&across)
}

/// What one component brings: its threads where they stand, and its round faces.
#[derive(Default)]
struct Fitting {
    threads: Vec<Piece>,
    rounds: Vec<Piece>,
}

impl Fitting {
    fn of(threads: &PartThreads, o: &Occurrence, shape: &Shape) -> Fitting {
        let rounds = rounds(shape);
        let mut found = Vec::new();
        for t in &threads.noted {
            let Some(row) = Thread::find(&t.designation) else {
                continue;
            };
            let axis = Axis {
                origin: o.placement.apply_point(flipped(t.start, o.reflect())),
                dir: o.placement.apply_direction(flipped(t.axis, o.reflect())),
            };
            found.push(Piece {
                axis,
                lo: 0.0,
                hi: t.length,
                radius: t.face_radius,
                hollow: t.internal,
                thread: Some((row, t.left_hand, t.starts)),
            });
        }
        for t in &threads.cut {
            found.extend(cut_pieces(t, &rounds));
        }
        Fitting {
            threads: found,
            rounds,
        }
    }
}

/// Where a thread that is cut as geometry is: the round faces of its size (the crests).
fn cut_pieces(t: &CutThread, rounds: &[Piece]) -> Vec<Piece> {
    let Some(row) = Thread::find(&t.designation) else {
        return Vec::new();
    };
    rounds
        .iter()
        .filter(|p| t.internal.is_none_or(|i| i == p.hollow))
        .filter(|p| {
            if p.hollow {
                tapped(&row, 2.0 * p.radius)
            } else {
                threaded(&row, 2.0 * p.radius)
            }
        })
        .map(|p| Piece {
            thread: Some((row.clone(), t.left_hand, t.starts)),
            ..p.clone()
        })
        .collect()
}

/// A thread that goes into its hole: the ring it takes up, and how it is known.
struct Fit {
    thread: Thread,
    callout: String,
    axis: Axis,
    lo: f64,
    hi: f64,
    known: &'static str,
    /// Whether the screw is the first of the two components.
    first: bool,
}

/// The threads of one pair of components that belong together, and what is said of those that do
/// not.
fn fits(a: &Fitting, b: &Fitting) -> (Vec<Fit>, Vec<String>) {
    let mut out: Vec<Fit> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut say = |s: String| {
        if !notes.contains(&s) {
            notes.push(s);
        }
    };
    for (screw, hole, first) in [(a, b, true), (b, a, false)] {
        let mut add = |t: &Piece, lo: f64, hi: f64, known: &'static str| {
            let Some((row, _, _)) = &t.thread else {
                return;
            };
            let same = out.iter_mut().find(|f| {
                f.first == first
                    && f.thread == *row
                    && f.axis.off(t.axis.origin) < SAME_AXIS
                    && norm(cross(f.axis.dir, t.axis.dir)) < SAME_TURN
            });
            if let Some(f) = same {
                let (p, q) = (f.axis.t(t.axis.at(lo)), f.axis.t(t.axis.at(hi)));
                f.lo = f.lo.min(p.min(q));
                f.hi = f.hi.max(p.max(q));
            } else {
                out.push(Fit {
                    thread: row.clone(),
                    callout: t.callout(),
                    axis: t.axis,
                    lo,
                    hi,
                    known,
                    first,
                });
            }
        };
        let outer: Vec<&Piece> = screw.threads.iter().filter(|p| !p.hollow).collect();
        let inner: Vec<&Piece> = hole.threads.iter().filter(|p| p.hollow).collect();
        // where two pieces on one axis are both, if anywhere
        let meet = |t: &Piece, o: &Piece| {
            let (lo, hi) = t.shared(o)?;
            let (lo, hi) = (lo.max(t.lo), hi.min(t.hi));
            (hi - lo > 1e-6).then_some((lo, hi))
        };
        for s in &outer {
            let mut named = false;
            for h in &inner {
                let Some((lo, hi)) = meet(s, h) else { continue };
                named = true;
                if s.thread == h.thread {
                    add(s, lo, hi, "both parts");
                } else {
                    say(format!(
                        "The threads do not match: {} on the screw, {} in the hole.",
                        s.callout(),
                        h.callout()
                    ));
                }
            }
            if named {
                continue;
            }
            let Some((row, _, _)) = &s.thread else {
                continue;
            };
            for h in hole.rounds.iter().filter(|p| p.hollow) {
                let Some((lo, hi)) = meet(s, h) else { continue };
                let across = 2.0 * h.radius;
                if tapped(row, across) {
                    add(s, lo, hi, "the screw, in a hole of the tapping drill");
                } else if across < row.major - 1e-3 {
                    say(format!(
                        "The hole is {across:.2} mm across, which is not the hole of an {} thread ({:.2} mm).",
                        s.callout(),
                        row.tap_drill
                    ));
                }
            }
        }
        for h in &inner {
            if outer.iter().any(|s| meet(h, s).is_some()) {
                continue;
            }
            let Some((row, _, _)) = &h.thread else {
                continue;
            };
            for s in screw.rounds.iter().filter(|p| !p.hollow) {
                let Some((lo, hi)) = meet(h, s) else { continue };
                let across = 2.0 * s.radius;
                if threaded(row, across) {
                    add(h, lo, hi, "the hole, with a shank of its size in it");
                } else if s.radius > h.radius {
                    say(format!(
                        "The hole has an {} thread, and what is in it is {across:.2} mm across.",
                        h.callout()
                    ));
                }
            }
        }
        // two plain cylinders that would be a thread, had the files said so
        if screw.threads.is_empty() && hole.threads.is_empty() {
            for s in screw.rounds.iter().filter(|p| !p.hollow) {
                for h in hole.rounds.iter().filter(|p| p.hollow) {
                    if s.radius > h.radius + 1e-3
                        && meet(s, h).is_some()
                        && let Some(t) = Thread::all()
                            .into_iter()
                            .find(|t| threaded(t, 2.0 * s.radius) && tapped(t, 2.0 * h.radius))
                    {
                        say(format!(
                            "The sizes are those of an {} screw in its tapped hole, but neither part says it has a thread. Note the thread on one of them (feature.add_thread, or the hole's `standard`) to have it listed as one.",
                            t.designation
                        ));
                    }
                }
            }
        }
    }
    (out, notes)
}

fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume.max(0.0))
}

/// What two bodies share, or `None` when they share nothing. The kernel answers an empty common
/// part and a failure alike, so when it says no the bodies are asked how far apart they are and
/// tried the other way round before nothing is said to be there.
fn common(a: &Shape, b: &Shape) -> Result<Option<Shape>, String> {
    let refused = match sf_kernel::boolean(a, b, BoolOp::Intersect) {
        Ok(s) => return Ok(Some(s)),
        Err(e) => e.to_string(),
    };
    if refused.contains("removed all material") {
        return Ok(None);
    }
    match sf_kernel::boolean(b, a, BoolOp::Intersect) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.to_string().contains("removed all material") => Ok(None),
        Err(_) => Err(refused),
    }
}

impl Fit {
    /// The ring the thread takes up: its two radii, and from where to where along the axis.
    fn ring(&self) -> (f64, f64, f64, f64) {
        let t = &self.thread;
        let (from, to) = (self.lo - RUN_OUT * t.pitch, self.hi + RUN_OUT * t.pitch);
        let taper = if t.family == sf_standards::Family::Npt {
            TAPER * (to - from)
        } else {
            0.0
        };
        (
            0.5 * (t.minor_internal() - SLACK * t.pitch) - taper,
            0.5 * (t.major + 0.02 * t.pitch) + taper,
            from,
            to,
        )
    }

    fn holds(&self, p: V3) -> bool {
        let (narrow, wide, from, to) = self.ring();
        (from..=to).contains(&self.axis.t(p)) && (narrow..=wide).contains(&self.axis.off(p))
    }
}

/// How much of a shared volume lies in the ring a thread takes up.
fn in_ring(shared: &Shape, f: &Fit) -> Result<f64, String> {
    let (narrow, wide, from, to) = f.ring();
    let (length, from) = (to - from, f.axis.at(from));
    let made = || -> Result<Shape, sf_kernel::KernelError> {
        let rod = sf_kernel::cylinder(wide, length, from, f.axis.dir)?;
        let core = sf_kernel::cylinder(narrow, length, from, f.axis.dir)?;
        sf_kernel::boolean(&rod, &core, BoolOp::Cut)
    };
    let ring = made().map_err(|e| e.to_string())?;
    Ok(common(shared, &ring)?.as_ref().map_or(0.0, volume))
}

/// How far inside a body a point must be to say that two bodies are in each other (mm): more than
/// a mesh is off its surface.
const DEEP: f64 = 0.05;

/// The middles of the triangles of one body's mesh that lie well inside the other. The kernel sometimes finds
/// nothing in common between a thread cut as geometry and what it goes through; this says whether
/// that can be right.
fn inside(a: &Shape, b: &Shape) -> Vec<V3> {
    let (Ok(ma), Ok(mb), Ok(Some(bb))) = (
        sf_kernel::mesh::mesh_data(a, Some(0.01)),
        sf_kernel::mesh::mesh_data(b, Some(0.01)),
        b.bounding_box(),
    ) else {
        return Vec::new();
    };
    let walls: Vec<[V3; 3]> = mb
        .faces
        .iter()
        .flatten()
        .flat_map(|f| f.triangles())
        .collect();
    let walls = Walls::new(&walls);
    let within = |p: V3| walls.around(p);
    ma.faces
        .iter()
        .flatten()
        .flat_map(|f| f.triangles())
        .map(|t| [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0))
        .filter(|p| (0..3).all(|k| p[k] > bb.min[k] + DEEP && p[k] < bb.max[k] - DEEP))
        .filter(|p| {
            within(*p)
                && (0..6).all(|k| {
                    let mut q = *p;
                    q[k % 3] += if k < 3 { DEEP } else { -DEEP };
                    within(q)
                })
        })
        .collect()
}

/// The direction points are looked along: no usual one, so that it does not graze the faces.
const RAY: V3 = [0.371_390_676, 0.557_086_015, 0.742_781_353];
/// How many columns there are each way.
const COLUMNS: usize = 96;

/// A closed mesh sorted into columns along the ray, so that a point is held against the few
/// triangles in its own column.
struct Walls<'a> {
    low: [f64; 2],
    size: [f64; 2],
    columns: Vec<Vec<&'a [V3; 3]>>,
}

impl<'a> Walls<'a> {
    fn new(all: &'a [[V3; 3]]) -> Self {
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in all.iter().flatten().map(|p| Self::flat(*p)) {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let size = [0, 1].map(|k| ((high[k] - low[k]) / COLUMNS as f64).max(1e-9));
        let mut w = Self {
            low,
            size,
            columns: vec![Vec::new(); COLUMNS * COLUMNS],
        };
        for t in all {
            let at = t.map(|p| w.column(p));
            let span = |k: usize| {
                let v = at.map(|a| a[k]);
                v[0].min(v[1]).min(v[2])..=v[0].max(v[1]).max(v[2])
            };
            for i in span(0) {
                for j in span(1) {
                    w.columns[i * COLUMNS + j].push(t);
                }
            }
        }
        w
    }

    /// Where a point is, seen along the ray.
    fn flat(p: V3) -> [f64; 2] {
        [p[0] - RAY[0] / RAY[2] * p[2], p[1] - RAY[1] / RAY[2] * p[2]]
    }

    /// (A point beside them all is put in the outermost column, where nothing is in its way.)
    fn column(&self, p: V3) -> [usize; 2] {
        let q = Self::flat(p);
        [0, 1].map(|k| (((q[k] - self.low[k]) / self.size[k]) as usize).min(COLUMNS - 1))
    }

    /// Whether they are all round a point.
    fn around(&self, p: V3) -> bool {
        let [i, j] = self.column(p);
        self.columns[i * COLUMNS + j]
            .iter()
            .filter(|t| pierces(p, RAY, t))
            .count()
            % 2
            == 1
    }
}

/// Whether the ray from `p` along `d` goes through a triangle.
fn pierces(p: V3, d: V3, t: &[V3; 3]) -> bool {
    let (e, f) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let h = cross(d, f);
    let det = dot(e, h);
    if det.abs() < 1e-14 {
        return false;
    }
    let s = sub(p, t[0]);
    let u = dot(s, h) / det;
    let q = cross(s, e);
    let v = dot(d, q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dot(f, q) / det > 0.0
}

/// A thread in its hole as the answer lists it. `volume` is null when it could not be worked out.
fn entry(f: &Fit, a: &str, b: &str, volume: Option<f64>) -> Value {
    let (screw, hole) = if f.first { (a, b) } else { (b, a) };
    json!({
        "a": a, "b": b, "volume": volume, "thread": f.callout, "screw": screw, "hole": hole,
        "engaged_mm": f.hi - f.lo, "known_from": f.known,
    })
}

/// The components' threads and round faces, read when they are first asked for.
struct Fittings(Vec<Option<Rc<Fitting>>>);

impl Fittings {
    fn get(
        &mut self,
        session: &mut Session,
        b: &Built,
        k: usize,
        part: &(i64, String, Shape),
    ) -> Rc<Fitting> {
        if let Some(f) = &self.0[k] {
            return Rc::clone(f);
        }
        let f = Rc::new(match b.assembly.occurrence(part.0) {
            Some(o) => Fitting::of(&said(session, b, o), o, &part.2),
            None => Fitting::default(),
        });
        self.0[k] = Some(Rc::clone(&f));
        f
    }
}

/// What the file of a component says of its threads.
fn said(session: &mut Session, b: &Built, o: &Occurrence) -> Rc<PartThreads> {
    component_path(o, &b.base)
        .map(|p| crate::part_threads::of(session, o, &p))
        .unwrap_or_default()
}

fn interference(session: &mut Session, i: InterferenceInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let tolerance = i.tolerance_mm3.unwrap_or(1e-3);
    let parts = placed_parts(&b);
    let boxes: Vec<_> = parts
        .iter()
        .map(|(_, _, s)| s.bounding_box().ok().flatten())
        .collect();
    // read only for the components that share space with another, once each
    let mut fittings = Fittings(vec![None; parts.len()]);
    let mut overlaps = Vec::new();
    let mut threads = Vec::new();
    let mut unread = Vec::new();
    for x in 0..parts.len() {
        for y in x + 1..parts.len() {
            if let (Some(p), Some(q)) = (&boxes[x], &boxes[y])
                && (0..3).any(|k| p.max[k] < q.min[k] || q.max[k] < p.min[k])
            {
                continue;
            }
            let found = match common(&parts[x].2, &parts[y].2) {
                Ok(Some(s)) => Ok(s),
                Ok(None) => Err(None),
                Err(e) => Err(Some(e)),
            };
            let shared = match found {
                Ok(s) => s,
                Err(why) => {
                    // nothing in common is believed, but not of a thread cut as geometry
                    let cut = [x, y].iter().any(|k| {
                        b.assembly
                            .occurrence(parts[*k].0)
                            .is_some_and(|o| !said(session, &b, o).cut.is_empty())
                    });
                    if !cut && why.is_none() {
                        continue;
                    }
                    let mut deep = Vec::new();
                    if cut {
                        deep = inside(&parts[x].2, &parts[y].2);
                        deep.extend(inside(&parts[y].2, &parts[x].2));
                    }
                    if deep.is_empty() {
                        if let Some(e) = why {
                            unread.push(format!("{} and {} ({e})", parts[x].1, parts[y].1));
                        }
                        continue;
                    }
                    let (p, q) = (
                        fittings.get(session, &b, x, &parts[x]),
                        fittings.get(session, &b, y, &parts[y]),
                    );
                    let (found, _) = fits(&p, &q);
                    if deep.iter().all(|p| found.iter().any(|f| f.holds(*p))) {
                        threads.extend(
                            found
                                .iter()
                                .filter(|f| deep.iter().any(|p| f.holds(*p)))
                                .map(|f| entry(f, &parts[x].1, &parts[y].1, None)),
                        );
                    } else {
                        unread.push(format!(
                            "{} and {} (they are in each other, but the shared volume could not be worked out)",
                            parts[x].1, parts[y].1
                        ));
                    }
                    continue;
                }
            };
            let whole = volume(&shared);
            if whole <= tolerance {
                continue;
            }
            let (p, q) = (
                fittings.get(session, &b, x, &parts[x]),
                fittings.get(session, &b, y, &parts[y]),
            );
            let (found, mut notes) = fits(&p, &q);
            let mut engaged = 0.0;
            for f in &found {
                match in_ring(&shared, f) {
                    Ok(v) if v > tolerance => {
                        engaged += v;
                        threads.push(entry(f, &parts[x].1, &parts[y].1, Some(v)));
                    }
                    Ok(_) => {}
                    Err(e) => notes.push(format!(
                        "The {} thread could not be told apart from the rest ({e}).",
                        f.callout
                    )),
                }
            }
            // (volumes of curved bodies are right to about a millionth)
            let rest = whole - engaged;
            if rest > tolerance + 1e-6 * whole {
                let mut o = json!({"a": parts[x].1, "b": parts[y].1, "volume": rest});
                if engaged > 0.0 {
                    o["thread_volume"] = json!(engaged);
                }
                if !notes.is_empty() {
                    o["note"] = json!(notes.join(" "));
                }
                overlaps.push(o);
            }
        }
    }
    let mut value = json!({"doc": doc, "overlaps": overlaps, "threads": threads,
                           "checked": parts.len()});
    if unread.is_empty() {
        return Ok(Output::new(value));
    }
    value["not_checked"] = json!(unread);
    Ok(Output::new(value).with_warning(format!(
        "These pairs could not be checked, so nothing is known of them: {}.",
        unread.join("; ")
    )))
}

pub fn register(r: &mut CommandRegistry) {
    r.add("assembly", "assembly.interference", CommandKind::Read,
        "Find components that overlap: every pair of visible components whose bodies share volume, with how much (`overlaps`). A screw in its nut or tapped hole always shares the ring between the thread's two diameters; that is no collision and is listed apart, in `threads`, with the thread named, which part is the screw and how far it is engaged (`volume` is null when it could not be worked out, which happens with threads cut as geometry). It counts as a thread only on one axis, when both parts say they have the same thread, or one says so and the other has its size (the tapping drill, the major diameter). What such a pair shares outside the ring stays in `overlaps`: a screw that bottoms, a shank too thick for its hole, two threads that do not match (with a `note`). Uses the solids, not the sculpt skins of the parts.",
        interference);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_of_a_thread_and_its_hole_are_told_from_others() {
        let t = Thread::find("M8").unwrap_or_else(|| panic!("M8 is in the table"));
        // ISO 724: M8 has d = 8 and D1 = 6.647; ISO 2306: it is drilled 6.8
        assert!(tapped(&t, 6.647) && tapped(&t, 6.8));
        assert!(!tapped(&t, 6.4) && !tapped(&t, 7.0) && !tapped(&t, 7.5));
        assert!(threaded(&t, 8.0) && threaded(&t, 7.8));
        assert!(!threaded(&t, 8.1) && !threaded(&t, 7.5));
    }
}

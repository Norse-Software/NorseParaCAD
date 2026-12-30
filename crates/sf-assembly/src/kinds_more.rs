//! The constraints beyond mate, flush, angle, tangent and insert (F13.8b): parallel,
//! perpendicular, distance (exact, or held between a least and a most), symmetric about a plane
//! of a third component, and the two motion constraints, gear (a turn drives a turn by a ratio)
//! and rack (a turn drives a slide by a distance per turn).
//!
//! The solver keeps its own residuals for the five first kinds; these are added through one hook
//! in it (`world_rows`), with what they need beyond the two frames carried in the frames' `extra`:
//! the third component's plane for a symmetry, and for a motion constraint where each side stood
//! when it was made (the "zero" of its turn or slide) and how far it has turned since, counted in
//! whole turns as well.
//!
//! A turn is measured in the world, about the side's own axis, from the direction a line across
//! the axis pointed when the constraint was made. That is the turn of a gear on a grounded shaft,
//! which is what gear trains are; a gear whose shaft itself swings is not modelled.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::model::{Assembly, Attachment, Constraint, Frame, PLANE, POINT};
use crate::pattern::flipped;
use crate::placement::{M3, V3};
use crate::solver::ResolvedConstraint;

pub const PARALLEL: &str = "parallel";
pub const PERPENDICULAR: &str = "perpendicular";
pub const DISTANCE: &str = "distance";
pub const SYMMETRIC: &str = "symmetric";
pub const GEAR: &str = "gear";
pub const RACK: &str = "rack";
/// The kinds this module adds.
pub const MORE_KINDS: [&str; 6] = [PARALLEL, PERPENDICULAR, DISTANCE, SYMMETRIC, GEAR, RACK];

/// Whether a kind relates movements rather than positions.
pub fn is_motion(kind: &str) -> bool {
    kind == GEAR || kind == RACK
}

// ------------------------------------------------------------------ vectors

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

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: V3, k: f64) -> V3 {
    a.map(|c| c * k)
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n < 1e-12 { a } else { scale(a, 1.0 / n) }
}

fn apply(m: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn across(v: V3, d: V3) -> V3 {
    sub(v, scale(d, dot(v, d)))
}

/// `v` mirrored in the plane with unit normal `n` through the origin.
fn reflect(v: V3, n: V3) -> V3 {
    sub(v, scale(n, 2.0 * dot(v, n)))
}

fn axial(f: &Frame) -> bool {
    f.axial()
}

fn vec_of(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// The angle in (-pi, pi] equal to `x` give or take whole turns.
pub fn wrap(x: f64) -> f64 {
    x.sin().atan2(x.cos())
}

/// The signed angle about the unit axis `w` from `zero` to `v`, both seen across the axis.
pub fn turn_about(w: V3, zero: V3, v: V3) -> f64 {
    let (z, v) = (across(zero, w), across(v, w));
    dot(cross(z, v), w).atan2(dot(z, v))
}

/// A unit vector across the axis `d`, the same every time for the same `d`.
pub fn across_axis(d: V3) -> V3 {
    let d = unit(d);
    let pick = if d[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(across(pick, d))
}

// ------------------------------------------------------------------ what a person reads

pub fn label(kind: &str) -> Option<&'static str> {
    if let Some(l) = crate::path_cam::label(kind) {
        return Some(l);
    }
    Some(match kind {
        PARALLEL => "Parallel",
        PERPENDICULAR => "Perpendicular",
        DISTANCE => "Distance",
        SYMMETRIC => "Symmetric",
        GEAR => "Gear",
        RACK => "Rack",
        _ => return None,
    })
}

/// Whether this pairing is one these kinds drive; `None` for the other kinds.
pub fn compatible(a: &Frame, b: &Frame, kind: &str) -> Option<bool> {
    if let Some(yes) = crate::path_cam::compatible(a, b, kind) {
        return Some(yes);
    }
    // an edge followed as a curve is for those only
    if a.kind == crate::path_cam::CURVE || b.kind == crate::path_cam::CURVE {
        return Some(false);
    }
    let direction = |f: &Frame| f.kind != POINT;
    Some(match kind {
        PARALLEL | PERPENDICULAR => direction(a) && direction(b),
        DISTANCE => true,
        SYMMETRIC => {
            (a.kind == PLANE && b.kind == PLANE)
                || (a.kind == POINT && b.kind == POINT)
                || (axial(a) && axial(b))
        }
        GEAR => axial(a) && axial(b),
        RACK => axial(a) && axial(b),
        _ => return None,
    })
}

/// One line saying what the constraint does; `None` for the other kinds.
pub fn describe(kind: &str, a: &Frame, b: &Frame) -> Option<String> {
    if let Some(d) = crate::path_cam::describe(kind) {
        return Some(d);
    }
    Some(match kind {
        PARALLEL if a.kind == PLANE && axial(b) || axial(a) && b.kind == PLANE => {
            "The axis runs along the face.".to_owned()
        }
        PARALLEL => "The two directions are made parallel.".to_owned(),
        PERPENDICULAR if a.kind == PLANE && axial(b) || axial(a) && b.kind == PLANE => {
            "The axis stands square to the face.".to_owned()
        }
        PERPENDICULAR => "The two directions are made square to each other.".to_owned(),
        DISTANCE => {
            "The pieces are held a distance apart (or between a least and a most).".to_owned()
        }
        SYMMETRIC => "The two pieces are mirror images in the plane of a third.".to_owned(),
        GEAR => "Turning the first turns the second by the ratio.".to_owned(),
        RACK => "Turning the first slides the second by the distance per turn.".to_owned(),
        _ => return None,
    })
}

// ------------------------------------------------------------------ priming

/// Where an attachment stands in the world: its origin, its direction, and a vector of the part
/// turned with it.
pub type WorldOf<'a> = dyn Fn(&Attachment, V3) -> Option<(V3, V3, V3)> + 'a;
/// The frame of a symmetry's plane found again on its component, and that component's flips.
pub type MidOf<'a> = dyn FnMut(&mut Attachment) -> Option<(Frame, [bool; 3])> + 'a;

/// What a motion constraint remembers of where its sides stood when it was made: a line across
/// each turning side's axis (in the part's own coordinates) and where it pointed in the world,
/// and the start and direction of a sliding side. `world` gives an attachment's frame in the
/// world, flips included, and a direction of the part in the world.
pub fn prime(c: &mut Constraint, world: &WorldOf<'_>) -> Result<(), String> {
    if !is_motion(&c.kind) {
        c.extra.remove("motion");
        return Ok(());
    }
    let mut m = Map::new();
    let turning = |att: &Attachment| -> Option<Value> {
        let r = across_axis(att.frame.direction);
        let (_, _, zero) = world(att, r)?;
        Some(json!({"ref": r, "zero": zero, "at": 0.0}))
    };
    m.insert(
        "a".into(),
        turning(&c.a).ok_or("the first component is not placed")?,
    );
    if c.kind == GEAR {
        m.insert(
            "b".into(),
            turning(&c.b).ok_or("the second component is not placed")?,
        );
    } else {
        let (start, dir, _) = world(&c.b, [0.0; 3]).ok_or("the second component is not placed")?;
        m.insert("b".into(), json!({"start": start, "dir": unit(dir)}));
    }
    c.extra.insert("motion".into(), Value::Object(m));
    Ok(())
}

// ------------------------------------------------------------------ rebuilding

/// Carry what a constraint of these kinds needs beyond its two frames into the frames the solver
/// is given (flipped like the frames are). `mid` finds the plane of a symmetry's third component:
/// its frame (as stored, to be found again on the body) and the occurrence's flips. An error is
/// what is wrong with the constraint.
pub fn decorate(
    c: &Constraint,
    fa: &mut Frame,
    fb: &mut Frame,
    flips: [[bool; 3]; 2],
    mid: &mut MidOf<'_>,
) -> Result<Option<Attachment>, String> {
    if is_motion(&c.kind) {
        let motion = c
            .extra
            .get("motion")
            .ok_or("it was made without the pose it starts from; make it again")?;
        for (key, frame, f) in [("a", &mut *fa, flips[0]), ("b", &mut *fb, flips[1])] {
            let side = &motion[key];
            if let (Some(r), Some(z)) = (vec_of(side.get("ref")), vec_of(side.get("zero"))) {
                frame.extra.insert(
                    "turn".into(),
                    json!({"ref": flipped(r, f), "zero": z,
                           "at": side.get("at").and_then(Value::as_f64).unwrap_or(0.0)}),
                );
            } else if let (Some(s), Some(d)) = (vec_of(side.get("start")), vec_of(side.get("dir")))
            {
                frame
                    .extra
                    .insert("slide".into(), json!({"start": s, "dir": d}));
            } else {
                return Err("its starting pose is not readable; make it again".to_owned());
            }
        }
    }
    if let Some(side) = c.extra.get("cam_side") {
        fa.extra.insert("cam_side".into(), side.clone());
    }
    if c.kind == SYMMETRIC {
        let mut att = c
            .extra
            .get("mid")
            .map(Attachment::from_json)
            .filter(|m| m.valid() || crate::datum::on_assembly(m))
            .ok_or("it has no plane to be symmetric about")?;
        let (frame, f) = mid(&mut att).ok_or("the component of its plane is not here")?;
        if frame.kind != PLANE {
            return Err(
                "the piece it is symmetric about must be flat (a face or a plane)".to_owned(),
            );
        }
        fa.extra.insert(
            "mid".into(),
            json!({"occurrence": att.occurrence, "origin": flipped(frame.origin, f),
                   "direction": flipped(frame.direction, f)}),
        );
        return Ok(Some(att));
    }
    if c.kind == DISTANCE {
        let lo = c.extra.get("min").and_then(Value::as_f64);
        let hi = c.extra.get("max").and_then(Value::as_f64);
        if lo.is_some() || hi.is_some() {
            fa.extra.insert("limits".into(), json!([lo, hi]));
        }
    }
    Ok(None)
}

type Pose = (V3, M3);

fn turn_of(frame: &Frame, pose: &Pose) -> Option<f64> {
    let t = frame.extra.get("turn")?;
    let r = vec_of(t.get("ref"))?;
    let z = vec_of(t.get("zero"))?;
    let at = t.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    let w = unit(apply(&pose.1, frame.direction));
    let now = turn_about(w, z, apply(&pose.1, r));
    // counted on from where it last stood, so a gear that has gone round three times says so
    Some(at + wrap(now - wrap(at)))
}

fn slide_of(frame: &Frame, pose: &Pose) -> Option<f64> {
    let s = frame.extra.get("slide")?;
    let start = vec_of(s.get("start"))?;
    let dir = vec_of(s.get("dir"))?;
    let o = add(apply(&pose.1, frame.origin), pose.0);
    Some(dot(sub(o, start), dir))
}

/// After a solve: how far each turning side of a motion constraint has turned, counted on from
/// what was stored, so the next solve counts on from there.
pub fn remember(asm: &mut Assembly, resolved: &[ResolvedConstraint], poses: &HashMap<i64, Pose>) {
    for r in resolved.iter().filter(|r| is_motion(&r.kind)) {
        let Some(c) = asm.constraints.iter_mut().find(|c| c.id == r.id) else {
            continue;
        };
        for (key, frame, occ) in [("a", &r.frame_a, r.occ_a), ("b", &r.frame_b, r.occ_b)] {
            let Some(pose) = poses.get(&occ) else {
                continue;
            };
            if let Some(t) = turn_of(frame, pose)
                && let Some(side) = c
                    .extra
                    .get_mut("motion")
                    .and_then(|m| m.get_mut(key))
                    .and_then(Value::as_object_mut)
            {
                side.insert("at".into(), json!(t));
            }
        }
    }
}

/// How far each side of a motion constraint stands from where it was made: degrees for a turn,
/// millimetres for a slide (for what is reported).
pub fn motion_state(c: &Constraint) -> Option<Value> {
    let m = c.extra.get("motion")?;
    let side = |k: &str| {
        m[k].get("at")
            .and_then(Value::as_f64)
            .map(|t| json!({"turn_deg": t.to_degrees()}))
    };
    Some(json!({"a": side("a"), "b": side("b")}))
}

// ------------------------------------------------------------------ residuals

/// The residuals of one constraint of these kinds where the components stand; `None` for a
/// kind the solver itself knows.
pub fn world_rows(c: &ResolvedConstraint, current: &HashMap<i64, Pose>) -> Option<Vec<f64>> {
    if let Some(r) = crate::path_cam::world_rows(c, current) {
        return Some(r);
    }
    if !MORE_KINDS.contains(&c.kind.as_str()) {
        return None;
    }
    let (pa, pb) = (current.get(&c.occ_a)?, current.get(&c.occ_b)?);
    let oa = add(apply(&pa.1, c.frame_a.origin), pa.0);
    let ob = add(apply(&pb.1, c.frame_b.origin), pb.0);
    let da = unit(apply(&pa.1, c.frame_a.direction));
    let db = unit(apply(&pb.1, c.frame_b.direction));
    let (fa, fb) = (&c.frame_a, &c.frame_b);
    let sign = if c.flip { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    match c.kind.as_str() {
        PARALLEL => {
            if fa.kind == PLANE && axial(fb) || axial(fa) && fb.kind == PLANE {
                out.push(dot(da, db));
            } else {
                out.extend(cross(da, db));
            }
        }
        PERPENDICULAR => {
            if fa.kind == PLANE && axial(fb) || axial(fa) && fb.kind == PLANE {
                out.extend(cross(da, db));
            } else {
                out.push(dot(da, db));
            }
        }
        DISTANCE => {
            let measured = distance_value(fa, fb, oa, da, ob, db, &mut out);
            let limits = fa.extra.get("limits");
            let lo = limits.and_then(|l| l.get(0)).and_then(Value::as_f64);
            let hi = limits.and_then(|l| l.get(1)).and_then(Value::as_f64);
            out.push(if lo.is_none() && hi.is_none() {
                measured - sign * c.offset
            } else if lo.is_some_and(|lo| measured < lo) {
                measured - lo.unwrap_or(0.0)
            } else if hi.is_some_and(|hi| measured > hi) {
                measured - hi.unwrap_or(0.0)
            } else {
                0.0
            });
        }
        SYMMETRIC => {
            let m = fa.extra.get("mid")?;
            let occ = m.get("occurrence")?.as_i64()?;
            let pm = current.get(&occ)?;
            let om = add(apply(&pm.1, vec_of(m.get("origin"))?), pm.0);
            let n = unit(apply(&pm.1, vec_of(m.get("direction"))?));
            // where the first piece's mirror image is
            let image = add(om, reflect(sub(oa, om), n));
            let image_dir = reflect(da, n);
            if fa.kind == POINT {
                out.extend(sub(ob, image));
            } else if fa.kind == PLANE {
                // the mirrored face: same plane, facing the mirrored way
                out.extend(sub(db, image_dir));
                out.push(dot(sub(ob, image), db));
            } else {
                out.extend(cross(db, image_dir));
                out.extend(across(sub(ob, image), db));
            }
        }
        GEAR => {
            let ta = turn_of(fa, pa)?;
            let tb = turn_of(fb, pb)?;
            out.push(tb - sign * c.offset * ta);
        }
        RACK => {
            let ta = turn_of(fa, pa)?;
            let s = slide_of(fb, pb)?;
            out.push(s - sign * c.offset * ta / std::f64::consts::TAU);
        }
        _ => return None,
    }
    Some(out)
}

/// What a distance constraint measures between its two pieces, pushing the rows that hold them
/// parallel where a distance between them only means something then.
fn distance_value(
    fa: &Frame,
    fb: &Frame,
    oa: V3,
    da: V3,
    ob: V3,
    db: V3,
    out: &mut Vec<f64>,
) -> f64 {
    let delta = sub(ob, oa);
    match (fa.kind.as_str(), fb.kind.as_str()) {
        (PLANE, PLANE) => {
            out.extend(cross(da, db));
            dot(delta, da)
        }
        (PLANE, _) if axial(fb) => {
            out.push(dot(da, db));
            dot(delta, da)
        }
        (_, PLANE) if axial(fa) => {
            out.push(dot(da, db));
            -dot(delta, db)
        }
        (PLANE, _) => dot(delta, da),
        (_, PLANE) => -dot(delta, db),
        _ if axial(fa) && axial(fb) => {
            out.extend(cross(da, db));
            norm(across(delta, da))
        }
        _ if axial(fa) => norm(across(delta, da)),
        _ if axial(fb) => norm(across(delta, db)),
        _ => norm(delta),
    }
}

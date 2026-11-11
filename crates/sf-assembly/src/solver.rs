//! Rigid placements solved against one another.
//!
//! A sketch solves points on a plane; an assembly solves whole bodies in space. Each
//! component that is not grounded carries six unknowns, three of position and three of
//! rotation (a rotation vector), and every constraint contributes residuals that must go to
//! zero. The same damped least squares drives both (`sf_sketch::lstsq`), with a numeric
//! Jacobian.

use std::collections::HashMap;

use nalgebra::DMatrix;
use sf_sketch::lstsq::{degrees_of_freedom, jacobian, minimise};

use crate::model::{ANGLE, AXIS, CIRCLE, FLUSH, Frame, INSERT, MATE, PLANE, POINT, TANGENT};
use crate::placement::{M3, Placement, V3, compose, rotation_matrix, shorten};

/// How hard a component resists being moved when the constraints do not care where it goes.
/// Small enough that a real constraint always wins, large enough that a free part does not
/// wander off across the assembly.
///
/// It is priced per *span of the assembly*, not per millimetre: a flat weight makes travel
/// cost grow with the size of the parts while rotation stays fixed, so past about a hundred
/// millimetres the cheapest way to close a gap becomes "tilt the part until the gap measures
/// zero", which satisfies the distance and wrecks the direction.
pub const ANCHOR_TRAVEL: f64 = 0.3;
/// Rotation is in radians, where a whole turn is only about 6 units, so the same nominal
/// weight would let parts spin freely; they should slide, not roll.
pub const ANCHOR_ROTATION: f64 = 0.45;
/// No assembly counts as smaller than this, so parts that start on top of one another do not
/// get an enormous anchor from a near-zero span.
pub const ANCHOR_MIN_SPAN: f64 = 15.0;
/// What counts as a residual that is zero.
pub const SATISFIED: f64 = 1e-4;
/// How far off a symmetry a retry starts, in radians.
pub const NUDGE: f64 = 0.25;

/// A constraint with both its frames found, ready to be solved.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedConstraint {
    pub id: i64,
    pub kind: String,
    pub occ_a: i64,
    pub occ_b: i64,
    pub frame_a: Frame,
    pub frame_b: Frame,
    pub offset: f64,
    pub flip: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SolveReport {
    pub ok: bool,
    /// How many ways the free components can still move.
    pub dof: usize,
    /// How many components were free to move.
    pub free: usize,
    /// The constraints still fighting after a failed solve.
    pub unsatisfied: Vec<i64>,
    pub message: String,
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
    [a[0] * k, a[1] * k, a[2] * k]
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn apply(m: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn axial(f: &Frame) -> bool {
    f.kind == AXIS || f.kind == CIRCLE
}

/// The part of `delta` that is not along `d`.
fn across(delta: V3, d: V3) -> V3 {
    sub(delta, scale(d, dot(delta, d)))
}

// ------------------------------------------------------------------ the residuals

/// Residuals for one constraint, given both frames in world space.
fn rows(c: &ResolvedConstraint, oa: V3, da: V3, ob: V3, db: V3) -> Vec<f64> {
    let (ka, kb) = (c.frame_a.kind.as_str(), c.frame_b.kind.as_str());
    let (axis_a, axis_b) = (axial(&c.frame_a), axial(&c.frame_b));
    let (ra, rb) = (c.frame_a.radius, c.frame_b.radius);
    let delta = sub(ob, oa);
    let mut out: Vec<f64> = Vec::new();
    let mut kind = c.kind.as_str();

    if kind == ANGLE {
        // one residual, one degree of freedom removed
        out.push(dot(da, db) - c.offset.to_radians().cos());
        return out;
    }

    if kind == TANGENT {
        let sign = if c.flip { -1.0 } else { 1.0 };
        if axis_a && kb == PLANE {
            out.push(dot(da, db)); // axis parallel to face
            out.push(dot(scale(delta, -1.0), db) - sign * (ra + c.offset));
            return out;
        }
        if ka == PLANE && axis_b {
            out.push(dot(db, da));
            out.push(dot(delta, da) - sign * (rb + c.offset));
            return out;
        }
        if axis_a && axis_b {
            out.extend(cross(da, db));
            out.push(norm(across(delta, da)) - sign * (ra + rb + c.offset));
            return out;
        }
        // two flat faces cannot be tangent; treat it as a mate rather than silently
        // contributing nothing
        kind = MATE;
    }

    if kind == INSERT && axis_a && axis_b {
        // insert pins the direction as well as the line, because which way a bolt goes into
        // a hole is exactly what it is for
        let d = if c.flip { sub(da, db) } else { add(da, db) };
        out.extend(d);
        out.extend(across(delta, da));
        out.push(dot(delta, da) - c.offset);
        return out;
    }

    // a mate turns the faces towards each other and a flush turns them the same way; the flip
    // is the other one of the two
    let aligned = (kind == FLUSH) != c.flip;

    if ka == PLANE && kb == PLANE {
        let d = if aligned { sub(da, db) } else { add(da, db) };
        out.extend(d);
        out.push(dot(delta, da) - c.offset);
        return out;
    }

    if axis_a && axis_b {
        // collinear axes. The slide along them is deliberately left free: that is what a
        // concentric mate means, and pinning it would jam the part to the middle of
        // whatever cylinder was picked
        out.extend(cross(da, db));
        out.extend(across(delta, da));
        return out;
    }

    if ka == PLANE && axis_b {
        out.push(dot(db, da)); // axis parallel to face
        out.push(dot(delta, da) - c.offset);
        return out;
    }

    if axis_a && kb == PLANE {
        out.push(dot(da, db));
        out.push(dot(scale(delta, -1.0), db) - c.offset);
        return out;
    }

    if ka == POINT && kb == POINT {
        out.extend(delta);
        return out;
    }

    if ka == POINT && kb == PLANE {
        out.push(dot(scale(delta, -1.0), db) - c.offset);
        return out;
    }

    if ka == PLANE && kb == POINT {
        out.push(dot(delta, da) - c.offset);
        return out;
    }

    if ka == POINT && axis_b {
        let neg = scale(delta, -1.0);
        out.extend(across(neg, db));
        return out;
    }

    if axis_a && kb == POINT {
        out.extend(across(delta, da));
        return out;
    }

    out
}

// ------------------------------------------------------------------ the solve

struct Prepared<'a> {
    c: &'a ResolvedConstraint,
    ao: V3,
    ad: V3,
    bo: V3,
    bd: V3,
}

type Pose = (V3, M3);

fn world_rows(p: &Prepared, current: &HashMap<i64, Pose>) -> Vec<f64> {
    if let Some(r) = crate::kinds_more::world_rows(p.c, current) {
        return r;
    }
    let (pa, ra) = &current[&p.c.occ_a];
    let (pb, rb) = &current[&p.c.occ_b];
    rows(
        p.c,
        add(apply(ra, p.ao), *pa),
        apply(ra, p.ad),
        add(apply(rb, p.bo), *pb),
        apply(rb, p.bd),
    )
}

/// Every residual of the constraints where the components stand (each constraint's rows, one
/// after the other), for a solve wrapped round this one (a flexible sub-assembly's joints).
pub(crate) fn residual_rows(
    placements: &HashMap<i64, Placement>,
    constraints: &[ResolvedConstraint],
) -> Vec<f64> {
    let current: HashMap<i64, Pose> = placements
        .iter()
        .map(|(id, p)| (*id, (p.position, p.matrix())))
        .collect();
    let mut out = Vec::new();
    for c in constraints
        .iter()
        .filter(|c| current.contains_key(&c.occ_a) && current.contains_key(&c.occ_b))
    {
        let p = Prepared {
            c,
            ao: c.frame_a.origin,
            ad: c.frame_a.direction,
            bo: c.frame_b.origin,
            bd: c.frame_b.direction,
        };
        out.extend(world_rows(&p, &current));
    }
    out
}

/// How far the constrained geometry starts apart, roughly: the furthest a free component
/// might reasonably have to travel to satisfy what has been asked of it, together with any
/// radius or offset that features in the answer.
fn span(prepared: &[Prepared], current: &HashMap<i64, Pose>) -> f64 {
    let mut reach = 0.0_f64;
    for p in prepared {
        let (pa, ra) = &current[&p.c.occ_a];
        let (pb, rb) = &current[&p.c.occ_b];
        let a = add(apply(ra, p.ao), *pa);
        let b = add(apply(rb, p.bo), *pb);
        reach = reach
            .max(norm(sub(b, a)))
            .max(p.c.offset.abs())
            .max(p.c.frame_a.radius)
            .max(p.c.frame_b.radius);
    }
    ANCHOR_MIN_SPAN.max(reach)
}

fn describe_state(report: &SolveReport, count: usize) -> String {
    if !report.ok {
        return format!(
            "{} constraint(s) cannot be satisfied",
            report.unsatisfied.len()
        );
    }
    if report.free == 0 {
        return "All components grounded".to_owned();
    }
    if report.dof == 0 {
        return "Fully constrained".to_owned();
    }
    format!("{count} constraint(s), {} DOF", report.dof)
}

fn worst(r: &[f64]) -> f64 {
    r.iter().fold(0.0_f64, |m, v| m.max(v.abs()))
}

/// Move the free components until the constraints are satisfied. `placements` is updated in
/// place. Components not listed in `free` are held exactly where they are: that is what
/// grounding means.
pub fn solve(
    placements: &mut HashMap<i64, Placement>,
    constraints: &[ResolvedConstraint],
    free: &[i64],
    max_iter: usize,
) -> SolveReport {
    let mut report = SolveReport {
        ok: true,
        ..SolveReport::default()
    };
    let order: Vec<i64> = free
        .iter()
        .copied()
        .filter(|id| placements.contains_key(id))
        .collect();
    report.free = order.len();

    let live: Vec<&ResolvedConstraint> = constraints
        .iter()
        .filter(|c| placements.contains_key(&c.occ_a) && placements.contains_key(&c.occ_b))
        .collect();
    if live.is_empty() || order.is_empty() {
        report.dof = 6 * order.len();
        report.message = describe_state(&report, live.len());
        return report;
    }

    let index: HashMap<i64, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let fixed: HashMap<i64, Pose> = placements
        .iter()
        .filter(|(id, _)| !index.contains_key(id))
        .map(|(id, p)| (*id, (p.position, p.matrix())))
        .collect();

    let mut x0 = vec![0.0; 6 * order.len()];
    for (id, &i) in &index {
        let p = &placements[id];
        x0[6 * i..6 * i + 3].copy_from_slice(&p.position);
        x0[6 * i + 3..6 * i + 6].copy_from_slice(&p.rotation);
    }

    // frames are fixed in component space, so unpack them once
    let prepared: Vec<Prepared> = live
        .iter()
        .map(|c| Prepared {
            c,
            ao: c.frame_a.origin,
            ad: c.frame_a.direction,
            bo: c.frame_b.origin,
            bd: c.frame_b.direction,
        })
        .collect();

    let state = |x: &[f64]| -> HashMap<i64, Pose> {
        let mut out = fixed.clone();
        for (id, &i) in &index {
            out.insert(
                *id,
                (
                    [x[6 * i], x[6 * i + 1], x[6 * i + 2]],
                    rotation_matrix([x[6 * i + 3], x[6 * i + 4], x[6 * i + 5]]),
                ),
            );
        }
        out
    };

    let residuals = |x: &[f64]| -> Vec<f64> {
        let current = state(x);
        let mut r = Vec::new();
        for p in &prepared {
            r.extend(world_rows(p, &current));
        }
        r
    };

    let span = span(&prepared, &state(&x0));
    let weights: Vec<f64> = (0..order.len())
        .flat_map(|_| {
            [
                ANCHOR_TRAVEL / span,
                ANCHOR_TRAVEL / span,
                ANCHOR_TRAVEL / span,
                ANCHOR_ROTATION,
                ANCHOR_ROTATION,
                ANCHOR_ROTATION,
            ]
        })
        .collect();

    let anchored = |x: &[f64]| -> Vec<f64> {
        let mut r = residuals(x);
        r.extend(
            x.iter()
                .zip(&x0)
                .zip(&weights)
                .map(|((a, b), w)| (a - b) * w),
        );
        r
    };

    if residuals(&x0).is_empty() {
        report.dof = 6 * order.len();
        report.message = describe_state(&report, live.len());
        return report;
    }

    // Position is in millimetres and rotation in radians, which are not comparable amounts:
    // on a 250 mm assembly a milliradian of tilt swings a face a quarter of a millimetre, so
    // the residuals are hundreds of times more sensitive to the rotation unknowns than the
    // position ones. Damped least squares damps every unknown equally, so mixed units make it
    // hold back the sensitive directions hardest and stop with the part hanging at an angle
    // that happens to measure the right distance. Solving in units where one unit of any
    // unknown moves the geometry about equally far puts them on the same terms. The scale
    // comes off again before anything is written back.
    let unit: Vec<f64> = (0..order.len())
        .flat_map(|_| [1.0, 1.0, 1.0, span, span, span])
        .collect();
    let unscale = |u: &[f64]| -> Vec<f64> { u.iter().zip(&unit).map(|(a, b)| a / b).collect() };
    let scaled = |u: &[f64]| residuals(&unscale(u));
    let scaled_anchored = |u: &[f64]| anchored(&unscale(u));

    let attempt = |start: &[f64]| -> Vec<f64> {
        // Two passes, exactly as the sketch solver drags: the anchored pass picks *which*
        // solution to head for out of the many a loose assembly allows, then the unanchored
        // pass makes the real constraints exact.
        let begin: Vec<f64> = start.iter().zip(&unit).map(|(a, b)| a * b).collect();
        let u = minimise(&scaled_anchored, begin, max_iter);
        let u = minimise(&scaled, u, max_iter);
        unscale(&u)
    };

    let mut x = attempt(&x0);
    let mut bad = worst(&residuals(&x));

    // Two faces pointing exactly away from each other are a stationary point of the flush
    // residual: turning the part either way improves it by the same amount, so the gradient
    // cancels and the solver sits on the spike rather than falling off it. Switching a mate to
    // a flush lands there every time, because a mate is precisely that arrangement. Nudging
    // the free components off the symmetry and starting again gets past it, and the nudge is
    // applied to the original pose rather than the stuck one so a failed attempt cannot drag
    // the next one along with it.
    for nudge in [[NUDGE, 0.0, 0.0], [0.0, NUDGE, 0.0], [0.0, 0.0, NUDGE]] {
        if bad < SATISFIED {
            break;
        }
        let mut start = x0.clone();
        for i in 0..order.len() {
            let turned = compose(nudge, [x0[6 * i + 3], x0[6 * i + 4], x0[6 * i + 5]]);
            start[6 * i + 3..6 * i + 6].copy_from_slice(&turned);
        }
        let candidate = attempt(&start);
        let value = worst(&residuals(&candidate));
        if value < bad {
            x = candidate;
            bad = value;
        }
    }

    let fin = residuals(&x);
    report.ok = fin.is_empty() || worst(&fin) < SATISFIED;

    for (id, &i) in &index {
        let p = placements.get_mut(id).expect("free ids are placed");
        p.position = [x[6 * i], x[6 * i + 1], x[6 * i + 2]];
        p.rotation = shorten([x[6 * i + 3], x[6 * i + 4], x[6 * i + 5]]);
    }

    let j: DMatrix<f64> = if fin.is_empty() {
        DMatrix::zeros(0, 0)
    } else {
        jacobian(&residuals, &x, &fin)
    };
    report.dof = degrees_of_freedom(&j, 6 * order.len());

    if !report.ok {
        let current = state(&x);
        report.unsatisfied = prepared
            .iter()
            .filter(|p| {
                let r = world_rows(p, &current);
                !r.is_empty() && r.iter().any(|v| v.abs() > SATISFIED)
            })
            .map(|p| p.c.id)
            .collect();
    }
    report.message = describe_state(&report, live.len());
    report
}

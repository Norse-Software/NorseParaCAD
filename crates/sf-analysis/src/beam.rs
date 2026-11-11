//! The part as a beam along one axis: reactions, internal forces, stresses, deflection and
//! buckling, from cross-sections at stations along the axis.
//!
//! Model (Euler-Bernoulli, small deflections, linear elastic, shear and torsion left out):
//!
//! * The loads are point actions (a force and a couple at a point; a face load is its resultant
//!   at the face's centroid, gravity is the weight of each slice at its centroid).
//! * One support: a cantilever, clamped there. Two (the two furthest apart are used): a beam on
//!   two simple supports; the axial reaction goes to the first support that is `fixed` (else the
//!   first). Two clamped ends are treated as simply supported unless asked otherwise
//!   ([`solve_with`]), which over-estimates the largest moment (F L / 4 against F L / 8 for a
//!   central load), so it is on the safe side.
//! * Clamped at both ends (asked for, both supports `fixed`): the beam is statically
//!   indeterminate. The end couples `C_A`, `C_B` (two components each across the axis) are the
//!   redundants: with them added to the simply supported beam, the slope at both supports must
//!   be zero. With the deflection zero at both supports that is `integral kappa ds = 0` and
//!   `integral (s - s_A) kappa ds = 0` over the span (two equations per bending plane), and
//!   `kappa` is linear in the couples, so four linear equations give them. For a constant
//!   section this is the textbook result (`F L / 8` at the ends and in the middle for a central
//!   load, `F a b^2 / L^2` at the near end for a load off the middle, deflection
//!   `F L^3 / (192 E I)`); it holds for a varying section too. The axial reaction is not shared
//!   between the two ends (it goes to the first, as before: on the safe side for that part).
//! * At a station `s` the section carries what acts beyond it (everything at a larger `s`,
//!   reactions included): the axial force `N = sum F . a` (tension positive) and the moment
//!   `M = sum (p - c) x F + sum C` about the section's centroid `c`. By equilibrium that is
//!   also minus what acts before it; at a station where something acts (a clamp's couple, a
//!   force off the axis) the two differ, and the side giving the larger stress is taken.
//! * The normal stress is linear over the section: `sigma = N / A + alpha_u u + alpha_v v`
//!   (u, v from the centroid), with
//!   `[Iuu Iuv; Iuv Ivv] [alpha_u; alpha_v] = [-M.v; M.u]`, which is `sigma = M c / I` for a
//!   symmetric section bent about a principal axis, and is right for any other section too.
//!   The largest |sigma| is at a corner of the section; the safety factor is
//!   `n = strength / max |sigma|`.
//! * Deflection: the curvature is `-(alpha_u, alpha_v) / E` (the side in tension gets longer),
//!   integrated twice along the axis with the curvature taken as linear between stations
//!   (exact for a constant section with point loads); a cantilever has no deflection or slope
//!   at its support, a simply supported beam no deflection at either support.
//! * Buckling (Euler): `Pcr = pi^2 E I_min / (K L)^2`, `I_min` the smallest principal second
//!   moment along the column, `L` the column's length (support to the furthest load for a
//!   cantilever, support to support otherwise), `K` the end factor (2 for a cantilever, 1 for
//!   pinned ends, unless given). Safety `Pcr / P` for the largest compression `P`.

use crate::geom::{V3, add, cross, dot, norm, scale, sub};
use crate::section::{Frame, Section};

/// A force and a couple at a point, at `s` along the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub s: f64,
    pub at: V3,
    /// N.
    pub force: V3,
    /// N mm.
    pub couple: V3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Clamped: no movement, no turning.
    Fixed,
    /// Held in place but free to turn (a simple support).
    Pinned,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Support {
    pub s: f64,
    pub at: V3,
    pub hold: Hold,
}

/// The section at a station.
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub s: f64,
    pub section: Section,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Cantilever,
    SimplySupported,
    /// Two supports, both clamped (asked for with [`solve_with`]).
    ClampedClamped,
}

impl Case {
    pub fn name(self) -> &'static str {
        match self {
            Case::Cantilever => "cantilever",
            Case::SimplySupported => "simply_supported",
            Case::ClampedClamped => "clamped_clamped",
        }
    }

    /// The buckling end factor K when none is given: 2 for a cantilever, 1 for pinned ends,
    /// 0.5 for two clamped ends (the theoretical Euler values).
    pub fn default_k(self) -> f64 {
        match self {
            Case::Cantilever => 2.0,
            Case::SimplySupported => 1.0,
            Case::ClampedClamped => 0.5,
        }
    }
}

pub struct Input<'a> {
    pub frame: Frame,
    /// In order of `s`.
    pub stations: &'a [Station],
    pub loads: &'a [Action],
    pub supports: &'a [Support],
    /// Young's modulus, MPa.
    pub e: f64,
    /// The strength the safety factor is taken against, MPa.
    pub strength: f64,
    /// The buckling end factor K, when not the default for the case.
    pub k_factor: Option<f64>,
}

/// What one station carries.
#[derive(Debug, Clone, PartialEq)]
pub struct StationResult {
    pub s: f64,
    /// The centroid of the section.
    pub centroid: V3,
    pub area: f64,
    /// The smaller principal second moment of area, mm^4.
    pub i_min: f64,
    /// The axial force, N (tension positive).
    pub axial: f64,
    /// The bending moment about the centroid (the part across the axis), N mm.
    pub moment: V3,
    /// N / A, MPa.
    pub sigma_axial: f64,
    /// The largest bending stress alone, MPa.
    pub sigma_bending: f64,
    /// The largest |N / A + bending|, MPa.
    pub sigma: f64,
    pub safety: f64,
    /// Where on the section that is.
    pub worst: V3,
    /// The stress gradient across the section (MPa / mm along u and v from the centroid).
    pub alpha: [f64; 2],
    /// The centroid (u, v) in the frame.
    pub centroid_uv: [f64; 2],
    /// The second moment of area about the axis of the bending moment (through the centroid),
    /// mm^4: the `I` of `sigma = M c / I` (the smaller principal one when there is no moment).
    pub i_bend: f64,
    /// The distance of the furthest corner from that axis, mm: the `c` of `M c / I`.
    pub c_bend: f64,
}

impl StationResult {
    /// The normal stress at (u, v) of the frame on this section (linear over the section).
    pub fn stress_at(&self, uv: [f64; 2]) -> f64 {
        self.sigma_axial
            + self.alpha[0] * (uv[0] - self.centroid_uv[0])
            + self.alpha[1] * (uv[1] - self.centroid_uv[1])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Buckling {
    pub k: f64,
    pub length: f64,
    pub i_min: f64,
    /// N.
    pub p_cr: f64,
    /// The largest compression, N.
    pub compression: f64,
    pub safety: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamResult {
    pub case: Case,
    /// Cantilever: from the support to the furthest load; else support to support.
    pub span: f64,
    /// The support(s) used, and what each one pushes back with (force, couple about its point).
    pub used: Vec<usize>,
    pub reactions: Vec<(V3, V3)>,
    pub stations: Vec<StationResult>,
    /// The deflection at each station.
    pub deflection: Vec<V3>,
    pub max_deflection: f64,
    /// The station where the deflection is largest.
    pub max_deflection_at: usize,
    /// The station with the smallest safety factor.
    pub weakest: usize,
    pub buckling: Option<Buckling>,
    /// The twist about the axis the supports were left to take (N mm), not checked.
    pub torsion: f64,
    /// For a beam clamped at both ends: the couples the two clamps put on it (N mm).
    pub end_couples: Option<[V3; 2]>,
}

fn fail(m: &str) -> String {
    m.to_owned()
}

/// Solve the 2 x 2 bending equations of a section: the stress gradient for a moment.
pub fn stress_gradient(sec: &Section, mu: f64, mv: f64) -> [f64; 2] {
    let det = sec.iuu * sec.ivv - sec.iuv * sec.iuv;
    if !(det.is_finite() && det > 0.0) {
        return [0.0, 0.0];
    }
    // [Iuu Iuv; Iuv Ivv] [au; av] = [-Mv; Mu]
    let au = (-mv * sec.ivv - sec.iuv * mu) / det;
    let av = (sec.iuu * mu + sec.iuv * mv) / det;
    [au, av]
}

/// The reactions of the supports, appended to the loads as actions.
fn reactions(
    frame: &Frame,
    loads: &[Action],
    supports: &[Support],
) -> Result<(Case, Vec<usize>, Vec<Action>, f64), String> {
    let a = frame.axis;
    let total_f = loads.iter().fold([0.0; 3], |acc, l| add(acc, l.force));
    match supports.len() {
        0 => Err(fail("There is no support.")),
        1 => {
            let sp = &supports[0];
            let mut m = [0.0; 3];
            for l in loads {
                m = add(m, add(cross(sub(l.at, sp.at), l.force), l.couple));
            }
            let r = Action {
                s: sp.s,
                at: sp.at,
                force: scale(total_f, -1.0),
                couple: scale(m, -1.0),
            };
            Ok((Case::Cantilever, vec![0], vec![r], 0.0))
        }
        _ => {
            // the two furthest apart
            let (mut i, mut j) = (0, 1);
            for p in 0..supports.len() {
                for q in 0..supports.len() {
                    if supports[q].s - supports[p].s > supports[j].s - supports[i].s {
                        (i, j) = (p, q);
                    }
                }
            }
            let (sa, sb) = (&supports[i], &supports[j]);
            let span = sb.s - sa.s;
            if span <= 1e-9 {
                return Err(fail(
                    "The supports are at the same place along the part, so it cannot be taken as a beam on two supports.",
                ));
            }
            // moment of the loads about the first support
            let mut m = [0.0; 3];
            for l in loads {
                m = add(m, add(cross(sub(l.at, sa.at), l.force), l.couple));
            }
            let torsion = dot(m, a);
            let m_perp = sub(m, scale(a, torsion));
            // span a x R_b + M_perp = 0, with R_b across the axis
            let rb = scale(cross(a, m_perp), 1.0 / span);
            let f_axial = dot(total_f, a);
            let f_perp = sub(total_f, scale(a, f_axial));
            let ra = scale(add(f_perp, rb), -1.0);
            let axial = scale(a, -f_axial);
            let b_takes_axial = sa.hold != Hold::Fixed && sb.hold == Hold::Fixed;
            let (ra, rb) = if b_takes_axial {
                (ra, add(rb, axial))
            } else {
                (add(ra, axial), rb)
            };
            let at_b = add(sa.at, scale(a, span));
            Ok((
                Case::SimplySupported,
                vec![i, j],
                vec![
                    Action {
                        s: sa.s,
                        at: sa.at,
                        force: ra,
                        couple: [0.0; 3],
                    },
                    Action {
                        s: sb.s,
                        at: at_b,
                        force: rb,
                        couple: [0.0; 3],
                    },
                ],
                torsion,
            ))
        }
    }
}

/// Integrate the curvature twice, from station `k0` where the deflection and the slope are
/// zero, both ways. The curvature is linear between stations.
fn integrate(s: &[f64], kappa: &[[f64; 2]], k0: usize) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let n = s.len();
    let mut w = vec![[0.0; 2]; n];
    let mut th = vec![[0.0; 2]; n];
    for i in k0..n.saturating_sub(1) {
        let h = s[i + 1] - s[i];
        for c in 0..2 {
            th[i + 1][c] = th[i][c] + h * (kappa[i][c] + kappa[i + 1][c]) / 2.0;
            w[i + 1][c] =
                w[i][c] + h * th[i][c] + h * h * (2.0 * kappa[i][c] + kappa[i + 1][c]) / 6.0;
        }
    }
    for i in (1..=k0).rev() {
        let h = s[i - 1] - s[i];
        for c in 0..2 {
            th[i - 1][c] = th[i][c] + h * (kappa[i][c] + kappa[i - 1][c]) / 2.0;
            w[i - 1][c] =
                w[i][c] + h * th[i][c] + h * h * (2.0 * kappa[i][c] + kappa[i - 1][c]) / 6.0;
        }
    }
    (w, th)
}

/// The bending moment (u, v components, about the centroid) a station carries from `acts`:
/// what acts beyond it, or (`beyond` false) minus what acts before it.
fn moment_uv(fr: &Frame, acts: &[Action], st: &Station, beyond: bool) -> [f64; 2] {
    let c = fr.point(st.s, st.section.centroid);
    let sign = if beyond { 1.0 } else { -1.0 };
    let mut m = [0.0; 3];
    for act in acts
        .iter()
        .filter(|x| if beyond { x.s > st.s } else { x.s < st.s })
    {
        m = add(
            m,
            scale(add(cross(sub(act.at, c), act.force), act.couple), sign),
        );
    }
    let m_perp = sub(m, scale(fr.axis, dot(m, fr.axis)));
    [dot(m_perp, fr.u), dot(m_perp, fr.v)]
}

/// Solve `a x = b` (4 x 4) by elimination with partial pivoting; None when it is singular.
#[allow(clippy::needless_range_loop)] // index arithmetic over small fixed systems
fn solve4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    let big = a
        .iter()
        .flatten()
        .fold(0.0_f64, |m, x| m.max(x.abs()))
        .max(1e-300);
    for col in 0..4 {
        let p = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[p][col].abs() <= 1e-12 * big {
            return None;
        }
        a.swap(col, p);
        b.swap(col, p);
        for r in col + 1..4 {
            let f = a[r][col] / a[col][col];
            for k in col..4 {
                a[r][k] -= f * a[col][k];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 4];
    for r in (0..4).rev() {
        let mut t = b[r];
        for k in r + 1..4 {
            t -= a[r][k] * x[k];
        }
        x[r] = t / a[r][r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The couples two clamps at supports `i` and `j` put on the beam (see the module notes):
/// with them added to the loads of the simply supported beam, the slope is zero at both.
/// `base` are the reactions of the simply supported beam. None when the equations are singular.
#[allow(clippy::needless_range_loop)] // index arithmetic over small fixed systems
fn end_couples(input: &Input, i: usize, j: usize, base: &[Action]) -> Option<[V3; 2]> {
    let fr = &input.frame;
    let (sa, sb) = (&input.supports[i], &input.supports[j]);
    let k0 = nearest(input.stations, sa.s);
    let k1 = nearest(input.stations, sb.s);
    if k1 <= k0 {
        return None;
    }
    let mut base_acts: Vec<Action> = input.loads.to_vec();
    base_acts.extend(base.iter().cloned());
    let mut systems: Vec<Vec<Action>> = vec![base_acts];
    for (sp, dir) in [(sa, fr.u), (sa, fr.v), (sb, fr.u), (sb, fr.v)] {
        let unit = Action {
            s: sp.s,
            at: sp.at,
            force: [0.0; 3],
            couple: dir,
        };
        let (_, _, r, _) = reactions(fr, std::slice::from_ref(&unit), input.supports).ok()?;
        let mut acts = vec![unit];
        acts.extend(r);
        systems.push(acts);
    }
    let tol = 1e-9 * (sb.s - sa.s).abs().max(1e-12);
    let span = &input.stations[k0..=k1];
    // the stress gradient (proportional to the curvature) of each system at each station of
    // the span, the moment taken on the side towards the span
    let grads: Vec<Vec<[f64; 2]>> = systems
        .iter()
        .map(|acts| {
            span.iter()
                .map(|st| {
                    let beyond = st.s < sb.s - tol;
                    let m = moment_uv(fr, acts, st, beyond);
                    stress_gradient(&st.section, m[0], m[1])
                })
                .collect()
        })
        .collect();
    // weights of integral kappa ds and integral (s - s0) kappa ds, kappa linear between stations
    let n = span.len();
    let mut w0 = vec![0.0; n];
    let mut w1 = vec![0.0; n];
    let x0 = span[0].s;
    for k in 0..n - 1 {
        let (xa, xb) = (span[k].s - x0, span[k + 1].s - x0);
        let h = xb - xa;
        w0[k] += h / 2.0;
        w0[k + 1] += h / 2.0;
        w1[k] += h / 6.0 * (2.0 * xa + xb);
        w1[k + 1] += h / 6.0 * (xa + 2.0 * xb);
    }
    let mut a = [[0.0; 4]; 4];
    let mut b = [0.0; 4];
    for (q, w) in [&w0, &w1].into_iter().enumerate() {
        for comp in 0..2 {
            let row = 2 * q + comp;
            for st in 0..n {
                b[row] -= w[st] * grads[0][st][comp];
                for k in 0..4 {
                    a[row][k] += w[st] * grads[k + 1][st][comp];
                }
            }
        }
    }
    let c = solve4(a, b)?;
    Some([
        add(scale(fr.u, c[0]), scale(fr.v, c[1])),
        add(scale(fr.u, c[2]), scale(fr.v, c[3])),
    ])
}

fn nearest(stations: &[Station], s: f64) -> usize {
    let mut best = 0;
    for (i, st) in stations.iter().enumerate() {
        if (st.s - s).abs() < (stations[best].s - s).abs() {
            best = i;
        }
    }
    best
}

/// Solve the beam; two clamped supports are taken as simple supports (on the safe side).
pub fn solve(input: &Input) -> Result<BeamResult, String> {
    solve_with(input, false)
}

/// Solve the beam. With `clamped_ends`, a beam on two supports that are both `fixed` is solved
/// as clamped at both ends ([`Case::ClampedClamped`]); otherwise as [`solve`].
pub fn solve_with(input: &Input, clamped_ends: bool) -> Result<BeamResult, String> {
    let fr = &input.frame;
    if input.stations.is_empty() {
        return Err(fail("The part has no cross-sections along its axis."));
    }
    if !(input.e > 0.0 && input.strength > 0.0) {
        return Err(fail(
            "The material has no stiffness or strength to check against.",
        ));
    }
    let (mut case, used, mut reacts, torsion) = reactions(fr, input.loads, input.supports)?;
    let mut loads: Vec<Action> = input.loads.to_vec();
    let mut couples: Option<[V3; 2]> = None;
    if clamped_ends
        && case == Case::SimplySupported
        && input.supports[used[0]].hold == Hold::Fixed
        && input.supports[used[1]].hold == Hold::Fixed
        && let Some(c) = end_couples(input, used[0], used[1], &reacts)
    {
        for (k, sp) in [used[0], used[1]]
            .iter()
            .map(|x| &input.supports[*x])
            .enumerate()
        {
            loads.push(Action {
                s: sp.s,
                at: sp.at,
                force: [0.0; 3],
                couple: c[k],
            });
        }
        reacts = reactions(fr, &loads, input.supports)?.2;
        case = Case::ClampedClamped;
        couples = Some(c);
    }
    let mut actions: Vec<Action> = loads.clone();
    actions.extend(reacts.iter().cloned());
    let mut out = Vec::with_capacity(input.stations.len());
    for st in input.stations {
        let sec = &st.section;
        let c = fr.point(st.s, sec.centroid);
        // what acts beyond the station, and (with the sign turned) what acts before it: the
        // same by equilibrium, except for an action at the station itself (a clamp's couple,
        // a force off the axis), where the larger of the two sides is taken
        let side = |beyond: bool| {
            let (mut f, mut m) = ([0.0; 3], [0.0; 3]);
            let sign = if beyond { 1.0 } else { -1.0 };
            for act in actions
                .iter()
                .filter(|x| if beyond { x.s > st.s } else { x.s < st.s })
            {
                f = add(f, scale(act.force, sign));
                m = add(
                    m,
                    scale(add(cross(sub(act.at, c), act.force), act.couple), sign),
                );
            }
            let axial = dot(f, fr.axis);
            let m_perp = sub(m, scale(fr.axis, dot(m, fr.axis)));
            let alpha = stress_gradient(sec, dot(m_perp, fr.u), dot(m_perp, fr.v));
            let sigma_axial = axial / sec.area;
            let (mut sigma, mut bend, mut worst) = (0.0_f64, 0.0_f64, sec.centroid);
            for q in &sec.corners {
                let b = alpha[0] * q[0] + alpha[1] * q[1];
                bend = bend.max(b.abs());
                let total = (sigma_axial + b).abs();
                if total > sigma {
                    sigma = total;
                    worst = [q[0] + sec.centroid[0], q[1] + sec.centroid[1]];
                }
            }
            (axial, m_perp, alpha, sigma_axial, bend, sigma, worst)
        };
        let ahead = side(true);
        let behind = side(false);
        let (axial, m_perp, alpha, sigma_axial, bend, sigma, worst) =
            if behind.5 > ahead.5 * (1.0 + 1e-9) {
                behind
            } else {
                ahead
            };
        // I and c of M c / I: about the axis of the moment, c to the furthest corner
        let (mu, mv) = (dot(m_perp, fr.u), dot(m_perp, fr.v));
        let mlen = (mu * mu + mv * mv).sqrt();
        let (i_bend, c_bend) = if mlen > 0.0 {
            let p = [-mv / mlen, mu / mlen];
            let i = sec.iuu * p[0] * p[0] + 2.0 * sec.iuv * p[0] * p[1] + sec.ivv * p[1] * p[1];
            let c = sec
                .corners
                .iter()
                .map(|q| (q[0] * p[0] + q[1] * p[1]).abs())
                .fold(0.0, f64::max);
            (i, c)
        } else {
            (sec.principal().0, 0.0)
        };
        let safety = if sigma > 0.0 {
            input.strength / sigma
        } else {
            f64::INFINITY
        };
        out.push(StationResult {
            s: st.s,
            centroid: c,
            area: sec.area,
            i_min: sec.principal().0,
            axial,
            moment: m_perp,
            sigma_axial,
            sigma_bending: bend,
            sigma,
            safety,
            worst: fr.point(st.s, worst),
            alpha,
            centroid_uv: sec.centroid,
            i_bend,
            c_bend,
        });
    }
    // deflection
    let s: Vec<f64> = input.stations.iter().map(|x| x.s).collect();
    let kappa: Vec<[f64; 2]> = out
        .iter()
        .map(|r| [-r.alpha[0] / input.e, -r.alpha[1] / input.e])
        .collect();
    let first = &input.supports[used[0]];
    let k0 = nearest(input.stations, first.s);
    let (mut w, _) = integrate(&s, &kappa, k0);
    if case != Case::Cantilever {
        let k1 = nearest(input.stations, input.supports[used[1]].s);
        let ds = s[k1] - s[k0];
        if ds.abs() > 1e-12 {
            let th = [-w[k1][0] / ds, -w[k1][1] / ds];
            for (i, wi) in w.iter_mut().enumerate() {
                for c in 0..2 {
                    wi[c] += th[c] * (s[i] - s[k0]);
                }
            }
        }
    }
    let deflection: Vec<V3> = w
        .iter()
        .map(|d| add(scale(fr.u, d[0]), scale(fr.v, d[1])))
        .collect();
    let mut max_deflection_at = 0;
    for (i, d) in deflection.iter().enumerate() {
        if norm(*d) > norm(deflection[max_deflection_at]) {
            max_deflection_at = i;
        }
    }
    let mut weakest = 0;
    for (i, r) in out.iter().enumerate() {
        if r.safety < out[weakest].safety {
            weakest = i;
        }
    }
    // the length of the column
    let span = match case {
        Case::Cantilever => input
            .loads
            .iter()
            .map(|l| (l.s - first.s).abs())
            .fold(0.0, f64::max),
        Case::SimplySupported | Case::ClampedClamped => (input.supports[used[1]].s - first.s).abs(),
    };
    let compression = out.iter().map(|r| -r.axial).fold(0.0, f64::max);
    let buckling = (compression > 0.0 && span > 0.0).then(|| {
        let k = input.k_factor.unwrap_or(case.default_k());
        let (lo, hi) = match case {
            Case::Cantilever => {
                let far = input
                    .loads
                    .iter()
                    .max_by(|a, b| (a.s - first.s).abs().total_cmp(&(b.s - first.s).abs()))
                    .map_or(first.s, |l| l.s);
                (first.s.min(far), first.s.max(far))
            }
            Case::SimplySupported | Case::ClampedClamped => (first.s, input.supports[used[1]].s),
        };
        let i_min = out
            .iter()
            .filter(|r| r.s >= lo - 1e-9 && r.s <= hi + 1e-9)
            .map(|r| r.i_min)
            .fold(f64::INFINITY, f64::min);
        let i_min = if i_min.is_finite() {
            i_min
        } else {
            out.iter().map(|r| r.i_min).fold(f64::INFINITY, f64::min)
        };
        let p_cr = std::f64::consts::PI.powi(2) * input.e * i_min / (k * span).powi(2);
        Buckling {
            k,
            length: span,
            i_min,
            p_cr,
            compression,
            safety: p_cr / compression,
        }
    });
    Ok(BeamResult {
        case,
        span,
        used,
        reactions: reacts.iter().map(|r| (r.force, r.couple)).collect(),
        max_deflection: norm(deflection[max_deflection_at]),
        max_deflection_at,
        deflection,
        stations: out,
        weakest,
        buckling,
        torsion,
        end_couples: couples,
    })
}

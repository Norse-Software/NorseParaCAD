//! Contact, second part (F17.6): bodies of different materials, gaps that close under the load,
//! weak stabilising springs, and a curved contact, each against a hand calculation written here:
//!
//! * two bars of different materials stacked end to end and pushed: in series,
//!   `w = F (L1 / (E1 A) + L2 / (E2 A))` plus the penalty layer, the same `sigma = F / A` in both.
//! * the same two bars with a gap `g` between them, the top of the upper one moved down by `d`:
//!   no force while `d < g`; then `F = (d - g) / (L1 / (E1 A) + L2 / (E2 A) + 1 / (penalty A))`.
//! * two cantilevers one above the other with a gap `g`, the upper one (steel) loaded at its tip:
//!   both deflect in the same (Timoshenko) shape `s(x)` scaled by `1 / E` (same Poisson's ratio),
//!   so they meet at the tip first and `R = (F s1 - g) / (s1 + s2)` (0 when `F s1 < g`).
//! * a body held only through a frictionless contact is not held sideways; weak stabilising
//!   springs along the faces hold it and carry next to nothing when the load is square to the
//!   joint.
//! * a steel cylinder pressed onto an aluminium block (plane strain, a quarter by symmetry):
//!   Hertz line contact, half-width `b = sqrt(4 P R / (pi E*))` and peak pressure
//!   `p0 = 2 P / (pi b)` with `1 / E* = (1 - nu1^2) / E1 + (1 - nu2^2) / E2`, P per unit length.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use sf_fem::contact::{ContactKind, find_contact};
use sf_fem::mesh::{TetMesh, box_tets};
use sf_fem::{ContactOptions, FemError, Material, Problem};

const STEEL: (f64, f64) = (210_000.0, 0.3);
const ALU: (f64, f64) = (70_000.0, 0.33);

fn mat((e, nu): (f64, f64)) -> Material {
    Material::new(e, nu).unwrap()
}

/// A T10 box `size` divided `n`, its corner at `at`.
fn block(size: [f64; 3], n: [usize; 3], at: [f64; 3]) -> TetMesh {
    let mut m = box_tets(size[0], size[1], size[2], n[0], n[1], n[2])
        .unwrap()
        .to_t10();
    for p in &mut m.nodes {
        for d in 0..3 {
            p[d] += at[d];
        }
    }
    m
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-300)
}

/// Per element the material of its body.
fn per_body(body: &[usize], mats: &[Material]) -> Vec<Material> {
    body.iter().map(|b| mats[*b]).collect()
}

/// Two bars 10 x 10, the lower (steel) from z = 0 to 50, the upper (aluminium) from `50 + gap`
/// to `100 + gap`, held in x on x = 0 and in y on y = 0 (symmetry planes), the bottom held in z;
/// `top` is either a pressure on the top face or a displacement of the top face down.
enum Top {
    Pressure(f64),
    MovedDown(f64),
}

struct Stack {
    top_w: f64,
    joint: [f64; 3],
    passes: usize,
    active: usize,
    vm_max: f64,
    /// The largest von Mises stress at the integration points.
    gauss_vm_max: f64,
    /// Half the work of the loads against the strain energy plus the springs' energy.
    work_and_energy: (f64, f64),
}

fn two_bars(gap: f64, top: Top, options: ContactOptions, penalty: f64) -> Result<Stack, FemError> {
    let lower = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
    let upper = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0, 0.0, 50.0 + gap]);
    let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
    let mut pr = Problem::new(&mesh, mat(STEEL));
    pr.set_element_materials(per_body(&body, &[mat(STEEL), mat(ALU)]))
        .unwrap();
    pr.fix(
        &mesh.nodes_where(|q| q[2].abs() < 1e-9),
        [false, false, true],
    )
    .unwrap();
    pr.fix(
        &mesh.nodes_where(|q| q[0].abs() < 1e-9),
        [true, false, false],
    )
    .unwrap();
    pr.fix(
        &mesh.nodes_where(|q| q[1].abs() < 1e-9),
        [false, true, false],
    )
    .unwrap();
    let z_top = 100.0 + gap;
    match top {
        Top::Pressure(p) => {
            let faces = mesh.faces_where(|c, n| (c[2] - z_top).abs() < 1e-9 && n[2] > 0.99);
            pr.add_pressure(&faces, p).unwrap();
        }
        Top::MovedDown(d) => {
            for n in mesh.nodes_where(|q| (q[2] - z_top).abs() < 1e-9) {
                pr.prescribe(n, 2, -d).unwrap();
            }
        }
    }
    // the search reaches over the gap
    let points = find_contact(&mesh, &body, 1.0 + 2.0 * gap);
    assert!(!points.is_empty());
    pr.add_contact_with(&points, ContactKind::Frictionless, penalty, options)
        .unwrap();
    let sol = pr.solve()?;
    let tops = mesh.nodes_where(|q| (q[2] - z_top).abs() < 1e-9);
    let top_w = tops.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tops.len() as f64;
    let c = sol.contact.clone().unwrap();
    let joint = c
        .forces
        .iter()
        .fold([0.0; 3], |a, f| [a[0] + f[0], a[1] + f[1], a[2] + f[2]]);
    let vm_max = sol
        .nodal_von_mises()
        .unwrap()
        .into_iter()
        .fold(0.0, f64::max);
    let gauss_vm_max = (0..mesh.tet_count())
        .flat_map(|t| sol.gauss_stresses(t).unwrap())
        .map(|x| x.von_mises())
        .fold(0.0, f64::max);
    let work: f64 = sol
        .load
        .iter()
        .zip(&sol.displacement)
        .map(|(f, u)| f[0] * u[0] + f[1] * u[1] + f[2] * u[2])
        .sum();
    let work_and_energy = (0.5 * work, sol.strain_energy().unwrap() + c.energy);
    Ok(Stack {
        top_w,
        joint,
        passes: c.passes,
        active: c.active.iter().filter(|a| **a).count(),
        vm_max,
        gauss_vm_max,
        work_and_energy,
    })
}

#[test]
fn two_bars_of_different_materials_shorten_in_series() {
    let (area, l, p) = (100.0, 50.0, 20.0);
    let f = p * area;
    let penalty = 1e3 * STEEL.0 / 5.0;
    let exact = -(f * l / (STEEL.0 * area) + f * l / (ALU.0 * area) + f / (penalty * area));
    let s = two_bars(0.0, Top::Pressure(p), ContactOptions::default(), penalty).unwrap();
    assert!(near(s.top_w, exact, 1e-9), "{} against {exact}", s.top_w);
    // the same stress in both, though they strain differently
    assert!(near(s.vm_max, p, 1e-7), "von Mises {}", s.vm_max);
    assert!(near(s.gauss_vm_max, p, 1e-7), "{}", s.gauss_vm_max);
    assert!(near(s.joint[2].abs(), f, 1e-9), "{:?}", s.joint);
    // each element's energy with its own material: the balance f . u / 2 holds
    let (work, energy) = s.work_and_energy;
    assert!(near(work, energy, 1e-9), "{work} against {energy}");
    // all one material (steel) would shorten less: the aluminium is three times as soft
    let one = -(2.0 * f * l / (STEEL.0 * area) + f / (penalty * area));
    assert!(s.top_w < 1.9 * one, "{} against all steel {one}", s.top_w);
}

#[test]
fn a_gap_between_two_bars_closes_once_the_top_has_moved_past_it() {
    let (area, l, gap) = (100.0, 50.0, 0.01);
    let penalty = 1e3 * STEEL.0 / 5.0;
    let closing = ContactOptions {
        close_gaps: true,
        ..Default::default()
    };
    let compliance = l / (STEEL.0 * area) + l / (ALU.0 * area) + 1.0 / (penalty * area);
    // moved down less than the gap: the faces never meet, nothing is carried
    let s = two_bars(gap, Top::MovedDown(0.6 * gap), closing, penalty).unwrap();
    assert_eq!(s.active, 0, "no point presses");
    assert!(s.joint[2].abs() < 1e-9, "{:?}", s.joint);
    assert!(s.vm_max < 1e-6, "no stress: {}", s.vm_max);
    assert_eq!(s.passes, 1, "open at the start, and they stay open");
    // moved down past the gap: F = (d - g) / compliance, the same stress in both bars
    for d in [1.5 * gap, 4.0 * gap] {
        let s = two_bars(gap, Top::MovedDown(d), closing, penalty).unwrap();
        let force = (d - gap) / compliance;
        assert!(
            near(s.joint[2].abs(), force, 1e-9),
            "moved {d}: the joint carries {:?}, wanted {force}",
            s.joint
        );
        assert!(near(s.vm_max, force / area, 1e-7), "{}", s.vm_max);
        assert_eq!(s.active, s.active.max(1));
    }
    // without closing gaps the faces count as touching from the start: no gap is subtracted
    let d = 4.0 * gap;
    let s = two_bars(gap, Top::MovedDown(d), ContactOptions::default(), penalty).unwrap();
    assert!(
        near(s.joint[2].abs(), d / compliance, 1e-9),
        "{:?}",
        s.joint
    );
}

/// Two cantilevers 200 x 20 x 5 along x, clamped at x = 0: the lower (aluminium, E/3, the same
/// Poisson's ratio as the steel) at z 0..5, the upper (steel) at z `5 + gap`..`10 + gap`, `force`
/// down on the end face of the upper one. Returns the force the upper one puts on the lower one
/// and the upper tip's deflection.
fn two_cantilevers(gap: f64, force: f64) -> (f64, f64, usize) {
    let lower = block([200.0, 20.0, 5.0], [40, 4, 2], [0.0; 3]);
    let upper = block([200.0, 20.0, 5.0], [40, 4, 2], [0.0, 0.0, 5.0 + gap]);
    let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
    let soft = (STEEL.0 / 3.0, STEEL.1);
    let mut pr = Problem::new(&mesh, mat(STEEL));
    pr.set_element_materials(per_body(&body, &[mat(soft), mat(STEEL)]))
        .unwrap();
    pr.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
        .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - 200.0).abs() < 1e-9 && n[0] > 0.99 && c[2] > 5.0);
    pr.add_traction(&end, [0.0, 0.0, -force / (20.0 * 5.0)])
        .unwrap();
    let points = find_contact(&mesh, &body, 1.5 * gap);
    let options = ContactOptions {
        close_gaps: true,
        ..Default::default()
    };
    pr.add_contact_with(
        &points,
        ContactKind::Frictionless,
        1e3 * STEEL.0 / 5.0,
        options,
    )
    .unwrap();
    let sol = pr.solve().unwrap();
    let c = sol.contact.unwrap();
    // the force on the lower body, whichever side is the slave
    let on_lower: f64 = points
        .iter()
        .zip(&c.forces)
        .map(|(p, f)| if p.slave_body == 0 { f[2] } else { -f[2] })
        .sum();
    let tip = mesh.nodes_where(|q| (q[0] - 200.0).abs() < 1e-9 && q[2] > 5.0);
    let w = -tip.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tip.len() as f64;
    (-on_lower, w, c.active.iter().filter(|a| **a).count())
}

#[test]
fn two_cantilevers_with_a_gap_meet_at_the_tip_and_share_the_load() {
    let (l, b, h, gap) = (200.0f64, 20.0f64, 5.0f64, 1.0);
    let s = |e: f64| {
        let g = e / (2.0 * (1.0 + STEEL.1));
        l.powi(3) / (3.0 * e * b * h.powi(3) / 12.0) + l / (5.0 / 6.0 * g * b * h)
    };
    let (s1, s2) = (s(STEEL.0), s(STEEL.0 / 3.0));
    // a small load: the upper tip moves less than the gap, nothing is carried
    let small = 0.5 * gap / s1;
    let (r, w, active) = two_cantilevers(gap, small);
    assert_eq!(active, 0);
    assert!(r.abs() < 1e-9, "{r}");
    assert!(
        near(w, small * s1, 0.015),
        "free tip {w} against {}",
        small * s1
    );
    // a larger load: they meet at the tip, R = (F s1 - g) / (s1 + s2)
    let f = 100.0;
    let want = (f * s1 - gap) / (s1 + s2);
    let (r, w, active) = two_cantilevers(gap, f);
    println!("R {r:.4} N against {want:.4} N; tip {w:.5} ({active} points press)");
    assert!(active > 0);
    assert!(near(r, want, 0.02), "R {r} against {want}");
    // the upper tip has come down by the gap plus the lower tip's deflection
    // (the structured T10 beams are about 0.8 % stiffer than Timoshenko, see contact.rs)
    assert!(
        near(w, gap + want * s2, 0.015),
        "{w} against {}",
        gap + want * s2
    );
}

#[test]
fn weak_stabilising_springs_hold_a_body_held_only_through_a_frictionless_contact() {
    // the upper bar is held by nothing but the contact: no symmetry planes on it
    let run = |stabilise: f64, sideways: f64| {
        let lower = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
        let upper = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0, 0.0, 50.0]);
        let lower_nodes = lower.nodes.len();
        let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
        let mut pr = Problem::new(&mesh, mat(STEEL));
        // the merged mesh has the lower bar's nodes first: only those are held
        let held = |keep: &dyn Fn([f64; 3]) -> bool| -> Vec<usize> {
            mesh.nodes_where(keep)
                .into_iter()
                .filter(|n| *n < lower_nodes)
                .collect()
        };
        pr.fix(&held(&|q| q[2].abs() < 1e-9), [false, false, true])
            .unwrap();
        pr.fix(&held(&|q| q[0].abs() < 1e-9), [true, false, false])
            .unwrap();
        pr.fix(&held(&|q| q[1].abs() < 1e-9), [false, true, false])
            .unwrap();
        let top = mesh.faces_where(|c, n| (c[2] - 100.0).abs() < 1e-9 && n[2] > 0.99);
        pr.add_pressure(&top, 20.0).unwrap();
        // a small push along x on the upper bar's side face x = 10 (pointing into it)
        let side =
            mesh.faces_where(|c, n| (c[0] - 10.0).abs() < 1e-9 && n[0] > 0.99 && c[2] > 50.0);
        pr.add_traction(&side, [-sideways / 500.0, 0.0, 0.0])
            .unwrap();
        let points = find_contact(&mesh, &body, 1.0);
        let options = ContactOptions {
            stabilise,
            ..Default::default()
        };
        pr.add_contact_with(
            &points,
            ContactKind::Frictionless,
            1e3 * STEEL.0 / 5.0,
            options,
        )?;
        pr.solve().map(|sol| {
            let tops = mesh.nodes_where(|q| (q[2] - 100.0).abs() < 1e-9);
            let w = tops.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tops.len() as f64;
            let c = sol.contact.unwrap();
            // the force on the upper bar, whichever side is the slave
            let on_upper = |v: &[[f64; 3]]| {
                let mut t = [0.0; 3];
                for (p, f) in points.iter().zip(v) {
                    let k = if p.slave_body == 1 { 1.0 } else { -1.0 };
                    for d in 0..3 {
                        t[d] += k * f[d];
                    }
                }
                t
            };
            (
                w,
                on_upper(&c.forces),
                on_upper(&c.stabilising),
                c.stabilising.len(),
            )
        })
    };
    // without them the upper bar is free sideways
    match run(0.0, 0.0) {
        Err(FemError::RigidBodyModes { piece, modes, .. }) => {
            assert_eq!(piece, 1, "the upper bar");
            assert!(
                modes.contains(&"translation along X".to_owned()),
                "{modes:?}"
            );
        }
        other => panic!("not held sideways: {other:?}"),
    }
    let (f, penalty) = (2000.0, 1e3 * STEEL.0 / 5.0);
    let exact = -(f * 100.0 / (STEEL.0 * 100.0) + f / (penalty * 100.0));
    // stiffness per area: a millionth of E over the bars' length
    let weak = 1e-6 * STEEL.0 / 100.0;
    let (w, joint, held, n) = run(weak, 0.0).unwrap();
    assert!(n > 0);
    assert!(near(w, exact, 1e-6), "{w} against {exact}");
    assert!(near(joint[2].abs(), f, 1e-6), "{joint:?}");
    // both bars swell alike: the weak springs carry next to nothing
    let len = (held[0].powi(2) + held[1].powi(2) + held[2].powi(2)).sqrt();
    assert!(len < 1e-6 * f, "the stabilising springs carry {held:?}");
    // pushed sideways by 1 N, the upper bar is held by the weak springs alone: they carry the
    // 1 N back (the frictionless joint carries nothing along x)
    let (_, joint, held, _) = run(weak, 1.0).unwrap();
    assert!(near(held[0], 1.0, 1e-6), "{held:?}");
    assert!(joint[0].abs() < 1e-9, "{joint:?}");
    assert!(matches!(run(-1.0, 0.0), Err(FemError::BadInput(_))));
}

/// A curve from 0 to `total` over `n` cells: `fine` cells of size `d`, then cells growing by a
/// constant ratio. `q` (0 to n) is the position in cells, so that midside nodes follow the same
/// smooth law.
fn graded(q: f64, n: usize, fine: usize, d: f64, total: f64) -> f64 {
    let a = fine as f64 * d;
    if q <= fine as f64 {
        return q * d;
    }
    let rest = (n - fine) as f64;
    let span = |r: f64| d * r * (r.powf(rest) - 1.0) / (r - 1.0);
    let (mut lo, mut hi) = (1.0 + 1e-9, 4.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if span(mid) < total - a {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let r = 0.5 * (lo + hi);
    a + d * r * (r.powf(q - fine as f64) - 1.0) / (r - 1.0)
}

/// A slab one element thick (`t` along z) mapped from the unit square: `map(s, u)` gives (x, y).
/// All the nodes (midside ones too) are mapped, so the elements follow curved edges.
fn mapped(n: [usize; 2], t: f64, map: impl Fn(f64, f64) -> (f64, f64)) -> TetMesh {
    let mut m = box_tets(1.0, 1.0, t, n[0], n[1], 1).unwrap().to_t10();
    for p in &mut m.nodes {
        let (x, y) = map(p[0], p[1]);
        p[0] = x;
        p[1] = y;
    }
    m
}

#[test]
fn a_cylinder_pressed_on_a_flat_block_gives_the_hertz_half_width_and_peak_pressure() {
    let (r, r_in, t) = (10.0f64, 4.0f64, 0.2);
    let quarter = std::f64::consts::FRAC_PI_2;
    // the cylinder (centre (0, R), touching y = 0 at x = 0): s along the radius (fine at the
    // outside), u along the angle from the bottom (fine near the contact); finer than the block
    // so that its points are the slave side
    let (nr, nphi) = (16, 26);
    let cylinder = mapped([nr, nphi], t, |s, u| {
        let rr = r - graded((1.0 - s) * nr as f64, nr, 6, 0.08, r - r_in);
        let phi = graded(u * nphi as f64, nphi, 13, 0.08, r * quarter) / r;
        (rr * phi.sin(), r - rr * phi.cos())
    });
    // the block below y = 0, fine near the contact
    let (w, h) = (12.0, 12.0);
    let (nx, ny) = (22, 16);
    let blockm = mapped([nx, ny], t, |s, u| {
        (
            graded(s * nx as f64, nx, 10, 0.1, w),
            -graded((1.0 - u) * ny as f64, ny, 6, 0.1, h),
        )
    });
    for m in [&cylinder, &blockm] {
        assert!((0..m.tet_count()).all(|k| m.tet_signed_volume(k) > 0.0));
    }
    let (mesh, body) = TetMesh::merged(&[blockm, cylinder]).unwrap();
    let mut pr = Problem::new(&mesh, mat(STEEL));
    pr.set_element_materials(per_body(&body, &[mat(ALU), mat(STEEL)]))
        .unwrap();
    // plane strain; symmetry on x = 0; the block's bottom held; the cylinder's inner arc moved
    // down as a rigid core
    let all: Vec<usize> = (0..mesh.nodes.len()).collect();
    pr.fix(&all, [false, false, true]).unwrap();
    pr.fix(
        &mesh.nodes_where(|q| q[0].abs() < 1e-9),
        [true, false, false],
    )
    .unwrap();
    pr.fix(
        &mesh.nodes_where(|q| (q[1] + h).abs() < 1e-9),
        [true, true, false],
    )
    .unwrap();
    let core: Vec<usize> = mesh.nodes_where(|q| {
        let rr = (q[0].powi(2) + (q[1] - r).powi(2)).sqrt();
        (rr - r_in).abs() < 1e-9
    });
    assert!(!core.is_empty());
    for &n in &core {
        pr.prescribe(n, 0, 0.0).unwrap();
        pr.prescribe(n, 1, -0.05).unwrap();
    }
    let points = find_contact(&mesh, &body, 0.2);
    assert!(
        points.iter().all(|p| p.slave_body == 1),
        "the cylinder is the slave"
    );
    let penalty = 1e3 * STEEL.0 / 0.08;
    let options = ContactOptions {
        close_gaps: true,
        ..Default::default()
    };
    pr.add_contact_with(&points, ContactKind::Frictionless, penalty, options)
        .unwrap();
    let sol = pr.solve().unwrap();
    let c = sol.contact.unwrap();
    assert!(c.settled, "{} passes", c.passes);
    // the force across (the block pushes the cylinder up) and its spread along x
    let mut total = 0.0;
    let mut second = 0.0;
    let mut widest = 0.0f64;
    for (p, f) in points.iter().zip(&c.forces) {
        let fy = f[1];
        total += fy;
        second += fy * p.at[0] * p.at[0];
        if fy > 0.0 {
            widest = widest.max(p.at[0]);
        }
    }
    // the reaction of the core balances it
    let core_reaction: f64 = core.iter().map(|n| sol.reaction[*n][1]).sum();
    assert!(
        near(-core_reaction, total, 1e-6),
        "{core_reaction} against {total}"
    );
    // Hertz, per unit length of the whole cylinder (both halves)
    let p_line = 2.0 * total / t;
    let e_star = 1.0 / ((1.0 - STEEL.1 * STEEL.1) / STEEL.0 + (1.0 - ALU.1 * ALU.1) / ALU.0);
    let b = (4.0 * p_line * r / (std::f64::consts::PI * e_star)).sqrt();
    let p0 = 2.0 * p_line / (std::f64::consts::PI * b);
    // for p0 sqrt(1 - x^2 / b^2), the mean of x^2 under the pressure is b^2 / 4
    let b_fe = 2.0 * (second / total).sqrt();
    // the pressure at a single point swings by tens of per cent around the curve (one point
    // against a quadratic face): the force over a strip of the contact divided by the strip's
    // area is the measure, against the mean of Hertz's pressure over the strip,
    // p0 / (x2 - x1) * [x / 2 sqrt(1 - x^2 / b^2) + b / 2 asin(x / b)] from x1 to x2
    let strip = |x1: f64, x2: f64| -> (f64, f64) {
        let (mut force, mut area) = (0.0, 0.0);
        for (p, f) in points.iter().zip(&c.forces) {
            if p.at[0] >= x1 && p.at[0] < x2 {
                force += f[1];
                area += p.area;
            }
        }
        let prim = |x: f64| {
            let x = x.min(b);
            0.5 * x * (1.0 - x * x / (b * b)).max(0.0).sqrt() + 0.5 * b * (x / b).asin()
        };
        (force / area, p0 * (prim(x2) - prim(x1)) / (x2 - x1))
    };
    println!(
        "P {p_line:.1} N/mm: b {b_fe:.4} (Hertz {b:.4}), widest pressing point {widest:.4}, p0 {p0:.1} MPa, {} passes",
        c.passes
    );
    assert!(
        b > 0.25 && b < 0.9,
        "the contact lies in the fine part of the meshes: b {b}"
    );
    assert!(near(b_fe, b, 0.03), "half-width {b_fe} against {b}");
    for (k, tol) in [(0, 0.05), (1, 0.05), (2, 0.08)] {
        let (x1, x2) = (k as f64 * b / 4.0, (k + 1) as f64 * b / 4.0);
        let (fe, hertz) = strip(x1, x2);
        println!("strip {x1:.3}..{x2:.3}: {fe:.1} MPa, Hertz {hertz:.1}");
        assert!(
            near(fe, hertz, tol),
            "strip {x1}..{x2}: {fe} against {hertz}"
        );
    }
    // the last pressing point is within one fine element of the edge of the contact
    assert!((widest - b).abs() < 0.1, "widest {widest} against {b}");
}

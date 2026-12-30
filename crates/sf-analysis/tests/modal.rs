#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Natural frequencies of beam and frame models (wave 6) against textbook closed forms written
//! here, independently of the code: Euler-Bernoulli beams clamped at one end, pinned at both,
//! clamped at both and free at both (`f = (beta L)^2 / (2 pi L^2) sqrt(E I / (rho A))`), the
//! first mode shape of a cantilever, the axial and torsional modes of a rod, a mass on a
//! cantilever by Rayleigh's quotient, and the sway of a portal frame with a stiff beam (column
//! stiffness 24 E I / h^3 when clamped at the foot, 6 E I / h^3 when pinned, column mass by the
//! static shape). Units: mm, MPa, g/cm^3, kg, Hz.

use sf_analysis::modal::{
    self, FIXED, FrameModel, MaterialProps, Member, ModalResult, ModeKind, Options, PINNED,
    SectionProps, Spring,
};
use std::f64::consts::PI;

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const RHO: f64 = 7.85; // g/cm^3
const RHO_T: f64 = 7.85e-9; // t/mm^3

fn steel() -> MaterialProps {
    MaterialProps {
        e: E,
        g: E / (2.0 * (1.0 + NU)),
        density: RHO,
    }
}

/// A straight beam along x from 0 to `l`: one member cut into `n` elements.
fn beam(l: f64, s: SectionProps, n: usize) -> FrameModel {
    FrameModel {
        nodes: vec![[0.0, 0.0, 0.0], [l, 0.0, 0.0]],
        members: vec![Member {
            a: 0,
            b: 1,
            section: s,
            material: steel(),
            up: None,
            elements: Some(n),
        }],
        ..FrameModel::default()
    }
}

fn run(m: &FrameModel, modes: usize) -> ModalResult {
    modal::solve(
        m,
        &Options {
            elements_per_member: 8,
            modes,
        },
    )
    .unwrap()
}

fn close(got: f64, want: f64, rel: f64) -> bool {
    (got - want).abs() <= rel * want.abs()
}

/// `(beta L)^2 / (2 pi L^2) sqrt(E I / (rho A))`.
fn euler_bernoulli(beta_l: f64, l: f64, i: f64, a: f64) -> f64 {
    beta_l * beta_l / (2.0 * PI * l * l) * (E * i / (RHO_T * a)).sqrt()
}

// a 1000 x 20 (wide, y) x 10 (high, z) steel bar: I about y = 20 * 10^3 / 12, about z four
// times as much, so the sideways modes are at twice the upright ones
const L: f64 = 1000.0;
const B: f64 = 20.0;
const H: f64 = 10.0;

fn section() -> SectionProps {
    SectionProps::rect(B, H)
}

#[test]
fn a_cantilever_has_the_three_textbook_bending_frequencies_in_both_directions() {
    let mut m = beam(L, section(), 16);
    m.restraints.push((0, FIXED));
    let r = run(&m, 6);
    let (a, iy, iz) = (B * H, B * H.powi(3) / 12.0, H * B.powi(3) / 12.0);
    // beta L of a cantilever: 1.87510, 4.69409, 7.85476
    let up = [1.875_104, 4.694_091, 7.854_757].map(|bl| euler_bernoulli(bl, L, iy, a));
    let side = [1.875_104, 4.694_091].map(|bl| euler_bernoulli(bl, L, iz, a));
    let mut want = [up[0], side[0], up[1], side[1], up[2]];
    want.sort_by(f64::total_cmp);
    for (k, w) in want.iter().enumerate() {
        let got = r.modes[k].frequency_hz;
        assert!(close(got, *w, 1e-3), "mode {k}: {got} Hz, want {w} Hz");
        assert_eq!(r.modes[k].kind, ModeKind::Bending);
    }
    // the first mode moves up (z), the second sideways (y)
    let tip = &r.modes[0].shape[1];
    assert!(
        (tip[2].abs() - 1.0).abs() < 1e-9 && tip[1].abs() < 1e-6,
        "{tip:?}"
    );
    let tip = &r.modes[1].shape[1];
    assert!(
        (tip[1].abs() - 1.0).abs() < 1e-9 && tip[2].abs() < 1e-6,
        "{tip:?}"
    );
    assert_eq!(r.rigid_modes, 0);
    // the bar's mass: 1000 x 20 x 10 mm^3 of steel
    assert!(close(r.total_mass_kg, L * B * H * RHO * 1e-6, 1e-12));
}

#[test]
fn the_first_mode_shape_of_a_cantilever_is_the_textbook_curve() {
    let mut m = beam(L, section(), 20);
    m.restraints.push((0, FIXED));
    let r = run(&m, 1);
    let bl: f64 = 1.875_104;
    let sigma = (bl.cosh() + bl.cos()) / (bl.sinh() + bl.sin());
    let curve = |x: f64| {
        let b = bl * x / L;
        b.cosh() - b.cos() - sigma * (b.sinh() - b.sin())
    };
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (p, s) in r.mesh_nodes.iter().zip(&r.modes[0].shape) {
        let (a, b) = (curve(p[0]), s[2]);
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    let mac = ab * ab / (aa * bb);
    assert!(mac > 0.999_99, "modal assurance {mac}");
    // the largest movement is at the free end and is +1
    let tip = r
        .mesh_nodes
        .iter()
        .position(|p| (p[0] - L).abs() < 1e-9)
        .unwrap();
    assert!((r.modes[0].shape[tip][2] - 1.0).abs() < 1e-9);
}

#[test]
fn a_beam_pinned_at_both_ends_has_n_squared_pi_over_2_l_squared() {
    let mut m = beam(L, section(), 16);
    m.restraints
        .push((0, [true, true, true, true, false, false]));
    m.restraints.push((1, PINNED));
    let r = run(&m, 5);
    let (a, iy, iz) = (B * H, B * H.powi(3) / 12.0, H * B.powi(3) / 12.0);
    let f = |n: f64, i: f64| n * n * PI / (2.0 * L * L) * (E * i / (RHO_T * a)).sqrt();
    let mut want = [f(1.0, iy), f(1.0, iz), f(2.0, iy), f(2.0, iz), f(3.0, iy)];
    want.sort_by(f64::total_cmp);
    for (k, w) in want.iter().enumerate() {
        let got = r.modes[k].frequency_hz;
        assert!(close(got, *w, 1e-3), "mode {k}: {got} Hz, want {w} Hz");
    }
    // the first shape is a half sine: the middle moves most
    let mid = r
        .mesh_nodes
        .iter()
        .position(|p| (p[0] - 0.5 * L).abs() < 1e-9)
        .unwrap();
    assert!((r.modes[0].shape[mid][2].abs() - 1.0).abs() < 1e-6);
}

#[test]
fn clamped_at_both_ends_and_free_at_both_have_beta_l_4_73() {
    let a = B * H;
    let iy = B * H.powi(3) / 12.0;
    let want = euler_bernoulli(4.730_041, L, iy, a);
    let mut m = beam(L, section(), 16);
    m.restraints.push((0, FIXED));
    m.restraints.push((1, FIXED));
    let r = run(&m, 1);
    assert!(
        close(r.modes[0].frequency_hz, want, 1e-3),
        "{}",
        r.modes[0].frequency_hz
    );
    // free at both ends: the same first frequency, after six rigid-body modes
    let m = beam(L, section(), 16);
    let r = run(&m, 1);
    assert_eq!(r.rigid_modes, 6, "{:?}", r.warnings);
    assert!(
        close(r.modes[0].frequency_hz, want, 1e-3),
        "{}",
        r.modes[0].frequency_hz
    );
    assert!(!r.warnings.is_empty());
}

#[test]
fn a_rod_has_its_axial_and_torsional_modes_at_c_over_4l() {
    // a round rod 500 long, d = 10, clamped at one end
    let (l, d) = (500.0, 10.0);
    let mut m = beam(l, SectionProps::circle(d), 40);
    m.restraints.push((0, FIXED));
    let r = run(&m, 50);
    let axial = r.modes.iter().find(|x| x.kind == ModeKind::Axial).unwrap();
    let torsion = r
        .modes
        .iter()
        .find(|x| x.kind == ModeKind::Torsion)
        .unwrap();
    // u'' = (rho / E) u_tt, fixed-free: f = (2n - 1) / (4 l) sqrt(E / rho)
    let fa = (E / RHO_T).sqrt() / (4.0 * l);
    // a round bar: J = Ip, f = sqrt(G / rho) / (4 l)
    let ft = (E / (2.0 * (1.0 + NU)) / RHO_T).sqrt() / (4.0 * l);
    assert!(
        close(axial.frequency_hz, fa, 2e-3),
        "{} vs {fa}",
        axial.frequency_hz
    );
    assert!(
        close(torsion.frequency_hz, ft, 2e-3),
        "{} vs {ft}",
        torsion.frequency_hz
    );
    // the axial mode carries mass along x only, the torsional one none
    assert!(axial.effective_mass_kg[0] > 0.5 * r.total_mass_kg);
    assert!(axial.effective_mass_kg[1] < 1e-9 && axial.effective_mass_kg[2] < 1e-9);
    assert!(torsion.effective_mass_kg.iter().all(|x| *x < 1e-9));
}

#[test]
fn a_mass_on_a_cantilever_follows_rayleigh_with_33_140_of_the_beam() {
    let (l, d, tip_kg) = (800.0, 20.0, 5.0);
    let s = SectionProps::circle(d);
    let mut m = beam(l, s, 12);
    m.restraints.push((0, FIXED));
    m.masses.push((1, tip_kg));
    let r = run(&m, 1);
    let i = PI * d.powi(4) / 64.0;
    let beam_t = RHO_T * PI * d * d / 4.0 * l;
    let k = 3.0 * E * i / l.powi(3); // N/mm
    let mass_t = tip_kg * 1e-3 + 33.0 / 140.0 * beam_t;
    let want = (k / mass_t).sqrt() / (2.0 * PI);
    // Rayleigh's quotient with the static shape is an upper bound, and close
    let got = r.modes[0].frequency_hz;
    assert!(
        got <= want * (1.0 + 1e-6) && close(got, want, 2e-3),
        "{got} vs {want}"
    );
    // most of the moving mass takes part in this mode
    let eff = r.modes[0].effective_mass_kg;
    let moving = eff[0].max(eff[1]).max(eff[2]);
    assert!(moving > tip_kg && moving < tip_kg + beam_t * 1e3, "{eff:?}");
}

/// A portal frame in the x z plane: two columns `h` high at x = 0 and x = `w`, a beam across
/// their tops with point masses on it, both feet held by `foot`.
fn portal(h: f64, w: f64, col: SectionProps, top_kg: f64, foot: [bool; 6]) -> FrameModel {
    let stiff = SectionProps {
        area: 1e5,
        iy: 1e12,
        iz: 1e12,
        j: 1e12,
    };
    let light = MaterialProps {
        density: 1e-6,
        ..steel()
    };
    FrameModel {
        nodes: vec![[0.0, 0.0, 0.0], [0.0, 0.0, h], [w, 0.0, h], [w, 0.0, 0.0]],
        members: vec![
            Member {
                a: 0,
                b: 1,
                section: col,
                material: steel(),
                up: None,
                elements: Some(12),
            },
            Member {
                a: 1,
                b: 2,
                section: stiff,
                material: light,
                up: None,
                elements: Some(4),
            },
            Member {
                a: 3,
                b: 2,
                section: col,
                material: steel(),
                up: None,
                elements: Some(12),
            },
        ],
        restraints: vec![(0, foot), (3, foot)],
        springs: vec![],
        masses: vec![(1, 0.5 * top_kg), (2, 0.5 * top_kg)],
    }
}

#[test]
fn a_portal_frame_sways_at_the_shear_building_frequency() {
    let (h, w, top) = (3000.0, 4000.0, 1000.0);
    // a 100 x 100 x 5 square tube
    let col = SectionProps::rect_tube(100.0, 100.0, 5.0);
    let i = (100f64.powi(4) - 90f64.powi(4)) / 12.0;
    let col_t = RHO_T * (100.0 * 100.0 - 90.0 * 90.0) * h;
    for (foot, k_each, share) in [
        // clamped foot, top held from turning by the stiff beam: 12 E I / h^3, shape 3x^2 - 2x^3
        (FIXED, 12.0 * E * i / h.powi(3), 13.0 / 35.0),
        // pinned foot: 3 E I / h^3; the column bends as a cantilever clamped at the moving top,
        // g = (3s^2 - s^3) / 2 from the top, so it moves 1 - g: the integral of (1 - g)^2 is
        // 1 - 2 (3/8) + 33/140 = 17/35
        (PINNED, 3.0 * E * i / h.powi(3), 17.0 / 35.0),
    ] {
        let m = portal(h, w, col, top, foot);
        let r = run(&m, 4);
        let mass_t = top * 1e-3 + 2.0 * share * col_t;
        let want = (2.0 * k_each / mass_t).sqrt() / (2.0 * PI);
        // the sway along x: the mode where most of the mass moves along x
        let sway = r
            .modes
            .iter()
            .find(|x| x.effective_mass_kg[0] > 0.9 * top)
            .unwrap_or_else(|| panic!("no sway mode along x: {:?}", r.modes));
        let got = sway.frequency_hz;
        assert!(close(got, want, 3e-3), "{foot:?}: {got} Hz, want {want} Hz");
        // the beam's two ends move along x together
        let (a, b) = (sway.shape[1][0], sway.shape[2][0]);
        assert!(close(a, b, 1e-3), "{a} {b}");
    }
}

#[test]
fn a_spring_and_a_mass_alone_give_sqrt_k_over_m() {
    // a very light, very stiff link from a held node to a mass on a spring along y
    let stiff = SectionProps {
        area: 1e6,
        iy: 1e12,
        iz: 1e12,
        j: 1e12,
    };
    let light = MaterialProps {
        density: 1e-9,
        ..steel()
    };
    let m = FrameModel {
        nodes: vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
        members: vec![Member {
            a: 0,
            b: 1,
            section: stiff,
            material: light,
            up: None,
            elements: Some(1),
        }],
        restraints: vec![(0, [true, false, true, true, true, true])],
        springs: vec![Spring {
            node: 0,
            rotational: false,
            direction: [0.0, 1.0, 0.0],
            stiffness: 50.0,
        }],
        masses: vec![(1, 2.0)],
    };
    let r = run(&m, 1);
    // 50 N/mm = 50000 N/m on 2 kg
    let want = (50_000.0f64 / 2.0).sqrt() / (2.0 * PI);
    assert!(
        close(r.modes[0].frequency_hz, want, 1e-4),
        "{}",
        r.modes[0].frequency_hz
    );
}

#[test]
fn a_bad_model_is_refused_with_a_reason() {
    let mut m = beam(L, section(), 4);
    m.members[0].b = 7;
    assert!(
        modal::solve(&m, &Options::default())
            .unwrap_err()
            .contains("node")
    );
    let mut m = beam(L, section(), 4);
    m.nodes[1] = [0.0, 0.0, 0.0];
    assert!(
        modal::solve(&m, &Options::default())
            .unwrap_err()
            .contains("no length")
    );
    let mut m = beam(L, section(), 4);
    m.members[0].section.area = 0.0;
    assert!(modal::solve(&m, &Options::default()).is_err());
}

#[test]
fn the_standard_sections_have_their_handbook_properties() {
    let r = SectionProps::rect(30.0, 60.0);
    assert!(close(r.area, 1800.0, 1e-12));
    assert!(close(r.iy, 30.0 * 216_000.0 / 12.0, 1e-12));
    assert!(close(r.iz, 60.0 * 27_000.0 / 12.0, 1e-12));
    // h / b = 2: J = 0.229 a b^3 (Roark, table for a rectangle; 0.2287 there)
    assert!(close(r.j, 0.2287 * 60.0 * 27_000.0, 3e-3), "{}", r.j);
    let c = SectionProps::circle(20.0);
    assert!(close(c.iy, PI * 20f64.powi(4) / 64.0, 1e-12));
    assert!(close(c.j, PI * 20f64.powi(4) / 32.0, 1e-12));
    let t = SectionProps::tube(60.0, 5.0);
    assert!(close(t.area, PI / 4.0 * (3600.0 - 2500.0), 1e-12));
    let ib = SectionProps::i_beam(100.0, 200.0, 8.5, 5.6);
    // flanges 100 x 8.5 at +-95.75 plus a 183 x 5.6 web
    let iy = 2.0 * (100.0 * 8.5f64.powi(3) / 12.0 + 100.0 * 8.5 * 95.75f64.powi(2))
        + 5.6 * 183f64.powi(3) / 12.0;
    assert!(close(ib.iy, iy, 1e-9), "{} vs {iy}", ib.iy);
    // a circle: Saint-Venant's estimate is exact
    let e = SectionProps::solid_estimate(c.area, c.iy, c.iz);
    assert!(close(e.j, c.j, 1e-12));
}

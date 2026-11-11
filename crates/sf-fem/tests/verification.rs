//! Exact verification: the patch test, a bar in uniaxial tension, equilibrium, energy, and the
//! error for a body that is not held. The expected values are worked out here from the elasticity
//! formulas, not taken from the library.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::close;
use sf_fem::mesh::{TetMesh, box_tets};
use sf_fem::{FemError, Material, Problem, Stress};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

/// Stress of a strain by Hooke's law, written out: `sigma = lambda tr(eps) I + 2 mu eps`
/// (tensor strain; engineering shear `gamma = 2 eps`).
fn hooke(eps: [[f64; 3]; 3]) -> [f64; 6] {
    let lambda = E * NU / ((1.0 + NU) * (1.0 - 2.0 * NU));
    let mu = E / (2.0 * (1.0 + NU));
    let tr = eps[0][0] + eps[1][1] + eps[2][2];
    [
        lambda * tr + 2.0 * mu * eps[0][0],
        lambda * tr + 2.0 * mu * eps[1][1],
        lambda * tr + 2.0 * mu * eps[2][2],
        2.0 * mu * eps[0][1],
        2.0 * mu * eps[1][2],
        2.0 * mu * eps[2][0],
    ]
}

/// A unit cube mesh with its interior nodes moved off the grid (a distorted patch).
fn distorted_cube() -> TetMesh {
    let mut mesh = box_tets(1.0, 1.0, 1.0, 3, 3, 3).unwrap();
    for (n, p) in mesh.nodes.iter_mut().enumerate() {
        let interior = p.iter().all(|&c| c > 1e-9 && c < 1.0 - 1e-9);
        if interior {
            let k = n as f64;
            p[0] += 0.06 * (1.7 * k).sin();
            p[1] += 0.05 * (2.3 * k).cos();
            p[2] += 0.04 * (0.9 * k + 1.0).sin();
        }
    }
    mesh
}

fn patch_test(mesh: &TetMesh) {
    // u = A x + b with a general (not symmetric) A: a strain plus a small rotation
    let a = [
        [1.0e-3, 2.0e-4, -3.0e-4],
        [-1.0e-4, -5.0e-4, 4.0e-4],
        [2.5e-4, 1.5e-4, 7.0e-4],
    ];
    let b = [0.01, -0.02, 0.005];
    let exact = |p: [f64; 3]| -> [f64; 3] {
        let mut u = b;
        for (i, ui) in u.iter_mut().enumerate() {
            for (j, pj) in p.iter().enumerate() {
                *ui += a[i][j] * pj;
            }
        }
        u
    };
    let material = Material::new(E, NU).unwrap();
    let mut problem = Problem::new(mesh, material);
    let on_boundary = |p: [f64; 3]| p.iter().any(|&c| c.abs() < 1e-9 || (c - 1.0).abs() < 1e-9);
    let boundary = mesh.nodes_where(on_boundary);
    assert!(
        boundary.len() < mesh.nodes.len(),
        "the patch has interior nodes"
    );
    for &n in &boundary {
        let u = exact(mesh.nodes[n]);
        for (c, v) in u.iter().enumerate() {
            problem.prescribe(n, c, *v).unwrap();
        }
    }
    let solution = problem.solve().unwrap();
    for (n, p) in mesh.nodes.iter().enumerate() {
        let u = exact(*p);
        for c in 0..3 {
            assert!(
                (solution.displacement[n][c] - u[c]).abs() < 1e-9 * 1e-3,
                "node {n} component {c}: {} vs {}",
                solution.displacement[n][c],
                u[c]
            );
        }
    }
    let mut eps = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            eps[i][j] = 0.5 * (a[i][j] + a[j][i]);
        }
    }
    let expected = hooke(eps);
    let scale = expected.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for t in 0..mesh.tet_count() {
        for s in solution.gauss_stresses(t).unwrap() {
            for k in 0..6 {
                assert!(
                    (s.0[k] - expected[k]).abs() < 1e-9 * scale,
                    "tet {t} stress {k}: {} vs {}",
                    s.0[k],
                    expected[k]
                );
            }
        }
    }
    for s in solution.nodal_stresses().unwrap() {
        for k in 0..6 {
            assert!((s.0[k] - expected[k]).abs() < 1e-9 * scale);
        }
    }
}

#[test]
fn patch_test_t4() {
    patch_test(&distorted_cube());
}

#[test]
fn patch_test_t10() {
    patch_test(&distorted_cube().to_t10());
}

/// A bar 100 x 10 x 10 pulled along x by 1000 N, held on three symmetry planes so it can
/// contract freely: the exact solution is linear, and both element kinds reproduce it.
fn bar(t10: bool) {
    let (l, w, h, f) = (100.0, 10.0, 10.0, 1000.0);
    let area = w * h;
    let mut mesh = box_tets(l, w, h, 10, 2, 2).unwrap();
    if t10 {
        mesh = mesh.to_t10();
    }
    let material = Material::new(E, NU).unwrap();
    let mut problem = Problem::new(&mesh, material);
    problem
        .fix(
            &mesh.nodes_where(|p| p[0].abs() < 1e-9),
            [true, false, false],
        )
        .unwrap();
    problem
        .fix(
            &mesh.nodes_where(|p| p[1].abs() < 1e-9),
            [false, true, false],
        )
        .unwrap();
    problem
        .fix(
            &mesh.nodes_where(|p| p[2].abs() < 1e-9),
            [false, false, true],
        )
        .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - l).abs() < 1e-9 && n[0] > 0.99);
    assert_eq!(
        end.len(),
        2 * 2 * 2,
        "two triangles per grid square on the end"
    );
    problem.add_traction(&end, [f / area, 0.0, 0.0]).unwrap();
    let s = problem.solve().unwrap();

    let sigma = f / area;
    let elongation = f * l / (E * area);
    for (n, p) in mesh.nodes.iter().enumerate() {
        let u = s.displacement[n];
        // u = sigma/E x, v = -nu sigma/E y, w = -nu sigma/E z
        assert!((u[0] - sigma / E * p[0]).abs() < 1e-12, "node {n}");
        assert!((u[1] + NU * sigma / E * p[1]).abs() < 1e-12, "node {n}");
        assert!((u[2] + NU * sigma / E * p[2]).abs() < 1e-12, "node {n}");
        if (p[0] - l).abs() < 1e-9 {
            assert!(close(u[0], elongation, 1e-9));
        }
    }
    for t in 0..mesh.tet_count() {
        for st in s.gauss_stresses(t).unwrap() {
            assert!(close(st.0[0], sigma, 1e-9), "sigma_xx {}", st.0[0]);
            for k in 1..6 {
                assert!(st.0[k].abs() < 1e-9 * sigma);
            }
            // uniaxial: von Mises equals the axial stress
            assert!(close(st.von_mises(), sigma, 1e-9));
        }
    }
    // the reactions balance the pull
    let (load, reaction) = s.load_and_reaction_totals();
    assert!(close(load[0], f, 1e-12));
    assert!(close(reaction[0], -f, 1e-9), "reaction {reaction:?}");
    assert!(reaction[1].abs() < 1e-9 && reaction[2].abs() < 1e-9);
    // energy: W = 1/2 F delta = 1/2 sigma^2 / E V
    let work = 0.5 * f * elongation;
    assert!(close(s.strain_energy().unwrap(), work, 1e-9));
    assert!(close(work, 0.5 * sigma * sigma / E * l * area, 1e-12));
}

#[test]
fn bar_in_tension_t4() {
    bar(false);
}

#[test]
fn bar_in_tension_t10() {
    bar(true);
}

#[test]
fn von_mises_of_known_states() {
    // pure shear tau: sqrt(3) tau; equal triaxial: 0; uniaxial: |sigma|
    assert!(close(
        Stress([0.0, 0.0, 0.0, 10.0, 0.0, 0.0]).von_mises(),
        3f64.sqrt() * 10.0,
        1e-12
    ));
    assert!(close(
        Stress([0.0, 0.0, 0.0, 0.0, 0.0, 4.0]).von_mises(),
        3f64.sqrt() * 4.0,
        1e-12
    ));
    assert!(Stress([5.0, 5.0, 5.0, 0.0, 0.0, 0.0]).von_mises() < 1e-12);
    assert!(close(
        Stress([0.0, -7.0, 0.0, 0.0, 0.0, 0.0]).von_mises(),
        7.0,
        1e-12
    ));
    // plane stress sx = 100, sy = 50: sqrt(sx^2 - sx sy + sy^2)
    let expected: f64 = (100.0f64 * 100.0 - 100.0 * 50.0 + 50.0 * 50.0).sqrt();
    assert!(close(
        Stress([100.0, 50.0, 0.0, 0.0, 0.0, 0.0]).von_mises(),
        expected,
        1e-12
    ));
}

/// A block on the ground under its own weight plus a sideways point force and a pressure on a
/// side: the reactions balance every load, and the work of the loads equals the strain energy.
fn equilibrium(t10: bool) {
    let mut mesh = box_tets(40.0, 20.0, 30.0, 4, 2, 3).unwrap();
    if t10 {
        mesh = mesh.to_t10();
    }
    let material = Material::new(70_000.0, 0.33).unwrap();
    let mut problem = Problem::new(&mesh, material);
    problem
        .fix(&mesh.nodes_where(|p| p[2].abs() < 1e-9), [true, true, true])
        .unwrap();
    let density = 2.7e-9; // t/mm^3
    let g = [0.0, 0.0, -9810.0]; // mm/s^2
    problem.add_gravity(density, g).unwrap();
    let corner = mesh.nodes_where(|p| {
        (p[0] - 40.0).abs() < 1e-9 && (p[1] - 20.0).abs() < 1e-9 && (p[2] - 30.0).abs() < 1e-9
    })[0];
    problem.add_point_force(corner, [15.0, -5.0, 2.0]).unwrap();
    let side = mesh.faces_where(|_, n| n[0] < -0.99);
    problem.add_pressure(&side, 0.1).unwrap();
    // the consistent loads add up to the totals worked out by hand
    let weight = density * g[2] * 40.0 * 20.0 * 30.0;
    let push = 0.1 * 20.0 * 30.0; // pressure on the x = 0 side pushes towards +x
    let s = problem.solve().unwrap();
    let (load, reaction) = s.load_and_reaction_totals();
    let expected = [15.0 + push, -5.0, 2.0 + weight];
    for d in 0..3 {
        assert!(
            close(load[d], expected[d], 1e-9),
            "load {load:?} vs {expected:?}"
        );
        assert!(
            (reaction[d] + load[d]).abs() < 1e-9 * 100.0,
            "reaction {reaction:?}"
        );
    }
    // the work of the loads (supports do no work: they do not move) equals the strain energy
    let work: f64 = 0.5
        * s.load
            .iter()
            .zip(&s.displacement)
            .map(|(f, u)| f[0] * u[0] + f[1] * u[1] + f[2] * u[2])
            .sum::<f64>();
    let energy = s.strain_energy().unwrap();
    assert!(work > 0.0);
    assert!(close(work, energy, 1e-9), "work {work} vs energy {energy}");
    assert!(s.residual < 1e-10);
}

#[test]
fn equilibrium_and_energy_t4() {
    equilibrium(false);
}

#[test]
fn equilibrium_and_energy_t10() {
    equilibrium(true);
}

#[test]
fn consistent_body_force_shares_of_one_t10() {
    // one straight-sided T10: corners get -V/20, midside nodes V/5 (sum V)
    let mesh = box_tets(1.0, 1.0, 1.0, 1, 1, 1).unwrap().to_t10();
    let mut problem = Problem::new(&mesh, Material::new(E, NU).unwrap());
    problem.add_body_force([0.0, 0.0, 1.0]).unwrap();
    // node shares summed over the six tets: check a corner used by one tet only
    let per_tet_volume = 1.0 / 6.0;
    let mut uses = vec![0usize; mesh.nodes.len()];
    let mut corner_uses = vec![0usize; mesh.nodes.len()];
    let mut mid_uses = vec![0usize; mesh.nodes.len()];
    for t in 0..mesh.tet_count() {
        for (k, &n) in mesh.tet(t).iter().enumerate() {
            uses[n] += 1;
            if k < 4 {
                corner_uses[n] += 1;
            } else {
                mid_uses[n] += 1;
            }
        }
    }
    for n in 0..mesh.nodes.len() {
        let expected =
            per_tet_volume * (-(corner_uses[n] as f64) / 20.0 + mid_uses[n] as f64 / 5.0);
        assert!(
            (problem.load()[3 * n + 2] - expected).abs() < 1e-12,
            "node {n}"
        );
    }
    let total: f64 = (0..mesh.nodes.len())
        .map(|n| problem.load()[3 * n + 2])
        .sum();
    assert!(close(total, 1.0, 1e-12));
}

#[test]
fn a_body_that_is_not_held_is_refused_with_its_free_motions() {
    let mesh = box_tets(10.0, 2.0, 2.0, 5, 1, 1).unwrap().to_t10();
    let material = Material::new(E, NU).unwrap();
    // nothing held: six free motions
    let problem = Problem::new(&mesh, material);
    match problem.solve() {
        Err(FemError::RigidBodyModes { modes, piece, .. }) => {
            assert_eq!(piece, 0);
            assert_eq!(modes.len(), 6, "{modes:?}");
        }
        other => panic!("expected RigidBodyModes, got {other:?}"),
    }
    // only the x component held on one end: free along Y and Z and about X
    let mut problem = Problem::new(&mesh, material);
    problem
        .fix(
            &mesh.nodes_where(|p| p[0].abs() < 1e-9),
            [true, false, false],
        )
        .unwrap();
    let err = problem.solve().unwrap_err();
    let FemError::RigidBodyModes { ref modes, .. } = err else {
        panic!("expected RigidBodyModes, got {err:?}");
    };
    assert_eq!(modes.len(), 3, "{modes:?}");
    let text = err.to_string();
    assert!(text.contains("not held"), "{text}");
    for word in [
        "translation along Y",
        "translation along Z",
        "rotation about X",
    ] {
        assert!(
            modes.iter().any(|m| m == word),
            "{word} missing in {modes:?}"
        );
    }
    // a single node held in all directions still lets the body turn about it
    let mut problem = Problem::new(&mesh, material);
    problem.fix(&[0], [true, true, true]).unwrap();
    let err = problem.solve().unwrap_err();
    assert!(matches!(err, FemError::RigidBodyModes { ref modes, .. } if modes.len() == 3));
    // one end clamped: solves
    let mut problem = Problem::new(&mesh, material);
    problem
        .fix(&mesh.nodes_where(|p| p[0].abs() < 1e-9), [true, true, true])
        .unwrap();
    assert!(problem.solve().is_ok());
}

#[test]
fn two_separate_pieces_are_each_checked() {
    // two boxes side by side that share no node; only the first is held
    let a = box_tets(1.0, 1.0, 1.0, 1, 1, 1).unwrap();
    let mut nodes = a.nodes.clone();
    let offset = nodes.len();
    nodes.extend(a.nodes.iter().map(|p| [p[0] + 2.0, p[1], p[2]]));
    let mut conn = a.conn.clone();
    conn.extend(a.conn.iter().map(|n| n + offset));
    let mesh = TetMesh::new(nodes, a.kind, conn).unwrap();
    let mut problem = Problem::new(&mesh, Material::new(E, NU).unwrap());
    problem
        .fix(&mesh.nodes_where(|p| p[0].abs() < 1e-9), [true, true, true])
        .unwrap();
    match problem.solve() {
        Err(FemError::RigidBodyModes { piece, modes, .. }) => {
            assert_eq!(piece, 1);
            assert_eq!(modes.len(), 6);
        }
        other => panic!("expected the second piece to be free, got {other:?}"),
    }
}

#[test]
fn bad_material_and_inverted_elements_are_refused() {
    assert!(Material::new(-1.0, 0.3).is_err());
    assert!(Material::new(1.0, 0.5).is_err());
    let mut mesh = box_tets(1.0, 1.0, 1.0, 1, 1, 1).unwrap();
    mesh.conn.swap(1, 2); // turn the first tetrahedron inside out
    let mut problem = Problem::new(&mesh, Material::new(E, NU).unwrap());
    problem
        .fix(&mesh.nodes_where(|p| p[2].abs() < 1e-9), [true, true, true])
        .unwrap();
    assert!(matches!(
        problem.solve(),
        Err(FemError::Inverted { element: 0, .. })
    ));
}

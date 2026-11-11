//! The solver's results kept to the last digits that matter (wave 2B, speed work).
//!
//! The numbers below were written down from the solver **as it was before** the assembly was
//! made faster (parallel element stiffness, a scatter map reused for the matrix, the stresses
//! from cached gradients): the same meshes, supports and loads must give the same results to
//! `1e-9` relative. Each case reduces the full fields (every displacement component, every nodal
//! von Mises stress, every reaction) to weighted sums, so a change in any one value shows.
//!
//! The cases: the structured plate with a hole of `bending.rs` (the Kt benchmark of
//! `docs/ANALYSIS.md`, 8 divisions per 45 degrees, T10 with the hole's nodes on the circle), a
//! committed Netgen mesh of the plate 100 x 50 x 5 (3-2-1 support, tension and gravity) and a T10
//! cantilever with a prescribed displacement (the right-hand side of the held components).
// (the numbers are the exact printouts of the old results, all their digits kept on purpose)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::excessive_precision)]

mod common;

use std::path::Path;

use common::HolePlate;
use sf_fem::mesh::TetMesh;
use sf_fem::netgen::read_netgen_file;
use sf_fem::{Material, Problem, Solution, box_tets};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

/// What one solve is reduced to: sums over the whole fields with weights that change from one
/// entry to the next, the strain energy and the largest values.
#[derive(Debug, Clone, Copy)]
struct Print {
    /// `sum u_i w_i` over every displacement component, `w_i = (i mod 13) - 6`.
    u_weighted: f64,
    /// `sum |u_i|`.
    u_abs: f64,
    /// The largest displacement length.
    u_max: f64,
    /// `sum vm_n w_n` over the nodal von Mises stresses.
    vm_weighted: f64,
    /// The largest nodal von Mises stress.
    vm_max: f64,
    /// `sum |r_i|` over the reactions.
    reaction_abs: f64,
    /// The strain energy.
    energy: f64,
}

fn weight(i: usize) -> f64 {
    (i % 13) as f64 - 6.0
}

fn print_of(s: &Solution<'_>) -> Print {
    let u: Vec<f64> = s.displacement.iter().flatten().copied().collect();
    let vm = s.nodal_von_mises().unwrap();
    let r: Vec<f64> = s.reaction.iter().flatten().copied().collect();
    Print {
        u_weighted: u.iter().enumerate().map(|(i, x)| x * weight(i)).sum(),
        u_abs: u.iter().map(|x| x.abs()).sum(),
        u_max: s.max_displacement().0,
        vm_weighted: vm.iter().enumerate().map(|(i, x)| x * weight(i)).sum(),
        vm_max: vm.iter().copied().fold(0.0, f64::max),
        reaction_abs: r.iter().map(|x| x.abs()).sum(),
        energy: s.strain_energy().unwrap(),
    }
}

/// Every number of `got` against `want`: within `1e-9` of the field's own size (a weighted sum is
/// compared with the sum of the absolute values, so a sum that nearly cancels is not held to more
/// digits than the field has).
fn assert_agrees(name: &str, got: Print, want: Print, vm_abs: f64) {
    let close = |what: &str, a: f64, b: f64, scale: f64| {
        assert!(
            (a - b).abs() <= 1e-9 * scale.abs().max(1e-300),
            "{name}: {what} {a:.17e} differs from {b:.17e} (relative {:e})",
            (a - b).abs() / scale.abs().max(1e-300)
        );
    };
    close(
        "u_weighted",
        got.u_weighted,
        want.u_weighted,
        6.0 * want.u_abs,
    );
    close("u_abs", got.u_abs, want.u_abs, want.u_abs);
    close("u_max", got.u_max, want.u_max, want.u_max);
    close(
        "vm_weighted",
        got.vm_weighted,
        want.vm_weighted,
        6.0 * vm_abs,
    );
    close("vm_max", got.vm_max, want.vm_max, want.vm_max);
    close(
        "reaction_abs",
        got.reaction_abs,
        want.reaction_abs,
        want.reaction_abs,
    );
    close("energy", got.energy, want.energy, want.energy);
}

fn show(name: &str, p: &Print, vm_abs: f64) {
    println!(
        "{name}: Print {{ u_weighted: {:.17e}, u_abs: {:.17e}, u_max: {:.17e}, vm_weighted: {:.17e}, vm_max: {:.17e}, reaction_abs: {:.17e}, energy: {:.17e} }} vm_abs {vm_abs:.17e}",
        p.u_weighted, p.u_abs, p.u_max, p.vm_weighted, p.vm_max, p.reaction_abs, p.energy
    );
}

fn vm_abs(s: &Solution<'_>) -> f64 {
    s.nodal_von_mises().unwrap().iter().map(|x| x.abs()).sum()
}

/// The structured quarter plate 200 x 100 x 1 with a hole d = 10 (symmetry on x, y, z = 0),
/// 10 MPa on the end: the Kt benchmark.
fn hole_plate_mesh() -> TetMesh {
    let plate = HolePlate {
        a: 5.0,
        s: 50.0,
        half_length: 100.0,
        half_thickness: 0.5,
        n_arc: 8,
        n_radial: 12,
        n_x: 6,
        n_z: 1,
        ratio: 1.25,
    };
    let mut mesh = plate.mesh().to_t10();
    plate.snap_to_hole(&mut mesh);
    mesh
}

fn hole_plate_problem(mesh: &TetMesh) -> Problem<'_> {
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    p.fix(
        &mesh.nodes_where(|q| q[0].abs() < 1e-9),
        [true, false, false],
    )
    .unwrap();
    p.fix(
        &mesh.nodes_where(|q| q[1].abs() < 1e-9),
        [false, true, false],
    )
    .unwrap();
    p.fix(
        &mesh.nodes_where(|q| q[2].abs() < 1e-9),
        [false, false, true],
    )
    .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - 100.0).abs() < 1e-9 && n[0] > 0.99);
    p.add_traction(&end, [10.0, 0.0, 0.0]).unwrap();
    p
}

/// The committed Netgen mesh of the plate 100 x 50 x 5 with a hole d = 20 (centred on x and y):
/// tension on both ends, gravity along -z, both end faces held in z (so gravity has something to
/// push against) and two nodes of the left end in x and y.
fn netgen_plate_mesh() -> TetMesh {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/netgen_plate_h5_t10.txt");
    read_netgen_file(&path).unwrap().mesh
}

fn netgen_plate_problem(mesh: &TetMesh) -> Problem<'_> {
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    let plus = mesh.faces_where(|c, n| (c[0] - 50.0).abs() < 1e-6 && n[0] > 0.99);
    let minus = mesh.faces_where(|c, n| (c[0] + 50.0).abs() < 1e-6 && n[0] < -0.99);
    p.add_traction(&plus, [10.0, 0.0, 0.0]).unwrap();
    p.add_traction(&minus, [-10.0, 0.0, 0.0]).unwrap();
    p.add_gravity(7.85e-6, [0.0, 0.0, -9810.0]).unwrap();
    let left = TetMesh::face_nodes(&minus);
    p.fix(&left, [false, false, true]).unwrap();
    p.fix(&TetMesh::face_nodes(&plus), [false, false, true])
        .unwrap();
    let nearest = |p: [f64; 3]| {
        *left
            .iter()
            .min_by(|a, b| {
                let d = |n: usize| {
                    let q = mesh.nodes[n];
                    (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)
                };
                d(**a).total_cmp(&d(**b))
            })
            .unwrap()
    };
    p.fix(&[nearest([-50.0, 0.0, 0.0])], [true, true, true])
        .unwrap();
    p.fix(&[nearest([-50.0, 25.0, 0.0])], [true, false, false])
        .unwrap();
    p
}

/// A T10 cantilever 200 x 20 x 10 (boxes 10 x 2 x 1), clamped at x = 0, the tip's middle node
/// pushed down by 0.5 mm (a prescribed displacement) and 40 N sideways on the end face.
fn cantilever_mesh() -> TetMesh {
    box_tets(200.0, 20.0, 10.0, 10, 2, 1).unwrap().to_t10()
}

fn cantilever_problem(mesh: &TetMesh) -> Problem<'_> {
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    p.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
        .unwrap();
    let tip = mesh.nodes_where(|q| (q[0] - 200.0).abs() < 1e-9 && (q[1] - 10.0).abs() < 1e-9);
    p.prescribe(tip[0], 2, -0.5).unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - 200.0).abs() < 1e-9 && n[0] > 0.99);
    p.add_traction(&end, [0.0, 40.0 / 200.0, 0.0]).unwrap();
    p
}

// Written down from the solver before the speed work (commit 660fec9), debug build.
const HOLE_PLATE: Print = Print {
    u_weighted: -1.08515552885892347e-1,
    u_abs: 4.91315521571224600e0,
    u_max: 4.86228565485574173e-3,
    vm_weighted: -1.32395470169842997e3,
    vm_max: 3.03988167677069185e1,
    reaction_abs: 2.62535609184206294e2,
    energy: 6.02332938148828045e-1,
};
const HOLE_PLATE_VM_ABS: f64 = 3.23600582033788269e4;
const NETGEN_PLATE: Print = Print {
    u_weighted: -5.42604154638154235e0,
    u_abs: 4.93752197954469182e2,
    u_max: 2.68434143742439735e-1,
    vm_weighted: -6.06955541706766871e3,
    vm_max: 2.58270152641276695e2,
    reaction_abs: 2.49560164744111034e3,
    energy: 1.48902250841228579e2,
};
const NETGEN_PLATE_VM_ABS: f64 = 1.50610712360985577e5;
const CANTILEVER: Print = Print {
    u_weighted: 7.07030532336001105e-1,
    u_abs: 7.15811762752506411e1,
    u_max: 5.06196299174825115e-1,
    vm_weighted: 1.38475408566320516e3,
    vm_max: 4.64304605247668150e1,
    reaction_abs: 9.71738265065913765e3,
    energy: 1.82974975796823855e1,
};
const CANTILEVER_VM_ABS: f64 = 4.49497072238394048e3;

#[test]
fn the_hole_plate_benchmark_gives_the_same_numbers_as_before() {
    let mesh = hole_plate_mesh();
    let s = hole_plate_problem(&mesh).solve().unwrap();
    let p = print_of(&s);
    show("HOLE_PLATE", &p, vm_abs(&s));
    assert_agrees("hole plate", p, HOLE_PLATE, HOLE_PLATE_VM_ABS);
}

#[test]
fn a_netgen_plate_under_tension_and_gravity_gives_the_same_numbers_as_before() {
    let mesh = netgen_plate_mesh();
    let s = netgen_plate_problem(&mesh).solve().unwrap();
    let p = print_of(&s);
    show("NETGEN_PLATE", &p, vm_abs(&s));
    assert_agrees("netgen plate", p, NETGEN_PLATE, NETGEN_PLATE_VM_ABS);
}

#[test]
fn a_cantilever_with_a_prescribed_displacement_gives_the_same_numbers_as_before() {
    let mesh = cantilever_mesh();
    let s = cantilever_problem(&mesh).solve().unwrap();
    let p = print_of(&s);
    show("CANTILEVER", &p, vm_abs(&s));
    assert_agrees("cantilever", p, CANTILEVER, CANTILEVER_VM_ABS);
}

/// Every case again with each fill-reducing ordering and with one and four threads: the same
/// numbers as before to `1e-9`.
/// A case: its name, mesh, how its problem is set up, and the old results.
type Case = (
    &'static str,
    TetMesh,
    fn(&TetMesh) -> Problem<'_>,
    Print,
    f64,
);

#[test]
fn every_ordering_and_thread_count_gives_the_same_numbers_as_before() {
    use sf_fem::Ordering;
    let cases: [Case; 3] = [
        (
            "hole plate",
            hole_plate_mesh(),
            hole_plate_problem,
            HOLE_PLATE,
            HOLE_PLATE_VM_ABS,
        ),
        (
            "netgen plate",
            netgen_plate_mesh(),
            netgen_plate_problem,
            NETGEN_PLATE,
            NETGEN_PLATE_VM_ABS,
        ),
        (
            "cantilever",
            cantilever_mesh(),
            cantilever_problem,
            CANTILEVER,
            CANTILEVER_VM_ABS,
        ),
    ];
    for (name, mesh, problem, want, vm) in &cases {
        for ordering in [Ordering::MinimumDegree, Ordering::NestedDissection] {
            for threads in [1, 4] {
                let mut p = problem(mesh);
                p.set_ordering(ordering);
                p.set_threads(threads);
                let s = p.solve().unwrap();
                assert_eq!(s.times.ordering, ordering);
                assert_eq!(s.times.threads, threads);
                assert_agrees(
                    &format!("{name}, {ordering:?}, {threads} threads"),
                    print_of(&s),
                    *want,
                    *vm,
                );
            }
        }
    }
}

/// A solid block large enough for the automatic choice to weigh both orderings: every
/// displacement component, nodal stress and reaction of the two orderings (and of one and four
/// threads) agree to `1e-9` of the field's largest value.
#[test]
fn both_orderings_give_the_same_field_on_a_solid_block() {
    use sf_fem::Ordering;
    let mesh = box_tets(60.0, 30.0, 30.0, 8, 4, 4).unwrap().to_t10();
    let solve = |ordering: Ordering, threads: usize| {
        let mut p = Problem::new(&mesh, Material::new(E, NU).unwrap());
        p.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
            .unwrap();
        let end = mesh.faces_where(|c, n| (c[0] - 60.0).abs() < 1e-9 && n[0] > 0.99);
        p.add_traction(&end, [1.0, -2.0, 0.5]).unwrap();
        p.add_gravity(7.85e-9, [0.0, 0.0, -9810.0]).unwrap();
        p.set_ordering(ordering);
        p.set_threads(threads);
        p.solve().unwrap()
    };
    let a = solve(Ordering::MinimumDegree, 1);
    let b = solve(Ordering::NestedDissection, 4);
    let auto = solve(Ordering::Auto, 4);
    assert!(a.times.unknowns > 3000, "{}", a.times.unknowns);
    assert_ne!(auto.times.ordering, Ordering::Auto);
    let field = |s: &Solution<'_>| -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        (
            s.displacement.iter().flatten().copied().collect(),
            s.nodal_von_mises().unwrap(),
            s.reaction.iter().flatten().copied().collect(),
        )
    };
    let (fa, fb, fc) = (field(&a), field(&b), field(&auto));
    let same = |x: &[f64], y: &[f64], what: &str| {
        let scale = x.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let worst = x
            .iter()
            .zip(y)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max);
        assert!(
            worst <= 1e-9 * scale,
            "{what}: differs by {worst:e} of {scale:e}"
        );
    };
    for other in [&fb, &fc] {
        same(&fa.0, &other.0, "displacement");
        same(&fa.1, &other.1, "von Mises");
        same(&fa.2, &other.2, "reactions");
    }
}

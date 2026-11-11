//! Bodies meshed one by one and joined where they touch (`sf_fem::contact`), against hand
//! calculations written here:
//!
//! * two bars stacked end to end, pushed (and pulled) along their axis, held on symmetry planes
//!   so the stress is exactly uniaxial: `sigma = F / A` everywhere, the end moves
//!   `F (L1 + L2) / (E A)` plus the penalty layer's `F / (penalty A)`, the contact carries `F`.
//!   Matching meshes on the joint reproduce this to rounding; non-matching meshes nearly.
//! * pulled apart: a bonded joint carries the pull, a frictionless one lets go and the upper bar
//!   is free to move away (`RigidBodyModes`).
//! * two layers stacked in a cantilever: bonded they bend as one beam of the full depth
//!   (Timoshenko, `F L^3 / (3 E I) + F L / (kappa G A)`), frictionless as two beams of half the
//!   depth sliding on each other (bending part four times as large, the same shear part).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use sf_fem::contact::{ContactKind, contact_areas, find_contact};
use sf_fem::mesh::{TetMesh, box_tets};
use sf_fem::{FemError, Material, Problem};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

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

/// Two bars 10 x 10, the lower from z = 0 to 50 and the upper from 50 to 100, a pressure `p`
/// on the top face (negative pulls), the lower bar's bottom held in z, each bar held in x on
/// x = 0 and in y on y = 0 (symmetry planes: free to contract and swell).
fn stacked(
    upper_divisions: usize,
    kind: Option<ContactKind>,
    p: f64,
    penalty: f64,
) -> Result<(f64, f64, [f64; 3], usize), FemError> {
    let lower = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
    let upper = block(
        [10.0, 10.0, 50.0],
        [upper_divisions, upper_divisions, 10],
        [0.0, 0.0, 50.0],
    );
    let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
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
    let top = mesh.faces_where(|c, n| (c[2] - 100.0).abs() < 1e-9 && n[2] > 0.99);
    pr.add_pressure(&top, p).unwrap();
    let points = find_contact(&mesh, &body, 1.0);
    if let Some(k) = kind {
        pr.add_contact(&points, k, penalty).unwrap();
    }
    let sol = pr.solve()?;
    let tops = mesh.nodes_where(|q| (q[2] - 100.0).abs() < 1e-9);
    let w = tops.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tops.len() as f64;
    let vm = sol.nodal_von_mises().unwrap();
    let vm_max = vm.iter().copied().fold(0.0, f64::max);
    let c = sol.contact.clone().unwrap_or_default();
    let force = c
        .forces
        .iter()
        .fold([0.0; 3], |a, f| [a[0] + f[0], a[1] + f[1], a[2] + f[2]]);
    Ok((w, vm_max, force, c.passes))
}

#[test]
fn the_touching_faces_of_two_blocks_are_found_with_their_area() {
    let lower = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
    let upper = block([10.0, 10.0, 50.0], [3, 3, 10], [0.0, 0.0, 50.0]);
    let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
    let points = find_contact(&mesh, &body, 1.0);
    assert!(!points.is_empty());
    // the finer side (the upper block, 3 x 3) is the slave, its points cover the 10 x 10 joint
    assert!(
        points
            .iter()
            .all(|p| p.slave_body == 1 && p.master_body == 0)
    );
    let areas = contact_areas(&points);
    assert_eq!(areas.len(), 1);
    assert!(near(areas[0].1, 100.0, 1e-12), "joint area {}", areas[0].1);
    for p in &points {
        assert!((p.at[2] - 50.0).abs() < 1e-9 && p.gap.abs() < 1e-9);
        assert!(
            (p.normal[2] - 1.0).abs() < 1e-12,
            "master normal points up into the slave"
        );
        let s: f64 = p.slave.iter().map(|x| x.1).sum();
        let m: f64 = p.master.iter().map(|x| x.1).sum();
        assert!((s - 1.0).abs() < 1e-12 && (m - 1.0).abs() < 1e-12);
    }
    // a gap larger than the tolerance: nothing touches; the side faces of the blocks (which face
    // the same way) never count
    let lower = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
    let upper = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0, 0.0, 52.0]);
    let (mesh, body) = TetMesh::merged(&[lower, upper]).unwrap();
    assert!(find_contact(&mesh, &body, 1.0).is_empty());
    assert!(!find_contact(&mesh, &body, 2.5).is_empty());
    // side by side along x, the joint is the 10 x 50 face x = 10
    let left = block([10.0, 10.0, 50.0], [2, 2, 10], [0.0; 3]);
    let right = block([10.0, 10.0, 50.0], [2, 2, 10], [10.0, 0.0, 0.0]);
    let (mesh, body) = TetMesh::merged(&[left, right]).unwrap();
    let points = find_contact(&mesh, &body, 1.0);
    let areas = contact_areas(&points);
    assert!(near(areas[0].1, 500.0, 1e-12));
    assert!(points.iter().all(|p| (p.at[0] - 10.0).abs() < 1e-9));
}

#[test]
fn two_stacked_bars_pushed_together_shorten_as_one_bar_plus_the_penalty_layer() {
    let p = 20.0; // MPa
    let area = 100.0;
    let f = p * area;
    let penalty = 1e3 * E / 5.0;
    // uniaxial: sigma = F / A, shortening F L / (E A) over both bars, plus F / (penalty A)
    let exact = -(f * 100.0 / (E * area) + f / (penalty * area));
    for kind in [ContactKind::Bonded, ContactKind::Frictionless] {
        // matching meshes on the joint: the uniform field is reproduced to rounding
        let (w, vm, force, passes) = stacked(2, Some(kind), p, penalty).unwrap();
        assert!(
            near(w, exact, 1e-9),
            "{kind:?}: top moves {w}, wanted {exact}"
        );
        assert!(near(vm, p, 1e-7), "{kind:?}: von Mises {vm}, wanted {p}");
        // the lower bar is the slave (as fine as the upper): the upper one pushes it down
        assert!(
            near(force[2], -f, 1e-9),
            "{kind:?}: the joint carries {force:?}"
        );
        assert!(force[0].abs() < 1e-6 * f && force[1].abs() < 1e-6 * f);
        assert_eq!(passes, 1, "{kind:?}: everything presses, one solve");
        // non-matching meshes (2 x 2 against 3 x 3): close, not exact
        let (w, vm, force, _) = stacked(3, Some(kind), p, penalty).unwrap();
        assert!(
            near(w, exact, 2e-3),
            "{kind:?}, non-matching: {w} against {exact}"
        );
        assert!(near(vm, p, 0.05), "{kind:?}, non-matching: von Mises {vm}");
        // the upper bar is the slave here (finer): the lower one pushes it up
        assert!(
            near(force[2], f, 1e-9),
            "{kind:?}, non-matching: joint {force:?}"
        );
        // the sideways swelling of the two bars is the same, so next to nothing goes across
        assert!(force[0].abs() < 1e-3 * f && force[1].abs() < 1e-3 * f);
    }
    // a softer penalty: the extra shortening is the layer's F / (penalty A), as said
    let soft = 10.0 * E / 5.0;
    let (w, ..) = stacked(2, Some(ContactKind::Bonded), p, soft).unwrap();
    assert!(near(w, -(f * 100.0 / (E * area) + f / (soft * area)), 1e-9));
    // without the contact the upper bar is not held along z
    match stacked(2, None, p, penalty) {
        Err(FemError::RigidBodyModes { piece, modes, .. }) => {
            assert_eq!(piece, 1);
            assert_eq!(modes, vec!["translation along Z".to_owned()]);
        }
        other => panic!("not held: {other:?}"),
    }
}

#[test]
fn pulled_apart_a_bonded_joint_holds_and_a_frictionless_one_lets_go() {
    let p = -20.0;
    let penalty = 1e3 * E / 5.0;
    let exact = 20.0 * 100.0 * 100.0 / (E * 100.0) + 20.0 / penalty;
    let (w, _, force, _) = stacked(2, Some(ContactKind::Bonded), p, penalty).unwrap();
    assert!(
        near(w, exact, 1e-9),
        "bonded under a pull: {w}, wanted {exact}"
    );
    assert!(near(force[2], 2000.0, 1e-9));
    match stacked(2, Some(ContactKind::Frictionless), p, penalty) {
        Err(FemError::RigidBodyModes { piece, modes, .. }) => {
            assert_eq!(piece, 1, "the upper bar comes off");
            assert_eq!(modes, vec!["translation along Z".to_owned()]);
        }
        other => panic!("a frictionless joint cannot pull: {other:?}"),
    }
}

/// A cantilever along x (200 long, 20 wide in y, 10 deep in z), clamped at x = 0, 100 N down on
/// the end face of the top: one block, or two layers 5 deep joined by `kind`.
fn cantilever(kind: Option<ContactKind>) -> (f64, Option<sf_fem::ContactSolution>) {
    let (mesh, body) = match kind {
        None => {
            let m = block([200.0, 20.0, 10.0], [40, 4, 4], [0.0; 3]);
            let n = m.tet_count();
            (m, vec![0; n])
        }
        Some(_) => TetMesh::merged(&[
            block([200.0, 20.0, 5.0], [40, 4, 2], [0.0; 3]),
            block([200.0, 20.0, 5.0], [40, 4, 2], [0.0, 0.0, 5.0]),
        ])
        .unwrap(),
    };
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
    pr.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
        .unwrap();
    // the load on the end face of the top layer only (its upper half for one block)
    let end = mesh.faces_where(|c, n| (c[0] - 200.0).abs() < 1e-9 && n[0] > 0.99 && c[2] > 5.0);
    pr.add_traction(&end, [0.0, 0.0, -100.0 / (20.0 * 5.0)])
        .unwrap();
    if let Some(k) = kind {
        let points = find_contact(&mesh, &body, 1.0);
        assert!(near(contact_areas(&points)[0].1, 200.0 * 20.0, 1e-12));
        pr.add_contact(&points, k, 1e3 * E / 5.0).unwrap();
    }
    let sol = pr.solve().unwrap();
    let tip = mesh.nodes_where(|q| (q[0] - 200.0).abs() < 1e-9);
    let w = -tip.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tip.len() as f64;
    (w, sol.contact)
}

#[test]
fn stacked_layers_bend_as_one_beam_bonded_and_as_two_frictionless() {
    let (f, l, b, h): (f64, f64, f64, f64) = (100.0, 200.0, 20.0, 10.0);
    let g = E / (2.0 * (1.0 + NU));
    let i_one = b * h.powi(3) / 12.0;
    let shear = f * l / (5.0 / 6.0 * g * b * h);
    let bending = f * l.powi(3) / (3.0 * E * i_one);
    // two layers of half the depth, bent together: 2 b (h/2)^3 / 12 = I / 4
    let bonded_exact = bending + shear;
    let loose_exact = 4.0 * bending + shear;
    let (one, _) = cantilever(None);
    let (bonded, c) = cantilever(Some(ContactKind::Bonded));
    let c = c.unwrap();
    assert_eq!(c.passes, 1);
    let total = c.forces.iter().fold(0.0, |a, x| a + x[2]);
    // the joint passes the load on to the lower layer: about half of it at the tip
    assert!(total.abs() < 100.0);
    let (loose, c) = cantilever(Some(ContactKind::Frictionless));
    let c = c.unwrap();
    println!(
        "tip: one block {one:.5}, bonded {bonded:.5}, frictionless {loose:.5} ({} passes, settled {}); Timoshenko {bonded_exact:.5} / {loose_exact:.5}",
        c.passes, c.settled
    );
    assert!(
        near(one, bonded_exact, 0.02),
        "one block {one} against {bonded_exact}"
    );
    assert!(
        near(bonded, one, 0.005),
        "bonded {bonded} against one block {one}"
    );
    assert!(near(bonded, bonded_exact, 0.02));
    assert!(
        near(loose, loose_exact, 0.03),
        "frictionless {loose} against {loose_exact}"
    );
    assert!(c.settled);
    // no friction: the joint passes no force along x or y, only along the normal z (where the
    // layers touch without pressing, the force of each point is noise around zero; their sum
    // is what counts)
    for f in &c.forces {
        assert!(
            f[0].abs() < 1e-9 && f[1].abs() < 1e-9,
            "a tangential force {f:?}"
        );
    }
    let pressed: f64 = c.forces.iter().map(|x| x[2]).sum();
    // the lower layer (the slave: both are as fine) is pushed down by about half of the load:
    // in beam theory each layer is a cantilever under F/2 at its tip (45 % measured: the load
    // is spread over the upper layer's end face and the contact over its last element)
    assert!(
        near(-pressed, 50.0, 0.15),
        "the lower layer carries {pressed}"
    );
}

#[test]
fn a_spring_ties_two_nodes_and_its_energy_is_counted() {
    // two separate unit cubes side by side, the left held on x = 0, the right one tied to it by
    // springs only, a pull on the right's far face: equilibrium holds and the energy balances
    let (mesh, _) = TetMesh::merged(&[
        block([1.0; 3], [1, 1, 1], [0.0; 3]),
        block([1.0; 3], [1, 1, 1], [1.0, 0.0, 0.0]),
    ])
    .unwrap();
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
    pr.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
        .unwrap();
    let left = mesh.nodes_where(|q| (q[0] - 1.0).abs() < 1e-9);
    let (a, b) = left.split_at(left.len() / 2);
    let _ = b;
    for &n in a {
        let q = mesh.nodes[n];
        let partner = (0..mesh.nodes.len())
            .find(|&m| m != n && (0..3).all(|d| (mesh.nodes[m][d] - q[d]).abs() < 1e-12))
            .unwrap();
        for c in 0..3 {
            pr.add_spring(&[(n, c, 1.0), (partner, c, -1.0)], 1e6)
                .unwrap();
        }
    }
    assert!(pr.add_spring(&[(0, 3, 1.0)], 1.0).is_err());
    assert!(pr.add_spring(&[(0, 0, 1.0)], 0.0).is_err());
    let far = mesh.faces_where(|c, n| (c[0] - 2.0).abs() < 1e-9 && n[0] > 0.99);
    pr.add_traction(&far, [10.0, 0.0, 0.0]).unwrap();
    let sol = pr.solve().unwrap();
    let (load, reaction) = sol.load_and_reaction_totals();
    for d in 0..3 {
        assert!((load[d] + reaction[d]).abs() < 1e-9 * 10.0);
    }
    let work: f64 = sol
        .load
        .iter()
        .zip(&sol.displacement)
        .map(|(f, u)| f[0] * u[0] + f[1] * u[1] + f[2] * u[2])
        .sum();
    let energy = sol.strain_energy().unwrap() + sol.contact.unwrap().energy;
    assert!(
        near(0.5 * work, energy, 1e-9),
        "{} against {energy}",
        0.5 * work
    );
}

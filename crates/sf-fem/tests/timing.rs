//! How long the steps of a solve take (wave 2B). Ignored: run in release, one at a time, with
//! `cargo test --release -p sf-fem --test timing -- --ignored --nocapture`. Prints the times of
//! `Solution::times` and of the stresses for a mesh near the node cap (about 100 000 nodes) and
//! for the committed Netgen plate.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::Instant;

use sf_fem::netgen::read_netgen_file;
use sf_fem::{Material, Problem, TetMesh, box_tets};

fn run(name: &str, mesh: &TetMesh, threads: Option<usize>) {
    let mut p = Problem::new(mesh, Material::new(210_000.0, 0.3).unwrap());
    if let Some(n) = threads {
        p.set_threads(n);
    }
    let lo = mesh.nodes_where(|q| q[0] <= mesh.nodes[0][0] + 1e-9 || q[0].abs() < 1e-9);
    p.fix(&lo, [true; 3]).unwrap();
    p.add_gravity(7.85e-9, [0.0, 0.0, -9810.0]).unwrap();
    let t0 = Instant::now();
    let s = p.solve().unwrap();
    let solve = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    let vm = s.nodal_von_mises().unwrap();
    let stresses = t1.elapsed().as_secs_f64();
    let t = s.times;
    println!(
        "{name}: {} nodes, {} tets, {} unknowns, {} entries, factor {}, threads {}: elements {:.3} s, assembly {:.3} s, factorisation {:.3} s ({:?}, ordering {:.3} s), substitution {:.3} s, check {:.3} s; solve {solve:.3} s; nodal stresses {stresses:.3} s (max vm {:.4e})",
        mesh.nodes.len(),
        mesh.tet_count(),
        t.unknowns,
        t.stiffness_entries,
        t.factor_entries,
        t.threads,
        t.elements,
        t.assembly,
        t.factorisation,
        t.ordering,
        t.symbolic,
        t.substitution,
        t.check,
        vm.iter().copied().fold(0.0, f64::max)
    );
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn solve_times() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/netgen_plate_h5_t10.txt");
    let plate = read_netgen_file(&path).unwrap().mesh;
    run("netgen plate h5", &plate, None);
    // about 30 000 nodes (the size of the F17.5 benchmark plate) and about 100 000 (the cap)
    let mid = box_tets(200.0, 40.0, 40.0, 40, 8, 8).unwrap().to_t10();
    run("box 30 000", &mid, Some(1));
    run("box 30 000", &mid, None);
    let big = box_tets(200.0, 40.0, 40.0, 64, 14, 12).unwrap().to_t10();
    run("box 100 000", &big, Some(1));
    run("box 100 000", &big, None);
}

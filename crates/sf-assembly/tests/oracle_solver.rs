#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F7, step 3): the assembly solver, against the Python reference.
//!
//! 206 made-up assemblies (the examples have no constraints): every kind of constraint on
//! every pair of frames that goes with it, with flips and offsets, chains, hinges, over-
//! constrained and conflicting sets, a mate turned into a flush (the symmetry the retries are
//! for), assemblies of 250 and 1000 mm, components nothing holds, and 60 random ones. Each
//! starts from a seeded pose. The reference solves them; the Rust solver must end where it
//! ended, as sure and as unsure, with the same constraints left unsatisfied.

mod common;

use std::collections::HashMap;

use common::root;
use serde_json::Value;
use sf_assembly::{Frame, Placement, ResolvedConstraint, rotation_matrix, solve};

fn fixture() -> Value {
    let path = root().join("oracle/solves.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/solves.json"))
        .expect("parse")
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn placement(v: &Value) -> Placement {
    Placement::new(v3(&v["position"]), v3(&v["rotation"]))
}

fn constraint(v: &Value) -> ResolvedConstraint {
    let frame_a = Frame::from_json(&v["frame_a"]);
    let frame_b = Frame::from_json(&v["frame_b"]);
    // The Python program ignored `flip` on any pair of two flat faces but an angle (the Flip box did
    // nothing). Here it turns the pair the other way round on purpose (see the test
    // `flip_on_a_mate_turns_the_block_over_so_its_faces_look_the_same_way`), so the flag is
    // taken off in the cases compared with Python for that pair alone.
    let plane_pair =
        frame_a.kind == "plane" && frame_b.kind == "plane" && v["kind"].as_str() != Some("angle");
    ResolvedConstraint {
        id: v["id"].as_i64().unwrap(),
        kind: v["kind"].as_str().unwrap().to_owned(),
        occ_a: v["occ_a"].as_i64().unwrap(),
        occ_b: v["occ_b"].as_i64().unwrap(),
        frame_a,
        frame_b,
        offset: v["offset"].as_f64().unwrap(),
        flip: v["flip"].as_bool().unwrap() && !plane_pair,
    }
}

/// How far two placements are apart: millimetres of position and the largest entry of the
/// difference of the rotation matrices (a rotation vector near a half turn has two names).
fn apart(a: &Placement, b: &Placement) -> (f64, f64) {
    let dp = (0..3)
        .map(|i| (a.position[i] - b.position[i]).abs())
        .fold(0.0, f64::max);
    let (ma, mb) = (rotation_matrix(a.rotation), rotation_matrix(b.rotation));
    let dr = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| (ma[i][j] - mb[i][j]).abs())
        .fold(0.0, f64::max);
    (dp, dr)
}

#[test]
fn every_assembly_ends_where_the_python_solver_left_it() {
    let fx = fixture();
    let cases = fx.as_object().unwrap();
    assert_eq!(
        cases.len(),
        206,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut worst, mut exact) = (Vec::new(), (0.0_f64, 0.0_f64), 0);
    for (name, case) in cases {
        let input = &case["input"];
        let mut placements: HashMap<i64, Placement> = input["placements"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.parse().unwrap(), placement(v)))
            .collect();
        let constraints: Vec<ResolvedConstraint> = input["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .map(constraint)
            .collect();
        let free: Vec<i64> = input["free"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        let report = solve(&mut placements, &constraints, &free, 60);

        let want = &case["result"]["report"];
        let unsatisfied: Vec<i64> = want["unsatisfied"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        let same_report = report.ok == want["ok"].as_bool().unwrap()
            && report.dof as i64 == want["dof"].as_i64().unwrap()
            && report.free as i64 == want["free"].as_i64().unwrap()
            && report.unsatisfied == unsatisfied
            && report.message == want["message"].as_str().unwrap();
        if !same_report {
            wrong.push(format!("{name}: {report:?} against {want}"));
        }
        // Where the components end is compared when it means something. A fully constrained
        // set has one answer. A loose one has many, and the two solvers walk to the nearest
        // from the same start, so they agree closely but not to the last digit. A set that
        // cannot be satisfied has no answer: both stop wherever the last retry left them
        // (which of the retries is nearest is a coin toss at the noise), and what is
        // compared is the report.
        let (tp, tr) = match (report.ok, report.dof) {
            (false, _) => continue,
            (true, 0) => {
                exact += 1;
                (1e-5, 1e-6)
            }
            (true, _) => (1e-3, 1e-3),
        };
        for (id, p) in &placements {
            let w = placement(&case["result"]["placements"][id.to_string()]);
            let (dp, dr) = apart(p, &w);
            worst = (worst.0.max(dp), worst.1.max(dr));
            if dp > tp || dr > tr {
                wrong.push(format!(
                    "{name}: component {id} is {dp:.2e} mm and {dr:.2e} off"
                ));
            }
        }
    }
    println!("worst: {worst:?}");
    assert!(
        exact >= 30,
        "fully constrained sets are compared exactly: {exact}"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(25)].join("\n")
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F7, step 1): the assembly document and the arithmetic of
//! placements, against the Python reference.
//!
//! 24 documents (the two example assemblies, and made-up ones that are old, odd or
//! incomplete) are read and written back, and must come out as the old program wrote
//! them; 79 rotations go through every operation placements have.

mod common;

use common::{first_difference, fixture};
use serde_json::{Map, Value, json};
use sf_assembly::{Assembly, Placement, compose, rotation_matrix, rotation_vector, shorten};

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn m3(v: &Value) -> [[f64; 3]; 3] {
    [0, 1, 2].map(|i| v3(&v[i]))
}

const TOL: f64 = 1e-9;

/// The old program wrote the kind of surface in OpenCASCADE's own words
/// (`GeomAbs_SurfaceType.GeomAbs_Plane`); here they are plain (`plane`): the one
/// deliberate difference (see `sf-naming`).
fn plain_words(want: &mut Value) {
    for c in want["constraints"].as_array_mut().unwrap() {
        for side in ["a", "b"] {
            if let Some(g) = c[side]["ref"].get_mut("geom")
                && let Some(text) = g.as_str()
            {
                *g = json!(sf_naming::normalise_geom(text));
            }
        }
    }
}

#[test]
fn every_document_reads_and_writes_as_the_python_app_did() {
    let fx = fixture();
    let docs = fx["documents"].as_object().unwrap();
    assert_eq!(
        docs.len(),
        24,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, d) in docs {
        let model: Map<String, Value> = d["input"].as_object().unwrap().clone();
        let mut written = Map::new();
        Assembly::from_model(&model).write_into(&mut written);
        let got = Value::Object(written);
        let mut want = d["read_back"].clone();
        plain_words(&mut want);
        if let Some(diff) = first_difference(&got, &want, "doc", TOL) {
            wrong.push(format!("{name}: {diff}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn rotation_vectors_go_to_matrices_and_back_as_in_python() {
    let a = &fixture()["arithmetic"];
    for case in a["matrix"].as_array().unwrap() {
        let got = rotation_matrix(v3(&case["w"]));
        let want = m3(&case["m"]);
        for i in 0..3 {
            for j in 0..3 {
                assert!((got[i][j] - want[i][j]).abs() < 1e-12, "{case}: {got:?}");
            }
        }
    }
    for case in a["vector"].as_array().unwrap() {
        let got = rotation_vector(&m3(&case["m"]));
        let want = v3(&case["w"]);
        for i in 0..3 {
            assert!((got[i] - want[i]).abs() < 1e-7, "{case}: {got:?}");
        }
    }
    for case in a["shorten"].as_array().unwrap() {
        let got = shorten(v3(&case["w"]));
        let want = v3(&case["short"]);
        for i in 0..3 {
            assert!((got[i] - want[i]).abs() < 1e-9, "{case}: {got:?}");
        }
    }
    for case in a["compose"].as_array().unwrap() {
        let got = compose(v3(&case["outer"]), v3(&case["inner"]));
        let want = v3(&case["w"]);
        for i in 0..3 {
            assert!((got[i] - want[i]).abs() < 1e-7, "{case}: {got:?}");
        }
    }
}

#[test]
fn placements_move_points_and_turn_about_points_as_in_python() {
    let a = &fixture()["arithmetic"];
    for case in a["place"].as_array().unwrap() {
        let p = Placement::new(v3(&case["position"]), v3(&case["rotation"]));
        let close = |got: [f64; 3], want: &Value| {
            let want = v3(want);
            for i in 0..3 {
                assert!((got[i] - want[i]).abs() < 1e-7, "{case}: {got:?}");
            }
        };
        close(p.apply_point(v3(&case["point"])), &case["applied_point"]);
        close(
            p.apply_direction(v3(&case["direction"])),
            &case["applied_direction"],
        );
        close(
            p.translated(v3(&case["delta"])).position,
            &case["translated"]["position"],
        );
        let centre = (!case["centre"].is_null()).then(|| v3(&case["centre"]));
        let r = p.rotated(v3(&case["turn"]), centre);
        close(r.position, &case["rotated"]["position"]);
        close(r.rotation, &case["rotated"]["rotation"]);
    }
    let _ = json!(null);
}

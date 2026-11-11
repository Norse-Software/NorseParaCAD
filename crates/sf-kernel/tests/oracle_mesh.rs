#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F2): the Rust mesher against the Python reference.
//!
//! Every recipe that gives a shape is built fresh, meshed with the quality the
//! old viewport asked for, and compared with what the old mesher made: the
//! deviation asked for, the triangle and node count of every face in the old
//! face order, the area of all the triangles, and the worst deviation reported.

mod common;

use common::{build, close, fixture};
use sf_kernel::mesh;

#[test]
fn every_mesh_matches_the_python_reference() {
    sf_kernel::init();
    let fx = fixture("mesh.json");
    assert!(
        (fx["deviation"].as_f64().unwrap() - 2.0e-4).abs() < 1e-12
            && (fx["angle"].as_f64().unwrap() - 0.14).abs() < 1e-12
    );
    let meshes = fx["meshes"].as_object().unwrap();
    assert_eq!(
        meshes.len(),
        58,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, want) in meshes {
        let shape = build(name);
        let tolerance = mesh::deflection(&shape);
        if !close(tolerance, want["deflection"].as_f64().unwrap()) {
            wrong.push(format!(
                "{name}: deflection {tolerance}, want {}",
                want["deflection"]
            ));
        }
        let got = mesh::mesh_data(&shape, None).unwrap();
        let faces = want["faces"].as_array().unwrap();
        if got.faces.len() != faces.len() {
            wrong.push(format!(
                "{name}: {} faces, want {}",
                got.faces.len(),
                faces.len()
            ));
            continue;
        }
        for (i, (g, w)) in got.faces.iter().zip(faces).enumerate() {
            let (tris, nodes) = g
                .as_ref()
                .map_or((0, 0), |f| (f.triangle_count(), f.node_count()));
            if tris as u64 != w["triangles"].as_u64().unwrap()
                || nodes as u64 != w["nodes"].as_u64().unwrap()
            {
                wrong.push(format!(
                    "{name}: face {i}: {tris} triangles {nodes} nodes, want {} / {}",
                    w["triangles"], w["nodes"]
                ));
            }
        }
        if !close(got.area(), want["mesh_area"].as_f64().unwrap()) {
            wrong.push(format!(
                "{name}: mesh area {}, want {}",
                got.area(),
                want["mesh_area"]
            ));
        }
        if !close(
            got.max_deflection(),
            want["max_deflection"].as_f64().unwrap(),
        ) {
            wrong.push(format!(
                "{name}: max deflection {}, want {}",
                got.max_deflection(),
                want["max_deflection"]
            ));
        }
        if got.triangle_count() as u64 != want["triangles"].as_u64().unwrap() {
            wrong.push(format!(
                "{name}: {} triangles in all, want {}",
                got.triangle_count(),
                want["triangles"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

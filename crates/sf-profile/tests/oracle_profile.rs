#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F3): sketches turned into geometry, against the Python
//! reference.
//!
//! 27 scenarios built to reach every branch (holes, islands in holes, three
//! circles that make seven regions, crossing lines, open paths, a tilted plane,
//! curves that are skipped) and the 77 sketches of the example documents. For
//! each, the old kernel's answer is compared: the closed loops and open chains,
//! the edge of every curve, the wires, the faces with their holes, the regions
//! (each with a point that lies on it), the profile, and the sweep path. Then
//! model edges flattened onto planes.

mod common;

use common::{build, facts, first_difference, fixture, root};
use serde_json::{Value, json};
use sf_kernel::Shape;
use sf_profile::{Projected, project_to_plane};
use sf_sketch::{Plane, Sketch};

#[test]
fn every_scenario_builds_what_the_python_kernel_built() {
    sf_kernel::init();
    let fx = fixture();
    let scenarios = fx["sketches"].as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        27,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, sc) in scenarios {
        let sketch = build(sc.get("plane"), &sc["ops"]);
        let got = facts(&sketch);
        let mut want = sc["facts"].clone();
        say_where_the_sketch_is_open(&mut want, &got);
        if let Some(d) = first_difference(&got, &want, "facts") {
            wrong.push(format!("{name}: {d}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The old kernel said only "sketch 'S' has no closed profile". Here the same sentence goes on to
/// say where the sketch is open (`profile.open` in `docs/STUDY-MODELLING-ERRORS.md`): ": 2 ends do
/// not meet, 22.4 mm apart at (0, 0)", so the person knows which gap to close (the deliberate
/// difference, from the P2 error work). The reference's text is swapped for ours only when ours is
/// the reference's sentence followed by ": " and the gap, so any other change of wording, or a
/// sketch the old kernel closed, still has to match exactly.
fn say_where_the_sketch_is_open(want: &mut Value, got: &Value) {
    let (Some(old), Some(new)) = (
        want["profile"]["error"].as_str(),
        got["profile"]["error"].as_str(),
    ) else {
        return;
    };
    if old.ends_with(" has no closed profile")
        && new
            .strip_prefix(old)
            .is_some_and(|gap| gap.starts_with(": ") && gap.contains(" at ("))
    {
        want["profile"]["error"] = json!(new);
    }
}

#[test]
fn every_example_sketch_builds_what_the_python_kernel_built() {
    sf_kernel::init();
    let fx = fixture();
    let examples = fx["examples"].as_array().unwrap();
    assert_eq!(examples.len(), 77);
    let mut wrong = Vec::new();
    for e in examples {
        let sketch = Sketch::from_json(&e["sketch"]).unwrap();
        if let Some(d) = first_difference(&facts(&sketch), &e["facts"], "facts") {
            wrong.push(format!(
                "{} feature {}: {d}",
                e["source"].as_str().unwrap(),
                e["feature"]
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

// ---------------------------------------------------------------- projection

/// The shapes the reference projected, built from the same numbers as the
/// kernel's recipes.
fn model(name: &str) -> Shape {
    let z = [0.0, 0.0, 1.0];
    let o = [0.0; 3];
    let plate = || sf_kernel::box_shape(100.0, 60.0, 10.0, o, false).unwrap();
    let hole = |x: f64| sf_kernel::cylinder(6.0, 30.0, [x, 30.0, -5.0], z).unwrap();
    match name {
        "box" => sf_kernel::box_shape(10.0, 20.0, 30.0, o, false).unwrap(),
        "cylinder" => sf_kernel::cylinder(7.5, 40.0, [1.0, 2.0, 3.0], z).unwrap(),
        "cone_point" => sf_kernel::cone(10.0, 0.0, 12.0, [0.0, 0.0, 5.0], [0.0, 1.0, 0.0]).unwrap(),
        "sphere" => sf_kernel::sphere(12.5, [3.0, 4.0, 5.0]).unwrap(),
        "torus" => sf_kernel::torus(20.0, 4.0, o, z).unwrap(),
        "cut_hole" => sf_kernel::boolean(&plate(), &hole(30.0), sf_kernel::BoolOp::Cut).unwrap(),
        "revolve_partial" => {
            let profile = sf_kernel::polygon_face(&[
                [10.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                [20.0, 0.0, 15.0],
                [10.0, 0.0, 15.0],
            ])
            .unwrap();
            sf_kernel::revolve(&profile, o, z, 100.0).unwrap()
        }
        "fillet_one_edge" => {
            let b = sf_kernel::box_shape(40.0, 30.0, 20.0, o, false).unwrap();
            sf_kernel::fillet(&b, &[0], 4.0).unwrap()
        }
        "two_holes_then_boss" => {
            let cut = sf_kernel::boolean(&plate(), &hole(30.0), sf_kernel::BoolOp::Cut).unwrap();
            let cut = sf_kernel::boolean(&cut, &hole(70.0), sf_kernel::BoolOp::Cut).unwrap();
            let ball = sf_kernel::sphere(14.0, [50.0, 30.0, 10.0]).unwrap();
            sf_kernel::boolean(&cut, &ball, sf_kernel::BoolOp::Join).unwrap()
        }
        "spline_edge" => {
            let mut s = Sketch::new(Plane::xy(), "spline");
            let id = s.add_spline(
                &[
                    [0.0, 0.0],
                    [10.0, 8.0],
                    [20.0, -4.0],
                    [30.0, 6.0],
                    [40.0, 0.0],
                ],
                false,
            );
            sf_profile::sketch_edge(&s, id).unwrap()
        }
        other => panic!("no model {other}"),
    }
}

fn plane(v: &Value) -> Plane {
    let t = |k: &str| {
        let a = v[k].as_array().unwrap();
        [
            a[0].as_f64().unwrap(),
            a[1].as_f64().unwrap(),
            a[2].as_f64().unwrap(),
        ]
    };
    Plane::new(t("origin"), t("normal"), t("xdir"), "p").unwrap()
}

fn encode(p: &Projected) -> Value {
    match p {
        Projected::Line(a, b) => json!({"kind": "line", "a": a, "b": b}),
        Projected::Circle { centre, radius } => {
            json!({"kind": "circle", "centre": centre, "radius": radius})
        }
        Projected::Arc {
            centre,
            radius,
            start,
            end,
        } => {
            json!({"kind": "arc", "centre": centre, "radius": radius, "start": start, "end": end})
        }
        Projected::Polyline(points) => json!({"kind": "polyline", "points": points}),
    }
}

#[test]
fn model_edges_flatten_onto_planes_as_the_python_kernel_flattened_them() {
    sf_kernel::init();
    let fx = fixture();
    let planes = fx["planes"].as_object().unwrap();
    let projections = fx["projections"].as_array().unwrap();
    assert_eq!(projections.len(), 50);
    let mut wrong = Vec::new();
    for p in projections {
        let (shape, pname) = (p["shape"].as_str().unwrap(), p["plane"].as_str().unwrap());
        let got: Vec<Value> = project_to_plane(&model(shape), &plane(&planes[pname]))
            .iter()
            .map(encode)
            .collect();
        if let Some(d) = first_difference(&Value::Array(got), &p["result"], "result") {
            wrong.push(format!("{shape} on {pname}: {d}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    let _ = root();
}

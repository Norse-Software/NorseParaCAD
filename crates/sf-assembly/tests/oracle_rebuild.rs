#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F7, step 4): an assembly rebuilt, against the Python reference.
//!
//! The two example assemblies as they are, and 24 made from the plywood tote and the
//! excavator: panels mated, flushed, held apart, concentric, at an angle, tangent; stored
//! frames that are stale, missing or of another sort; constraints that cannot be driven,
//! cannot be satisfied or lost their component; files missing, suppressed, hidden, found by
//! name or not a part; an assembly placed in an assembly. Python builds every part and solves;
//! Rust must report the same, place the components where they went, and make the same
//! bodies, parts list and mass.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::{first_difference, root};
use serde_json::{Map, Value, json};
use sf_assembly::{
    Assembly, Library, Placement, density_of, mass_g, rebuild, rotation_matrix, rows_for, scope_of,
};
use sf_kernel::Shape;

// what the fixture's paths start with in place of the folder the Python app ran in
const OLD_ROOT: &str = "/old/project";

fn fixture() -> Value {
    let path = root().join("oracle/rebuilds.json");
    let text = std::fs::read_to_string(path).expect("read oracle/rebuilds.json");
    // the fixture was written on the machine the Python app ran on: its folder is not this one
    serde_json::from_str(&text.replace(OLD_ROOT, "<root>")).expect("parse")
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn shape_facts(s: &Option<Shape>) -> Value {
    let Some(s) = s else { return Value::Null };
    let p = s.properties().unwrap();
    let b = p.bbox.unwrap();
    json!({"volume": p.volume, "area": p.area, "centre": p.centre, "bbox_min": b.min,
           "bbox_max": b.max, "faces": p.faces, "edges": p.edges, "solids": p.solids})
}

/// Only what does not depend on where things ended up.
fn size_only(v: &Value) -> Value {
    if v.is_null() {
        return Value::Null;
    }
    let mut m = Map::new();
    for k in ["volume", "area", "faces", "edges", "solids"] {
        m.insert(k.to_owned(), v[k].clone());
    }
    Value::Object(m)
}

fn ref_facts(a: &sf_assembly::Attachment) -> Value {
    a.reference.as_ref().map_or(Value::Null, |r| {
        json!({"kind": r.kind.as_str(), "index": r.index, "centre": r.centre, "size": r.size,
               "resolved": r.resolved})
    })
}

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
fn every_assembly_is_rebuilt_as_the_python_app_rebuilt_it() {
    sf_kernel::init();
    let fx = fixture();
    let scenarios = fx.as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        36,
        "the fixture changed size: read why before changing this"
    );
    let mut library = Library::new();
    let mut wrong: Vec<String> = Vec::new();
    for (name, sc) in scenarios {
        let model: Map<String, Value> = sc["input"].as_object().unwrap().clone();
        let base: PathBuf = root().join("oracle").join(sc["base"].as_str().unwrap());
        let mut asm = Assembly::from_model(&model);
        let scope = scope_of(&model);
        let built = rebuild(&mut asm, &scope, &base, &mut library, 0);
        let want = &sc["facts"];
        let mut problem = |what: String| wrong.push(format!("{name}: {what}"));

        // the report
        let r = &built.report;
        let wr = &want["report"];
        let errors: Vec<String> = wr["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap().to_owned())
            .collect();
        let missing: Vec<String> = wr["missing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap().to_owned())
            .collect();
        if (r.ok, r.dof as i64, r.placed as i64, &r.missing, &r.solver)
            != (
                wr["ok"].as_bool().unwrap(),
                wr["dof"].as_i64().unwrap(),
                wr["placed"].as_i64().unwrap(),
                &missing,
                &wr["solver"].as_str().unwrap().to_owned(),
            )
        {
            problem(format!("report {r:?} against {wr}"));
        }
        if r.errors
            .iter()
            .map(|e| e.replace(root().to_str().unwrap(), "<root>"))
            .collect::<Vec<_>>()
            != errors
        {
            problem(format!("errors {:?} against {errors:?}", r.errors));
        }

        // how much to trust where things ended: exactly when nothing is loose
        let mode = match (r.ok, r.dof) {
            (false, _) => 0,
            (true, 0) => 2,
            (true, _) => 1,
        };
        let tol = if mode == 2 { 1e-6 } else { 1e-5 };

        // the components
        for (o, w) in asm
            .occurrences
            .iter()
            .zip(want["occurrences"].as_array().unwrap())
        {
            let state = built.state(o.id).unwrap();
            if o.id != w["id"].as_i64().unwrap()
                || state.error
                    != w["error"]
                        .as_str()
                        .unwrap()
                        .replace("<root>", root().to_str().unwrap())
            {
                problem(format!(
                    "component {} error {:?} against {}",
                    o.id, state.error, w["error"]
                ));
            }
            if state.shape.is_some() != w["has_shape"].as_bool().unwrap() {
                problem(format!(
                    "component {} has_shape {}",
                    o.id,
                    state.shape.is_some()
                ));
            }
            let wp = Placement::new(
                v3(&w["placement"]["position"]),
                v3(&w["placement"]["rotation"]),
            );
            let (dp, dr) = apart(&o.placement, &wp);
            let (tp, tr) = match mode {
                2 => (1e-5, 1e-6),
                1 => (1e-3, 1e-3),
                _ => (f64::INFINITY, f64::INFINITY),
            };
            if dp > tp || dr > tr {
                problem(format!(
                    "component {} is {dp:.2e} mm and {dr:.2e} off",
                    o.id
                ));
            }
            // a part in its own coordinates does not depend on the solve
            let got = shape_facts(&state.shape);
            if let Some(d) =
                first_difference(&got, &w["shape"], &format!("component {} body", o.id), 1e-7)
            {
                problem(d);
            }
        }

        // the constraints
        for (c, w) in asm
            .constraints
            .iter()
            .zip(want["constraints"].as_array().unwrap())
        {
            let e = built
                .constraint_errors
                .get(&c.id)
                .cloned()
                .unwrap_or_default();
            if e != w["error"].as_str().unwrap() {
                problem(format!(
                    "constraint {} error {e:?} against {}",
                    c.id, w["error"]
                ));
            }
            for (side, a) in [("a", &c.a), ("b", &c.b)] {
                if let Some(d) = first_difference(
                    &a.frame.to_json(),
                    &w[side]["frame"],
                    &format!("constraint {} {side} frame", c.id),
                    1e-9,
                ) {
                    problem(d);
                }
                if let Some(d) = first_difference(
                    &ref_facts(a),
                    &w[side]["ref"],
                    &format!("constraint {} {side} ref", c.id),
                    1e-9,
                ) {
                    problem(d);
                }
            }
        }

        // the whole
        let got = shape_facts(&built.shape);
        let (got, wantshape) = if mode == 0 {
            (size_only(&got), size_only(&want["shape"]))
        } else {
            (got, want["shape"].clone())
        };
        if let Some(d) = first_difference(&got, &wantshape, "assembly body", tol) {
            problem(d);
        }
        let members: Vec<String> = built
            .members
            .iter()
            .map(|m| {
                m.as_ref().map_or(String::new(), |p| {
                    p.display()
                        .to_string()
                        .replace(root().to_str().unwrap(), "<root>")
                })
            })
            .collect();
        let want_members: Vec<String> = want["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m.as_str().unwrap_or("").to_owned())
            .collect();
        if members != want_members {
            problem(format!("members {members:?} against {want_members:?}"));
        }

        // the mass
        let want_mass = &want["mass_g"];
        match (&built.shape, want_mass.as_f64()) {
            (Some(shape), Some(w)) => {
                let got = mass_g(shape.properties().unwrap().volume, density_of(&model));
                if (got - w).abs() > 1e-6 * w.abs().max(1.0) {
                    problem(format!("mass {got} against {w}"));
                }
            }
            (None, None) => {}
            (g, w) => problem(format!("mass {:?} against {w:?}", g.is_some())),
        }

        // the parts list
        for (key, recurse) in [("bom", false), ("bom_deep", true)] {
            let rows: Vec<Value> = rows_for(&asm, &base, recurse)
                .into_iter()
                .map(|mut row| {
                    row.path = row.path.replace(root().to_str().unwrap(), "<root>");
                    row.key = row.key.replace(root().to_str().unwrap(), "<root>");
                    row.to_json()
                })
                .collect();
            let want_rows: Vec<Value> = want[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    for k in ["path", "key"] {
                        // a file that is not there has no path (the old program kept None)
                        let t = r[k]
                            .as_str()
                            .unwrap_or("")
                            .replace(root().to_str().unwrap(), "<root>");
                        r[k] = json!(t);
                    }
                    r
                })
                .collect();
            if let Some(d) =
                first_difference(&Value::Array(rows), &Value::Array(want_rows), key, 1e-9)
            {
                problem(d);
            }
        }
        let _ = HashMap::<i64, i64>::new();
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
}

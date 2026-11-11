#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 4): a sheet laid out and rebuilt, against the Python reference.
//!
//! 38 sheets made from the example nest: the nest as it is, arranged all over or only the new
//! parts, on a small sheet and with a big tool, parts moved and turned by hand; parts that are
//! suppressed, missing, found by name, not parts, or assemblies; a cut face that was never
//! remembered, picked by hand, flipped, drifted a little, nowhere near, or on the wrong side of
//! the sheet; sides for loops that are no longer there; tools and sheets from parameters. For
//! each, every step (what arranging gave each part, what a move did) and the rebuild that ends
//! it: the report, each part's error, profile, cut face and sides, and the toolpath.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::{first_difference, pass_facts, root};
use serde_json::{Map, Value, json};
use sf_assembly::{Library, scope_of};
use sf_cam::{Cam, PlacedPart, Rebuild, auto_arrange, move_part, rebuild, set_cut_face};

fn fixture() -> Value {
    let path = root().join("oracle/nests.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/nests.json"))
        .expect("parse")
}

fn snapshot(p: &PlacedPart) -> Value {
    let sides: Map<String, Value> = p.sides.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    json!({"id": p.id, "name": p.name, "position": p.position, "rotation": p.rotation, "mirror": p.mirror,
           "manual": p.manual, "laid_out": p.laid_out, "suppressed": p.suppressed, "sides": sides})
}

fn ref_facts(p: &PlacedPart) -> Value {
    p.cut_face.reference.as_ref().map_or(Value::Null, |r| {
        json!({"kind": r.kind.as_str(), "index": r.index, "centre": r.centre, "size": r.size, "resolved": r.resolved})
    })
}

fn facts(cam: &Cam, built: &Rebuild) -> Value {
    let root_text = root().display().to_string();
    let parts: Vec<Value> = cam
        .parts
        .iter()
        .map(|p| {
            let s = built.state(p.id).unwrap();
            let sides: Map<String, Value> = p.sides.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            let face = match (&s.shape, &s.face) {
                (Some(shape), Some(face)) => shape.faces().unwrap().iter().position(|f| f.same_as(face)).map_or(Value::Null, |i| json!(i)),
                _ => Value::Null,
            };
            json!({"id": p.id, "error": s.error.replace(&root_text, "<root>"), "has_shape": s.shape.is_some(),
                   "profile": s.profile.as_ref().map(|pr| pr.loops.iter().map(|l| json!({"key": l.key, "area": l.area, "outer": l.outer})).collect::<Vec<_>>()),
                   "profile_size": s.profile.as_ref().map(|pr| json!([pr.width, pr.height, pr.thickness])),
                   "sides": sides,
                   "cut_face": {"ref": ref_facts(p), "thickness": p.cut_face.thickness, "flip": p.cut_face.flip,
                                "manual": p.cut_face.manual, "warning": s.cut_warning, "error": s.cut_error, "face": face}})
        })
        .collect();
    let r = &built.report;
    json!({"report": {"ok": r.ok, "placed": r.placed, "missing": r.missing,
                      "errors": r.errors.iter().map(|e| e.replace(&root_text, "<root>")).collect::<Vec<_>>(),
                      "warnings": r.warnings, "message": r.message().replace(&root_text, "<root>")},
           "parts": parts, "passes": r.toolpath.passes.iter().map(pass_facts).collect::<Vec<_>>(),
           "tp": {"errors": r.toolpath.errors, "warnings": r.toolpath.warnings, "message": r.toolpath.message()}})
}

#[test]
fn every_sheet_is_laid_out_and_rebuilt_as_the_python_app_did() {
    sf_kernel::init();
    let fx = fixture();
    let scenarios = fx.as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        38,
        "the fixture changed size: read why before changing this"
    );
    let base: PathBuf = root().join("oracle/examples/plywood-tote");
    let mut library = Library::new();
    let (mut wrong, mut arranged) = (Vec::new(), 0);
    for (name, sc) in scenarios {
        let model: Map<String, Value> = sc["input"].as_object().unwrap().clone();
        let mut cam = Cam::from_model(&model);
        let scope = scope_of(&model);
        let mut built = rebuild(&mut cam, &scope, &base, &mut library);
        let mut steps = Vec::new();
        for op in sc["ops"].as_array().unwrap() {
            let op = op.as_array().unwrap();
            match op[0].as_str().unwrap() {
                "arrange" => {
                    let profiles: HashMap<i64, _> = built
                        .parts
                        .iter()
                        .filter_map(|s| s.profile.clone().map(|p| (s.id, p)))
                        .collect();
                    let n = auto_arrange(&mut cam, &profiles, &scope, op[1].as_bool().unwrap());
                    arranged += n;
                    steps.push(json!({"op": op, "arranged": n, "parts": cam.parts.iter().map(snapshot).collect::<Vec<_>>()}));
                }
                "move" => {
                    let position = op[2]
                        .as_array()
                        .map(|a| [a[0].as_f64().unwrap(), a[1].as_f64().unwrap()]);
                    move_part(
                        &mut cam,
                        op[1].as_i64().unwrap(),
                        position,
                        op[3].as_f64(),
                        op[4].as_bool(),
                    );
                    steps.push(json!({"op": op, "parts": cam.parts.iter().map(snapshot).collect::<Vec<_>>()}));
                }
                "rebuild" => {
                    built = rebuild(&mut cam, &scope, &base, &mut library);
                    steps.push(json!({"op": op, "facts": facts(&cam, &built)}));
                }
                "set_cut_face" => {
                    let id = op[1].as_i64().unwrap();
                    let body = built.state(id).unwrap().shape.clone().unwrap();
                    let face = body
                        .faces()
                        .unwrap()
                        .remove(op[2].as_u64().unwrap() as usize);
                    let ok = set_cut_face(&mut cam, id, &body, &face);
                    let p = cam.part(id).unwrap();
                    steps.push(json!({"op": op, "ok": ok,
                                      "cut_face": {"ref": ref_facts(p), "manual": p.cut_face.manual, "flip": p.cut_face.flip}}));
                }
                other => panic!("{other}"),
            }
        }
        built = rebuild(&mut cam, &scope, &base, &mut library);
        let mut written = Map::new();
        cam.write_into(&mut written);
        let model_out = json!({"next_id": written["next_id"], "sheet": written["sheet"], "tool": written["tool"], "parts": written["parts"]});
        let got = json!({"steps": steps, "facts": facts(&cam, &built), "parts": cam.parts.iter().map(snapshot).collect::<Vec<_>>(),
                         "model": model_out});
        let mut want = sc["result"].clone();
        plain_words(&mut want);
        let mut got = got;
        by_key(&mut got);
        by_key(&mut want);
        for side in [&mut got, &mut want] {
            for p in side["model"]["parts"].as_array_mut().unwrap() {
                if let Some(r) = p["cut_face"]["ref"].as_object_mut()
                    && let Some(l) = r.remove("local")
                    && let Some(l) = l.as_array()
                {
                    // where the face sits in the part's box: the old program measured the box
                    // from whatever mesh the shape happened to carry, so it is only a place
                    assert!(
                        l.iter().all(|x| (0.0..=1.0).contains(&x.as_f64().unwrap())),
                        "{name}: {l:?}"
                    );
                }
            }
        }
        if let Some(d) = first_difference(&got, &want, name, 1e-6) {
            wrong.push(d);
        }
    }
    assert!(arranged >= 20, "{arranged} parts arranged");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(30)].join("\n")
    );
}

/// The old program wrote the kind of surface in OpenCASCADE's own words; here they are plain.
fn plain_words(want: &mut Value) {
    for p in want["model"]["parts"].as_array_mut().unwrap() {
        if let Some(g) = p["cut_face"]["ref"].get_mut("geom")
            && let Some(text) = g.as_str()
        {
            *g = json!(sf_naming::normalise_geom(text));
        }
    }
}

/// Holes of the same size came in the order of the last digit of their areas in the old program,
/// which nobody can keep; here they come in the order of their keys. Compare both by key.
fn by_key(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k == "profile"
                    && let Some(a) = x.as_array_mut()
                {
                    a.sort_by_key(|l| {
                        (
                            l["key"] != "outer",
                            l["key"].as_str().unwrap_or("").to_owned(),
                        )
                    });
                }
                if k == "passes"
                    && let Some(a) = x.as_array_mut()
                {
                    for pass in a.iter_mut() {
                        pass["order"] = Value::Null;
                    }
                    a.sort_by_key(|p| {
                        (
                            p["part_id"].as_i64(),
                            p["outer"].as_bool(),
                            p["key"].as_str().unwrap_or("").to_owned(),
                        )
                    });
                }
                by_key(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(by_key),
        _ => {}
    }
}

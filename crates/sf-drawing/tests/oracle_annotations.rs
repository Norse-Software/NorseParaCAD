#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F8, step 4): what is written on a view and follows the model, against the
//! Python reference.
//!
//! 15 drawings: dimensions snapped to the corners of a block that follows it when it grows (at
//! full and half scale, from above, on a projected view) and is marked sick when its corners are
//! gone, one corner and one free point, notes with nothing to follow; snapping to corners at 42
//! places; parts lists of an assembly (flat and opened) and of a part, without a view or a
//! model, kept from the file when the models are cached; balloons reading their number from the
//! list; and where the components of an assembly land on the paper.

mod common;

use common::{first_difference, report_in_todays_words, root};
use serde_json::{Value, json};
use sf_drawing::{
    Annotation, Drawing, Generator, State, cache_from_json, nearest_corner, projected_vertices,
    resolved_orientation, snap, state_from_cache,
};

const PLACE: &str = "{root}";

fn replace(v: &Value, from: &str, to: &str) -> Value {
    match v {
        Value::String(s) => Value::String(s.replace(from, to)),
        Value::Array(a) => Value::Array(a.iter().map(|x| replace(x, from, to)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.replace(from, to), replace(x, from, to)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The old program wrote the kind of surface in OpenCASCADE's own words; here they are plain.
fn plain_words(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(g)) = m.get("geom") {
                let n = sf_naming::normalise_geom(g);
                m.insert("geom".into(), json!(n));
            }
            m.values_mut().for_each(plain_words);
        }
        Value::Array(a) => a.iter_mut().for_each(plain_words),
        _ => {}
    }
}

fn read() -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("oracle/annotations.json")).unwrap())
        .unwrap()
}

fn notes(d: &Drawing) -> Value {
    let list: Vec<Value> = d
        .sheets
        .iter()
        .flat_map(|s| s.annotations.iter())
        .map(|a| {
            json!({"id": a.id, "kind": a.kind, "view": a.view, "points": a.points,
                   "anchors": a.anchors.iter().map(|x| x.as_ref().map_or(Value::Null, sf_naming::ShapeRef::to_json)).collect::<Vec<_>>(),
                   "sick": a.sick, "item": a.item, "component": a.component})
        })
        .collect();
    let mut v = Value::Array(list);
    plain_words(&mut v);
    v
}

fn lists(d: &Drawing, state: &State) -> Value {
    let list: Vec<Value> = d
        .sheets
        .iter()
        .flat_map(|s| s.parts_lists.iter())
        .map(|t| {
            json!({"id": t.id, "error": state.lists.get(&t.id).cloned().unwrap_or_default(),
                        "rows": t.rows.iter().map(sf_assembly::Row::to_json).collect::<Vec<_>>()})
        })
        .collect();
    Value::Array(list)
}

#[test]
fn everything_written_on_a_view_follows_the_model_as_it_did_in_the_python_app() {
    sf_kernel::init();
    let fx = read();
    let scenarios = fx.as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        15,
        "the fixture changed size: read why before changing this"
    );
    let here = root().display().to_string();
    let (mut wrong, mut steps, mut sick, mut snapped) = (Vec::new(), 0, 0, 0);
    for (name, sc) in scenarios {
        let work = std::env::temp_dir().join(format!("sf-annot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        let folder = if sc["folder"] == "tote" {
            root().join("oracle/examples/plywood-tote")
        } else {
            for f in sc["files"].as_array().unwrap() {
                std::fs::copy(
                    root()
                        .join("oracle/drawing_models")
                        .join(f[0].as_str().unwrap()),
                    work.join(f[1].as_str().unwrap()),
                )
                .unwrap();
            }
            work.clone()
        };
        let mut input = replace(&sc["input"], PLACE, &here);
        let cache = input
            .as_object_mut()
            .unwrap()
            .remove("cache")
            .unwrap_or(json!({}));
        let mut doc = Drawing::from_model(input.as_object().unwrap());
        let mut state = state_from_cache(&doc, &cache_from_json(&json!({"views": cache})));
        let mut g = Generator::new();
        for (op, step) in sc["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(sc["steps"].as_array().unwrap())
        {
            steps += 1;
            let at = format!("{name}.{}", op[0].as_str().unwrap());
            let sid = doc.sheets[0].id;
            match op[0].as_str().unwrap() {
                "rebuild" => {
                    let r = g.rebuild(&mut doc, &mut state, &folder, op[1].as_bool().unwrap());
                    let got = json!({"ok": r.ok, "generated": r.generated, "cached": r.cached, "stale": r.stale,
                                     "missing": r.missing, "errors": r.errors, "message": r.message()});
                    wrong.extend(first_difference(
                        &got,
                        &report_in_todays_words(&step["report"]),
                        &format!("{at}.report"),
                        1e-9,
                    ));
                }
                "copy" => {
                    std::fs::copy(
                        root()
                            .join("oracle/drawing_models")
                            .join(op[1].as_str().unwrap()),
                        work.join(op[2].as_str().unwrap()),
                    )
                    .unwrap();
                }
                "anchor" => {
                    let (nid, vid, kind) = (
                        op[1].as_i64().unwrap(),
                        op[2].as_i64().unwrap(),
                        op[3].as_str().unwrap(),
                    );
                    let sheet = doc.sheet(sid).unwrap();
                    let v = sheet.view(vid).unwrap();
                    let shape = g.model_of(&doc, sheet, v, &folder).unwrap();
                    let (d, u) = resolved_orientation(&doc, sheet, v);
                    let centre = state[&vid].projection.as_ref().unwrap().centre;
                    let scale = doc.view_scale(sheet, v);
                    let at_index: std::collections::HashMap<usize, (f64, f64)> =
                        projected_vertices(&shape, d, u, centre, scale)
                            .into_iter()
                            .map(|(p, i)| (i, p))
                            .collect();
                    let (mut pts, mut anchors) = (Vec::new(), Vec::new());
                    for pick in op[4].as_array().unwrap() {
                        let Some(i) = pick.as_u64() else {
                            pts.push(vec![5.0, 5.0]);
                            anchors.push(None);
                            continue;
                        };
                        let (p, r) =
                            snap(&shape, d, u, at_index[&(i as usize)], centre, scale, 6.0);
                        pts.push(p.to_vec());
                        anchors.push(r);
                    }
                    let mut note = Annotation::new(kind);
                    (note.id, note.view, note.points, note.anchors) = (nid, vid, pts, anchors);
                    doc.sheets[0].annotations.push(note);
                }
                "note" => doc.sheets[0]
                    .annotations
                    .push(Annotation::from_json(&op[1])),
                "vertices" => {
                    let sheet = doc.sheet(sid).unwrap();
                    let v = sheet.view(op[1].as_i64().unwrap()).unwrap();
                    let shape = g.model_of(&doc, sheet, v, &folder).unwrap();
                    let (d, u) = resolved_orientation(&doc, sheet, v);
                    let centre = state[&v.id].projection.as_ref().unwrap().centre;
                    let got: Vec<Value> =
                        projected_vertices(&shape, d, u, centre, doc.view_scale(sheet, v))
                            .iter()
                            .map(|(p, i)| json!([[p.0, p.1], i]))
                            .collect();
                    snapped += got.len();
                    wrong.extend(first_difference(
                        &Value::Array(got),
                        &step["result"],
                        &format!("{at}.vertices"),
                        1e-9,
                    ));
                }
                "snap" => {
                    let sheet = doc.sheet(sid).unwrap();
                    let v = sheet.view(op[1].as_i64().unwrap()).unwrap();
                    let shape = g.model_of(&doc, sheet, v, &folder).unwrap();
                    let (d, u) = resolved_orientation(&doc, sheet, v);
                    let centre = state[&v.id].projection.as_ref().unwrap().centre;
                    let p = (op[2][0].as_f64().unwrap(), op[2][1].as_f64().unwrap());
                    let (point, r) = snap(
                        &shape,
                        d,
                        u,
                        p,
                        centre,
                        doc.view_scale(sheet, v),
                        op[3].as_f64().unwrap(),
                    );
                    let mut got = json!({"point": point, "ref": r.as_ref().map_or(Value::Null, sf_naming::ShapeRef::to_json)});
                    plain_words(&mut got);
                    let mut want = step["result"].clone();
                    plain_words(&mut want);
                    snapped += usize::from(r.is_some());
                    wrong.extend(first_difference(
                        &got,
                        &want,
                        &format!("{at} {}", op[2]),
                        1e-9,
                    ));
                }
                "targets" => {
                    let sheet = doc.sheet(sid).unwrap();
                    let v = sheet.view(op[1].as_i64().unwrap()).unwrap();
                    let seat = (op[2][0].as_f64().unwrap(), op[2][1].as_f64().unwrap());
                    let got: Vec<Value> = g
                        .balloon_targets(&doc, sheet, v, &state, &folder)
                        .iter()
                        .map(|t| {
                            let n = nearest_corner(t, seat);
                            json!({"path": t.path, "middle": [t.middle.0, t.middle.1],
                                   "corners": t.corners.iter().map(|c| json!([c.0, c.1])).collect::<Vec<_>>(),
                                   "nearest": [n.0, n.1]})
                        })
                        .collect();
                    let got = replace(&Value::Array(got), &here, PLACE);
                    wrong.extend(first_difference(
                        &got,
                        &step["result"],
                        &format!("{at}.{}", op[1]),
                        1e-6,
                    ));
                }
                "forget" => state.views.values_mut().for_each(|s| s.projection = None),
                other => panic!("{other}"),
            }
            let got_notes = replace(&notes(&doc), &here, PLACE);
            let mut want_notes = step["notes"].clone();
            plain_words(&mut want_notes);
            sick += got_notes
                .as_array()
                .unwrap()
                .iter()
                .filter(|n| n["sick"] == true)
                .count();
            wrong.extend(first_difference(
                &got_notes,
                &want_notes,
                &format!("{at}.notes"),
                1e-6,
            ));
            let got_lists = replace(&lists(&doc, &state), &here, PLACE);
            wrong.extend(first_difference(
                &got_lists,
                &step["lists"],
                &format!("{at}.lists"),
                1e-9,
            ));
        }
        let _ = std::fs::remove_dir_all(&work);
    }
    assert!(
        steps >= 90 && sick >= 4 && snapped >= 20,
        "{steps} steps, {sick} sick, {snapped} snapped"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}

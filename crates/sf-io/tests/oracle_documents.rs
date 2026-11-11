//! Differential and round-trip tests (F1) over every example document.
//!
//! Each of the 34 example files is read by the legacy reader and compared with
//! what the Python reference recorded in `oracle/fixtures`: kind, units,
//! parameters (with their evaluated values), feature types, and counts. Then it
//! is written as `.sforge` and read back, and nothing may differ, key order
//! included.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{close, example_path, fixtures, temp};
use serde_json::Value;
use sf_core::model::{DocKind, Document};
use sf_io::{legacy, sforge};

fn read(fx: &Value) -> Document {
    let path = example_path(fx);
    legacy::read(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", fx["source"]))
        .document
}

#[test]
fn there_are_34_fixtures() {
    assert_eq!(fixtures().len(), 34);
}

#[test]
fn every_example_matches_the_python_reference() {
    let mut wrong = Vec::new();
    for (_, fx) in fixtures() {
        let source = fx["source"].as_str().unwrap().to_owned();
        let doc = read(&fx);
        if doc.kind.as_str() != fx["kind"].as_str().unwrap() {
            wrong.push(format!("{source}: kind {:?}", doc.kind));
        }
        if doc.units != fx["manifest"]["units"].as_str().unwrap() {
            wrong.push(format!("{source}: units {}", doc.units));
        }
        match doc.kind {
            DocKind::Part | DocKind::Assembly => {
                let table = doc.parameters();
                let want = fx["parameters"].as_array().unwrap();
                if table.len() != want.len() {
                    wrong.push(format!(
                        "{source}: {} parameters, want {}",
                        table.len(),
                        want.len()
                    ));
                }
                for (got, w) in table.iter().zip(want) {
                    let ok = got.name == w["name"].as_str().unwrap()
                        && got.expression == w["expression"].as_str().unwrap()
                        && got.unit == w["unit"].as_str().unwrap()
                        && close(got.value, w["value"].as_f64().unwrap())
                        && got.error == w["error"].as_str().unwrap();
                    if !ok {
                        wrong.push(format!(
                            "{source}: parameter {} = {} [{}]",
                            got.name, got.value, got.error
                        ));
                    }
                }
            }
            DocKind::Drawing | DocKind::Cam => {
                let mut keys: Vec<&str> = doc.model.keys().map(String::as_str).collect();
                keys.sort_unstable();
                let want: Vec<&str> = fx["geometry_keys"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| k.as_str().unwrap())
                    .collect();
                if keys != want {
                    wrong.push(format!("{source}: model keys {keys:?}, want {want:?}"));
                }
            }
        }
        if doc.kind == DocKind::Part {
            let types: Vec<String> = doc.features().into_iter().map(|f| f.type_name).collect();
            let want: Vec<String> = fx["features"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t.as_str().unwrap().to_owned())
                .collect();
            if types != want {
                wrong.push(format!("{source}: features {types:?}, want {want:?}"));
            }
        }
        if doc.kind == DocKind::Assembly {
            let count = |key: &str| {
                doc.model
                    .get(key)
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            };
            if count("occurrences") as u64 != fx["occurrences"].as_u64().unwrap()
                || count("constraints") as u64 != fx["constraints"].as_u64().unwrap()
            {
                wrong.push(format!("{source}: occurrences/constraints differ"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn model_text(doc: &Document) -> String {
    serde_json::to_string(&Value::Object(doc.model.clone())).unwrap()
}

#[test]
fn every_example_survives_a_round_trip_through_sforge_without_loss() {
    let dir = temp("roundtrip");
    let mut wrong = Vec::new();
    for (n, (_, fx)) in fixtures().into_iter().enumerate() {
        let source = fx["source"].as_str().unwrap().to_owned();
        let doc = read(&fx);
        let target = dir.join(format!("{n}.sforge"));
        sforge::write(&target, &doc).unwrap_or_else(|e| panic!("{source}: {e}"));
        let back =
            sforge::read(&target, Some(doc.kind)).unwrap_or_else(|e| panic!("{source}: {e}"));
        if back != doc {
            wrong.push(format!("{source}: document differs after round trip"));
        }
        // equality of maps ignores key order, so compare the text as well
        if model_text(&back) != model_text(&doc) {
            wrong.push(format!("{source}: model text differs (order or numbers)"));
        }
        if format!("{:?}", back.extra) != format!("{:?}", doc.extra) {
            wrong.push(format!("{source}: extra members differ"));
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
fn writing_the_same_document_twice_gives_the_same_bytes() {
    let dir = temp("determinism");
    for (n, (_, fx)) in fixtures().into_iter().enumerate().take(6) {
        let doc = read(&fx);
        let (a, b) = (
            dir.join(format!("a{n}.sforge")),
            dir.join(format!("b{n}.sforge")),
        );
        sforge::write(&a, &doc).unwrap();
        sforge::write(&b, &doc).unwrap();
        assert_eq!(
            std::fs::read(&a).unwrap(),
            std::fs::read(&b).unwrap(),
            "{}",
            fx["source"]
        );
    }
}

#[test]
fn the_drawing_keeps_its_cache_member_and_the_thumbnail_survives() {
    let dir = temp("members");
    let mut saw_cache = false;
    let mut saw_thumbnail = false;
    for (n, (_, fx)) in fixtures().into_iter().enumerate() {
        let doc = read(&fx);
        saw_cache |= doc.extra.contains_key("cache.json");
        saw_thumbnail |= doc.thumbnail.is_some();
        let target = dir.join(format!("{n}.sforge"));
        sforge::write(&target, &doc).unwrap();
        let back = sforge::read(&target, None).unwrap();
        assert_eq!(back.thumbnail, doc.thumbnail, "{}", fx["source"]);
        assert_eq!(
            back.extra.keys().collect::<Vec<_>>(),
            doc.extra.keys().collect::<Vec<_>>()
        );
    }
    assert!(
        saw_cache,
        "no example carried a cache member, so that path is untested"
    );
    assert!(
        saw_thumbnail,
        "no example carried a thumbnail, so that path is untested"
    );
}

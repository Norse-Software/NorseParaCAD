#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A section of an assembly through the real server, with parts the catalogue made: a screw in its
//! tapped hole does not take the housing away, fasteners are drawn whole and other catalogue parts
//! cut, and `drawing_set_section_parts` changes that. The housing is 160 x 40 x 14 with a hole 5
//! across under an M6 screw 20 long, whose tip so stands 6 under it.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

fn section(c: &mut Client) -> Value {
    c.ok("drawing_info", json!({}))["sheets"][0]["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["kind"] == "section")
        .unwrap()
        .clone()
}

fn states(v: &Value) -> Vec<(String, String)> {
    let mut l: Vec<(String, String)> = v["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap().to_owned(),
                p["state"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    l.sort();
    l
}

#[test]
fn an_agent_sections_an_assembly_of_catalogue_parts_and_says_which_are_cut() {
    let mut r = Client::start(&["--read-only"]);
    assert!(
        !r.tool_names()
            .contains(&"drawing_set_section_parts".to_owned())
    );
    r.finish();

    let dir = scratch("section-parts");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let listed = c.ok("commands_list", json!({}));
    let spec = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "drawing.set_section_parts")
        .unwrap()
        .clone();
    assert!(spec["description"].as_str().unwrap().contains("Example: {"));

    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 160, "b": 40, "c": 14}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 2.5, "b": 20, "origin": [20, 20, -3], "operation": "cut"}),
    );
    c.ok("document_save", json!({"path": "housing.sforge"}));
    for (kind, size, length, file) in [
        ("iso4762", "M6", Some(20), "screw"),
        ("iso4032", "M6", None, "nut"),
        ("iso7089", "M6", None, "washer"),
        ("iso2338", "6", Some(20), "pin"),
        ("iso15", "6204", None, "bearing"),
    ] {
        let mut a = json!({"kind": kind, "size": size, "path": format!("{file}.sforge")});
        if let Some(l) = length {
            a["length"] = json!(l);
        }
        c.ok("catalog_make", a);
    }
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "housing.sforge"}));
    // the screw in its hole, the rest standing in a row on the top of the housing
    for (file, x) in [
        ("screw", 20),
        ("nut", 45),
        ("washer", 65),
        ("pin", 85),
        ("bearing", 120),
    ] {
        c.ok(
            "assembly_place",
            json!({"path": format!("{file}.sforge"), "name": file, "position": [x, 20, 14]}),
        );
    }
    c.ok("document_save", json!({"path": "asm.sforge"}));
    c.ok("drawing_new", json!({"title": "Section"}));
    c.ok(
        "drawing_add_view",
        json!({"kind": "base", "file": "asm.sforge", "orientation": "top", "scale": 1,
               "at": [150, 200], "name": "Top"}),
    );
    c.ok(
        "drawing_add_view",
        json!({"kind": "section", "parent": "Top", "at": [150, 90], "name": "S"}),
    );
    let v = section(&mut c);
    assert!(
        (v["size"]["width"].as_f64().unwrap() - 160.0).abs() < 1e-3,
        "{v}"
    );
    let want = |cut: &[&str]| -> Vec<(String, String)> {
        let mut l: Vec<(String, String)> =
            ["bearing", "housing:1", "nut", "pin", "screw", "washer"]
                .iter()
                .map(|n| {
                    let s = if cut.contains(n) { "cut" } else { "whole" };
                    ((*n).to_owned(), s.to_owned())
                })
                .collect();
        l.sort();
        l
    };
    assert_eq!(states(&v), want(&["housing:1", "bearing"]));

    // the bearing whole too, and the screw cut after all
    let a = c.ok(
        "drawing_set_section_parts",
        json!({"view": "S", "whole": ["bearing"], "cut": ["screw"]}),
    );
    assert_eq!(a["fasteners"], "whole");
    assert_eq!(a["always_whole"], json!(["bearing"]));
    assert_eq!(a["drawn_cut"], 2);
    assert_eq!(states(&section(&mut c)), want(&["housing:1", "screw"]));
    // the two hatches can be told apart
    let h = c.ok("drawing_set_hatch", json!({"view": "S"}));
    let of = |n: &str| {
        let g = h["regions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["component"] == n)
            .unwrap();
        (g["angles"].clone(), g["spacing"].clone())
    };
    assert_ne!(of("housing:1"), of("screw"));
    c.finish();
}

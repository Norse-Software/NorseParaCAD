#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The acceptance test of F9: an agent cuts the plywood tote from a sheet, over MCP, and the
//! file it writes is the one the old program wrote.
//!
//! The brief:
//!
//! > The tote's parts are in the project folder (the old program's files: a base, two side
//! > panels and two end panels). Cut them from plywood 1220 x 610 x 12 with a 6 mm tool and a
//! > 20 mm clamp margin. Lay them out and look. Then put one side panel on top of the other, to
//! > see what is said, and mend it. Put the parts where the old program's nest had them, write
//! > the DXF and check it is the old program's file. Then drill a hole in the base, and see the
//! > sheet follow.
//!
//! "The same file" is compared entity by entity, not byte by byte: the old program cut the holes
//! of one size in the order of the last digit of their areas, and ran some arcs the long way
//! round the circle, so the same cuts come in another order and an arc may have its ends the
//! other way. What is compared is the set of lines, circles and polylines, and the arcs by
//! where they are and which two angles they run between (the middle of each is checked against
//! the cut in the step 5 tests).

mod common;

use std::collections::BTreeMap;

use base64::Engine as _;
use common::{Client, oracle, png_size, raw_call, scratch};
use serde_json::{Value, json};

fn part_of<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {info}"))
}

/// A DXF file as the set of its entities, arcs by place and ends.
fn entities(text: &str) -> (String, BTreeMap<String, usize>) {
    let text = text
        .replace("\r\n", "\n")
        .replace("-0.000000\n", "0.000000\n")
        .replace("\n50\n360.000000\n", "\n50\n0.000000\n")
        .replace("\n51\n360.000000\n", "\n51\n0.000000\n");
    let at = text.find("0\nSECTION\n2\nENTITIES\n").unwrap();
    let (head, body) = text.split_at(at);
    let mut set = BTreeMap::new();
    for e in body.split("\n0\n").skip(1) {
        let lines: Vec<&str> = e.lines().collect();
        let key = if lines[0] == "ARC" {
            let get = |code: &str| {
                let at = (1..lines.len())
                    .step_by(2)
                    .find(|&k| lines[k] == code)
                    .unwrap();
                lines[at + 1].parse::<f64>().unwrap()
            };
            let (a, b) = (get("50"), get("51"));
            format!(
                "ARC {} {:.4} {:.4} {:.4} {:.4} {:.4}",
                lines[2],
                get("10"),
                get("20"),
                get("40"),
                a.min(b),
                a.max(b)
            )
        } else {
            e.to_owned()
        };
        *set.entry(key).or_insert(0) += 1;
    }
    (head.to_owned(), set)
}

/// The layer of each entity, in the order they come: holes before the outline of each part.
fn layer_run(dxf: &str) -> Vec<String> {
    let text = dxf.replace("\r\n", "\n");
    let at = text.find("0\nSECTION\n2\nENTITIES\n").unwrap();
    text[at..]
        .split("\n0\n")
        .skip(1)
        .filter_map(|e| e.lines().nth(2).map(str::to_owned))
        .filter(|l| l.starts_with("CUT_"))
        .collect()
}

fn count(dxf: &str, kind: &str) -> usize {
    let lines: Vec<&str> = dxf.lines().collect();
    lines
        .chunks(2)
        .filter(|c| c[0].trim() == "0" && c.get(1) == Some(&kind))
        .count()
}

#[test]
fn an_agent_cuts_the_plywood_tote_and_writes_the_old_programs_file() {
    let dir = scratch("cam-tote");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    // the old program's parts, made new files (the old ones are only read)
    let from = oracle("examples/plywood-tote");
    for (old, new) in [
        ("Base", "base"),
        ("Side Panel", "side"),
        ("End Panel", "end"),
    ] {
        std::fs::copy(
            from.join(format!("{old}.pdat")),
            dir.join(format!("{old}.pdat")),
        )
        .unwrap();
        let opened = c.ok("document_open", json!({"path": format!("{old}.pdat")}));
        c.ok("document_save", json!({"doc": opened["doc"], "path": new}));
    }

    let sheet = c.ok("cam_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "cam_set_sheet",
        json!({"doc": sheet, "width": 1220, "height": 610, "thickness": 12, "margin": 20}),
    );
    c.ok("cam_set_tool", json!({"doc": sheet, "diameter": 6}));
    for (file, times) in [("base", 1), ("side", 2), ("end", 2)] {
        for _ in 0..times {
            c.ok(
                "cam_add_part",
                json!({"doc": sheet, "path": format!("{file}.sforge")}),
            );
        }
    }

    // laid out by the program: all five, sound, and told that the end panels are thinner
    let info = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(info["report"]["ok"], true, "{info}");
    assert_eq!(info["parts"].as_array().unwrap().len(), 5);
    assert_eq!(info["cuts"].as_array().unwrap().len(), 21, "{info}");
    let thin = info["report"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w.as_str().unwrap().contains("mm thick"))
        .count();
    assert_eq!(thin, 2, "{info}");
    let r = raw_call(&mut c, "cam_render", json!({"doc": sheet}));
    assert_eq!(r["isError"], json!(false), "{r}");
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(png_size(&png), (900, 600));
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(std::path::Path::new(&folder).join("20-tote-nest.png"), &png).unwrap();
    }
    let names: Vec<String> = info["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["base:1", "side:1", "side:2", "end:1", "end:2"]);

    // one side panel on top of the other: told, and the file refused
    let at = part_of(&info, "side:1")["position"].clone();
    c.ok(
        "cam_move_part",
        json!({"doc": sheet, "part": "side:2", "position": at}),
    );
    let crowded = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(crowded["report"]["ok"], false, "{crowded}");
    assert!(
        crowded["report"]["errors"].to_string().contains("overlap"),
        "{crowded}"
    );
    assert_eq!(
        c.err("cam_export_dxf", json!({"doc": sheet, "path": "tote"}))["code"],
        "incomplete_nest"
    );

    // the old program's places for them
    let old: Value =
        serde_json::from_str(&std::fs::read_to_string(oracle("nests.json")).unwrap()).unwrap();
    let old_parts = old["the_example_nest"]["input"]["parts"]
        .as_array()
        .unwrap();
    for (name, p) in names.iter().zip(old_parts) {
        c.ok("cam_move_part", json!({"doc": sheet, "part": name, "position": p["position"], "rotation": p["rotation"]}));
    }
    let placed = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(placed["report"]["ok"], true, "{placed}");
    assert_eq!(placed["cuts"].as_array().unwrap().len(), 21);
    let out = c.ok("cam_export_dxf", json!({"doc": sheet, "path": "tote"}));
    assert_eq!(out["cuts"], 21);
    let mine = std::fs::read_to_string(dir.join("tote.dxf")).unwrap();
    assert!(mine.contains("\r\n"));

    // the old program's file for the same nest
    let dxf: Value =
        serde_json::from_str(&std::fs::read_to_string(oracle("dxf.json")).unwrap()).unwrap();
    let theirs = dxf["nests"]["the_example_nest"]["plain"]["text"]
        .as_str()
        .unwrap();
    let ((head_mine, set_mine), (head_theirs, set_theirs)) = (entities(&mine), entities(theirs));
    assert_eq!(head_mine, head_theirs, "the header, layers and extent");
    assert_eq!(
        set_mine.values().sum::<usize>(),
        set_theirs.values().sum::<usize>()
    );
    let only_mine: Vec<_> = set_mine
        .iter()
        .filter(|(k, n)| set_theirs.get(*k) != Some(n))
        .take(3)
        .collect();
    let only_theirs: Vec<_> = set_theirs
        .iter()
        .filter(|(k, n)| set_mine.get(*k) != Some(n))
        .take(3)
        .collect();
    assert!(
        only_mine.is_empty() && only_theirs.is_empty(),
        "mine only: {only_mine:?}\ntheirs only: {only_theirs:?}"
    );

    // cut in the same order: the same run of holes and outlines, part by part
    assert_eq!(layer_run(&mine), layer_run(theirs));

    // a hole drilled in the base, in the base's own file: the sheet gets another cut
    let circles = count(&mine.replace("\r\n", "\n"), "CIRCLE");
    let base = c.ok("document_open", json!({"path": "base.sforge"}));
    let doc = base["doc"].as_str().unwrap();
    let sk = c.ok(
        "sketch_new",
        json!({"doc": doc, "face": {"where": {"facing": "top"}}}),
    );
    let sid = sk["sketch"].clone();
    c.ok(
        "sketch_add_circle",
        json!({"doc": doc, "sketch": sid, "center": [0, 0], "radius": 10}),
    );
    c.ok(
        "feature_add_hole",
        json!({"doc": doc, "sketch_id": sid, "diameter": 20, "through": true}),
    );
    c.ok(
        "document_save",
        json!({"doc": doc, "path": "base", "overwrite": true}),
    );
    let drilled = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(drilled["cuts"].as_array().unwrap().len(), 22, "{drilled}");
    assert_eq!(
        part_of(&drilled, "base:1")["loops"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "{drilled}"
    );
    c.ok(
        "cam_export_dxf",
        json!({"doc": sheet, "path": "tote", "overwrite": true}),
    );
    let after = std::fs::read_to_string(dir.join("tote.dxf"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(count(&after, "CIRCLE"), circles + 1);
    // the tool runs on the inside of a hole 20 across, so its centre line is a circle 7 in radius
    assert!(after.contains("\n40\n7.000000\n"), "no circle of radius 7");
}

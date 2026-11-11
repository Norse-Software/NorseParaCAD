#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Print preparation (F16) as MCP tools: listed with schemas and examples, the read-only server
//! keeps only the ones that look, and an agent places, turns, colours, checks and exports a
//! plate through the real server, undoes a step and saves the recipe with the part.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 14] = [
    "print_create",
    "print_get",
    "print_list",
    "print_set_plate",
    "print_place",
    "print_orient",
    "print_scale",
    "print_set_colour",
    "print_set_role",
    "print_set_sculpt",
    "print_set_options",
    "print_clear",
    "print_check",
    "print_export",
];

#[test]
fn the_print_commands_are_tools_with_schemas() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    assert_eq!(
        // the colour region, support and bottom (chamfer with brim, raft) tools have their own
        // lists (tests/print_region_tools.rs, tests/print_support_tools.rs,
        // tests/print_bottom_tools.rs)
        names
            .iter()
            .filter(|n| {
                n.starts_with("print_")
                    && !n.starts_with("print_region_")
                    && !n.starts_with("print_support_")
                    && *n != "print_chamfer_brim"
                    && *n != "print_raft"
                    && !n.starts_with("print_cavity_")
                    // the bed profiles have their own list (tests/print_bed_tools.rs)
                    && !n.starts_with("print_bed_")
                    // several plates have their own list (tests/print_plate_tools.rs)
                    && !n.starts_with("print_plate_")
                    && *n != "print_assign"
                    // the layer preview has its own list (tests/print_layers_tools.rs)
                    && !n.starts_with("print_layer")
            })
            .count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name} has no example"
        );
        assert!(spec["input_schema"].is_object());
        assert_eq!(spec["module"], json!("print"));
    }
    let orient = specs.iter().find(|s| s["name"] == "print.orient").unwrap();
    assert_eq!(orient["kind"], "write");
    assert!(orient["input_schema"]["properties"]["face"].is_object());
    let export = specs.iter().find(|s| s["name"] == "print.export").unwrap();
    assert_eq!(export["writes_files"], json!(true));
    let check = specs.iter().find(|s| s["name"] == "print.check").unwrap();
    assert_eq!(check["kind"], "read");
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_lists_and_checks_but_does_not_change_or_write() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in ["print_get", "print_list", "print_check"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in [
        "print_create",
        "print_place",
        "print_orient",
        "print_scale",
        "print_set_colour",
        "print_set_options",
        "print_export",
    ] {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_prepares_a_plate_checks_it_exports_it_and_saves_the_recipe() {
    let dir = scratch("print");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5, "operation": "new", "body_name": "Fin", "origin": [50, 0, 0]}),
    );
    c.ok(
        "print_create",
        json!({"plate": {"width": 220, "depth": 220}}),
    );
    let first = c.ok("print_list", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned();
    // a 30 degree turn about X: the 10 x 20 bottom hangs (cos 30 is past cos 45)
    c.ok("print_orient", json!({"body": first, "set": [30, 0, 0]}));
    let r = c.ok("print_check", json!({}));
    let a = r["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["body"] == json!(first))
        .unwrap()["overhang"]["area_mm2"]
        .as_f64()
        .unwrap();
    assert!((a - 200.0).abs() < 1e-6, "{r}");
    // undo the turn: nothing hangs
    c.ok("session_undo", json!({}));
    let r = c.ok("print_check", json!({}));
    assert_eq!(r["ready"], json!(true), "{r}");
    // the print scale: the 10 x 20 x 30 box printed at 1.5 is 15 x 30 x 45; undo takes it back
    let sc = c.ok("print_scale", json!({"body": first, "factor": 1.5}));
    let b = sc["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["body"] == json!(first))
        .unwrap();
    assert_eq!(b["scale"], json!(1.5));
    assert!((b["height"].as_f64().unwrap() - 45.0).abs() < 1e-6, "{b}");
    let refused = c
        .err("print_scale", json!({"body": first, "factor": 11}))
        .to_string();
    assert!(refused.contains("invalid_input"), "{refused}");
    c.ok("session_undo", json!({}));
    let r = c.ok("print_get", json!({}));
    assert_eq!(r["bodies"][0]["scale"], json!(1.0), "{r}");
    c.ok(
        "print_set_colour",
        json!({"body": "Fin", "slot": 2, "colour": "#D62828"}),
    );
    c.ok("print_set_role", json!({"body": "Fin", "role": "support"}));
    // the document says who the file names as its writer: Norse ParaCAD here, a plain core file
    let o = c.ok("print_set_options", json!({"writer": "norse_paracad"}));
    assert_eq!(o["writer"], json!("norse_paracad"));
    let e = c.ok("print_export", json!({"path": "plate.3mf"}));
    assert_eq!(e["writer"], json!("norse_paracad"));
    assert_eq!(e["objects"].as_array().unwrap().len(), 2);
    assert_eq!(e["objects"][1]["slot"], json!(2));
    assert!(dir.join("plate.3mf").exists());
    let again = c.err("print_export", json!({"path": "plate.3mf"}));
    assert!(again.to_string().contains("file_exists"), "{again}");
    // the 3MF is a ZIP with the model part
    let z = zip::ZipArchive::new(std::fs::File::open(dir.join("plate.3mf")).unwrap()).unwrap();
    let names: Vec<String> = z
        .file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .collect();
    assert!(names.iter().any(|n| n == "3D/3dmodel.model"), "{names:?}");
    // saved and opened again, the recipe is there
    c.ok("document_save", json!({"path": "part.sforge"}));
    c.ok("document_open", json!({"path": "part.sforge"}));
    let g = c.ok("print_get", json!({}));
    assert_eq!(g["exists"], json!(true));
    assert_eq!(g["plate"]["width"], json!(220.0));
    let fin = g["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["body"] == json!("Fin"))
        .unwrap();
    assert_eq!(fin["slot"], json!(2));
    assert_eq!(fin["role"], json!("support"));
    assert_eq!(fin["colour"], json!("#D62828"));
    assert_eq!(g["writer"], json!("norse_paracad"));
    c.finish();
}

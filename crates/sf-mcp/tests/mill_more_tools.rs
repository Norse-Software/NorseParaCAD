#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, second round, over MCP: the entry of a pocket (helix, ramp), waterline and
//! trochoidal operations and the cutting sheet's G-code are tools of the real server with their
//! fields in the schema; the sheet's text stays in the read-only server and the file does not.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn the_new_fields_and_the_sheet_g_code_are_tools_and_an_agent_uses_them() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in ["cam_sheet_post", "cam_sheet_export_gcode"] {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let spec = |n: &str| {
        specs
            .iter()
            .find(|s| s["name"] == json!(n))
            .unwrap()
            .clone()
    };
    let add = spec("cam.add_operation");
    for f in [
        "entry",
        "entry_angle",
        "helix_diameter",
        "scallop",
        "slot_width",
        "engagement",
    ] {
        assert!(add["input_schema"]["properties"][f].is_object(), "{f}");
    }
    for n in ["cam.sheet_post", "cam.sheet_export_gcode"] {
        let s = spec(n);
        assert!(s["description"].as_str().unwrap().contains("Example: {"));
        assert_eq!(s["module"], json!("cam"));
        for f in [
            "dialect",
            "material",
            "stepdown",
            "breakthrough",
            "entry_angle",
        ] {
            assert!(s["input_schema"]["properties"][f].is_object(), "{n}: {f}");
        }
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"cam_sheet_post".to_owned()));
    assert!(!names.contains(&"cam_sheet_export_gcode".to_owned()));
    r.finish();

    // an agent pockets with a helix, then cuts a sheet and writes its program
    let dir = scratch("mill-more");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    c.ok("cam_setup", json!({"origin": "plane:XY", "stock_top": 0}));
    c.ok(
        "cam_add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = c.ok(
        "cam_add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 4, "stepover": 2.4, "entry": "helix"}),
    );
    assert_eq!(made["plan"]["facts"]["entries"][0]["kind"], "helix");
    let e = c.err(
        "cam_set_operation",
        json!({"operation": "Pocket 1", "entry_angle": 90}),
    );
    assert!(e["message"].as_str().unwrap().contains("at most 45"), "{e}");
    c.ok("document_save", json!({"path": "block"}));
    let sheet = c.ok("cam_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "cam_set_sheet",
        json!({"doc": sheet, "width": 200, "height": 150, "thickness": 10, "margin": 10}),
    );
    c.ok(
        "cam_add_part",
        json!({"doc": sheet, "path": "block.sforge"}),
    );
    let post = c.ok("cam_sheet_post", json!({"doc": sheet, "dialect": "grbl"}));
    let text = post["text"].as_str().unwrap();
    assert!(text.contains("Not tried on a machine") && text.contains("G21"));
    assert!(
        text.contains("Z-10.2"),
        "through the 10 mm sheet and 0.2 more"
    );
    let out = c.ok(
        "cam_sheet_export_gcode",
        json!({"doc": sheet, "path": "sheet"}),
    );
    assert!(out["path"].as_str().unwrap().ends_with("sheet.nc"));
    assert!(dir.join("sheet.nc").exists());
    assert!(c.finish().success());
}

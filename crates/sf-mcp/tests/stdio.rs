#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The server as a client sees it: the real `sf-mcp` program, spoken to in raw
//! JSON-RPC over its standard input and output. Nothing here uses the MCP
//! library, so what is checked is the protocol on the wire.

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::{Client, png_size, raw_call, scratch};
use serde_json::{Value, json};

#[test]
fn the_handshake_names_the_server_and_tells_the_agent_how_to_work() {
    let mut c = Client::start(&[]);
    let init = c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    );
    let r = &init["result"];
    assert_eq!(r["serverInfo"]["name"], "norseparacad");
    // the version as people see it: the workspace version and the release label
    assert_eq!(
        r["serverInfo"]["version"],
        format!("{} alpha", env!("CARGO_PKG_VERSION"))
    );
    assert!(r["capabilities"]["tools"].is_object());
    let how = r["instructions"].as_str().unwrap();
    for must in [
        "part_new",
        "millimetres",
        "feature_add_",
        "session_undo",
        "commands_list",
    ] {
        assert!(how.contains(must), "the instructions leave out {must}");
    }
    assert!(c.finish().success());
}

#[test]
fn every_command_is_a_tool_with_a_description_a_schema_and_honest_hints() {
    let mut c = Client::start(&[]);
    let v = c.request("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap();
    // 10 core commands, 2 file commands and 25 part commands so far
    assert!(tools.len() >= 37, "{} tools", tools.len());
    for t in tools {
        let name = t["name"].as_str().unwrap();
        assert!(
            name.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
            "{name} would not do for every client"
        );
        assert!(t["description"].as_str().unwrap().len() > 20, "{name}");
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
    }
    let find = |n: &str| {
        tools
            .iter()
            .find(|t| t["name"] == n)
            .unwrap_or_else(|| panic!("no tool {n}"))
    };
    assert_eq!(
        find("part_rebuild")["annotations"]["readOnlyHint"],
        json!(true)
    );
    assert_eq!(
        find("feature_add_extrude")["annotations"]["readOnlyHint"],
        json!(false)
    );
    assert_eq!(
        find("feature_remove")["annotations"]["destructiveHint"],
        json!(true)
    );
    assert_eq!(
        find("document_save")["annotations"]["destructiveHint"],
        json!(true)
    );
    assert_eq!(
        find("feature_add_extrude")["annotations"]["destructiveHint"],
        json!(false)
    );
    let props = &find("feature_add_extrude")["inputSchema"]["properties"];
    assert!(
        props["regions"]["description"]
            .as_str()
            .unwrap()
            .contains("part_regions")
            || props["regions"]["description"]
                .as_str()
                .unwrap()
                .contains("part.regions")
    );
    assert!(c.finish().success());
}

#[test]
fn a_part_can_be_made_measured_changed_and_taken_back_over_the_wire() {
    let mut c = Client::start(&[]);
    let made = c.ok("part_new", json!({"title": "Block"}));
    assert_eq!(made["doc"], "doc1");

    let added = c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": 5}),
    );
    assert_eq!(added["built"], json!(true));
    let volume = added["bodies"][0]["volume"].as_f64().unwrap();
    assert!((volume - 1000.0).abs() < 1e-6, "{volume}");

    c.ok("param_set", json!({"name": "t", "expression": 8}));
    let edited = c.ok(
        "feature_update",
        json!({"feature": "Box", "set": {"c": "t"}}),
    );
    assert!((edited["bodies"][0]["volume"].as_f64().unwrap() - 1600.0).abs() < 1e-6);
    let measured = c.ok("part_measure", json!({}));
    assert!((measured["bodies"][0]["mass_g"].as_f64().unwrap() - 1.6).abs() < 1e-9);

    c.ok("session_undo", json!({}));
    c.ok("session_undo", json!({}));
    let back = c.ok("part_rebuild", json!({}));
    assert!((back["bodies"][0]["volume"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
    let history = c.ok("session_history", json!({}));
    assert_eq!(history["redo"].as_array().unwrap().len(), 2);
    assert!(c.finish().success());
}

#[test]
fn a_whole_piece_of_work_is_one_undo_step() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "session_begin_group",
        json!({"label": "Make a block with a post"}),
    );
    c.ok("feature_add_primitive", json!({"a": 40, "b": 40, "c": 10}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 20, "origin": [20, 20, 10]}),
    );
    c.ok("session_end_group", json!({}));
    assert_eq!(
        c.ok("document_info", json!({}))["features"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    c.ok("session_undo", json!({}));
    assert_eq!(c.ok("document_info", json!({}))["features"], json!([]));
    assert!(c.finish().success());
}

#[test]
fn failures_are_tool_errors_the_agent_can_read_and_act_on() {
    let mut c = Client::start(&[]);
    let none = c.err("document_info", json!({}));
    assert_eq!(none["code"], "no_document");
    assert!(none["hint"].as_str().unwrap().contains("part.new"));

    c.ok("part_new", json!({}));
    let typo = c.err("feature_add_primitive", json!({"kind": "box", "sise": 3}));
    assert_eq!(typo["code"], "invalid_input");
    assert!(typo["message"].as_str().unwrap().contains("sise"));

    let unknown = c.err("part_rebild", json!({}));
    assert_eq!(unknown["code"], "unknown_command");
    assert!(
        unknown["hint"].as_str().unwrap().contains("part.rebuild"),
        "{unknown}"
    );

    // a feature that does not build is an answer, not an error
    let (v, is_error) = c.tool("feature_add_hole", json!({"sketch_id": 9}));
    assert!(!is_error, "{v}");
    assert_eq!(v["result"]["built"], json!(false));
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("does not build")
    );
    assert!(c.finish().success());
}

#[test]
fn documents_are_saved_and_opened_inside_the_project_folder_only() {
    let dir = scratch("project");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 10, "b": 10, "c": 10}));
    let saved = c.ok("document_save", json!({"path": "cube"}));
    assert_eq!(saved["path"], dir.join("cube.sforge").display().to_string());
    assert!(dir.join("cube.sforge").exists());

    for path in ["../escape", "/tmp/escape-from-sf-mcp", "a/../../escape"] {
        assert_eq!(
            c.err("document_save", json!({"path": path}))["code"],
            "outside_project",
            "{path}"
        );
    }
    let opened = c.ok("document_open", json!({"path": "cube.sforge"}));
    assert_eq!(opened["doc"], "doc2");
    assert_eq!(opened["features"], 1);
    let again = c.ok("part_measure", json!({"doc": "doc2"}));
    assert!((again["total_volume"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_server_shows_and_allows_only_what_looks() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for gone in [
        "feature_add_extrude",
        "feature_remove",
        "param_set",
        "document_save",
        "session_undo_nothing",
    ] {
        assert!(
            !names.contains(&gone.to_owned()),
            "{gone} is offered in read-only mode"
        );
    }
    for kept in [
        "part_rebuild",
        "part_measure",
        "document_info",
        "document_open",
        "commands_list",
        "part_regions",
    ] {
        assert!(
            names.contains(&kept.to_owned()),
            "{kept} is missing in read-only mode"
        );
    }
    // asking for one anyway is refused with a reason
    c.ok("part_new", json!({}));
    let refused = c.err("feature_add_primitive", json!({}));
    assert_eq!(refused["code"], "read_only");
    assert!(refused["hint"].as_str().unwrap().contains("--read-only"));
    assert_eq!(c.ok("document_info", json!({}))["features"], json!([]));
    assert!(c.finish().success());
}

#[test]
fn the_tools_listed_are_the_commands_registered_and_no_others() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    let commands = c.ok("commands_list", json!({}));
    let mut from_commands: Vec<String> = commands["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().replacen('.', "_", 1))
        .collect();
    let mut listed = names.clone();
    listed.sort();
    from_commands.sort();
    assert_eq!(listed, from_commands);
    assert!(c.finish().success());
}

#[test]
fn the_program_explains_itself_and_refuses_bad_options() {
    let help = Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--read-only"));
    let bad = Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
        .arg("--frobnicate")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        bad.stdout.is_empty(),
        "nothing but protocol on standard output"
    );
    let missing = Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
        .args(["--project", "/no/such/folder"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn reading_a_step_file_writes_nothing_but_protocol_to_standard_output() {
    // OpenCASCADE prints transfer statistics to standard output when it reads a
    // file, unless the kernel has been told not to; one stray line would break
    // the connection. `request` fails the test on any line that is not JSON.
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/io");
    let mut c = Client::start(&["--project", folder.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    let imported = c.ok("feature_add_import", json!({"path": "box.step"}));
    assert_eq!(imported["built"], json!(true), "{imported}");
    assert!((imported["bodies"][0]["volume"].as_f64().unwrap() - 6000.0).abs() < 1e-6);
    let again = c.ok(
        "feature_add_import",
        json!({"path": "sphere.iges", "operation": "new"}),
    );
    assert_eq!(again["built"], json!(true), "{again}");
    assert!(c.finish().success());
}

#[test]
fn a_picture_comes_back_as_an_image_and_not_as_a_wall_of_text() {
    use base64::Engine as _;
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    let r = raw_call(
        &mut c,
        "view_render",
        json!({"view": "iso", "width": 320, "height": 200}),
    );
    assert_eq!(r["isError"], json!(false));
    let blocks = r["content"].as_array().unwrap();
    assert_eq!(blocks.len(), 2, "the description, then the picture");
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[1]["type"], "image");
    assert_eq!(blocks[1]["mimeType"], "image/png");
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(png_size(&png), (320, 200));
    // the text and the structured result carry the facts, without the picture's bytes
    let text = blocks[0]["text"].as_str().unwrap();
    assert!(text.len() < 2000, "{} characters of text", text.len());
    assert!(!text.contains("iVBOR"), "no base64 in the text");
    let structured = &r["structuredContent"];
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), *structured);
    assert!(structured["result"]["image"].get("data_base64").is_none());
    assert_eq!(structured["result"]["image"]["width"], 320);
    assert_eq!(structured["result"]["bodies_drawn"], json!(["Solid1"]));
    assert!(c.finish().success());
}

#[test]
fn a_sketch_can_be_looked_at_over_the_wire_too() {
    use base64::Engine as _;
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    let sk = c.ok("sketch_new", json!({}))["sketch"].as_i64().unwrap();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    );
    let r = raw_call(
        &mut c,
        "sketch_render",
        json!({"sketch": sk, "width": 400, "height": 300}),
    );
    let blocks = r["content"].as_array().unwrap();
    assert_eq!(blocks[1]["type"], "image");
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(png_size(&png), (400, 300));
    assert_eq!(r["structuredContent"]["result"]["grid_mm"], 5.0);
    assert!(r["structuredContent"]["result"]["legend"].is_object());
    assert!(c.finish().success());
}

#[test]
fn a_failed_picture_is_a_text_error_with_no_image() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    let r = raw_call(&mut c, "view_render", json!({}));
    assert_eq!(r["isError"], json!(true));
    assert_eq!(r["content"].as_array().unwrap().len(), 1);
    assert_eq!(r["structuredContent"]["error"]["code"], "nothing_to_draw");
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_may_draw_but_not_save_pictures() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for kept in ["view_render", "sketch_render"] {
        assert!(
            names.contains(&kept.to_owned()),
            "{kept} missing in read-only mode"
        );
    }
    assert!(
        !names.contains(&"view_save_image".to_owned()),
        "writing a picture to a file is writing a file"
    );
    assert!(c.finish().success());
}

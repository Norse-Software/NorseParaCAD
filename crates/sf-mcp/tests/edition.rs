#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An edition of the program: the basic one leaves out what only industry uses (cutting sheet
//! stock on a machine) and says why when it is asked for it; nothing is removed, and the full
//! edition has all of it.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn the_basic_edition_leaves_out_cutting_for_a_machine_and_says_so() {
    let mut basic = Client::start(&["--edition", "basic"]);
    let names = basic.tool_names();
    assert!(
        !names.iter().any(|n| n.starts_with("cam_")),
        "cam tools in the basic edition"
    );
    for everyday in [
        "part_new",
        "feature_add_extrude",
        "assembly_new",
        "drawing_new",
        "dxf_export_face",
        "view_render",
        "rule_add",
    ] {
        assert!(
            names.contains(&everyday.to_owned()),
            "{everyday} is for everyone"
        );
    }
    let e = basic.err("cam_new", json!({}));
    assert_eq!(e["code"], "not_in_edition");
    assert!(e["hint"].as_str().unwrap().contains("full edition"));
    basic.finish();

    let mut full = Client::start(&[]);
    let names = full.tool_names();
    assert!(
        names.contains(&"cam_new".to_owned()),
        "the full edition has it all"
    );
    let listed = full.ok("commands_list", json!({}));
    let cam = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "cam.new")
        .unwrap();
    assert_eq!(cam["tier"], "industrial");
    let part = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "part.new")
        .unwrap();
    assert_eq!(part["tier"], "basic");
    full.finish();
}

#[test]
fn an_edition_that_is_not_one_is_refused_at_the_start() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
        .args(["--edition", "pro"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--edition is `full` or `basic`"));
}

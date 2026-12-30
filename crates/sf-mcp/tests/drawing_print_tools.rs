#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Printing a drawing as MCP tools, through the real server: a plate 60 x 40 x 10 at full size on
//! an A3 sheet and a second A4 sheet. The numbers are worked out here: A3 fits A4 landscape with
//! 10 mm margins at min(277 / 420, 190 / 297) = 63.97 %, and the A4 sheet at
//! min(277 / 297, 190 / 210) = 90.48 %.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn the_print_tools_plan_and_write_and_say_what_is_wrong_in_plain_words() {
    let dir = scratch("print-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    c.ok(
        "document_save",
        json!({"path": "plate.sforge", "overwrite": true}),
    );
    c.ok("drawing_new", json!({"title": "Print"}));
    c.ok(
        "drawing_add_view",
        json!({"kind": "base", "file": "plate.sforge", "orientation": "top", "scale": 1.0, "at": [200, 150]}),
    );
    c.ok("drawing_add_sheet", json!({"size": "A4", "name": "Notes"}));

    // the plan: two pages, fit on A4
    let plan = c.ok("drawing_print_plan", json!({}));
    let pages = plan["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 2, "{plan}");
    let near = |v: &serde_json::Value, x: f64, tol: f64| (v.as_f64().unwrap() - x).abs() < tol;
    assert!(
        near(&pages[0]["percent"], 100.0 * 190.0 / 297.0, 0.01),
        "{plan}"
    );
    assert!(
        near(&pages[1]["percent"], 100.0 * 190.0 / 210.0, 0.01),
        "{plan}"
    );
    assert!(near(
        &pages[0]["printed_100mm"],
        100.0 * 190.0 / 297.0,
        0.01
    ));
    // true size on A4: the A3 sheet does not fit and is said to be cut off
    let t = c.ok(
        "drawing_print_plan",
        json!({"scale": "1:1", "sheets": "current"}),
    );
    assert_eq!(t["pages"].as_array().unwrap().len(), 1);
    assert_eq!(t["pages"][0]["cropped"], true, "{t}");
    assert_eq!(t["pages"][0]["true_size"], true);
    // a range and portrait paper
    let r = c.ok(
        "drawing_print_plan",
        json!({"sheets": "range", "range": "2", "orientation": "portrait"}),
    );
    assert_eq!(r["pages"][0]["sheet"], "Notes");
    assert!(near(&r["pages"][0]["paper_mm"][0], 210.0, 1e-6));

    // the file
    let w = c.ok(
        "drawing_print",
        json!({"path": "out", "paper": "A2", "scale": "1:1", "check_mark": true}),
    );
    assert_eq!(w["pages"].as_array().unwrap().len(), 2);
    let pdf = std::fs::read(dir.join("out.pdf")).unwrap();
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert!(text.contains("/Count 2"));
    // A2 is 594 x 420 mm
    assert!(
        text.contains("/MediaBox [0 0 1683.78 1190.551]"),
        "{text:.400}"
    );
    assert!(text.contains("(100 mm)"), "the check bar's label");

    // mistakes, said in plain words
    assert_eq!(
        c.err("drawing_print", json!({"path": "out"}))["code"],
        "file_exists"
    );
    assert!(
        c.err(
            "drawing_print_plan",
            json!({"sheets": "range", "range": "5"})
        )["message"]
            .as_str()
            .unwrap()
            .contains("outside the sheets")
    );
    assert!(
        c.err("drawing_print_plan", json!({"paper": "B7"}))["message"]
            .as_str()
            .unwrap()
            .contains("no paper")
    );
    assert!(
        c.err("drawing_print_plan", json!({"scale": "big"}))["message"]
            .as_str()
            .unwrap()
            .contains("not a print scale")
    );
    assert!(
        c.err("drawing_print_plan", json!({"margin": 80}))["message"]
            .as_str()
            .unwrap()
            .contains("margin")
    );
    c.err("drawing_print", json!({"path": "/tmp/outside-sf"}));
    c.err("drawing_print", json!({}));
    assert!(c.finish().success());
}

#[test]
fn the_writer_is_hidden_from_the_read_only_server_and_both_have_examples() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    for cmd in ["drawing.print", "drawing.print_plan"] {
        let spec = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == cmd)
            .unwrap_or_else(|| panic!("{cmd}"))
            .clone();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{cmd}"
        );
    }
    c.finish();
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(!names.contains(&"drawing_print".to_owned()));
    assert!(names.contains(&"drawing_print_plan".to_owned()));
    r.finish();
}

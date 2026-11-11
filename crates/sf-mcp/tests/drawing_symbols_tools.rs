#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The symbols and the view options of a drawing as MCP tools: listed with schemas and examples,
//! hidden from the read-only server, and used through the real server on a plate 60 x 40 x 10 and
//! a bar 200 x 10 x 10, with the answers checked against numbers worked out here and the mistakes
//! said in plain words.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

const WRITE: &[&str] = &[
    "drawing_add_surface_texture",
    "drawing_add_weld_symbol",
    "drawing_add_edge_symbol",
    "drawing_add_gdt_frame",
    "drawing_add_datum",
    "drawing_add_datum_target",
    "drawing_set_symbol",
    "drawing_set_break",
    "drawing_set_crop",
    "drawing_set_shading",
    "drawing_add_broken_out_section",
    "drawing_add_exploded_view",
];

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn part(c: &mut Client, file: &str, size: [u32; 3]) {
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
    );
    c.ok("document_save", json!({"path": file, "overwrite": true}));
}

fn view_of(c: &mut Client, file: &str, scale: f64) -> i64 {
    c.ok("drawing_new", json!({"title": "Marks"}));
    c.ok(
        "drawing_add_view",
        json!({"kind": "base", "file": file, "orientation": "top", "scale": scale, "at": [200, 150]}),
    )["view"]
        .as_i64()
        .unwrap()
}

#[test]
fn the_tools_are_listed_with_examples_and_the_writers_hidden_from_the_read_only_server() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in WRITE {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for t in WRITE {
        let cmd = t.replacen('_', ".", 1);
        let spec = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == cmd.as_str())
            .unwrap_or_else(|| panic!("{cmd}"))
            .clone();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{cmd}"
        );
        assert!(spec["input_schema"].is_object(), "{cmd}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in WRITE {
        assert!(!names.contains(&(*t).to_owned()), "{t} changes a drawing");
    }
    r.finish();
}

#[test]
fn an_agent_marks_a_plate_with_symbols_and_the_answers_say_where_they_went() {
    let dir = scratch("symbols-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    part(&mut c, "plate.sforge", [60, 40, 10]);
    let view = view_of(&mut c, "plate.sforge", 1.0);
    // a datum first, then a frame that refers to it: no warning for A, one for B
    let d = c.ok(
        "drawing_add_datum",
        json!({"view": view, "at": [-30.0, 0.0], "letter": "A"}),
    );
    assert!(near(d["at"][0].as_f64().unwrap(), -30.0), "{d}");
    let f = c.ok(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.0], "symbol": "perpendicularity", "zone": 0.05,
               "datums": ["A"]}),
    );
    assert_eq!(f["text"], "Perpendicularity 0.05 A", "{f}");
    assert_eq!(f["symbol"]["kind"], "gdt_frame");
    // texture, weld, edge and target
    let s = c.ok(
        "drawing_add_surface_texture",
        json!({"view": view, "at": [10.0, 20.4], "ra": 3.2}),
    );
    assert_eq!(s["text"], "Machined Ra 3.2", "{s}");
    assert!(near(s["at"][1].as_f64().unwrap(), 20.0));
    let w = c.ok(
        "drawing_add_weld_symbol",
        json!({"view": view, "at": [-10.0, 20.0],
               "arrow_side": {"kind": "fillet", "size": "a4"}, "all_around": true}),
    );
    assert!(w["text"].as_str().unwrap().contains("all around"), "{w}");
    c.ok(
        "drawing_add_edge_symbol",
        json!({"view": view, "at": [20.0, 20.0], "kind": "burr", "size": 0.5}),
    );
    c.ok(
        "drawing_add_datum_target",
        json!({"view": view, "at": [30.0, 5.0], "letter": "A", "number": 2}),
    );
    let info = c.ok("drawing_info", json!({}));
    let kinds: Vec<&str> = info["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        vec![
            "datum",
            "gdt_frame",
            "surface_texture",
            "weld",
            "edge_symbol",
            "datum_target"
        ]
    );
    // changing one is checked as the first time was
    let id = info["sheets"][0]["annotations"][2]["id"].as_i64().unwrap();
    c.ok(
        "drawing_set_symbol",
        json!({"annotation": id, "settings": {"ra": "0.8"}}),
    );
    let e = c.err(
        "drawing_set_symbol",
        json!({"annotation": id, "settings": {"lay": "wavy"}}),
    );
    assert!(e["message"].as_str().unwrap().contains("lay"), "{e}");
    // plain-English mistakes come back as errors with a hint
    let e = c.err(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [0.0, 20.0], "symbol": "flatness", "zone": 0.05, "datums": ["A"]}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("form tolerance"),
        "{e}"
    );
    let e = c.err(
        "drawing_add_surface_texture",
        json!({"view": view, "at": [0.0, 0.0]}),
    );
    assert_eq!(e["code"], "no_edge_near");
    assert!(e["hint"].as_str().unwrap().contains("free"), "{e}");
    let e = c.err(
        "drawing_add_datum",
        json!({"view": view, "at": [30.0, 0.0], "letter": "I"}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("capital letter"),
        "{e}"
    );
    assert!(c.finish().success());
}

#[test]
fn an_agent_breaks_a_bar_crops_it_and_dimensions_across_the_break() {
    let dir = scratch("viewfx-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    part(&mut c, "bar.sforge", [200, 10, 10]);
    let view = view_of(&mut c, "bar.sforge", 0.5);
    let r = c.ok(
        "drawing_set_break",
        json!({"view": view, "from": -15.0, "to": 15.0, "gap": 4.0}),
    );
    assert!(near(r["drawn_length"].as_f64().unwrap(), 74.0), "{r}");
    assert!(near(r["model_length"].as_f64().unwrap(), 200.0), "{r}");
    let d = c.ok(
        "drawing_add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-37.0, 2.5]}, {"at": [37.0, 2.5]}]}),
    );
    assert_eq!(d["dimension"]["caption"], "200", "{d}");
    let e = c.err(
        "drawing_set_break",
        json!({"view": view, "from": 60.0, "to": 70.0}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("inside the part"),
        "{e}"
    );
    c.ok("drawing_set_break", json!({"view": view, "remove": true}));
    // a crop of the whole bar's left end
    let r = c.ok(
        "drawing_set_crop",
        json!({"view": view, "shape": "rect", "box": [-60.0, -10.0, -40.0, 10.0]}),
    );
    assert!(near(r["size"]["width"].as_f64().unwrap(), 10.0), "{r}");
    let e = c.err(
        "drawing_set_crop",
        json!({"view": view, "shape": "rect", "box": [0.0, -1.0, 5.0, 1.0]}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("nothing inside"),
        "{e}"
    );
    assert!(c.finish().success());
}

#[test]
fn an_agent_shades_a_view_and_draws_an_exploded_assembly_with_balloons() {
    let dir = scratch("exploded-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    part(&mut c, "plate.sforge", [20, 20, 10]);
    part(&mut c, "block.sforge", [10, 10, 10]);
    let a = c.ok("assembly_new", json!({}))["doc"].clone();
    c.ok("assembly_place", json!({"doc": a, "path": "plate.sforge"}));
    c.ok(
        "assembly_place",
        json!({"doc": a, "path": "block.sforge", "position": [5, 5, 10]}),
    );
    let e = c.ok("explode_new", json!({"doc": a, "name": "Service"}))["explosion"].clone();
    c.ok(
        "explode_add_step",
        json!({"doc": a, "explosion": e, "components": ["block:1"], "direction": [0, 0, 1], "distance": 50}),
    );
    c.ok(
        "document_save",
        json!({"doc": a, "path": "stack.sforge", "overwrite": true}),
    );
    c.ok("drawing_new", json!({"title": "Stack"}));
    let r = c.ok(
        "drawing_add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front", "scale": 1.0}),
    );
    assert_eq!(r["balloons"], json!(2), "{r}");
    let view = r["view"].as_i64().unwrap();
    let info = c.ok("drawing_info", json!({}));
    let v = info["sheets"][0]["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == json!(view))
        .unwrap();
    assert!(near(v["size"]["height"].as_f64().unwrap(), 70.0), "{v}");
    let e = c.err(
        "drawing_add_exploded_view",
        json!({"file": "stack.sforge", "explosion": "Nope"}),
    );
    assert!(e["message"].as_str().unwrap().contains("Nope"), "{e}");
    assert!(e["hint"].as_str().unwrap().contains("Service"), "{e}");
    // shading, and turning the base view to a corner at the same time
    let r = c.ok(
        "drawing_set_shading",
        json!({"view": view, "shaded": true, "orientation": "iso"}),
    );
    assert!(r["faces"].as_u64().unwrap() >= 6, "{r}");
    let e = c.err(
        "drawing_set_shading",
        json!({"view": view, "orientation": "sideways"}),
    );
    assert!(e["message"].as_str().unwrap().contains("sideways"), "{e}");
    let _: Value = r;
    assert!(c.finish().success());
}

#[test]
fn an_agent_uses_fit_tolerances_the_rest_roughness_weld_finish_and_frame_modifiers() {
    let dir = scratch("wave2c-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // the read-only server lists the surfaces but cannot add one
    part(&mut c, "plate.sforge", [60, 40, 10]);
    let view = view_of(&mut c, "plate.sforge", 1.0);
    // a 20 mm dimension with the fit H7: ISO 286 gives +0.021 over 0 for 18 to 30 mm
    let d = c.ok(
        "drawing_add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-30.0, -20.0]}, {"at": [-10.0, -20.0]}],
               "fit": "H7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(d["dimension"]["caption"], "20 H7 +0.021/0", "{d}");
    // the rest roughness, one ordinary one, and the list
    let r = c.ok(
        "drawing_add_surface_texture",
        json!({"view": view, "at": [0.0, -30.0], "ra": 3.2, "others": true}),
    );
    assert_eq!(r["text"], "All other surfaces Ra 3.2", "{r}");
    c.ok(
        "drawing_add_surface_texture",
        json!({"view": view, "at": [0.0, 20.0], "ra": 1.6}),
    );
    let l = c.ok("drawing_list_surface_textures", json!({}));
    assert_eq!(l["count"], 2, "{l}");
    assert_eq!(l["all_other_surfaces"]["ra"], "3.2");
    assert_eq!(l["surfaces"][0]["ra"], "1.6");
    // a weld with a convex contour finished by grinding
    let w = c.ok(
        "drawing_add_weld_symbol",
        json!({"view": view, "at": [-10.0, 20.0],
               "arrow_side": {"kind": "fillet", "size": "a4", "contour": "convex", "finish": "G"}}),
    );
    assert!(
        w["text"].as_str().unwrap().contains("convex finish (G)"),
        "{w}"
    );
    // a frame with a maximum material condition and a projected zone of 12
    let f = c.ok(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [20.0, 20.0], "symbol": "position", "zone": 0.1,
               "diameter": true, "modifier": "MP", "projected": 12, "datums": ["A"]}),
    );
    assert_eq!(f["text"], "Position \u{d8}0.1 (M) (P) 12 A", "{f}");
    let e = c.err(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [20.0, 20.0], "symbol": "flatness", "zone": 0.1,
               "modifier": "P"}),
    );
    assert!(e["message"].as_str().unwrap().contains("projected"), "{e}");
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"drawing_list_surface_textures".to_owned()));
    assert!(!names.contains(&"drawing_add_surface_texture".to_owned()));
    r.finish();
}

#[test]
fn an_agent_uses_zone_forms_composite_frames_pair_fits_and_the_rest_roughness_link() {
    let dir = scratch("wave3c-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let names = c.tool_names();
    for t in ["drawing_link_rest_roughness", "drawing_set_exploded_trails"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    part(&mut c, "plate.sforge", [60, 40, 10]);
    let view = view_of(&mut c, "plate.sforge", 1.0);
    // a composite position frame with a combined zone and a datum with two circled letters
    let f = c.ok(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [20.0, 20.0], "symbol": "position", "zone": 0.5,
               "diameter": true, "zone_form": "CZ", "datums": ["A(MP)"],
               "lower": {"zone": 0.1, "datums": ["A"]}}),
    );
    assert_eq!(f["text"], "Position \u{d8}0.5 A(MP) CZ | 0.1 A", "{f}");
    let e = c.err(
        "drawing_add_gdt_frame",
        json!({"view": view, "at": [20.0, 20.0], "symbol": "position", "zone": 0.5,
               "datums": ["A"], "lower": {"zone": 0.9}}),
    );
    assert!(e["message"].as_str().unwrap().contains("finer zone"), "{e}");
    // a fit of two classes: 20 mm H7/g6
    let d = c.ok(
        "drawing_add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-30.0, -20.0]}, {"at": [-10.0, -20.0]}],
               "fit": "H7/g6", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(
        d["dimension"]["caption"], "20 H7/g6 H7 +0.021/0; g6 -0.007/-0.02",
        "{d}"
    );
    // the rest roughness in the title block follows the symbol
    c.ok(
        "drawing_add_surface_texture",
        json!({"view": view, "at": [0.0, -30.0], "ra": 3.2, "others": true}),
    );
    let r = c.ok("drawing_link_rest_roughness", json!({}));
    assert_eq!(r["value"], "Ra 3.2", "{r}");
    assert_eq!(r["linked"], json!(true));
    // a view that is no exploded view has no trails
    let e = c.err("drawing_set_exploded_trails", json!({"view": view}));
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("not an exploded view"),
        "{e}"
    );
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in ["drawing_link_rest_roughness", "drawing_set_exploded_trails"] {
        assert!(!names.contains(&t.to_owned()), "{t} changes a drawing");
    }
    r.finish();
}

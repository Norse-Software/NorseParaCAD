#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The CAM sheet document, against what can be worked out by hand.

mod common;

use common::root;
use serde_json::{Map, Value, json};
use sf_cam::{Cam, g3, scope_of};

fn model(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
fn the_example_nest_comes_through_the_old_reader_whole() {
    let doc = sf_io::legacy::read(&root().join("oracle/examples/plywood-tote/Tote Nest.cdat"))
        .unwrap()
        .document;
    let cam = Cam::from_model(&doc.model);
    assert_eq!(cam.parts.len(), 5);
    let scope = scope_of(&doc.model);
    let stock = cam.stock(&scope);
    assert_eq!(
        (stock.width, stock.height, stock.thickness, stock.margin),
        (1220.0, 610.0, 12.0, 20.0)
    );
    assert_eq!(stock.inner(), (20.0, 20.0, 1200.0, 590.0));
    let tool = cam.tool(&scope);
    assert_eq!(
        (tool.diameter, tool.radius(), tool.plunge),
        (6.0, 3.0, true)
    );
    assert_eq!(tool.label(), "6 mm straight, 2 flute");
    assert!(
        cam.parts
            .iter()
            .all(|p| p.cut_face.known() && p.laid_out && !p.suppressed)
    );
    // read, written back and read again: the same sheet
    let mut written = doc.model.clone();
    cam.write_into(&mut written);
    assert_eq!(Cam::from_model(&written), cam);
}

#[test]
fn what_is_not_the_sheets_own_is_left_alone_and_unknown_keys_are_kept() {
    let m = model(json!({
        "units": "mm", "rules": [1], "material": "Birch", "parameters": [],
        "sheet": {"width": "100", "colour": "red"}, "tool": {"diameter": "3", "coolant": true},
        "parts": [{"id": 1, "ref": {"path": "A.pdat"}, "note": "x", "cut_face": {"thickness": 3, "hint": 1},
                   "position": [1, 2]}],
        "future": [1, 2]
    }));
    let cam = Cam::from_model(&m);
    let mut out = m.clone();
    cam.write_into(&mut out);
    for key in ["units", "rules", "material", "parameters", "future"] {
        assert_eq!(out[key], m[key], "{key}");
    }
    assert_eq!(out["sheet"]["colour"], "red");
    assert_eq!(out["tool"]["coolant"], true);
    assert_eq!(out["parts"][0]["note"], "x");
    assert_eq!(out["parts"][0]["cut_face"]["hint"], 1);
    assert_eq!(out["components"][0]["path"], "A.pdat");
}

#[test]
fn the_sheet_and_tool_are_numbers_over_the_parameters_or_the_stand_in() {
    let m = model(json!({
        "parameters": [{"name": "w", "expression": "20 * 2", "unit": "mm", "comment": ""}],
        "sheet": {"width": "w * 30", "height": "nope", "thickness": "w / 4", "margin": "w / 2"},
        "tool": {"diameter": "w / 8", "lead_length": "-3"}
    }));
    let cam = Cam::from_model(&m);
    let scope = scope_of(&m);
    let s = cam.stock(&scope);
    assert_eq!(
        (s.width, s.height, s.thickness, s.margin),
        (1200.0, 3000.0, 10.0, 20.0)
    );
    assert_eq!(cam.tool(&scope).diameter, 5.0);
    assert_eq!(cam.leads(&scope), 0.0, "a lead cannot be negative");
    let plain = Cam::from_model(&Map::new());
    let s = plain.stock(&Default::default());
    assert_eq!(
        (s.width, s.height, s.thickness, s.margin),
        (1500.0, 3000.0, 3.0, 15.0)
    );
}

#[test]
fn parts_are_named_numbered_and_found_by_id_and_a_side_is_set_and_read() {
    let m = model(json!({"parts": [
        {"ref": {"path": "Panel.pdat", "label": "Panel"}}, {"ref": {"path": "Panel.pdat", "label": "Panel"}},
        {"id": 9, "ref": {"path": "x/Plate.v2.pdat", "name": "Plate.v2.pdat"}, "suppressed": true}, {"ref": {}}]}));
    let mut cam = Cam::from_model(&m);
    let names: Vec<&str> = cam.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Panel:1", "Panel:2", "Plate.v2:1", "Part:1"]);
    let ids: Vec<i64> = cam.parts.iter().map(|p| p.id).collect();
    assert_eq!(ids, [10, 11, 9, 12]);
    assert_eq!(cam.new_id(), 13);
    assert_eq!(cam.unique_name("Panel"), "Panel:3");
    assert_eq!(cam.active().len(), 3);
    assert_eq!(cam.part(9).unwrap().name, "Plate.v2:1");
    assert!(cam.part(99).is_none());
    // a loop's side: what was said, else the default
    let p = &mut cam.parts[0];
    assert_eq!(p.side_for("outer", "outside"), "outside");
    p.set_side("outer", "inside");
    p.set_side("outer", "outside");
    p.set_side("hole@5,5", "inside");
    assert_eq!(p.side_for("outer", "inside"), "outside");
    assert_eq!(p.side_for("hole@5,5", "outside"), "inside");
    assert_eq!(p.sides.len(), 2, "one entry for each loop");
}

#[test]
fn labels_and_numbers_read_as_a_person_writes_them() {
    assert_eq!(g3(6.0), "6");
    assert_eq!(g3(6.35), "6.35");
    assert_eq!(g3(12.7), "12.7");
    assert_eq!(g3(0.125), "0.125");
    assert_eq!(g3(1234.0), "1.23e+03");
    assert_eq!(g3(999.5), "1e+03");
    assert_eq!(g3(0.00001), "1e-05");
    let cam = Cam::from_model(&model(json!({"tool": {"diameter": "6.35"}})));
    assert_eq!(cam.tool(&Default::default()).label(), "6.35 mm cutter");
}

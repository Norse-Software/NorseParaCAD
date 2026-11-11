#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the bridge tells the window about a drawing: the sheets, views and notes as the session
//! lists them, and the sheet drawn as things to draw.

use serde_json::json;
use sf_bridge::{Item, scene_of};
use sf_mcp::start_session;

#[test]
fn a_drawing_scene_has_its_views_notes_and_the_sheet_drawn() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-drw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    let d = h.call("part.new", json!({}))["result"]["doc"].clone();
    h.call(
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    assert_eq!(
        h.call(
            "document.save",
            json!({"doc": d, "path": "block.sforge", "overwrite": true})
        )["ok"],
        json!(true)
    );
    let doc = h.call("drawing.new", json!({"title": "Block"}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // an empty sheet: a frame and a title block, no views
    let d2 = doc.clone();
    let empty = h.run(move |s, _| scene_of(s, &d2)).unwrap();
    let info = empty.drawing.clone().expect("a drawing says what it holds");
    assert!(empty.bodies.is_empty());
    assert_eq!(
        (
            info.sheets.len(),
            info.sheets[0].views.len(),
            info.sheets[0].notes.len()
        ),
        (1, 0, 0)
    );
    assert_eq!((info.width, info.height), (420.0, 297.0), "A3 landscape");
    assert!(
        !info.items.is_empty(),
        "the frame and the title block are drawn"
    );
    assert!(
        info.properties
            .iter()
            .any(|(k, v)| k == "Title" && v == "Block"),
        "{:?}",
        info.properties
    );
    // the standard views
    let r = h.call(
        "drawing.add_standard_views",
        json!({"doc": doc, "file": "block.sforge"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let d2 = doc.clone();
    let info = h
        .run(move |s, _| scene_of(s, &d2))
        .unwrap()
        .drawing
        .unwrap();
    let sheet = info.sheet().unwrap();
    assert_eq!(sheet.views.len(), 4);
    assert_eq!(sheet.views[0].kind, "base");
    assert_eq!(
        (
            sheet.views[0].display.as_str(),
            sheet.views[0].file.as_deref()
        ),
        ("hidden", Some("block.sforge"))
    );
    assert!(
        sheet.views[1..]
            .iter()
            .all(|v| v.kind == "projected" && v.parent == sheet.views[0].id)
    );
    // the base view seen from the top is the 40 x 30 footprint, twice life size: 80 x 60
    assert_eq!(sheet.views[0].size, Some([80.0, 60.0]));
    assert!((sheet.views[0].scale - 2.0).abs() < 1e-9);
    assert!(info.report.ok, "{:?}", info.report);
    assert!(
        info.items
            .iter()
            .any(|i| matches!(i, Item::Line { .. } | Item::Path { .. })),
        "lines of the views"
    );
    // a dimension
    let base = sheet.views[0].id;
    let r = h.call(
        "drawing.add_dimension",
        json!({"doc": doc, "view": base, "kind": "linear",
        "points": [{"model": [0, 0, 0]}, {"model": [40, 0, 0]}]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let d2 = doc.clone();
    let info = h
        .run(move |s, _| scene_of(s, &d2))
        .unwrap()
        .drawing
        .unwrap();
    let n = &info.sheet().unwrap().notes;
    assert_eq!(n.len(), 1);
    assert_eq!(
        (n[0].kind.as_str(), n[0].view, n[0].anchored),
        ("linear", base, true)
    );
    assert!(n[0].caption.contains("40"), "{}", n[0].caption);
    assert!(
        info.items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text.contains("40")))
    );
    // a part has no drawing
    let p = h.call("part.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        h.run(move |s, _| scene_of(s, &p))
            .unwrap()
            .drawing
            .is_none()
    );
}

#[test]
fn tables_and_the_new_marks_of_a_drawing_are_read_into_the_sheet() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-tbl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    let d = h.call("part.new", json!({}))["result"]["doc"].clone();
    h.call(
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    h.call(
        "document.save",
        json!({"doc": d, "path": "block.sforge", "overwrite": true}),
    );
    let doc = h.call("drawing.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let view = h.call(
        "drawing.add_view",
        json!({"doc": doc, "kind": "base", "file": "block.sforge", "orientation": "top",
               "scale": 1, "at": [200.0, 150.0]}),
    )["result"]["view"]
        .clone();
    // a custom table at a place, a dimension with a tolerance and a fit, a baseline pair
    let r = h.call(
        "drawing.add_custom_table",
        json!({"doc": doc, "columns": ["PART", "QTY"], "rows": [["Plate", 2], ["Bolt", "8"]],
               "at": [300.0, 100.0], "corner": "top-right", "title": "LIST"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = h.call(
        "drawing.add_dimension",
        json!({"doc": doc, "view": view, "kind": "linear",
               "points": [{"model": [0, 0, 0]}, {"model": [40, 0, 0]}],
               "tolerance": {"kind": "deviation", "plus": 0.2, "minus": 0.1}, "fit": "H7"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = h.call(
        "drawing.add_baseline_dimensions",
        json!({"doc": doc, "view": view, "origin": {"model": [0, 0, 0]},
               "points": [{"model": [40, 0, 0]}], "direction": "horizontal"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let d2 = doc.clone();
    let info = h
        .run(move |s, _| scene_of(s, &d2))
        .unwrap()
        .drawing
        .unwrap();
    let sheet = info.sheet().unwrap();
    assert_eq!(sheet.tables.len(), 1);
    let t = &sheet.tables[0];
    assert_eq!((t.kind.as_str(), t.title.as_str()), ("custom", "LIST"));
    assert_eq!(
        (t.at, t.corner.as_str(), t.view),
        ([300.0, 100.0], "top-right", 0)
    );
    assert_eq!(t.columns, ["PART", "QTY"]);
    assert_eq!(t.rows, [["Plate", "2"], ["Bolt", "8"]]);
    assert_eq!(t.widths.len(), 2);
    // 7 high a row: a title, the headings and two rows
    assert_eq!(t.size[1], 28.0);
    assert!((t.size[0] - t.widths.iter().sum::<f64>()).abs() < 1e-9);
    // placed by its top right corner: it hangs to the left of and below the point
    let b = t.bounds();
    assert_eq!((b[2], b[3]), (300.0, 100.0));
    assert_eq!((b[0], b[1]), (300.0 - t.size[0], 100.0 - 28.0));
    // the annotations carry their tolerance, fit and direction
    let dim = &sheet.notes[0];
    let tol = dim.tolerance.as_ref().unwrap();
    assert_eq!(
        (tol.kind.as_str(), tol.plus, tol.minus),
        ("deviation", 0.2, 0.1)
    );
    assert_eq!((dim.fit.as_str(), dim.axis.as_str()), ("H7", ""));
    let base = &sheet.notes[1];
    assert_eq!(base.axis, "horizontal");
    assert!(base.tolerance.is_none() && base.fit.is_empty());
    // the table is drawn
    assert!(
        info.items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == "Plate"))
    );
}

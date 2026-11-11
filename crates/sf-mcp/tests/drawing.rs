#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawings over MCP: an agent draws the side panel on an A3 sheet, then the tote with its
//! parts list and balloons, looks at the sheet, writes PDF, SVG, DXF and PNG, and sees a part
//! change come through to the drawing.

mod common;

use std::path::Path;

use base64::Engine as _;
use common::{Client, oracle, png_size, raw_call, scratch};
use serde_json::{Value, json};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(1.0)
}

fn look(c: &mut Client, args: Value, name: &str) -> Value {
    let r = raw_call(c, "drawing_render", args.clone());
    assert_eq!(r["isError"], json!(false), "{r}");
    let blocks = r["content"].as_array().unwrap();
    assert_eq!(blocks[1]["type"], "image");
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    let result = &r["structuredContent"]["result"];
    assert_eq!(
        (u64::from(png_size(&png).0), u64::from(png_size(&png).1)),
        (
            result["image"]["width"].as_u64().unwrap(),
            result["image"]["height"].as_u64().unwrap()
        )
    );
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(Path::new(&folder).join(format!("{name}.png")), &png).unwrap();
    }
    result.clone()
}

fn copy_tote(dir: &Path) {
    let from = oracle("examples/plywood-tote");
    for f in [
        "Base.pdat",
        "End Panel.pdat",
        "Side Panel.pdat",
        "Tote.adat",
    ] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
}

fn sheet0(info: &Value) -> &Value {
    &info["sheets"][0]
}

fn view<'a>(info: &'a Value, id: &Value) -> &'a Value {
    sheet0(info)["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| &v["id"] == id)
        .unwrap_or_else(|| panic!("no view {id} in {info}"))
}

#[test]
fn an_agent_draws_the_side_panel_and_the_tote() {
    let dir = scratch("drawing");
    copy_tote(&dir);
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    let made = c.ok("drawing_new", json!({"title": "Side panel", "size": "A3"}));
    let doc = made["doc"].as_str().unwrap().to_owned();
    assert_eq!(made["angle"], "first");
    c.ok(
        "drawing_set_properties",
        json!({"doc": doc, "author": "Tux", "revision": "B"}),
    );

    // three views and an isometric at a scale that fits
    let std = c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "Side Panel.pdat"}),
    );
    assert_eq!(std["report"]["ok"], true, "{std}");
    let ids = std["views"].as_array().unwrap().clone();
    assert_eq!(ids.len(), 4);
    for id in &ids {
        let v = view(&std, id);
        assert!(v.get("error").is_none(), "{v}");
        assert!(v["lines"].as_u64().unwrap() > 0, "{v}");
    }
    let front = view(&std, &ids[0]);
    let (w, h) = (
        front["size"]["width"].as_f64().unwrap(),
        front["size"]["height"].as_f64().unwrap(),
    );
    assert!(w > 0.0 && h > 0.0);

    // a section across the front view, and a detail
    let section = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "section", "parent": ids[0]}),
    );
    let sid = section["view"].clone();
    assert_eq!(view(&section, &sid)["letter"], "A", "{section}");
    assert!(view(&section, &sid)["lines"].as_u64().unwrap() > 0);
    let detail = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "detail", "parent": ids[0]}),
    );
    assert!(
        view(&detail, &detail["view"])["lines"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "{detail}"
    );

    // no view stands on another
    let boxes: Vec<(i64, [f64; 4])> = sheet0(&detail)["views"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v.get("size").is_some())
        .map(|v| {
            let (x, y) = (v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap());
            let (w, h) = (
                v["size"]["width"].as_f64().unwrap(),
                v["size"]["height"].as_f64().unwrap(),
            );
            (
                v["id"].as_i64().unwrap(),
                [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0],
            )
        })
        .collect();
    assert_eq!(boxes.len(), 6, "{detail}");
    for (k, (a, p)) in boxes.iter().enumerate() {
        for (b, q) in &boxes[k + 1..] {
            let apart = p[2] <= q[0] || q[2] <= p[0] || p[3] <= q[1] || q[3] <= p[1];
            assert!(apart, "views {a} and {b} overlap: {p:?} {q:?}");
        }
    }

    // dimensions on the length (corner to corner) and one fixed to the model
    let info0 = c.ok("drawing_info", json!({"doc": doc}));
    assert_eq!(info0["report"]["ok"], true, "{info0}");
    let dim = c.ok(
        "drawing_add_dimension",
        json!({"doc": doc, "view": ids[0], "kind": "linear", "reach": 10,
               "points": [{"at": [-w / 2.0, -h / 2.0]}, {"at": [w / 2.0, -h / 2.0]}]}),
    );
    let read = dim["dimension"]["caption"].as_str().unwrap().to_owned();
    assert!(read.chars().any(|ch| ch.is_ascii_digit()), "{dim}");
    assert_eq!(dim["dimension"]["sick"], false);
    assert_eq!(dim["dimension"]["anchored"], true, "{dim}");
    // a wrong count of points is refused
    let e = c.err(
        "drawing_add_dimension",
        json!({"doc": doc, "view": ids[0], "kind": "angular", "points": [{"at": [0, 0]}]}),
    );
    assert_eq!(e["code"], "invalid_input");
    // an unknown view says what there is
    let e = c.err(
        "drawing_add_dimension",
        json!({"doc": doc, "view": 9999, "kind": "linear", "points": [{"at": [0, 0]}, {"at": [1, 0]}]}),
    );
    assert_eq!(e["code"], "unknown_view");
    assert!(e["hint"].as_str().unwrap().contains("views are"));

    // we look at it
    let pic = look(&mut c, json!({"doc": doc, "width": 1400}), "30-side-panel");
    assert_eq!(pic["image"]["width"], 1400);

    // write it out
    for (tool, file) in [
        ("drawing_export_pdf", "panel"),
        ("drawing_export_svg", "panel"),
        ("drawing_export_dxf", "panel"),
        ("drawing_export_png", "panel"),
    ] {
        let o = c.ok(tool, json!({"doc": doc, "path": file}));
        assert!(Path::new(o["path"].as_str().unwrap()).exists(), "{o}");
    }
    let pdf = std::fs::read(dir.join("panel.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let svg = std::fs::read_to_string(dir.join("panel.svg")).unwrap();
    assert!(svg.contains("<svg"));
    let dxf = std::fs::read_to_string(dir.join("panel.dxf")).unwrap();
    assert!(dxf.contains("SECTION"));
    assert_eq!(
        png_size(&std::fs::read(dir.join("panel.png")).unwrap()).0,
        2480
    );
    // not over a file, unless said, and not outside the project
    assert_eq!(
        c.err("drawing_export_pdf", json!({"doc": doc, "path": "panel"}))["code"],
        "file_exists"
    );
    c.ok(
        "drawing_export_pdf",
        json!({"doc": doc, "path": "panel", "overwrite": true}),
    );
    c.err(
        "drawing_export_pdf",
        json!({"doc": doc, "path": "/tmp/outside-sf"}),
    );

    // a second sheet: the PDF has a page for each, or for the one asked for
    c.ok(
        "drawing_add_sheet",
        json!({"doc": doc, "size": "A4", "name": "Notes"}),
    );
    let both = c.ok("drawing_export_pdf", json!({"doc": doc, "path": "both"}));
    assert_eq!(both["pages"], 2, "{both}");
    let one = c.ok(
        "drawing_export_pdf",
        json!({"doc": doc, "path": "one", "sheet": "Notes"}),
    );
    assert_eq!(one["pages"], 1, "{one}");
    c.ok(
        "drawing_remove_sheet",
        json!({"doc": doc, "sheet": "Notes"}),
    );

    // saved and opened again: the lines are kept, nothing has to be drawn
    c.ok("document_save", json!({"doc": doc, "path": "side-panel"}));
    let again = c.ok("document_open", json!({"path": "side-panel.sforge"}));
    let info = c.ok("drawing_info", json!({"doc": again["doc"]}));
    assert_eq!(info["report"]["ok"], true, "{info}");
    assert_eq!(info["report"]["generated"], 0, "{info}");
    assert_eq!(sheet0(&info)["views"].as_array().unwrap().len(), 6);

    // the tote: a parts list and balloons
    let t = c.ok("drawing_new", json!({"title": "Tote", "size": "A3"}));
    let tdoc = t["doc"].as_str().unwrap().to_owned();
    let v = c.ok(
        "drawing_add_view",
        json!({"doc": tdoc, "kind": "base", "file": "Tote.adat", "orientation": "iso", "scale": 0.1}),
    );
    assert_eq!(v["report"]["ok"], true, "{v}");
    let vid = v["view"].clone();
    let list = c.ok("drawing_add_parts_list", json!({"doc": tdoc, "view": vid}));
    let rows = sheet0(&list)["parts_lists"][0]["rows"]
        .as_array()
        .unwrap()
        .clone();
    assert!(rows.len() >= 3, "{list}");
    let component = rows[0]["path"].as_str().map(str::to_owned);
    if let Some(comp) = component.filter(|p| !p.is_empty()) {
        let b = c.ok(
            "drawing_add_balloon",
            json!({"doc": tdoc, "view": vid, "component": comp}),
        );
        assert_eq!(b["balloon"]["item"], 1, "{b}");
    }
    look(&mut c, json!({"doc": tdoc}), "31-tote");
    let removed = c.err("drawing_remove_sheet", json!({"doc": tdoc}));
    assert_eq!(removed["code"], "last_sheet");
    assert!(near(1.0, 1.0));
}

#[test]
fn a_part_that_changes_makes_its_drawing_say_so_and_the_dimensions_follow() {
    let dir = scratch("drawing-follows");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    let bar = c.ok("part_new", json!({"title": "Bar"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "param_set",
        json!({"doc": bar, "name": "height", "expression": 20}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"doc": bar, "a": 100, "b": 40, "c": "height"}),
    );
    c.ok("document_save", json!({"doc": bar, "path": "bar"}));

    let d = c.ok("drawing_new", json!({"title": "Bar"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let std = c.ok(
        "drawing_add_standard_views",
        json!({"doc": d, "file": "bar.sforge"}),
    );
    let ids = std["views"].as_array().unwrap().clone();
    // the front view is the one under the plan: height is up on the paper
    let front = &ids[1];
    let bbox = c.ok("part_measure", json!({"doc": bar}));
    let lo = [0, 1, 2].map(|i| bbox["bodies"][0]["bbox"]["min"][i].as_f64().unwrap());
    let dim = c.ok(
        "drawing_add_dimension",
        json!({"doc": d, "view": front, "kind": "linear",
               "points": [{"model": [lo[0], lo[1], lo[2]]}, {"model": [lo[0], lo[1], lo[2] + 20.0]}]}),
    );
    assert_eq!(dim["dimension"]["anchored"], true, "{dim}");
    assert_eq!(dim["dimension"]["caption"], "20", "{dim}");
    let id = dim["annotation"].clone();

    // nothing has changed yet: nothing is out of date
    let info = c.ok("drawing_info", json!({"doc": d}));
    assert_eq!(info["report"]["stale"], json!([]), "{info}");

    // the part is made taller and saved: the drawing says its views are out of date
    c.ok(
        "param_set",
        json!({"doc": bar, "name": "height", "expression": 35}),
    );
    c.ok(
        "document_save",
        json!({"doc": bar, "path": "bar", "overwrite": true}),
    );
    let stale = c.ok("drawing_info", json!({"doc": d}));
    assert!(
        !stale["report"]["stale"].as_array().unwrap().is_empty(),
        "{stale}"
    );
    let r = c.ok("drawing_export_pdf", json!({"doc": d, "path": "bar"}));
    assert!(r.get("path").is_some());

    // drawn again: the dimension went with the corner
    let fresh = c.ok("drawing_update", json!({"doc": d}));
    assert_eq!(fresh["report"]["stale"], json!([]), "{fresh}");
    assert!(fresh["redrawn"].as_u64().unwrap() > 0, "{fresh}");
    let note = sheet0(&fresh)["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap();
    assert_eq!(note["caption"], "35", "{fresh}");
    assert_eq!(note["sick"], false);

    // and a model that is gone says so rather than breaking the drawing
    std::fs::remove_file(dir.join("bar.sforge")).unwrap();
    let gone = c.ok("drawing_info", json!({"doc": d}));
    assert_eq!(gone["report"]["ok"], false, "{gone}");
    assert!(near(1.0, 1.0));
}

#[test]
fn a_projected_view_goes_beside_its_parent_with_a_gap_on_the_side_asked_for() {
    let dir = scratch("drawing-sides");
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let base = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Side Panel.pdat", "orientation": "top", "scale": 0.25, "at": [150, 150]}),
    )["view"]
        .clone();
    let size = |info: &Value, id: &Value| {
        let v = view(info, id);
        (
            v["at"][0].as_f64().unwrap(),
            v["at"][1].as_f64().unwrap(),
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
        )
    };
    for (side, dx, dy) in [
        ("right", 1.0, 0.0),
        ("left", -1.0, 0.0),
        ("above", 0.0, 1.0),
        ("below", 0.0, -1.0),
    ] {
        let r = c.ok(
            "drawing_add_view",
            json!({"doc": doc, "kind": "projected", "parent": base, "side": side}),
        );
        let (px, py, pw, ph) = size(&r, &base);
        let (x, y, w, h) = size(&r, &r["view"]);
        let want = (
            px + dx * (pw + w) / 2.0 + dx * 18.0,
            py + dy * (ph + h) / 2.0 + dy * 18.0,
        );
        assert!(
            near(x, want.0) && near(y, want.1),
            "{side}: {x},{y} not {want:?}"
        );
    }
    // given a place, it stays there
    let r = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "projected", "parent": base, "at": [300, 40]}),
    );
    assert_eq!(view(&r, &r["view"])["at"], json!([300.0, 40.0]));
}

/// The box a view takes on the sheet: (left, bottom, right, top).
fn view_box(info: &Value, id: &Value) -> (f64, f64, f64, f64) {
    let v = view(info, id);
    let (x, y) = (v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap());
    let (w, h) = (
        v["size"]["width"].as_f64().unwrap(),
        v["size"]["height"].as_f64().unwrap(),
    );
    (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

fn apart(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.2 <= b.0 || a.0 >= b.2 || a.3 <= b.1 || a.1 >= b.3
}

/// An A3 sheet: the frame is 20 from the left and 10 from the other edges, the title block is 180
/// by 46 in the bottom right corner of the frame.
const FRAME: (f64, f64, f64, f64) = (20.0, 10.0, 410.0, 287.0);
const TITLE_BLOCK: (f64, f64, f64, f64) = (230.0, 10.0, 410.0, 56.0);

#[test]
fn a_projected_view_with_no_room_on_its_side_goes_to_the_free_area_not_over_the_title_block() {
    let dir = scratch("drawing-room");
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // a base view low on the sheet: "below" it is the title block and the edge of the frame
    let base = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Side Panel.pdat", "orientation": "top", "scale": 0.9, "at": [215, 80]}),
    )["view"]
        .clone();
    let r = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "projected", "parent": base, "side": "below"}),
    );
    let (new, old) = (view_box(&r, &r["view"]), view_box(&r, &base));
    assert!(
        new.0 >= FRAME.0 && new.1 >= FRAME.1 && new.2 <= FRAME.2 && new.3 <= FRAME.3,
        "inside the frame: {new:?}"
    );
    assert!(apart(new, TITLE_BLOCK), "clear of the title block: {new:?}");
    assert!(apart(new, old), "clear of its parent: {new:?} {old:?}");
}

#[test]
fn a_projected_view_that_fits_nowhere_at_its_scale_is_made_smaller_but_a_given_scale_is_kept() {
    let dir = scratch("drawing-shrink");
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // a base view as wide as the frame, in the middle: the strip left above and below is thin
    let base = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Side Panel.pdat", "orientation": "top", "scale": 1.3, "at": [215, 148]}),
    )["view"]
        .clone();
    let r = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "projected", "parent": base, "side": "right"}),
    );
    let new = view_box(&r, &r["view"]);
    let old = view_box(&r, &base);
    assert!(
        new.0 >= FRAME.0 && new.1 >= FRAME.1 && new.2 <= FRAME.2 && new.3 <= FRAME.3,
        "inside the frame: {new:?}"
    );
    assert!(apart(new, TITLE_BLOCK) && apart(new, old), "{new:?}");
    assert!(
        view(&r, &r["view"])["scale"].as_f64().unwrap() < 1.3,
        "smaller than its parent: {r}"
    );
    // a scale that was asked for is the person's: it stays, wherever the view lands
    let r = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "projected", "parent": base, "side": "right", "scale": 1.3}),
    );
    assert_eq!(view(&r, &r["view"])["scale"].as_f64().unwrap(), 1.3);
}

#[test]
fn a_parts_list_takes_a_corner_no_view_is_in() {
    let dir = scratch("drawing-list-corner");
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // with room at the bottom right, that is where it goes (above the title block)
    let top = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Side Panel.pdat", "orientation": "top", "scale": 0.5, "at": [215, 220]}),
    )["view"]
        .clone();
    let l = c.ok("drawing_add_parts_list", json!({"doc": doc, "view": top}));
    assert_eq!(
        sheet0(&l)["parts_lists"][0]["corner"],
        "bottom-right",
        "{l}"
    );
    c.ok(
        "drawing_remove_annotation",
        json!({"doc": doc, "id": l["parts_list"]}),
    );
    c.ok("drawing_remove_view", json!({"doc": doc, "view": top}));
    // a view that fills the bottom right above the title block
    let base = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Side Panel.pdat", "orientation": "top", "scale": 0.9, "at": [275, 100]}),
    )["view"]
        .clone();
    let l = c.ok("drawing_add_parts_list", json!({"doc": doc, "view": base}));
    let list = &sheet0(&l)["parts_lists"][0];
    assert_ne!(list["corner"], "bottom-right", "{list}");
    // a corner that was asked for is kept
    let l = c.ok(
        "drawing_add_parts_list",
        json!({"doc": doc, "view": base, "corner": "bottom-right"}),
    );
    assert_eq!(sheet0(&l)["parts_lists"][1]["corner"], "bottom-right");
}

#[test]
fn a_part_nobody_has_saved_can_be_drawn_by_its_id_and_the_drawing_follows_it() {
    let dir = scratch("drawing-open-part");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let part = c.ok("part_new", json!({"title": "Loose"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "feature_add_primitive",
        json!({"doc": part, "kind": "box", "a": 100, "b": 40, "c": 20}),
    );
    let d = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = c.ok(
        "drawing_add_view",
        json!({"doc": d, "kind": "base", "file": format!("open:{part}|Loose"), "orientation": "top", "scale": 1}),
    );
    assert_eq!(r["report"]["ok"], true, "{r}");
    let v = view(&r, &r["view"]);
    assert_eq!(
        v["file"].as_str().unwrap().rsplit('/').next().unwrap(),
        "Loose.sforge"
    );
    let wide = view_box(&r, &r["view"]);
    assert!(((wide.2 - wide.0) - 100.0).abs() < 1e-6, "{wide:?}");
    // the part grows and the drawing is told, then drawn again from the open part
    c.ok(
        "feature_add_primitive",
        json!({"doc": part, "kind": "box", "a": 160, "b": 40, "c": 20}),
    );
    let fresh = c.ok("drawing_update", json!({"doc": d}));
    assert_eq!(fresh["report"]["stale"], json!([]), "{fresh}");
    let after = view_box(&fresh, &r["view"]);
    assert!(((after.2 - after.0) - 160.0).abs() < 1e-6, "{after:?}");
    // a document that is no part cannot be drawn
    let other = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let e = c.err(
        "drawing_add_view",
        json!({"doc": d, "kind": "base", "file": format!("open:{other}")}),
    );
    assert_eq!(e["code"], "not_drawable", "{e}");
}

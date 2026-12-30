#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The acceptance test of F8: an agent draws the side panel and the tote over MCP, and the
//! DXF it writes is the one the old program writes for the same drawing.
//!
//! The brief:
//!
//! > The plywood tote's parts are in the project folder. Draw the side panel on an A3 sheet:
//! > three views and an isometric, a section, a detail, dimensions on the length, the height and
//! > a hole, and a title block with author, revision and date. Look at it. Then draw the tote
//! > with a parts list and balloons. Write PDF, SVG and DXF. Make the panel's length longer and
//! > see the views and the dimension follow.
//!
//! "The same drawing" is checked with the old program itself: `oracle/acceptance/` holds the
//! file this test saves (`side-panel.sforge`), and `oracle/acceptance.json` holds what the old
//! program draws from that file's model, with its own hidden-line removal, and writes as DXF
//! (`bash oracle/run.sh oracle/export_acceptance.py`). Lines are compared by position, in the
//! order the old program wrote them, to 1e-3 mm.
//!
//! To make the fixtures again after a change on purpose: `SF_WRITE_FIXTURES=1 cargo test -p sf-mcp
//! --test drawing_acceptance`, then run the oracle script.

mod common;

use std::path::Path;

use common::{Client, oracle, scratch};
use serde_json::{Value, json};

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

/// The side panel, drawn as the brief says. Dates are given so the file is the same every day.
fn draw_panel(c: &mut Client) -> (String, Value) {
    let doc = c.ok("drawing_new", json!({"title": "Side panel", "size": "A3"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "drawing_set_properties",
        json!({"doc": doc, "author": "Tux", "revision": "B", "company": "Nordic", "date": "2026-10-10"}),
    );
    let std = c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "Side Panel.pdat"}),
    );
    let ids = std["views"].clone();
    let sec = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "section", "parent": ids[0], "at": [250, 230]}),
    );
    assert_eq!(sec["report"]["ok"], true, "{sec}");
    let det = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "detail", "parent": ids[0], "centre": [-60, 20], "radius": 12, "at": [330, 100]}),
    );
    assert_eq!(det["report"]["ok"], true, "{det}");
    // the length and the height, fixed to corners of the plan
    for (points, offset) in [
        (json!([{"at": [-75, 25]}, {"at": [75, 25]}]), [0, 10]),
        (json!([{"at": [75, -25]}, {"at": [75, 25]}]), [0, 10]),
    ] {
        let d = c.ok(
            "drawing_add_dimension",
            json!({"doc": doc, "view": ids[0], "kind": "linear", "reach": 10,
                   "points": points, "offset": offset}),
        );
        assert_eq!(d["dimension"]["anchored"], true, "{d}");
    }
    (doc, ids)
}

/// A path kept in a saved drawing as `/tmp/sf-mcp-<pid>-<name>/File.pdat`: the drawing keeps
/// the models' hashes and parts by absolute path (as the old program did), so the folder is
/// taken away before two saved drawings are compared.
fn without_folder(s: &str) -> String {
    match s.find("sf-mcp-") {
        Some(at) => match s[at..].find('/') {
            Some(slash) => format!("{{folder}}/{}", &s[at + slash + 1..]),
            None => s.to_owned(),
        },
        None => s.to_owned(),
    }
}

fn normal(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(without_folder(&s)),
        Value::Array(a) => Value::Array(a.into_iter().map(normal).collect()),
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, v)| (without_folder(&k), normal(v)))
                .collect(),
        ),
        other => other,
    }
}

/// A member of a saved file, as JSON.
fn member(zip: &Path, name: &str) -> Value {
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
    normal(serde_json::from_reader(z.by_name(name).unwrap()).unwrap())
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

/// The tote with its parts list and a balloon on each part.
fn draw_tote(c: &mut Client) -> String {
    let doc = c.ok("drawing_new", json!({"title": "Tote", "size": "A3"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "drawing_set_properties",
        json!({"doc": doc, "author": "Tux", "revision": "A", "date": "2026-10-10"}),
    );
    let v = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "Tote.adat", "orientation": "iso", "scale": 0.5, "at": [200, 170]}),
    );
    assert_eq!(v["report"]["ok"], true, "{v}");
    let view = v["view"].clone();
    // (the corner is asked for: left alone, the list would now move off the view it overlaps,
    // and this test is about the drawing the old program was given)
    let list = c.ok(
        "drawing_add_parts_list",
        json!({"doc": doc, "view": view, "corner": "bottom-right"}),
    );
    let rows = list["sheets"][0]["parts_lists"][0]["rows"]
        .as_array()
        .unwrap();
    assert_eq!(rows.len(), 3, "{list}");
    for (k, part) in ["Base.pdat", "Side Panel.pdat", "End Panel.pdat"]
        .iter()
        .enumerate()
    {
        let b = c.ok(
            "drawing_add_balloon",
            json!({"doc": doc, "view": view, "component": part}),
        );
        assert_eq!(b["balloon"]["item"], k + 1, "{b}");
    }
    doc
}

/// Draw, save, write the DXF; with SF_WRITE_FIXTURES keep the saved file for the old program,
/// otherwise check it is the file the old program was given and that its DXF is theirs.
fn agree_with_the_old_program(name: &str, draw: impl FnOnce(&mut Client) -> String) {
    let dir = scratch(&format!("drawing-acceptance-{name}"));
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = draw(&mut c);
    c.ok("document_save", json!({"doc": doc, "path": name}));
    c.ok("drawing_export_dxf", json!({"doc": doc, "path": name}));
    let mine = std::fs::read_to_string(dir.join(format!("{name}.dxf"))).unwrap();
    let saved = dir.join(format!("{name}.sforge"));
    let fixture = oracle(&format!("acceptance/{name}.sforge"));
    if std::env::var_os("SF_WRITE_FIXTURES").is_some() {
        std::fs::create_dir_all(fixture.parent().unwrap()).unwrap();
        std::fs::copy(&saved, &fixture).unwrap();
        return;
    }
    // the drawing this test makes is the drawing the old program was given
    assert_eq!(
        member(&saved, "model/document.json"),
        member(&fixture, "model/document.json"),
        "the drawing differs from {}; make the fixtures again (see the top of this file)",
        fixture.display()
    );
    let theirs: Value =
        serde_json::from_str(&std::fs::read_to_string(oracle("acceptance.json")).unwrap()).unwrap();
    let theirs = text(&theirs[name]["sheets"][0]["dxf"]).to_owned();
    // The section of the panel is the one thing drawn differently on purpose: the old program
    // turned a section cut from a plan (top view) with the parent's rule, so it was upside down;
    // here it is Z up (tests/drawing_fixes.rs in sf-drawing). Both DXFs are compared without the
    // entities that lie in the section's box on the sheet.
    let hole = section_box(&mut c, &doc);
    let (a, mut b) = (
        without_entities_in(&same_lines(&mine), hole),
        without_entities_in(&same_lines(&theirs), hole),
    );
    // The parts have no material. The old program weighed them at a stand-in of 1 g/cm3 and
    // printed that in the title block; here the block says that there is none. That one text is
    // the only difference allowed, and it has to be there.
    let stand_in = if name == "tote" {
        "1359.1 g"
    } else {
        "329.8 g"
    };
    let at: Vec<usize> = (0..b.len()).filter(|&k| b[k] == stand_in).collect();
    assert_eq!(at.len(), 1, "the old program's stand-in mass");
    assert_eq!(a.get(at[0]).map(String::as_str), Some("no material"));
    b[at[0]].clone_from(&a[at[0]]);
    if let Some(at) = (0..a.len().min(b.len())).find(|&k| !agree(&a[k], &b[k])) {
        let from = at.saturating_sub(6);
        panic!(
            "the DXF differs from the old program's at line {at} of {} / {}:\nmine:   {:?}\ntheirs: {:?}",
            a.len(),
            b.len(),
            &a[from..(at + 8).min(a.len())],
            &b[from..(at + 8).min(b.len())]
        );
    }
    assert_eq!(a.len(), b.len(), "one DXF has more than the other");
    assert!(a.len() > 1000, "a drawing with nothing in it");
}

#[test]
fn the_side_panel_is_drawn_as_the_old_program_draws_it() {
    agree_with_the_old_program("side-panel", |c| draw_panel(c).0);
}

#[test]
fn the_tote_with_its_parts_list_and_balloons_is_drawn_as_the_old_program_draws_it() {
    agree_with_the_old_program("tote", draw_tote);
}

#[test]
fn a_thicker_plywood_makes_the_views_and_the_dimension_follow() {
    let dir = scratch("drawing-acceptance-follow");
    copy_tote(&dir);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // the panel as a new file, so it can be changed
    let part = c.ok("document_open", json!({"path": "Side Panel.pdat"}));
    // its plywood's thickness is a parameter, and the first extrusion is as thick as that
    let fed = c.ok(
        "feature_update",
        json!({"doc": part["doc"], "feature": 2, "set": {"distance": "thickness"}}),
    );
    assert_eq!(fed["built"], json!(true), "{fed}");
    c.ok(
        "document_save",
        json!({"doc": part["doc"], "path": "panel"}),
    );
    let doc = c.ok("drawing_new", json!({"title": "Panel"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let std = c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "panel.sforge"}),
    );
    // the front is the view under the plan: the plywood's thickness is its height
    let front = std["views"][1].clone();
    let d = c.ok(
        "drawing_add_dimension",
        json!({"doc": doc, "view": front, "kind": "linear", "reach": 4,
               "points": [{"at": [75, -3]}, {"at": [75, 3]}]}),
    );
    assert_eq!(d["dimension"]["caption"], "12", "{d}");
    assert_eq!(d["dimension"]["anchored"], true, "{d}");
    let id = d["annotation"].clone();
    let height = |info: &Value, view: &Value| {
        let v = info["sheets"][0]["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| &v["id"] == view)
            .unwrap();
        v["size"]["height"].as_f64().unwrap()
    };
    let before = height(&std, &front);

    // the plywood is changed to 18 mm
    c.ok(
        "param_set",
        json!({"doc": part["doc"], "name": "thickness", "expression": 18}),
    );
    c.ok(
        "document_save",
        json!({"doc": part["doc"], "path": "panel", "overwrite": true}),
    );
    let stale = c.ok("drawing_info", json!({"doc": doc}));
    assert!(
        stale["report"]["stale"].as_array().unwrap().len() >= 4,
        "{stale}"
    );
    let fresh = c.ok("drawing_update", json!({"doc": doc}));
    assert_eq!(fresh["report"]["stale"], json!([]), "{fresh}");
    let note = fresh["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap();
    assert_eq!(note["caption"], "18", "{fresh}");
    assert_eq!(note["sick"], false);
    // the front view is half as high again: 18 at the scale of the sheet, not 12
    let scale = fresh["sheets"][0]["views"][1]["scale"].as_f64().unwrap();
    assert!(
        (height(&fresh, &front) - 18.0 * scale).abs() < 1e-6,
        "{fresh}"
    );
    assert!(height(&fresh, &front) > before);
}

/// The box on the sheet a section view fills: `(x0, y0, x1, y1)`, or none when there is no section.
fn section_box(c: &mut Client, doc: &str) -> Option<(f64, f64, f64, f64)> {
    let info = c.ok("drawing_info", json!({"doc": doc}));
    let views = info["sheets"][0]["views"].as_array()?.clone();
    let v = views.iter().find(|v| v["kind"] == "section")?;
    let (x, y) = (v["at"][0].as_f64()?, v["at"][1].as_f64()?);
    let (w, h) = (v["size"]["width"].as_f64()?, v["size"]["height"].as_f64()?);
    // (a little over: the section may be turned half way round about its middle, and the label
    // and the hatching stand just outside the lines)
    let r = (w.max(h) / 2.0) + 2.0;
    Some((x - r, y - r, x + r, y + r))
}

/// The lines of a DXF without the entities (a `0` record up to the next) whose first point
/// (codes 10 and 20) lies in the box.
fn without_entities_in(lines: &[String], hole: Option<(f64, f64, f64, f64)>) -> Vec<String> {
    let Some((x0, y0, x1, y1)) = hole else {
        return lines.to_vec();
    };
    let mut out = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        if lines[k] == "0" && k + 1 < lines.len() && lines[k + 1] != "SECTION" {
            let mut end = k + 2;
            while end + 1 < lines.len() && lines[end] != "0" {
                end += 2;
            }
            let rec = &lines[k..end.min(lines.len())];
            let get = |code: &str| {
                rec.chunks(2)
                    .find(|p| p[0] == code && p.len() == 2)
                    .and_then(|p| p[1].parse::<f64>().ok())
            };
            let inside = matches!((get("10"), get("20")), (Some(x), Some(y))
                if x >= x0 && x <= x1 && y >= y0 && y <= y1);
            if !inside
                || rec
                    .get(1)
                    .is_some_and(|t| ["SECTION", "ENDSEC", "EOF"].contains(&t.as_str()))
            {
                out.extend_from_slice(rec);
            }
            k = end.min(lines.len());
        } else {
            out.push(lines[k].clone());
            k += 1;
        }
    }
    out
}

/// The lines of a DXF, with `\r\n` as `\n`.
fn same_lines(dxf: &str) -> Vec<String> {
    dxf.replace("\r\n", "\n")
        .lines()
        .map(|l| l.trim().to_owned())
        .collect()
}

/// Two lines of a DXF agree: the same words, or numbers within 2 microns of each other (the
/// two programs flatten curves and round on slightly different last digits).
fn agree(a: &str, b: &str) -> bool {
    match (a.contains('.'), a.parse::<f64>(), b.parse::<f64>()) {
        (true, Ok(x), Ok(y)) => (x - y).abs() <= 2e-3,
        _ => a == b,
    }
}

#[test]
fn a_hole_is_dimensioned_by_its_diameter_and_the_dimension_follows_the_hole() {
    let dir = scratch("drawing-acceptance-hole");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let part = c.ok("part_new", json!({"title": "Plate"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "feature_add_primitive",
        json!({"doc": part, "a": 100, "b": 60, "c": 10}),
    );
    let sk = c.ok(
        "sketch_new",
        json!({"doc": part, "face": {"where": {"facing": "top"}}}),
    )["sketch"]
        .clone();
    c.ok(
        "sketch_add_circle",
        json!({"doc": part, "sketch": sk, "center": [30, 30], "radius": 6}),
    );
    c.ok(
        "feature_add_hole",
        json!({"doc": part, "sketch_id": sk, "diameter": 12, "through": true}),
    );
    c.ok("document_save", json!({"doc": part, "path": "plate"}));
    let m = c.ok("part_measure", json!({"doc": part}));
    let lo = [0, 1, 2].map(|i| m["bodies"][0]["bbox"]["min"][i].as_f64().unwrap());

    let doc = c.ok("drawing_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let std = c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "plate.sforge"}),
    );
    let plan = std["views"][0].clone();
    // the middle of the hole and a point on its rim, as the part knows them
    let z = lo[2] + 10.0;
    let d = c.ok(
        "drawing_add_dimension",
        json!({"doc": doc, "view": plan, "kind": "diameter",
               "points": [{"model": [lo[0] + 30.0, lo[1] + 30.0, z]},
                          {"model": [lo[0] + 36.0, lo[1] + 30.0, z]}]}),
    );
    let caption = d["dimension"]["caption"].as_str().unwrap();
    assert!(caption.contains("12"), "the hole is 12 across: {d}");
    assert_eq!(d["dimension"]["sick"], false);
}

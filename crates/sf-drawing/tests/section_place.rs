#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A section view made without a place lands on the sheet, beside what it is cut from and clear
//! of the other views. Found in a real window: Section View > Plan > OK put the view below the
//! paper where nobody could see it. The sizes are worked out here from the part (a block 150 x
//! 150 x 64), the sheet (A3: 420 x 297) and the scale, not read from the placing code.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-secplace-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir);
        Bench { r, s }
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn views(&mut self) -> Vec<Value> {
        self.ok("drawing.info", json!({}))["sheets"][0]["views"]
            .as_array()
            .unwrap()
            .clone()
    }
}

/// The paper rectangle of a view: its middle and its drawn size.
fn rect(v: &Value) -> (f64, f64, f64, f64) {
    let (x, y) = (v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap());
    let (w, h) = (
        v["size"]["width"].as_f64().unwrap(),
        v["size"]["height"].as_f64().unwrap(),
    );
    (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

fn overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

#[test]
fn a_new_section_view_is_on_the_sheet_beside_its_parent_and_clear_of_the_others() {
    let mut b = Bench::new("plan");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 150, "b": 150, "c": 64}),
    );
    b.ok(
        "document.save",
        json!({"path": "block.sforge", "overwrite": true}),
    );
    b.ok(
        "drawing.new",
        json!({"title": "Block", "standard": "ISO", "size": "A3"}),
    );
    // the way the readme scene lays a sheet out: front above, plan below it, iso at the right
    let add = |b: &mut Bench, v: Value| b.ok("drawing.add_view", v);
    add(
        &mut b,
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "scale": 1,
               "at": [110, 232], "name": "Front"}),
    );
    add(
        &mut b,
        json!({"kind": "projected", "parent": "Front", "side": "below", "at": [110, 105],
               "name": "Plan"}),
    );
    add(
        &mut b,
        json!({"kind": "base", "file": "block.sforge", "orientation": "iso", "scale": 0.8,
               "at": [312, 200], "name": "Iso"}),
    );
    let made = add(&mut b, json!({"kind": "section", "parent": "Plan"}));
    let id = made["view"].as_i64().unwrap();
    let views = b.views();
    let me = views.iter().find(|v| v["id"] == json!(id)).unwrap();
    let r = rect(me);
    // inside the sheet (A3 is 420 x 297 millimetres; the frame is at least 5 mm in)
    assert!(
        r.0 >= 5.0 && r.1 >= 5.0 && r.2 <= 415.0 && r.3 <= 292.0,
        "the section is on the paper: {r:?}"
    );
    // not on top of another view
    for v in views.iter().filter(|v| v["id"] != json!(id)) {
        assert!(
            !overlap(r, rect(v)),
            "overlaps {}: {r:?} {:?}",
            v["name"],
            rect(v)
        );
    }
    // a section of a 150 x 150 x 64 block cut across the middle is 150 wide and 64 high at the
    // scale of the plan it is cut from, or smaller if there was no room at that scale
    let scale = me["scale"].as_f64().unwrap();
    assert!(scale > 0.2 && scale <= 1.0, "scale {scale}");
    assert!((r.2 - r.0 - 150.0 * scale).abs() < 1.0, "width {r:?}");
}

/// A detail view made without a place or a scale, on a sheet with no free spot for it at twice its
/// parent's scale: it gets smaller in steps (as a section does) until it fits, never smaller than
/// its parent, and stays on the paper clear of the other views. It used to keep its first scale
/// and be pushed inside the frame on top of the views there.
#[test]
fn a_new_detail_view_with_no_room_at_its_scale_gets_smaller_until_it_fits() {
    let mut b = Bench::new("detail");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 150, "b": 150, "c": 64}),
    );
    b.ok(
        "document.save",
        json!({"path": "block.sforge", "overwrite": true}),
    );
    b.ok(
        "drawing.new",
        json!({"title": "Block", "standard": "ISO", "size": "A4"}),
    );
    b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top", "scale": 1,
               "at": [90, 110], "name": "Plan"}),
    );
    // a circle of radius 60 round a corner of a 150 x 150 plan on an A4 sheet (297 x 210): what
    // is inside it is 80 across, 160 at twice the plan's scale, more than the 120 or so left at
    // the right of the plan
    let made = b.ok(
        "drawing.add_view",
        json!({"kind": "detail", "parent": "Plan", "radius": 60, "centre": [50, 50]}),
    );
    let id = made["view"].as_i64().unwrap();
    let views = b.views();
    let me = views.iter().find(|v| v["id"] == json!(id)).unwrap();
    let r = rect(me);
    assert!(
        r.0 >= 5.0 && r.1 >= 5.0 && r.2 <= 292.0 && r.3 <= 205.0,
        "the detail is on the paper: {r:?}"
    );
    for v in views.iter().filter(|v| v["id"] != json!(id)) {
        assert!(
            !overlap(r, rect(v)),
            "overlaps {}: {r:?} {:?}",
            v["name"],
            rect(v)
        );
    }
    let scale = me["scale"].as_f64().unwrap();
    assert!(
        scale < 2.0 - 1e-9,
        "the detail kept twice the plan's scale: {scale}"
    );
    assert!(
        scale >= 1.0 - 1e-9,
        "the detail is smaller than its parent: {scale}"
    );
}

/// A detail with no free spot even at its parent's scale stops getting smaller there (a detail
/// smaller than its parent shows nothing more) and is kept on the paper, inside the frame.
#[test]
fn a_detail_with_no_room_even_at_its_parents_scale_stops_there_inside_the_frame() {
    let mut b = Bench::new("detail-floor");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 150, "b": 150, "c": 64}),
    );
    b.ok(
        "document.save",
        json!({"path": "block.sforge", "overwrite": true}),
    );
    b.ok(
        "drawing.new",
        json!({"title": "Block", "standard": "ISO", "size": "A4"}),
    );
    b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top", "scale": 1,
               "at": [90, 110], "name": "Plan"}),
    );
    // a circle round the whole plan: 150 across at the plan's scale, and the A4 sheet has no
    // free place that big beside the plan
    let made = b.ok(
        "drawing.add_view",
        json!({"kind": "detail", "parent": "Plan", "radius": 110, "centre": [0, 0]}),
    );
    let id = made["view"].as_i64().unwrap();
    let views = b.views();
    let me = views.iter().find(|v| v["id"] == json!(id)).unwrap();
    let scale = me["scale"].as_f64().unwrap();
    assert!(
        (scale - 1.0).abs() < 1e-9,
        "the detail is not at its parent's scale: {scale}"
    );
    let r = rect(me);
    assert!(
        r.0 >= 5.0 && r.1 >= 5.0 && r.2 <= 292.0 && r.3 <= 205.0,
        "the detail is on the paper: {r:?}"
    );
}

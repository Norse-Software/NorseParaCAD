#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the bridge tells the window about a cutting sheet: the stock, the parts as outlines where
//! they lie, and the tool's path, as the session finds them.

use serde_json::json;
use sf_bridge::scene_of;
use sf_mcp::start_session;

#[test]
fn a_cutting_sheet_scene_has_the_stock_the_parts_laid_out_and_the_toolpath() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-cam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    // a plate 60 x 40 x 5 with a hole of 10 across
    let d = h.call("part.new", json!({}))["result"]["doc"].clone();
    h.call(
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 5}),
    );
    let s = h.call("sketch.new", json!({"doc": d, "plane": "XY"}))["result"]["sketch"].clone();
    h.call(
        "sketch.add_circle",
        json!({"doc": d, "sketch": s, "center": [30, 20], "radius": 5}),
    );
    assert_eq!(
        h.call(
            "feature.add_hole",
            json!({"doc": d, "sketch_id": s, "diameter": 10})
        )["ok"],
        json!(true)
    );
    assert_eq!(
        h.call(
            "document.save",
            json!({"doc": d, "path": "plate.sforge", "overwrite": true})
        )["ok"],
        json!(true)
    );
    let c = h.call("cam.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        h.call(
            "cam.set_sheet",
            json!({"doc": c, "width": 200, "height": 100, "thickness": 5, "margin": 5})
        )["ok"],
        json!(true)
    );
    assert_eq!(
        h.call("cam.set_tool", json!({"doc": c, "diameter": 4}))["ok"],
        json!(true)
    );
    let empty = {
        let c = c.clone();
        h.run(move |s, _| scene_of(s, &c)).unwrap()
    };
    let pic = empty.cam.expect("a sheet says what it holds");
    assert_eq!(
        (
            pic.width,
            pic.height,
            pic.thickness,
            pic.margin,
            pic.tool_diameter
        ),
        (200.0, 100.0, 5.0, 5.0, 4.0)
    );
    assert!(pic.parts.is_empty() && pic.cuts.is_empty());
    assert!(empty.bodies.is_empty());
    let r = h.call("cam.add_part", json!({"doc": c, "path": "plate.sforge"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let pic = {
        let c = c.clone();
        h.run(move |s, _| scene_of(s, &c)).unwrap()
    }
    .cam
    .unwrap();
    assert_eq!(pic.parts.len(), 1);
    let part = &pic.parts[0];
    assert_eq!(part.loops.len(), 2, "the outline and the hole");
    let outer = part.loops.iter().find(|l| l.outer).unwrap();
    let hole = part.loops.iter().find(|l| !l.outer).unwrap();
    let span = |l: &sf_cam::commands::PictureLoop, k: usize| {
        let (lo, hi) = l
            .points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        hi - lo
    };
    assert!((span(outer, 0) - 60.0).abs() < 1e-6 && (span(outer, 1) - 40.0).abs() < 1e-6);
    assert!(
        (span(hole, 0) - 10.0).abs() < 0.05 && (span(hole, 1) - 10.0).abs() < 0.05,
        "a round hole of 10"
    );
    // a closed run with no point twice in a row
    for l in &part.loops {
        assert_eq!(l.points.first(), l.points.last(), "closed");
        assert!(
            l.points
                .windows(2)
                .all(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) > 1e-9),
            "a point twice"
        );
    }
    // inside the stock, clear of the margin
    for p in &outer.points {
        assert!(
            p[0] >= 5.0 - 1e-6 && p[0] <= 195.0 + 1e-6 && p[1] >= 5.0 - 1e-6 && p[1] <= 95.0 + 1e-6,
            "{p:?}"
        );
    }
    // the toolpath: one cut for the hole (inside), one for the outline (outside), the hole first
    assert_eq!(pic.cuts.len(), 2);
    assert!(
        !pic.cuts[0].outer && pic.cuts[1].outer,
        "holes before the outline"
    );
    assert!(pic.cuts.iter().all(|c| c.ok && !c.lines.is_empty()));
    // the centre line of the tool runs half its diameter outside the outline: 64 wide
    let cut = &pic.cuts[1];
    let xs: Vec<f64> = cut.lines.iter().flatten().map(|p| p[0]).collect();
    let (lo, hi) = (
        xs.iter().cloned().fold(f64::MAX, f64::min),
        xs.iter().cloned().fold(f64::MIN, f64::max),
    );
    assert!(
        hi - lo >= 64.0 - 1e-6,
        "the path of a 4 mm tool outside a 60 mm part is 64 wide at least: {}",
        hi - lo
    );
    assert!(pic.used_percent > 0.0 && pic.ok, "{}", pic.message);
    // a part has no sheet
    let p = h.call("part.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(h.run(move |s, _| scene_of(s, &p)).unwrap().cam.is_none());
}

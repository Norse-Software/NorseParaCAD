#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Work geometry as MCP tools: listed with their schema, hidden from the read-only server (except
//! the one that only reads), and an agent builds a plane through three points, an axis through two
//! points, a point where the axis meets the plane, a coordinate system and a pattern along a path
//! through the real server, with the numbers worked out here and plain-English errors.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

#[test]
fn work_geometry_is_tools_and_an_agent_builds_planes_axes_points_and_patterns() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in [
        "feature_add_work_axis",
        "feature_add_work_point",
        "feature_add_ucs",
        "part_work_geometry",
    ] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    let spec = |name: &str| {
        listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()
            .clone()
    };
    let axis = spec("feature.add_work_axis");
    assert!(axis["description"].as_str().unwrap().contains("Example: {"));
    let schema = serde_json::to_string(&axis["input_schema"]).unwrap();
    for k in ["two_points", "face_normal", "plane1", "from"] {
        assert!(schema.contains(&format!("\"{k}\"")), "{k}");
    }
    let plane = serde_json::to_string(&spec("feature.add_workplane")["input_schema"]).unwrap();
    for k in ["three_points", "tangent", "midplane", "about_axis", "p1"] {
        assert!(plane.contains(&format!("\"{k}\"")), "{k}");
    }
    let pattern = serde_json::to_string(&spec("feature.add_pattern")["input_schema"]).unwrap();
    for k in [
        "path",
        "points",
        "path_id",
        "points_id",
        "placement",
        "orientation",
    ] {
        assert!(pattern.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(!names.contains(&"feature_add_work_axis".to_owned()));
    assert!(names.contains(&"part_work_geometry".to_owned()));
    r.finish();

    let dir = scratch("workgeo");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_workplane",
        json!({"kind": "three_points", "p1": [0, 0, 10], "p2": [1, 0, 10], "p3": [0, 1, 10]}),
    );
    c.ok(
        "feature_add_work_axis",
        json!({"name": "Rod", "from": [1, 2, 3], "to": [1, 2, 13]}),
    );
    c.ok(
        "feature_add_workplane",
        json!({"name": "Level", "offset": 7}),
    );
    c.ok(
        "feature_add_work_point",
        json!({"name": "Hit", "mode": "axis_plane", "axis": "Rod", "plane": "Level"}),
    );
    c.ok(
        "feature_add_ucs",
        json!({"name": "Jig", "origin": "Hit", "x_dir": [0, 1, 0], "y_dir": [-1, 0, 0]}),
    );
    let g = c.ok("part_work_geometry", json!({}));
    let find = |key: &str, name: &str| {
        g[key]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
            .unwrap_or_else(|| panic!("{key} {name}: {g}"))
            .clone()
    };
    // the plane through (0,0,10), (1,0,10), (0,1,10) is z = 10
    let p = find("planes", "Work Plane");
    assert!(
        (v3(&p["origin"])[2] - 10.0).abs() < 1e-9 && (v3(&p["normal"])[2].abs() - 1.0).abs() < 1e-9,
        "{p}"
    );
    // the rod along z through (1, 2, 3) meets z = 7 at (1, 2, 7)
    assert!(close3(v3(&find("points", "Hit")["at"]), [1.0, 2.0, 7.0]));
    assert!(close3(
        v3(&find("axes", "Rod")["direction"]),
        [0.0, 0.0, 1.0]
    ));
    assert!(close3(
        v3(&find("coordinate_systems", "Jig")["origin"]),
        [1.0, 2.0, 7.0]
    ));
    assert!(close3(
        v3(&find("planes", "Jig XY")["origin"]),
        [1.0, 2.0, 7.0]
    ));

    // a pattern along a 100 mm path: five posts 20 apart
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10, "origin": [10, 20, 0]}),
    );
    let s = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_line",
        json!({"sketch": s, "from": [10, 20], "to": [110, 20]}),
    );
    let v = c.ok(
        "feature_add_pattern",
        json!({"mode": "path", "parents": [6], "path_id": s, "count1": 5, "spacing1": 20}),
    );
    assert_eq!(v["built"], true, "{v}");
    let faces = c.ok("model_faces", json!({"where": {"type": "cylinder"}}));
    let mut xs: Vec<f64> = faces["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["centre"][0].as_f64().unwrap())
        .collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(xs.len(), 5, "{faces}");
    for (x, want) in xs.iter().zip([10.0, 30.0, 50.0, 70.0, 90.0]) {
        assert!((x - want).abs() < 1e-6, "{xs:?}");
    }

    // plain-English errors: a name that is not there, a spacing that does not fit
    c.ok(
        "feature_add_workplane",
        json!({"name": "Lost", "kind": "three_points", "p1": "Nowhere", "p2": [1, 0, 0], "p3": [0, 1, 0]}),
    );
    let bad = c.ok(
        "feature_add_pattern",
        json!({"mode": "path", "parents": [6], "path_id": s, "count1": 9, "spacing1": 20, "name": "Too long"}),
    );
    let text = bad.to_string();
    assert!(
        text.contains("does not build") || text.contains("built"),
        "{bad}"
    );
    let rebuilt = c.ok("part_rebuild", json!({})).to_string();
    assert!(
        rebuilt.contains("no work point called `Nowhere`"),
        "{rebuilt}"
    );
    assert!(
        rebuilt.contains(
            "9 copies 20.000 apart need a path 160.000 long, but the path is only 100.000 long"
        ),
        "{rebuilt}"
    );
    let e = c.err("feature_add_work_axis", json!({"mode": "sideways"}));
    assert!(e["message"].as_str().unwrap().contains("sideways"), "{e}");
    let e = c.err("feature_add_work_point", json!({"distnce": 4}));
    assert!(e["message"].as_str().unwrap().contains("distnce"), "{e}");
    c.finish();
}

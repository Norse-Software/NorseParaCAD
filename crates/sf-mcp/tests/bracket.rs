#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The acceptance test of F5: an agent makes a part from a written brief, over
//! MCP, looking at pictures as it goes.
//!
//! The brief:
//!
//! > A mounting bracket. A base plate 80 mm wide and 40 deep, 6 thick, with two
//! > 6 mm holes near the back edge; a wall along the front edge, 80 wide, 6 thick
//! > and 46 high, with a 10 mm hole; and a triangular gusset in the middle, 6
//! > thick, bracing the wall to the plate. Width, depth, thickness and height are
//! > parameters. Save it.
//!
//! The "agent" here is a script: it makes the calls a careful one would, in the
//! order it would, including a slip it then corrects. What is checked is what the
//! server says back and the part that comes out, measured against formulas, not
//! that a particular model could do it.

mod common;

use std::f64::consts::PI;

use base64::Engine as _;
use common::{Client, png_size, raw_call, scratch};
use serde_json::{Value, json};

fn ids(v: &Value, key: &str) -> Vec<u64> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// Ask for a picture; check it is one; keep it if `SF_PICTURES` names a folder, so a
/// person can look at what the agent saw.
fn look(c: &mut Client, tool: &str, args: Value, name: &str) -> Value {
    let r = raw_call(c, tool, args.clone());
    assert_eq!(r["isError"], json!(false), "{tool} {args}: {r}");
    let blocks = r["content"].as_array().unwrap();
    assert_eq!(blocks[1]["type"], "image", "{tool} gave no picture");
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    let (w, h) = png_size(&png);
    assert_eq!(
        (u64::from(w), u64::from(h)),
        (
            r["structuredContent"]["result"]["image"]["width"]
                .as_u64()
                .unwrap(),
            r["structuredContent"]["result"]["image"]["height"]
                .as_u64()
                .unwrap()
        )
    );
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(
            std::path::Path::new(&folder).join(format!("{name}.png")),
            &png,
        )
        .unwrap();
    }
    r["structuredContent"]["result"].clone()
}

/// The volume the bracket should have, for a wall `height` high.
fn bracket_volume(height: f64) -> f64 {
    let (width, depth, t) = (80.0, 40.0, 6.0);
    let base = width * depth * t;
    let wall = width * t * height;
    let overlap = width * t * t; // where the wall stands in the plate
    let base_holes = 2.0 * PI * 3.0 * 3.0 * t;
    let wall_hole = PI * 5.0 * 5.0 * t;
    let gusset = 0.5 * 30.0 * 34.0 * t;
    base + wall - overlap - base_holes - wall_hole + gusset
}

/// Draw a rectangle from the sketch's origin and tie its size to two parameters.
fn parametric_rectangle(
    c: &mut Client,
    sketch: i64,
    origin: u64,
    w: &str,
    h: &str,
    size: (f64, f64),
) -> Value {
    let rect = c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sketch, "corner1": [0, 0], "corner2": [size.0, size.1]}),
    );
    let p = ids(&rect, "points");
    c.ok(
        "sketch_constrain",
        json!({"sketch": sketch, "kind": "coincident", "points": [p[0], origin]}),
    );
    c.ok(
        "sketch_constrain",
        json!({"sketch": sketch, "kind": "distance_x", "points": [p[0], p[1]], "expression": w}),
    );
    c.ok(
        "sketch_constrain",
        json!({"sketch": sketch, "kind": "distance_y", "points": [p[1], p[2]], "expression": h}),
    )
}

/// A circle whose centre and size are tied down.
fn pinned_circle(c: &mut Client, sketch: i64, origin: u64, at: (&str, &str), radius: f64) {
    let circle = c.ok(
        "sketch_add_circle",
        json!({"sketch": sketch, "center": [1, 1], "radius": radius}),
    );
    let (entity, centre) = (ids(&circle, "entities")[0], ids(&circle, "points")[0]);
    c.ok("sketch_constrain", json!({"sketch": sketch, "kind": "distance_x", "points": [origin, centre], "expression": at.0}));
    c.ok("sketch_constrain", json!({"sketch": sketch, "kind": "distance_y", "points": [origin, centre], "expression": at.1}));
    let done = c.ok(
        "sketch_constrain",
        json!({"sketch": sketch, "kind": "radius", "entities": [entity], "value": radius}),
    );
    assert_eq!(done["status"]["fully_constrained"], json!(true), "{done}");
}

fn new_sketch(c: &mut Client, plane: &str, name: &str) -> (i64, u64) {
    let made = c.ok("sketch_new", json!({"plane": plane, "name": name}));
    (
        made["sketch"].as_i64().unwrap(),
        made["origin_point"].as_u64().unwrap(),
    )
}

#[test]
fn an_agent_makes_a_bracket_from_a_written_brief_and_looks_at_it() {
    let dir = scratch("bracket");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    // the whole job is one step in the history
    c.ok("session_begin_group", json!({"label": "Make the bracket"}));
    c.ok("part_new", json!({"title": "Mounting bracket"}));
    for (name, value) in [
        ("width", 80),
        ("depth", 40),
        ("thickness", 6),
        ("height", 46),
    ] {
        c.ok("param_set", json!({"name": name, "expression": value}));
    }

    // the base plate: sketch it, tie it to the parameters, look at it, extrude it
    let (base, origin) = new_sketch(&mut c, "XY", "Base outline");
    let last = parametric_rectangle(&mut c, base, origin, "width", "depth", (78.0, 41.0));
    assert_eq!(last["status"]["degrees_of_freedom"], 0, "{last}");
    assert_eq!(last["status"]["fully_constrained"], json!(true));
    let drawn = look(
        &mut c,
        "sketch_render",
        json!({"sketch": base}),
        "1-base-sketch",
    );
    assert_eq!(drawn["closed_regions"], 1);
    // what the part file holds, not what sketch_info works out again: the width came from
    // the parameter, not from where the rectangle was first drawn (78 mm)
    let stored = c.ok("feature_get", json!({"feature": base}));
    let far = stored["feature"]["sketch"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["x"].as_f64().unwrap())
        .fold(0.0_f64, f64::max);
    assert!(
        (far - 80.0).abs() < 1e-6,
        "the sketch was solved with the parameters at once: {far}"
    );

    // a slip: a misspelt parameter. The feature is added and says it does not build
    let slip = c.call(
        "feature_add_extrude",
        json!({"sketch_id": base, "regions": [0], "distance": "thicknes"}),
    );
    let slip = &slip["result"]["structuredContent"];
    assert_eq!(slip["result"]["built"], json!(false), "{slip}");
    assert!(
        slip["result"]["error"]
            .as_str()
            .unwrap()
            .contains("thicknes")
    );
    assert!(
        slip["warnings"][0]
            .as_str()
            .unwrap()
            .contains("does not build")
    );
    let extrude = slip["result"]["feature"].as_i64().unwrap();
    let fixed = c.ok(
        "feature_update",
        json!({"feature": extrude, "set": {"distance": "thickness"}}),
    );
    assert_eq!(fixed["built"], json!(true));
    assert!(near(
        fixed["bodies"][0]["volume"].as_f64().unwrap(),
        80.0 * 40.0 * 6.0
    ));

    // the wall along the front edge, standing on the plate
    let (wall, origin) = new_sketch(&mut c, "XZ", "Wall outline");
    parametric_rectangle(&mut c, wall, origin, "width", "height", (80.0, 46.0));
    let ext = c.ok(
        "feature_add_extrude",
        json!({"sketch_id": wall, "regions": [0], "distance": "thickness", "reversed": true}),
    );
    assert_eq!(ext["built"], json!(true), "{ext}");
    let l_shape = 80.0 * 40.0 * 6.0 + 80.0 * 6.0 * 46.0 - 80.0 * 6.0 * 6.0;
    assert!(
        near(ext["bodies"][0]["volume"].as_f64().unwrap(), l_shape),
        "{}",
        ext["bodies"][0]["volume"]
    );
    assert_eq!(
        ext["bodies"][0]["solids"], 1,
        "plate and wall are one solid"
    );
    look(
        &mut c,
        "view_render",
        json!({"view": "iso"}),
        "2-plate-and-wall",
    );

    // two mounting holes in the plate, near the back edge
    let (holes, origin) = new_sketch(&mut c, "XY", "Mounting holes");
    pinned_circle(&mut c, holes, origin, ("15", "depth - 12"), 3.0);
    pinned_circle(&mut c, holes, origin, ("width - 15", "depth - 12"), 3.0);
    let drilled = c.ok(
        "feature_add_hole",
        json!({"sketch_id": holes, "diameter": 6}),
    );
    assert_eq!(drilled["built"], json!(true), "{drilled}");

    // a hole through the wall
    let (eye, origin) = new_sketch(&mut c, "XZ", "Wall hole");
    pinned_circle(&mut c, eye, origin, ("width / 2", "height - 16"), 5.0);
    let through = c.ok(
        "feature_add_hole",
        json!({"sketch_id": eye, "diameter": 10}),
    );
    assert_eq!(through["built"], json!(true), "{through}");

    // the gusset: a work plane through the middle, a triangle on it, extruded both ways
    let plane = c.ok(
        "feature_add_workplane",
        json!({"name": "Middle", "base": "YZ", "offset": "width / 2"}),
    );
    assert_eq!(plane["built"], json!(true));
    let (gusset, _) = new_sketch(&mut c, "Middle", "Gusset outline");
    c.ok(
        "sketch_add_polyline",
        json!({"sketch": gusset, "points": [[6, 6], [36, 6], [6, 40]], "closed": true}),
    );
    let regions = c.ok("part_regions", json!({"sketch": gusset}));
    assert!(near(regions["regions"][0]["area"].as_f64().unwrap(), 510.0));
    let braced = c.ok("feature_add_extrude", json!({"sketch_id": gusset, "regions": [0], "distance": "thickness", "extent": "symmetric"}));
    assert_eq!(braced["built"], json!(true), "{braced}");
    c.ok("session_end_group", json!({}));

    // look at it from the front, from above and cut open through the gusset
    let iso = look(
        &mut c,
        "view_render",
        json!({"view": "iso", "sketches": false}),
        "3-bracket-iso",
    );
    assert_eq!(iso["bodies_drawn"], json!(["Solid1"]));
    look(
        &mut c,
        "view_render",
        json!({"view": "top", "axes": false}),
        "4-bracket-top",
    );
    look(
        &mut c,
        "view_render",
        json!({"view": "right", "axes": false, "section": {"axis": "x", "position": 40, "keep": "below"}}),
        "5-section-through-the-gusset",
    );

    // the part is what the brief says
    let all = c.ok("part_rebuild", json!({}));
    assert_eq!(all["ok"], json!(true), "{}", all["errors"]);
    assert_eq!(all["features"].as_array().unwrap().len(), 11);
    let m = c.ok("part_measure", json!({}));
    let volume = m["total_volume"].as_f64().unwrap();
    assert!(
        near(volume, bracket_volume(46.0)),
        "{volume} against {}",
        bracket_volume(46.0)
    );
    assert_eq!(m["bodies"].as_array().unwrap().len(), 1);
    assert_eq!(m["bodies"][0]["solids"], 1);
    let (lo, hi) = (
        &m["bodies"][0]["bbox"]["min"],
        &m["bodies"][0]["bbox"]["max"],
    );
    for (k, want) in [(0, 80.0), (1, 40.0), (2, 46.0)] {
        assert!(
            lo[k].as_f64().unwrap().abs() < 1e-6 && (hi[k].as_f64().unwrap() - want).abs() < 1e-6,
            "axis {k}: {lo} {hi}"
        );
    }
    assert!(near(
        m["bodies"][0]["mass_g"].as_f64().unwrap(),
        volume / 1000.0
    ));

    // the whole job is one undo step, and can be done again
    let history = c.ok("session_history", json!({}));
    assert_eq!(history["undo"], json!(["Make the bracket"]));
    c.ok("session_undo", json!({}));
    assert_eq!(c.ok("document_info", json!({}))["features"], json!([]));
    c.ok("session_redo", json!({}));
    assert!(near(
        c.ok("part_measure", json!({}))["total_volume"]
            .as_f64()
            .unwrap(),
        volume
    ));

    // save it
    let saved = c.ok("document_save", json!({"path": "bracket"}));
    assert_eq!(
        saved["path"],
        dir.join("bracket.sforge").display().to_string()
    );
    assert!(c.finish().success());

    // a new session, a new process: open it, change the height, and it follows
    let mut c = Client::start(&["--project", project]);
    let opened = c.ok("document_open", json!({"path": "bracket.sforge"}));
    assert_eq!(opened["features"], 11);
    let again = c.ok("part_rebuild", json!({}));
    assert_eq!(again["ok"], json!(true));
    assert!(
        near(
            c.ok("part_measure", json!({}))["total_volume"]
                .as_f64()
                .unwrap(),
            bracket_volume(46.0)
        ),
        "what was saved is what comes back"
    );
    let taller = c.ok("param_set", json!({"name": "height", "expression": 60}));
    assert_eq!(taller["errors"], json!([]), "{taller}");
    assert!(
        near(
            taller["bodies"][0]["volume"].as_f64().unwrap(),
            bracket_volume(60.0)
        ),
        "{} against {}",
        taller["bodies"][0]["volume"],
        bracket_volume(60.0)
    );
    let tall = c.ok("part_measure", json!({}));
    assert!((tall["bodies"][0]["bbox"]["max"][2].as_f64().unwrap() - 60.0).abs() < 1e-6);
    look(
        &mut c,
        "view_render",
        json!({"view": "iso", "sketches": false}),
        "6-taller-bracket",
    );
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the finished bracket weighs in volume: a plate and a wall, the plate's two back
/// corners rounded, the wall's top outer edge chamfered, a round label boss on the wall.
fn finished_volume(depth: f64, height: f64) -> f64 {
    let (width, t) = (80.0, 6.0);
    let l_shape = width * depth * t + width * t * height - width * t * t;
    let rounds = 2.0 * (1.0 - PI / 4.0) * 8.0 * 8.0 * t;
    let chamfer = 2.0 * 2.0 / 2.0 * width;
    let boss = PI * 6.0 * 6.0 * 2.0;
    l_shape - rounds - chamfer + boss
}

/// F6's acceptance: the agent finishes a bracket by pointing at what it sees. It rounds
/// two corners and chamfers an edge, puts a boss on a face of the wall, then changes
/// the size and finds every one of them where it belongs.
#[test]
fn an_agent_finishes_a_bracket_by_pointing_at_edges_and_faces() {
    let dir = scratch("bracket-finish");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    c.ok(
        "session_begin_group",
        json!({"label": "Make and finish the bracket"}),
    );
    c.ok("part_new", json!({"title": "Finished bracket"}));
    for (name, value) in [
        ("width", 80),
        ("depth", 40),
        ("thickness", 6),
        ("height", 46),
    ] {
        c.ok("param_set", json!({"name": name, "expression": value}));
    }
    let (base, origin) = new_sketch(&mut c, "XY", "Base outline");
    parametric_rectangle(&mut c, base, origin, "width", "depth", (80.0, 40.0));
    c.ok(
        "feature_add_extrude",
        json!({"sketch_id": base, "regions": [0], "distance": "thickness"}),
    );
    let (wall, origin) = new_sketch(&mut c, "XZ", "Wall outline");
    parametric_rectangle(&mut c, wall, origin, "width", "height", (80.0, 46.0));
    let l = c.ok(
        "feature_add_extrude",
        json!({"sketch_id": wall, "regions": [0], "distance": "thickness", "reversed": true}),
    );
    assert_eq!(l["built"], json!(true), "{l}");

    // look at the part with its edges numbered, as an agent would before choosing any
    let numbered = look(
        &mut c,
        "view_render",
        json!({"view": "iso", "axes": false, "label_edges": {"direction": "z"}}),
        "7-vertical-edges-numbered",
    );
    let seen = numbered["numbered"]["edges"].as_array().unwrap().len();
    assert!(
        seen >= 4,
        "the vertical edges of the plate and wall: {seen}"
    );

    // the two back corners of the plate: vertical edges at the back, described not counted
    let back = json!({"where": {"direction": "z", "at": {"axis": "y", "value": 40}}});
    let listed = c.ok(
        "model_edges",
        json!({"where": {"direction": "z", "at": {"axis": "y", "value": 40}}}),
    );
    assert_eq!(listed["matching"], 2, "{listed}");
    let rounded = c.ok("feature_add_fillet", json!({"edges": [back], "radius": 8}));
    assert_eq!(rounded["built"], json!(true), "{rounded}");
    assert_eq!(rounded["references"], 2);

    // the top edge of the wall on its outer side: named by a point on it
    let chamfered = c.ok(
        "feature_add_chamfer",
        json!({"edges": [{"near": [40, 0, 46]}], "distance": 2}),
    );
    assert_eq!(chamfered["built"], json!(true), "{chamfered}");

    // a slip: "the top face" fits the plate's and the wall's, and the server says so
    // instead of choosing
    let slip = c.err("sketch_new", json!({"face": {"where": {"facing": "top"}}}));
    assert_eq!(slip["code"], "ambiguous_pick", "{slip}");
    let faces = c.ok("model_faces", json!({"where": {"facing": "top"}}));
    assert!(faces["matching"].as_u64().unwrap() >= 2, "{faces}");

    // the wall's outer face, by a point on it; a label boss drawn there
    let (boss, _) = {
        let made = c.ok(
            "sketch_new",
            json!({"face": {"near": [40, 0, 26]}, "name": "Label boss"}),
        );
        assert_eq!(made["plane"], "Face");
        let n = &made["frame"]["normal"];
        assert!(
            (n[1].as_f64().unwrap() + 1.0).abs() < 1e-9,
            "looks at the wall from outside: {n}"
        );
        (
            made["sketch"].as_i64().unwrap(),
            made["origin_point"].as_u64().unwrap(),
        )
    };
    // the circle's centre is put where the wall's middle is, found through the frame
    let info = c.ok("sketch_info", json!({"sketch": boss}));
    let o = &info["plane"]["origin"];
    let x = &info["plane"]["x_direction"];
    let nrm = &info["plane"]["normal"];
    let v3 = |v: &Value| [0, 1, 2].map(|i| v[i].as_f64().unwrap());
    let (o, x, nrm) = (v3(o), v3(x), v3(nrm));
    let y = [
        nrm[1] * x[2] - nrm[2] * x[1],
        nrm[2] * x[0] - nrm[0] * x[2],
        nrm[0] * x[1] - nrm[1] * x[0],
    ];
    let d = [40.0 - o[0], 0.0 - o[1], 25.0 - o[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    c.ok(
        "sketch_add_circle",
        json!({"sketch": boss, "center": [dot(d, x), dot(d, y)], "radius": 6}),
    );
    let pushed = c.ok(
        "feature_add_extrude",
        json!({"sketch_id": boss, "distance": 2}),
    );
    assert_eq!(pushed["built"], json!(true), "{pushed}");
    c.ok("session_end_group", json!({}));

    look(
        &mut c,
        "view_render",
        json!({"view": "iso", "sketches": false}),
        "8-finished-bracket",
    );
    let measured = c.ok("part_measure", json!({}));
    assert!(
        near(
            measured["total_volume"].as_f64().unwrap(),
            finished_volume(40.0, 46.0)
        ),
        "{} against {}",
        measured["total_volume"],
        finished_volume(40.0, 46.0)
    );
    assert_eq!(measured["bodies"][0]["solids"], 1);

    // save, come back in a new process, and change the size
    c.ok("document_save", json!({"path": "finished"}));
    assert!(c.finish().success());
    let mut c = Client::start(&["--project", project]);
    c.ok("document_open", json!({"path": "finished.sforge"}));
    let same = c.ok("part_rebuild", json!({}));
    assert_eq!(same["ok"], json!(true), "{same}");
    assert!(near(
        c.ok("part_measure", json!({}))["total_volume"]
            .as_f64()
            .unwrap(),
        finished_volume(40.0, 46.0)
    ));
    c.ok("param_set", json!({"name": "height", "expression": 60}));
    let deeper = c.ok("param_set", json!({"name": "depth", "expression": 50}));
    assert_eq!(deeper["errors"], json!([]), "{deeper}");
    let want = finished_volume(50.0, 60.0);
    let got = deeper["bodies"][0]["volume"].as_f64().unwrap();
    assert!(near(got, want), "{got} against {want}");
    let rebuilt = c.ok("part_rebuild", json!({}));
    assert_eq!(
        rebuilt["log"],
        json!([]),
        "nothing was lost on the way: {rebuilt}"
    );
    look(
        &mut c,
        "view_render",
        json!({"view": "iso", "sketches": false}),
        "9-bigger-finished-bracket",
    );
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_brief_cannot_be_met_by_an_agent_that_is_not_allowed_to_change_things() {
    let dir = scratch("bracket-readonly");
    let mut c = Client::start(&["--project", dir.to_str().unwrap(), "--read-only"]);
    c.ok("part_new", json!({"title": "Mounting bracket"}));
    let refused = c.err("param_set", json!({"name": "width", "expression": 80}));
    assert_eq!(refused["code"], "read_only");
    assert!(refused["hint"].as_str().unwrap().contains("--read-only"));
    assert_eq!(c.err("sketch_new", json!({}))["code"], "read_only");
    assert_eq!(
        c.err("document_save", json!({"path": "x"}))["code"],
        "read_only"
    );
    assert!(!dir.join("x.sforge").exists());
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

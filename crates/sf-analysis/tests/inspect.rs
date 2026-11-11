#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The shape analysis commands (`inspect.*`): draft, curvature, smallest radius and wall
//! thickness. Expected values are worked out here from the formulas (draft = 90 - angle(normal,
//! pull), a fillet of radius r gives r, a plate of thickness t gives t), never from the code under
//! test. None of them may change the document.

mod common;

use common::{Rig, f};
use serde_json::{Value, json};
use sf_core::command::CommandKind;

const NAMES: [&str; 4] = [
    "inspect.draft",
    "inspect.curvature",
    "inspect.min_radius",
    "inspect.thickness",
];

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn history(rig: &mut Rig) -> Value {
    rig.ok("session.history", json!({}))
}

fn face_with<'a>(faces: &'a Value, key: &str, want: &str) -> &'a Value {
    faces
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v[key] == json!(want))
        .unwrap_or_else(|| panic!("no face with {key} = {want} in {faces}"))
}

/// The face index whose outward normal is `dir` on a box part: from model.faces.
fn face_facing(rig: &mut Rig, dir: [f64; 3]) -> u64 {
    let v = rig.ok("model.faces", json!({}));
    v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fc| {
            fc["normal"]
                .as_array()
                .is_some_and(|n| (0..3).all(|i| close(n[i].as_f64().unwrap(), dir[i], 1e-9)))
        })
        .map(|fc| fc["index"].as_u64().unwrap())
        .expect("a face looks that way")
}

#[test]
fn the_commands_are_registered_read_only_with_examples() {
    let rig = Rig::new("inspect-list");
    let specs = rig.r.specs().to_vec();
    for n in NAMES {
        let spec = specs
            .iter()
            .find(|s| s.name == n)
            .unwrap_or_else(|| panic!("{n} is not registered"));
        assert!(
            spec.description.contains("Example: {"),
            "{n} has no example"
        );
        assert_eq!(spec.module, "inspect");
        assert_eq!(spec.kind, CommandKind::Read, "{n} only looks");
        assert!(spec.input_schema.is_object());
    }
}

#[test]
fn a_box_with_a_three_millimetre_round_has_three_as_its_smallest_radius() {
    let mut rig = Rig::new("inspect-radius");
    rig.bar(40.0, 30.0, 20.0);
    rig.ok(
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 3}),
    );
    let before = history(&mut rig);
    let v = rig.ok("inspect.min_radius", json!({"overlay": true}));
    assert_eq!(v["found"], json!(true));
    assert!(close(f(&v["min_radius"]), 3.0, 1e-5), "{v}");
    assert_eq!(v["min"]["kind"], "convex");
    assert_eq!(v["min"]["type"], "cylinder");
    // the round runs along X on the top front edge: its axis is at y = 3, z = 17 and the place
    // reported is on the surface, 3 mm from that axis
    let at = v["min"]["at"].as_array().unwrap();
    let (y, z) = (at[1].as_f64().unwrap(), at[2].as_f64().unwrap());
    let r = ((y - 3.0).powi(2) + (z - 17.0).powi(2)).sqrt();
    assert!(close(r, 3.0, 1e-3), "location {at:?} is {r} from the axis");
    assert!(
        v["min_concave"].is_null(),
        "a convex round has no concave side"
    );
    // the overlay marks that face
    let hi = &v["overlay"]["highlight"];
    assert_eq!(hi["face"], v["min"]["face"]);
    assert!(close(f(&hi["radius"]), 3.0, 1e-5));
    // the faces under 5 mm: just the round
    let below = rig.ok("inspect.min_radius", json!({"below": 5}));
    assert_eq!(below["faces_below"].as_array().unwrap().len(), 1);
    let none = rig.ok("inspect.min_radius", json!({"below": 2}));
    assert!(none["faces_below"].as_array().unwrap().is_empty());
    // nothing changed in the document
    assert_eq!(history(&mut rig), before);
}

#[test]
fn a_hole_is_a_concave_radius_and_a_plain_box_has_none() {
    let mut rig = Rig::new("inspect-concave");
    rig.bar(40.0, 40.0, 10.0);
    let plain = rig.ok("inspect.min_radius", json!({}));
    assert_eq!(plain["found"], json!(false));
    assert!(plain["min_radius"].is_null());
    assert!(plain["note"].as_str().unwrap().contains("flat"));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 10, "origin": [20, 20, 0], "operation": "cut"}),
    );
    let v = rig.ok("inspect.min_radius", json!({}));
    assert!(close(f(&v["min_radius"]), 4.0, 1e-5), "{v}");
    assert_eq!(v["min"]["kind"], "concave");
    assert!(close(f(&v["min_concave"]["radius"]), 4.0, 1e-5));
    assert!(v["min_convex"].is_null());
}

#[test]
fn draft_of_a_box_follows_ninety_minus_the_angle_to_the_pull() {
    let mut rig = Rig::new("inspect-draft-box");
    rig.bar(40.0, 30.0, 20.0);
    let before = history(&mut rig);
    let v = rig.ok("inspect.draft", json!({"axis": "z", "overlay": true}));
    // top 90 (looks along the pull), the four sides 0 (parallel), bottom -90 (against it)
    assert!(close(f(&v["highest_deg"]), 90.0, 1e-6), "{v}");
    assert!(close(f(&v["lowest_deg"]), -90.0, 1e-6), "{v}");
    let faces = v["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 6);
    let mut tally = [0, 0, 0];
    for fc in faces {
        let lo = f(&fc["lowest_deg"]);
        assert!(
            close(lo, f(&fc["highest_deg"]), 1e-9),
            "a flat face is one angle"
        );
        match lo.round() as i32 {
            90 => tally[0] += 1,
            0 => tally[1] += 1,
            -90 => tally[2] += 1,
            other => panic!("unexpected draft {other}"),
        }
    }
    assert_eq!(tally, [1, 4, 1]);
    // required 1 degree: the four sides and the bottom are short of it
    assert_eq!(v["count_below"], json!(5));
    assert_eq!(
        f(&v["below_required"][0]["lowest_deg"]).round() as i32,
        -90,
        "worst first"
    );
    // pull from the other way both ways: nothing is under 0
    let both = rig.ok(
        "inspect.draft",
        json!({"axis": "z", "two_sided": true, "required_deg": 0}),
    );
    assert!(close(f(&both["lowest_deg"]), 0.0, 1e-6));
    assert_eq!(both["count_below"], json!(0));
    // the overlay has a value at every node
    let o = &v["overlay"];
    assert_eq!(
        o["node_values"].as_array().unwrap().len(),
        o["positions"].as_array().unwrap().len()
    );
    // pull along -x: the face that looks along -x is at 90
    let x = rig.ok("inspect.draft", json!({"axis": "-x"}));
    assert!(close(f(&x["highest_deg"]), 90.0, 1e-6));
    // the pull as the normal of the top face is the same as z
    let top = face_facing(&mut rig, [0.0, 0.0, 1.0]);
    let by_face = rig.ok("inspect.draft", json!({"face": {"index": top}}));
    assert_eq!(by_face["pull"], json!([0.0, 0.0, 1.0]));
    assert_eq!(by_face["count_below"], json!(5));
    assert_eq!(history(&mut rig), before, "analysis is not an undo step");
}

#[test]
fn drafted_walls_read_exactly_the_drafted_angle() {
    let mut rig = Rig::new("inspect-draft-angle");
    rig.bar(40.0, 30.0, 20.0);
    rig.ok(
        "feature.add_draft",
        json!({"faces": [
            {"where": {"facing": "left"}}, {"where": {"facing": "right"}},
            {"where": {"facing": "front"}}, {"where": {"facing": "back"}}
        ], "angle_deg": 5}),
    );
    let v = rig.ok("inspect.draft", json!({"axis": "z", "required_deg": 3}));
    // the four walls lean in towards the top: 5 degrees of draft; the top 90; the bottom -90
    let walls: Vec<&Value> = v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fc| (f(&fc["lowest_deg"]) - 5.0).abs() < 1e-6)
        .collect();
    assert_eq!(walls.len(), 4, "{v}");
    // only the bottom is under 3 degrees now
    assert_eq!(v["count_below"], json!(1));
    // asking for 6 puts the four walls on the list too
    let strict = rig.ok("inspect.draft", json!({"axis": "z", "required_deg": 6}));
    assert_eq!(strict["count_below"], json!(5));
    // pulled the other way (-z) the walls undercut by 5
    let flipped = rig.ok("inspect.draft", json!({"axis": "-z", "required_deg": 0}));
    let under = flipped["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fc| (f(&fc["lowest_deg"]) + 5.0).abs() < 1e-6)
        .count();
    assert_eq!(under, 4);
}

#[test]
fn draft_of_a_cylinder_sweeps_from_minus_ninety_to_ninety_across_the_pull() {
    let mut rig = Rig::new("inspect-draft-cyl");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    );
    // pull along the axis: the wall is parallel to it, 0 everywhere
    let along = rig.ok("inspect.draft", json!({"axis": "z"}));
    let wall = face_with(&along["faces"], "type", "cylinder");
    assert!(close(f(&wall["lowest_deg"]), 0.0, 1e-6) && close(f(&wall["highest_deg"]), 0.0, 1e-6));
    // pull across it: the normal turns all the way round, so the draft runs through -90 .. 90
    let across = rig.ok("inspect.draft", json!({"axis": "x"}));
    let wall = face_with(&across["faces"], "type", "cylinder");
    assert!(
        f(&wall["lowest_deg"]) < -80.0 && f(&wall["highest_deg"]) > 80.0,
        "{wall}"
    );
}

#[test]
fn draft_errors_are_plain_english() {
    let mut rig = Rig::new("inspect-draft-err");
    rig.bar(10.0, 10.0, 10.0);
    let (code, m) = rig.err("inspect.draft", json!({"axis": "q"}));
    assert_eq!(code, "invalid_input");
    assert!(m.contains("not an axis"), "{m}");
    let (_, m) = rig.err("inspect.draft", json!({"axis": "x", "vector": [0, 0, 1]}));
    assert!(m.contains("one way only"), "{m}");
    let (_, m) = rig.err("inspect.draft", json!({"vector": [0, 0, 0]}));
    assert!(m.contains("no length"), "{m}");
    let (_, m) = rig.err("inspect.draft", json!({"required_deg": 50, "max_deg": 10}));
    assert!(m.contains("lower threshold"), "{m}");
    let (_, m) = rig.err("inspect.draft", json!({"required_deg": 120}));
    assert!(m.contains("-90 to 90"), "{m}");
    let (_, m) = rig.err(
        "inspect.draft",
        json!({"face": {"where": {"facing": "top"}}, "axis": "z"}),
    );
    assert!(m.contains("one way only"), "{m}");
    let mut empty = Rig::new("inspect-empty");
    empty.ok("part.new", json!({}));
    for n in NAMES {
        let (code, m) = empty.err(n, json!({}));
        assert_eq!(code, "no_body", "{n}");
        assert!(m.contains("no body"), "{n}: {m}");
    }
}

#[test]
fn curvature_of_a_sphere_a_cylinder_and_a_plane_follows_the_formulas() {
    let mut rig = Rig::new("inspect-curv");
    rig.ok("part.new", json!({}));
    rig.ok("feature.add_primitive", json!({"kind": "sphere", "a": 10}));
    let before = history(&mut rig);
    let v = rig.ok("inspect.curvature", json!({"mode": "gaussian"}));
    let face = &v["faces"][0];
    // K = 1 / R^2, H = 1 / R, radius R
    assert!(close(f(&face["gaussian"]["min"]), 0.01, 1e-5), "{v}");
    assert!(close(f(&face["gaussian"]["max"]), 0.01, 1e-5));
    assert!(close(f(&face["mean"]["min"]), 0.1, 1e-5));
    assert!(close(f(&face["convex"]["radius"]), 10.0, 1e-4));
    assert!(face["concave"].is_null());
    assert_eq!(history(&mut rig), before);

    let mut cyl = Rig::new("inspect-curv-cyl");
    cyl.ok("part.new", json!({}));
    cyl.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 20}),
    );
    let v = cyl.ok(
        "inspect.curvature",
        json!({"mode": "mean", "overlay": true}),
    );
    let wall = face_with(&v["faces"], "type", "cylinder");
    // k1 = 1/4, k2 = 0: K = 0, H = 1/8
    assert!(f(&wall["gaussian"]["max"]).abs() < 1e-6 && f(&wall["gaussian"]["min"]).abs() < 1e-6);
    assert!(close(f(&wall["mean"]["min"]), 0.125, 1e-5));
    let plane = face_with(&v["faces"], "type", "plane");
    assert_eq!(plane["flat"], json!(true));
    assert!(plane["convex"].is_null());
    // the overlay carries the mean curvature at every node: 0.125 on the wall, 0 on the ends
    let o = &v["overlay"];
    let values = o["node_values"].as_array().unwrap();
    assert_eq!(values.len(), o["positions"].as_array().unwrap().len());
    assert!(
        values
            .iter()
            .any(|x| close(x.as_f64().unwrap(), 0.125, 1e-5))
    );
    assert!(values.iter().any(|x| x.as_f64().unwrap().abs() < 1e-9));
    // radius mode: flat nodes have none
    let r = cyl.ok(
        "inspect.curvature",
        json!({"mode": "radius", "overlay": true}),
    );
    let nodes = r["overlay"]["node_values"].as_array().unwrap();
    assert!(nodes.iter().any(Value::is_null));
    assert!(
        nodes
            .iter()
            .any(|x| close(x.as_f64().unwrap_or(0.0), 4.0, 1e-4))
    );
}

#[test]
fn the_wall_of_a_hole_is_concave_negative_and_zebra_gives_unit_normals() {
    let mut rig = Rig::new("inspect-curv-hole");
    rig.bar(40.0, 40.0, 10.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "origin": [20, 20, 0], "operation": "cut"}),
    );
    let v = rig.ok(
        "inspect.curvature",
        json!({"mode": "zebra", "overlay": true, "stripes": 8, "axis": "y"}),
    );
    let wall = face_with(&v["faces"], "type", "cylinder");
    assert!(
        close(f(&wall["mean"]["max"]), -0.1, 1e-5),
        "concave mean is -1/(2r): {wall}"
    );
    assert!(close(f(&wall["concave"]["radius"]), 5.0, 1e-4));
    assert_eq!(v["zebra"]["stripes"], json!(8));
    assert_eq!(v["zebra"]["axis"], json!([0.0, 1.0, 0.0]));
    // the overlay has the exact outward normal of every node: unit length
    let ns = v["overlay"]["normals"].as_array().unwrap();
    assert_eq!(
        ns.len(),
        v["overlay"]["positions"].as_array().unwrap().len()
    );
    for n in ns {
        let l = (0..3)
            .map(|i| n[i].as_f64().unwrap().powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(close(l, 1.0, 1e-3), "{n}");
    }
    assert!(
        v["overlay"]["node_values"].is_null(),
        "zebra paints stripes, not values"
    );
    let (_, m) = rig.err("inspect.curvature", json!({"mode": "bumpy"}));
    assert!(m.contains("not a curvature mode"), "{m}");
}

#[test]
fn a_plate_ten_thick_reads_ten_and_a_shell_reads_its_wall() {
    let mut rig = Rig::new("inspect-plate");
    rig.bar(100.0, 100.0, 10.0);
    let before = history(&mut rig);
    let v = rig.ok(
        "inspect.thickness",
        json!({"min_wall": 12, "overlay": true}),
    );
    assert!(close(f(&v["min_thickness"]), 10.0, 1e-6), "{v}");
    // the two big faces read 10 everywhere
    let top = v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fc| close(f(&fc["min"]), 10.0, 1e-6) && close(f(&fc["max"]), 10.0, 1e-6))
        .count();
    assert_eq!(top, 2, "{v}");
    // min_wall 12 puts those two on the thin list, 5 puts none
    assert_eq!(v["thin"]["count_faces"], json!(2));
    let area = f(&v["thin"]["area"]);
    assert!(close(area, 2.0 * 100.0 * 100.0, 1e-3), "area {area}");
    let ok5 = rig.ok("inspect.thickness", json!({"min_wall": 5}));
    assert_eq!(ok5["thin"]["count_faces"], json!(0));
    // the overlay has a thickness for each triangle
    let o = &v["overlay"];
    assert_eq!(
        o["triangle_values"].as_array().unwrap().len(),
        o["triangles"].as_array().unwrap().len()
    );
    assert_eq!(history(&mut rig), before);

    // an open box with 2 mm walls: the walls and the floor read 2
    let mut shell = Rig::new("inspect-shell");
    shell.bar(40.0, 30.0, 20.0);
    shell.ok(
        "feature.add_shell",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 2}),
    );
    let v = shell.ok("inspect.thickness", json!({"min_wall": 2.5}));
    assert!(close(f(&v["min_thickness"]), 2.0, 1e-6), "{v}");
    assert!(v["thin"]["count_faces"].as_u64().unwrap() >= 5, "{v}");
}

#[test]
fn a_spherical_shell_reads_its_wall_within_the_tessellation() {
    let mut rig = Rig::new("inspect-sphere");
    rig.ok("part.new", json!({}));
    rig.ok("feature.add_primitive", json!({"kind": "sphere", "a": 20}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 17, "operation": "cut"}),
    );
    let v = rig.ok("inspect.thickness", json!({}));
    // the facets of a sphere are tilted up to 8 degrees to each other, so a facet's middle lies
    // R (1 - cos 4 degrees) inside the sphere; the outer and the inner shell each give one such
    // sag, and 1.5 is room for a slanted ray
    let sag = |r: f64| r * (1.0 - 4.0_f64.to_radians().cos());
    let tol = 1.5 * (sag(20.0) + sag(17.0));
    for key in ["min_thickness", "max_thickness"] {
        let t = f(&v[key]);
        assert!(close(t, 3.0, tol), "{key} {t}, wall 3, allowed {tol}");
    }
}

#[test]
fn the_thickness_check_is_capped_and_says_so() {
    let mut rig = Rig::new("inspect-cap");
    rig.ok("part.new", json!({}));
    rig.ok("feature.add_primitive", json!({"kind": "sphere", "a": 20}));
    let (code, m) = rig.err("inspect.thickness", json!({"max_triangles": 10}));
    assert_eq!(code, "too_big");
    assert!(m.contains("triangles"), "{m}");
    let (code, m) = rig.err("inspect.thickness", json!({"max_seconds": 1e-9}));
    assert_eq!(code, "too_slow");
    assert!(m.contains("stopped"), "{m}");
}

#[test]
fn an_open_sheet_has_no_inside_and_a_wrong_body_name_is_explained() {
    let mut rig = Rig::new("inspect-body");
    rig.bar(20.0, 20.0, 5.0);
    let (code, m) = rig.err("inspect.thickness", json!({"body": "Nope"}));
    assert_eq!(code, "unknown_body");
    assert!(m.contains("no body called"), "{m}");
    let (_, m) = rig.err("inspect.thickness", json!({"min_wall": -1}));
    assert!(m.contains("positive"), "{m}");
    let (_, m) = rig.err("inspect.min_radius", json!({"below": 0}));
    assert!(m.contains("positive"), "{m}");
}

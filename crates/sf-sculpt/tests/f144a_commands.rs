#![allow(clippy::unwrap_used, clippy::expect_used)]
//! F14.4a, the finish of the engine: `sculpt.health` lists the thin and overhanging triangles,
//! `sculpt.strokes` makes many strokes as one step, `sculpt.mesh` refuses to overwrite a file
//! unless told to and writes a material, and `sculpt.resize_frame` says which route a body takes.
//! Every expectation is worked out here from the points and triangles of the answers.

mod cmd_common;

use cmd_common::{Rig, close, scratch};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Instant;

type V3 = [f64; 3];

fn points(m: &Value) -> Vec<V3> {
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn triangles(m: &Value) -> Vec<[usize; 3]> {
    serde_json::from_value(m["triangle_indices"].clone()).unwrap()
}

fn indices(v: &Value) -> Vec<usize> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as usize)
        .collect()
}

// ------------------------------------------------------------------ health: triangle numbers

#[test]
fn health_lists_the_thin_triangles_of_a_plate_by_their_numbers() {
    // a plate 40 x 40 x 2: the triangles of the top and the bottom are 2 mm from the other
    // side, the triangles of the four sides 40 mm
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "plate", "shape": "box", "width": 40, "depth": 40, "height": 2, "resolution": 10}));
    let m = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    let (p, t) = (points(&m), triangles(&m));
    let flat = |tri: &[usize; 3], z: f64| tri.iter().all(|&i| (p[i][2] - z).abs() < 1e-9);
    let want: Vec<usize> = (0..t.len())
        .filter(|&k| flat(&t[k], 0.0) || flat(&t[k], 2.0))
        .collect();
    assert!(want.len() > 100 && want.len() < t.len());
    let h = rig.ok("sculpt.health", json!({"min_wall": 3.0}));
    let mut got = indices(&h["thin_triangles"]);
    got.sort_unstable();
    assert_eq!(got, want);
    // the count the window shows is the same list
    assert_eq!(
        h["wall_thickness"]["thin_triangles"].as_u64().unwrap() as usize,
        want.len()
    );
    // with a limit under 2 mm nothing is thin
    let none = rig.ok("sculpt.health", json!({"min_wall": 1.5}));
    assert_eq!(none["thin_triangles"], json!([]));
    assert_eq!(none["wall_thickness"]["thin_triangles"], json!(0));
}

#[test]
fn health_lists_the_overhanging_triangles_of_a_ball_by_their_numbers() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 10, "resolution": 12}),
    );
    let m = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    let (p, t) = (points(&m), triangles(&m));
    // a triangle needs support when its normal points down further than cos(90 - limit)
    let down = |k: usize| {
        let [a, b, c] = t[k].map(|i| p[i]);
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        -n[2] / (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
    };
    for limit in [30.0f64, 45.0, 60.0] {
        let cos_limit = (90.0 - limit).to_radians().cos();
        let want: Vec<usize> = (0..t.len()).filter(|&k| down(k) > cos_limit).collect();
        let h = rig.ok("sculpt.health", json!({"max_overhang_angle": limit}));
        let mut got = indices(&h["overhang_triangles"]);
        got.sort_unstable();
        assert_eq!(got, want, "limit {limit}");
        assert_eq!(h["overhang"]["triangles"], json!(want.len()));
    }
    // a steeper limit lists fewer
    let a = rig.ok("sculpt.health", json!({"max_overhang_angle": 30}));
    let b = rig.ok("sculpt.health", json!({"max_overhang_angle": 60}));
    assert!(indices(&a["overhang_triangles"]).len() > indices(&b["overhang_triangles"]).len());
}

// ------------------------------------------------------------------ strokes

fn ball() -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 20, "resolution": 24}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig.ok("sculpt.layer_add", json!({"name": "b"}));
    rig
}

/// A mix of strokes on two layers: draw, inflate (which reads the shape so far), smooth, pinch
/// and a mirrored one.
fn the_strokes() -> Vec<Value> {
    let mut v = Vec::new();
    for k in 0..12 {
        let a = k as f64 * 0.5;
        let p = [20.0 * a.cos(), 20.0 * a.sin(), 0.0];
        v.push(json!({"layer": "a", "point": p, "radius": 4, "depth": 1.5}));
    }
    v.push(json!({"layer": "b", "point": [0, 0, 20], "radius": 6, "depth": 1, "brush": {"kind": "inflate"}}));
    v.push(json!({"layer": "b", "point": [3, 0, 20], "radius": 6, "brush": {"kind": "smooth", "strength": 0.5}}));
    v.push(json!({"layer": "a", "point": [0, 20, 0], "radius": 5, "brush": {"kind": "pinch"}}));
    v.push(
        json!({"layer": "a", "point": [10, 10, 15], "radius": 3, "depth": -1,
                  "symmetry": {"mirror": ["x"]}}),
    );
    v
}

#[test]
fn many_strokes_in_one_command_give_exactly_what_one_command_each_gives() {
    let list = the_strokes();
    let mut one = ball();
    for s in &list {
        let mut args = s.clone();
        args["layer"] = s["layer"].clone();
        one.ok("sculpt.stroke", args);
    }
    let mut many = ball();
    let a = many.ok("sculpt.strokes", json!({"strokes": list}));
    assert_eq!(a["strokes"]["count"], json!(list.len()));
    let (m1, m2) = (
        one.ok("sculpt.mesh", json!({"include_mesh": true})),
        many.ok("sculpt.mesh", json!({"include_mesh": true})),
    );
    // bit for bit the same shape, and the same strokes stored on the layers
    assert_eq!(m1["points"], m2["points"]);
    assert_eq!(
        one.ok("sculpt.list", json!({}))["sculpts"][0]["layers"],
        many.ok("sculpt.list", json!({}))["sculpts"][0]["layers"]
    );
    // the volume change in the answer is the change the mesh shows
    let v0 = 4.0 / 3.0 * std::f64::consts::PI * 8000.0;
    let vol = m2["volume"].as_f64().unwrap();
    close(
        a["strokes"]["volume_change"].as_f64().unwrap(),
        vol - a["strokes"]["volume_before"].as_f64().unwrap(),
        1e-9,
        "volume change",
    );
    assert!((vol - v0).abs() > 1.0, "the strokes changed the volume");
    assert!(a["strokes"]["affected_anchors"].as_u64().unwrap() > 50);
    // the mirrored stroke counts two instances
    assert_eq!(
        a["strokes"]["instances"].as_u64().unwrap(),
        list.len() as u64 + 1
    );
}

#[test]
fn many_strokes_are_one_undo_step() {
    let mut rig = ball();
    let before = rig.volume();
    let steps = rig.s.history().0.len();
    rig.ok("sculpt.strokes", json!({"strokes": the_strokes()}));
    let (done, _) = rig.s.history();
    assert_eq!(done.len(), steps + 1);
    assert_eq!(done.last().unwrap(), "sculpt.strokes");
    assert_ne!(rig.volume().to_bits(), before.to_bits());
    assert_eq!(rig.undo(), "sculpt.strokes");
    assert_eq!(rig.volume().to_bits(), before.to_bits());
    // and the layers have no strokes left
    for l in rig.ok("sculpt.list", json!({}))["sculpts"][0]["layers"]
        .as_array()
        .unwrap()
    {
        assert_eq!(l["strokes"], json!(0));
    }
}

#[test]
fn a_wrong_stroke_makes_nothing_and_the_error_names_its_number() {
    let mut rig = ball();
    let steps = rig.s.history().0.len();
    let before = rig.s.entry(None).unwrap().1.doc.clone();
    let mut list = the_strokes();
    list[5] = json!({"layer": "nope", "point": [0, 0, 20], "radius": 3, "depth": 1});
    let e = rig.err("sculpt.strokes", json!({"strokes": list}));
    assert_eq!(e["code"], "unknown_layer");
    assert!(
        e["message"].as_str().unwrap().starts_with("Stroke 5: "),
        "{e}"
    );
    // a later one: a draw without a depth
    let mut list = the_strokes();
    list[9] = json!({"layer": "a", "point": [0, 0, 20], "radius": 3});
    let e = rig.err("sculpt.strokes", json!({"strokes": list}));
    assert_eq!(e["code"], "invalid_input");
    assert!(
        e["message"].as_str().unwrap().starts_with("Stroke 9: "),
        "{e}"
    );
    assert!(e["message"].as_str().unwrap().contains("depth"), "{e}");
    assert_eq!(rig.s.history().0.len(), steps);
    assert_eq!(rig.s.entry(None).unwrap().1.doc, before);
}

#[test]
fn the_number_of_strokes_is_limited_to_one_to_five_thousand() {
    let mut rig = ball();
    let e = rig.err("sculpt.strokes", json!({"strokes": []}));
    assert_eq!(e["code"], "invalid_input");
    let one = json!({"layer": "a", "point": [0, 0, 20], "radius": 1, "depth": 0.1});
    let too_many: Vec<Value> = (0..5001).map(|_| one.clone()).collect();
    let e = rig.err("sculpt.strokes", json!({"strokes": too_many}));
    assert_eq!(e["code"], "invalid_input");
    assert!(e["message"].as_str().unwrap().contains("5000"), "{e}");
    // exactly 5000 is taken (tiny brushes, one point each: quick)
    let fits: Vec<Value> = (0..5000).map(|_| one.clone()).collect();
    let a = rig.ok("sculpt.strokes", json!({"strokes": fits}));
    assert_eq!(a["strokes"]["count"], json!(5000));
    // unknown fields are refused, as for sculpt.stroke
    rig.err(
        "sculpt.strokes",
        json!({"strokes": [{"layer": "a", "point": [0, 0, 20], "radius": 1, "depth": 1, "colour": 3}]}),
    );
}

#[test]
fn two_hundred_and_forty_strokes_take_far_less_time_in_one_command() {
    let strokes: Vec<Value> = (0..240)
        .map(|k| {
            let a = k as f64 * 0.37;
            let z = 20.0 * ((k % 24) as f64 / 12.0 - 1.0);
            let r = (400.0 - z * z).sqrt();
            json!({"layer": "a", "point": [r * a.cos(), r * a.sin(), z], "radius": 2.5, "depth": 0.8})
        })
        .collect();
    let mut one = ball();
    let t0 = Instant::now();
    for s in &strokes {
        one.ok("sculpt.stroke", s.clone());
    }
    let each = t0.elapsed().as_secs_f64();
    let mut many = ball();
    let t0 = Instant::now();
    many.ok("sculpt.strokes", json!({"strokes": strokes}));
    let together = t0.elapsed().as_secs_f64();
    eprintln!("240 strokes: {each:.2} s one by one, {together:.2} s in one command");
    assert!(together < 10.0, "{together} s");
    assert!(together * 5.0 < each, "{together} s against {each} s");
}

// ------------------------------------------------------------------ files: overwrite, material

fn cube_in(dir: &std::path::Path) -> Rig {
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.to_path_buf());
    rig.ok("sculpt.create", json!({"name": "c", "shape": "box", "width": 10, "depth": 10, "height": 10, "resolution": 2}));
    rig
}

#[test]
fn a_file_that_exists_is_not_overwritten_unless_asked() {
    let dir = scratch("f144a-overwrite");
    let mut rig = cube_in(&dir);
    for ext in ["stl", "3mf", "obj", "glb"] {
        let path = format!("part.{ext}");
        rig.ok("sculpt.mesh", json!({"path": path}));
        let first = std::fs::read(dir.join(&path)).unwrap();
        // marks the file so a second write would show
        std::fs::write(dir.join(&path), b"mine").unwrap();
        let e = rig.err("sculpt.mesh", json!({"path": path}));
        assert_eq!(e["code"], "file_exists", "{ext}");
        assert!(e["message"].as_str().unwrap().contains(&path), "{e}");
        assert_eq!(std::fs::read(dir.join(&path)).unwrap(), b"mine", "{ext}");
        // `overwrite: false` says the same
        rig.err("sculpt.mesh", json!({"path": path, "overwrite": false}));
        rig.ok("sculpt.mesh", json!({"path": path, "overwrite": true}));
        assert_eq!(std::fs::read(dir.join(&path)).unwrap(), first, "{ext}");
    }
    // only the .mtl of an OBJ is in the way: also refused, and nothing is written
    std::fs::remove_file(dir.join("part.obj")).unwrap();
    std::fs::write(dir.join("part.mtl"), b"mine").unwrap();
    let e = rig.err("sculpt.mesh", json!({"path": "part.obj"}));
    assert_eq!(e["code"], "file_exists");
    assert!(!dir.join("part.obj").exists());
    // a path without an extension takes the one of `format`: the file that would be written counts
    rig.ok("sculpt.mesh", json!({"path": "other", "format": "stl"}));
    assert!(dir.join("other.stl").exists());
    let e = rig.err("sculpt.mesh", json!({"path": "other", "format": "stl"}));
    assert_eq!(e["code"], "file_exists");
}

/// The JSON chunk of a GLB.
fn glb_json(bytes: &[u8]) -> Value {
    assert_eq!(&bytes[0..4], b"glTF");
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}

#[test]
fn the_material_goes_into_the_obj_and_the_glb() {
    let dir = scratch("f144a-material");
    let mut rig = cube_in(&dir);
    let material =
        json!({"name": "copper", "colour": [0.72, 0.45, 0.2], "metallic": 1.0, "roughness": 0.25});
    rig.ok(
        "sculpt.mesh",
        json!({"path": "m.obj", "material": material}),
    );
    let mtl = std::fs::read_to_string(dir.join("m.mtl")).unwrap();
    assert!(mtl.contains("newmtl copper"), "{mtl}");
    let kd: Vec<f64> = mtl
        .lines()
        .find(|l| l.starts_with("Kd "))
        .unwrap()
        .split_whitespace()
        .skip(1)
        .map(|x| x.parse().unwrap())
        .collect();
    for (a, b) in kd.iter().zip([0.72, 0.45, 0.2]) {
        close(*a, b, 1e-9, "Kd");
    }
    let pm: f64 = mtl.lines().find(|l| l.starts_with("Pm ")).unwrap()[3..]
        .trim()
        .parse()
        .unwrap();
    let pr: f64 = mtl.lines().find(|l| l.starts_with("Pr ")).unwrap()[3..]
        .trim()
        .parse()
        .unwrap();
    close(pm, 1.0, 1e-9, "Pm");
    close(pr, 0.25, 1e-9, "Pr");
    let obj = std::fs::read_to_string(dir.join("m.obj")).unwrap();
    assert!(obj.contains("usemtl copper"), "the OBJ uses the material");
    rig.ok(
        "sculpt.mesh",
        json!({"path": "m.glb", "material": material}),
    );
    let g = glb_json(&std::fs::read(dir.join("m.glb")).unwrap());
    let mat = &g["materials"][0];
    assert_eq!(mat["name"], "copper");
    let pbr = &mat["pbrMetallicRoughness"];
    close(
        pbr["metallicFactor"].as_f64().unwrap(),
        1.0,
        1e-9,
        "metallic",
    );
    close(
        pbr["roughnessFactor"].as_f64().unwrap(),
        0.25,
        1e-9,
        "roughness",
    );
    for (a, b) in pbr["baseColorFactor"]
        .as_array()
        .unwrap()
        .iter()
        .zip([0.72, 0.45, 0.2, 1.0])
    {
        close(a.as_f64().unwrap(), b, 1e-6, "baseColorFactor");
    }
    // without `material` the old default is written
    rig.ok("sculpt.mesh", json!({"path": "d.glb"}));
    let g = glb_json(&std::fs::read(dir.join("d.glb")).unwrap());
    assert_eq!(g["materials"][0]["name"], "default");
}

#[test]
fn a_bad_material_is_refused_and_stl_says_it_has_none() {
    let dir = scratch("f144a-badmaterial");
    let mut rig = cube_in(&dir);
    for bad in [
        json!({"colour": [1.2, 0, 0]}),
        json!({"colour": [0, -0.1, 0]}),
        json!({"metallic": 2}),
        json!({"roughness": -1}),
        json!({"name": " "}),
        json!({"shine": 1}),
    ] {
        let e = rig.err("sculpt.mesh", json!({"path": "x.obj", "material": bad}));
        assert_eq!(e["code"], "invalid_input", "{bad}");
        assert!(!dir.join("x.obj").exists());
    }
    let e = rig.err("sculpt.mesh", json!({"material": {"metallic": 1}}));
    assert_eq!(e["code"], "invalid_input");
    // STL and 3MF carry no material: written, with a warning
    let v = rig.call(
        "sculpt.mesh",
        json!({"path": "s.stl", "material": {"metallic": 1}}),
    );
    assert_eq!(v["ok"], json!(true));
    assert!(v["warnings"].to_string().contains("no material"), "{v}");
    assert!(dir.join("s.stl").exists());
}

#[test]
fn the_new_commands_are_in_the_examples() {
    // the example of sculpt.strokes runs on the sculpt `vase` the example of sculpt.create makes
    let mut rig = Rig::new();
    let listed = rig.ok("commands.list", json!({}));
    let example = |name: &str| -> Value {
        let c = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap();
        let text = c["description"].as_str().unwrap();
        serde_json::from_str(text[text.find("Example: ").unwrap() + 9..].trim_end_matches('.'))
            .unwrap()
    };
    rig.ok("sculpt.create", example("sculpt.create"));
    rig.ok("sculpt.layer_add", example("sculpt.layer_add"));
    let a = rig.ok("sculpt.strokes", example("sculpt.strokes"));
    assert_eq!(a["strokes"]["count"], json!(2));
    let names: BTreeSet<&str> = ["thin_triangles", "overhang_triangles"].into();
    let h = rig.ok("sculpt.health", example("sculpt.health"));
    for n in names {
        assert!(h.get(n).is_some(), "{n}");
    }
}

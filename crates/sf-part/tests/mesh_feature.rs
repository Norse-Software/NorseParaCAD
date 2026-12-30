#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Reference meshes in a part. The files are written here, corner by corner, and the expected
//! numbers are worked by hand from the box they make: a x b x c has the volume abc and the area
//! 2 (ab + bc + ca).

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

/// The twelve triangles of a box from the origin, with the normals pointing out.
const BOX: [[usize; 3]; 12] = [
    [0, 2, 1],
    [0, 3, 2],
    [4, 5, 6],
    [4, 6, 7],
    [0, 1, 5],
    [0, 5, 4],
    [1, 2, 6],
    [1, 6, 5],
    [2, 3, 7],
    [2, 7, 6],
    [3, 0, 4],
    [3, 4, 7],
];

fn corners(size: [f64; 3], at: [f64; 3]) -> [[f64; 3]; 8] {
    let [a, b, c] = size;
    [
        [0.0, 0.0, 0.0],
        [a, 0.0, 0.0],
        [a, b, 0.0],
        [0.0, b, 0.0],
        [0.0, 0.0, c],
        [a, 0.0, c],
        [a, b, c],
        [0.0, b, c],
    ]
    .map(|p| [p[0] + at[0], p[1] + at[1], p[2] + at[2]])
}

/// A box as an OBJ, leaving out its last `without` triangles.
fn obj(size: [f64; 3], at: [f64; 3], without: usize) -> String {
    let mut s = String::from("# a box\n");
    for p in corners(size, at) {
        s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for t in &BOX[..12 - without] {
        s.push_str(&format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1));
    }
    s
}

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        let dir = std::env::temp_dir().join(format!("sf-mesh-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        let mut b = Bench { r, s, dir };
        b.ok("part.new", json!({}));
        b
    }

    fn file(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// The error of a command that must refuse: its code and all it says.
    fn no(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name}: {v}");
        let e = &v["error"];
        (
            e["code"].as_str().unwrap().to_owned(),
            format!(
                "{} {}",
                e["message"].as_str().unwrap(),
                e["hint"].as_str().unwrap_or("")
            ),
        )
    }

    fn mesh(&mut self) -> Value {
        let r = self.ok("part.meshes", json!({}));
        assert_eq!(r["errors"], json!([]), "{r}");
        assert_eq!(r["meshes"].as_array().unwrap().len(), 1, "{r}");
        r["meshes"][0].clone()
    }
}

fn near(v: &Value, want: f64) -> bool {
    v.as_f64()
        .is_some_and(|v| (v - want).abs() <= 1e-9 * want.abs().max(1.0))
}

fn box_is(m: &Value, lo: [f64; 3], hi: [f64; 3]) {
    for k in 0..3 {
        assert!(near(&m["bbox"]["min"][k], lo[k]), "{lo:?} {}", m["bbox"]);
        assert!(near(&m["bbox"]["max"][k], hi[k]), "{hi:?} {}", m["bbox"]);
    }
}

#[test]
fn a_box_of_10_20_30_has_the_volume_6000_the_area_2200_and_its_own_box() {
    let mut b = Bench::new("known");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [1.0, 2.0, 3.0], 0));
    let r = b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    assert_eq!(r["file_unit"], "mm");
    assert_eq!(r["name"], "block", "called after its file");
    let m = b.mesh();
    assert!(near(&m["volume"], 6000.0), "{m}");
    assert!(near(&m["area"], 2200.0), "{m}");
    assert_eq!(
        (&m["triangles"], &m["points"], &m["closed"]),
        (&json!(12), &json!(8), &json!(true))
    );
    box_is(&m, [1.0, 2.0, 3.0], [11.0, 22.0, 33.0]);
}

#[test]
fn unit_scale_turn_place_and_shift_come_in_that_order() {
    let mut b = Bench::new("order");
    b.file("block.obj", &obj([1.0, 2.0, 3.0], [5.0, 5.0, 5.0], 0));
    // inches times 2: 50.8 x 101.6 x 152.4. A quarter turn about X takes Z to -Y and Y to Z:
    // 50.8 x 152.4 x 101.6. On the ground, in the middle, then 7 along X.
    b.ok(
        "feature.add_mesh",
        json!({"path": "block.obj", "unit": "inch", "scale": 2, "rx": 90, "place": "ground", "dx": 7}),
    );
    let m = b.mesh();
    box_is(&m, [7.0 - 25.4, -76.2, 0.0], [7.0 + 25.4, 76.2, 101.6]);
    assert!(near(&m["volume"], 50.8 * 101.6 * 152.4), "{m}");
    // the middle of it on the origin
    let id = m["feature"].clone();
    b.ok(
        "feature.update",
        json!({"feature": id, "set": {"place": "centre", "dx": 0, "rx": 0, "scale": 1, "unit": "cm"}}),
    );
    let m = b.mesh();
    box_is(&m, [-5.0, -10.0, -15.0], [5.0, 10.0, 15.0]);
}

#[test]
fn the_turns_are_about_x_then_y_then_z() {
    let mut b = Bench::new("turns");
    b.file("block.obj", &obj([1.0, 2.0, 3.0], [0.0; 3], 0));
    // X by 90: (x, y, z) -> (x, -z, y). Z by 90 after it: (x, y, z) -> (-y, x, z).
    // Together (x, y, z) -> (z, x, y): 3 x 1 x 2 from the origin. The other order gives
    // (-y, -z, x), which has another box.
    b.ok(
        "feature.add_mesh",
        json!({"path": "block.obj", "rx": 90, "rz": 90}),
    );
    box_is(&b.mesh(), [0.0; 3], [3.0, 1.0, 2.0]);
}

#[test]
fn a_parameter_drives_the_scale() {
    let mut b = Bench::new("param");
    b.file("block.obj", &obj([10.0, 10.0, 10.0], [0.0; 3], 0));
    b.ok("param.set", json!({"name": "times", "expression": "2"}));
    b.ok(
        "feature.add_mesh",
        json!({"path": "block.obj", "scale": "times"}),
    );
    assert!(near(&b.mesh()["volume"], 8000.0));
    b.ok("param.set", json!({"name": "times", "expression": "3"}));
    assert!(near(&b.mesh()["volume"], 27000.0));
}

#[test]
fn an_open_mesh_has_a_box_and_an_area_and_says_why_it_has_no_volume() {
    let mut b = Bench::new("open");
    b.file("tray.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 2));
    let v = b.call("feature.add_mesh", json!({"path": "tray.obj"}));
    assert_eq!(v["ok"], json!(true), "{v}");
    let said = v["warnings"].to_string();
    assert!(
        said.contains("not closed") && said.contains("4 open"),
        "{said}"
    );
    let m = b.mesh();
    // one side of 20 x 30 is missing
    assert!(near(&m["area"], 2200.0 - 600.0), "{m}");
    assert_eq!(
        (&m["closed"], &m["volume"], &m["open_edges"]),
        (&json!(false), &Value::Null, &json!(4)),
        "{m}"
    );
}

#[test]
fn undo_takes_the_mesh_away_and_redo_brings_it_back() {
    let mut b = Bench::new("undo");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    std::fs::remove_file(b.dir.join("block.obj")).unwrap();
    b.ok("session.undo", json!({}));
    assert_eq!(b.ok("part.meshes", json!({}))["meshes"], json!([]));
    b.ok("session.redo", json!({}));
    assert!(near(&b.mesh()["volume"], 6000.0));
}

#[test]
fn a_saved_part_has_its_mesh_when_the_mesh_file_is_gone() {
    let mut b = Bench::new("save");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    let full = b.dir.join("block.obj").display().to_string();
    b.ok("feature.add_mesh", json!({"path": full, "dx": 4}));
    b.ok("document.save", json!({"path": "kept.sforge"}));
    std::fs::remove_file(b.dir.join("block.obj")).unwrap();
    // in a session that never saw it
    let mut s = Session::new();
    s.project_dir = Some(b.dir.clone());
    b.s = s;
    b.ok("document.open", json!({"path": "kept.sforge"}));
    let m = b.mesh();
    assert!(near(&m["volume"], 6000.0), "{m}");
    box_is(&m, [4.0, 0.0, 0.0], [14.0, 20.0, 30.0]);
    // only the name of the file is remembered, not the folder it was in
    assert_eq!(m["path"], "block.obj");
}

#[test]
fn a_mesh_that_is_removed_or_read_anew_leaves_no_triangles_behind() {
    let mut b = Bench::new("prune");
    b.file("one.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    b.file("two.obj", &obj([5.0, 5.0, 5.0], [0.0; 3], 0));
    let kept = |b: &mut Bench| -> usize {
        b.s.entry(None)
            .unwrap()
            .1
            .doc
            .extra
            .get(sf_part::meshref::MEMBER)
            .and_then(|v| v["meshes"].as_object().map(serde_json::Map::len))
            .unwrap_or(0)
    };
    let id = b.ok("feature.add_mesh", json!({"path": "one.obj"}))["feature"].clone();
    // the same file twice is kept once
    let twin = b.ok("feature.add_mesh", json!({"path": "one.obj", "dx": 50}))["feature"].clone();
    assert_eq!(kept(&mut b), 1);
    b.ok("feature.remove", json!({"feature": twin}));
    assert_eq!(kept(&mut b), 1, "the other one still uses it");
    b.ok(
        "feature.update",
        json!({"feature": id, "set": {"path": "two.obj"}}),
    );
    assert!(near(&b.mesh()["volume"], 125.0));
    assert_eq!(kept(&mut b), 1);
    b.ok("feature.remove", json!({"feature": id}));
    assert_eq!(kept(&mut b), 0);
}

#[test]
fn what_a_mesh_cannot_do_is_said_plainly() {
    let mut b = Bench::new("refuse");
    b.file("block.obj", &obj([10.0, 10.0, 10.0], [0.0; 3], 0));
    b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    // alone in the part: no feature has anything to work on
    for (name, args) in [
        (
            "feature.add_fillet",
            json!({"edges": [{"near": [5.0, 0.0, 10.0]}], "radius": 1}),
        ),
        (
            "feature.add_shell",
            json!({"faces": [{"near": [5.0, 5.0, 10.0]}], "thickness": 1}),
        ),
        ("part.export_step", json!({"path": "out.step"})),
    ] {
        let v = b.call(name, args);
        let all = v.to_string();
        assert!(all.contains("reference mesh"), "{name}: {all}");
    }
    assert!(!b.dir.join("out.step").exists());
    // beside a solid: a boolean with it by name
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5}),
    );
    let v = b.call(
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["block"], "operation": "cut"}),
    );
    let all = v.to_string();
    assert!(
        all.contains("block") && all.contains("reference mesh"),
        "{all}"
    );
}

#[test]
fn the_solids_of_the_part_are_measured_without_the_mesh() {
    let mut b = Bench::new("beside");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [100.0, 0.0, 0.0], 0));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5}),
    );
    b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    let r = b.ok("part.measure", json!({}));
    assert_eq!(r["bodies"].as_array().unwrap().len(), 1, "{r}");
    assert!(
        (r["total_volume"].as_f64().unwrap() - 125.0).abs() < 1e-6,
        "{r}"
    );
    assert!(near(&r["meshes"][0]["volume"], 6000.0), "{r}");
}

#[test]
fn a_damaged_or_missing_store_is_an_error_on_the_feature_and_not_a_crash() {
    let mut b = Bench::new("damaged");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    let good = b.s.entry(None).unwrap().1.doc.extra[sf_part::meshref::MEMBER].clone();
    let key = good["meshes"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let with = |field: &str, v: Value| {
        let mut bad = good.clone();
        bad["meshes"][&key][field] = v;
        bad
    };
    let fields: Vec<String> = good["meshes"][&key]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let mut tried = vec![
        json!(null),
        json!([]),
        json!({"meshes": 4}),
        json!({"meshes": {}}),
    ];
    for f in &fields {
        for v in [json!("!!"), json!("AAAA"), json!(-1), json!({"a": [1e300]})] {
            tried.push(with(f, v));
        }
    }
    let mut refused = 0;
    for bad in tried {
        let doc = b.s.document_mut(None).unwrap();
        doc.extra
            .insert(sf_part::meshref::MEMBER.to_owned(), bad.clone());
        let r = b.ok("part.meshes", json!({}));
        if !r["errors"].as_array().unwrap().is_empty() {
            assert_eq!(r["meshes"], json!([]), "{bad}");
            refused += 1;
        }
    }
    assert!(refused >= 8, "only {refused} were refused");
}

#[test]
fn a_broken_file_adds_nothing_and_says_which_file_it_was() {
    let mut b = Bench::new("broken");
    b.file("cut.obj", "v 0 0 0\nv 1 0 0\nv 0 nan 0\nf 1 2 3\n");
    b.file("empty.obj", "v 0 0 0\nv 1 0 0\nv 0 1 0\n");
    b.file("words.txt", "hello");
    for (file, code) in [
        ("cut.obj", "mesh_damaged"),
        ("empty.obj", "mesh_empty"),
        ("words.txt", "mesh_format"),
    ] {
        let (got, said) = b.no("feature.add_mesh", json!({"path": file}));
        assert_eq!(got, code, "{said}");
        assert!(said.contains(file), "{said}");
    }
    let (_, said) = b.no("feature.add_mesh", json!({"path": "none.obj"}));
    assert!(said.contains("none.obj"), "{said}");
    // out of all reach
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    for args in [
        json!({"path": "block.obj", "scale": 1e9}),
        json!({"path": "block.obj", "scale": 0}),
        json!({"path": "block.obj", "scale": -1}),
    ] {
        let (_, said) = b.no("feature.add_mesh", args);
        assert!(said.contains("scale") || said.contains("large"), "{said}");
    }
    let r = b.ok("part.meshes", json!({}));
    assert_eq!((&r["meshes"], &r["errors"]), (&json!([]), &json!([])));
}

#[test]
fn a_part_without_a_mesh_says_nothing_about_meshes() {
    let mut b = Bench::new("plain");
    b.ok("feature.add_primitive", json!({"a": 5, "b": 5, "c": 5}));
    for name in ["part.measure", "part.rebuild"] {
        let r = b.ok(name, json!({}));
        assert!(r.get("meshes").is_none(), "{name}: {r}");
    }
}

/// The area of flat triangles, and the volume below them down to z = 0, worked here.
fn area(t: &[[f64; 3]; 3]) -> f64 {
    let u = [0, 1, 2].map(|k| t[1][k] - t[0][k]);
    let v = [0, 1, 2].map(|k| t[2][k] - t[0][k]);
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
}

#[test]
fn a_section_through_the_middle_leaves_half_the_box_with_a_closed_cut() {
    let mut b = Bench::new("section");
    b.file("block.obj", &obj([10.0, 20.0, 30.0], [0.0; 3], 0));
    b.ok("feature.add_mesh", json!({"path": "block.obj"}));
    let (_, built) = sf_part::commands::rebuilt(&mut b.s, None).unwrap();
    let placed = built.meshes[0].placed().unwrap();
    // cut at z = 12, below kept: 10 x 20 x 12, so 2 (200 + 120 + 240) = 1120 with the cut
    let cut = placed.cut_open(2, 12.0, true);
    assert!(cut.filled);
    let total: f64 = cut.triangles.iter().map(|(t, _)| area(t)).sum();
    assert!((total - 1120.0).abs() < 1e-6, "{total}");
    assert!(
        cut.triangles
            .iter()
            .flat_map(|(t, _)| t)
            .all(|p| p[2] <= 12.0 + 1e-9)
    );
    // the other half: 10 x 20 x 18, so 2 (200 + 180 + 360) = 1480
    let up = placed.cut_open(2, 12.0, false);
    let total: f64 = up.triangles.iter().map(|(t, _)| area(t)).sum();
    assert!((total - 1480.0).abs() < 1e-6, "{total}");
}

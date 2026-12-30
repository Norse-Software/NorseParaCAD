#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Reference meshes over the protocol: a file made here byte by byte is brought in, measured,
//! drawn, and written out again; what was written is read by `sf_io::readback`, which shares no
//! code with the reader or the writer. A box of a x b x c has the volume abc and the area
//! 2 (ab + bc + ca).

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_io::readback::{read_3mf, read_stl};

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

/// A box from the origin as a binary STL.
fn stl([a, b, c]: [f32; 3]) -> Vec<u8> {
    let p = [
        [0.0, 0.0, 0.0],
        [a, 0.0, 0.0],
        [a, b, 0.0],
        [0.0, b, 0.0],
        [0.0, 0.0, c],
        [a, 0.0, c],
        [a, b, c],
        [0.0, b, c],
    ];
    let mut out = vec![0u8; 80];
    out.extend(12u32.to_le_bytes());
    for t in BOX {
        out.extend([0u8; 12]);
        for k in t {
            for v in p[k] {
                out.extend(v.to_le_bytes());
            }
        }
        out.extend([0u8; 2]);
    }
    out
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * b.abs().max(1.0)
}

fn start(name: &str) -> (Client, std::path::PathBuf) {
    let dir = scratch(name);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({"title": "Scan"}));
    (c, dir)
}

#[test]
fn an_stl_brought_in_measures_right_and_goes_out_the_same_as_stl_and_3mf() {
    let (mut c, dir) = start("mesh-round");
    std::fs::write(dir.join("block.stl"), stl([10.0, 20.0, 30.0])).unwrap();
    let r = c.ok(
        "feature_add_mesh",
        json!({"path": "block.stl", "unit": "cm", "dx": 5}),
    );
    assert_eq!(r["mesh"]["triangles"], 12, "{r}");
    let m = c.ok("part_meshes", json!({}))["meshes"][0].clone();
    // 100 x 200 x 300 mm
    assert!(near(m["volume"].as_f64().unwrap(), 6.0e6), "{m}");
    assert!(near(m["area"].as_f64().unwrap(), 220_000.0), "{m}");
    let measured = c.ok("part_measure", json!({}));
    assert!(
        near(measured["meshes"][0]["volume"].as_f64().unwrap(), 6.0e6),
        "{measured}"
    );
    c.ok("part_export_mesh", json!({"path": "out"}));
    c.ok("part_export_mesh", json!({"path": "out", "format": "3mf"}));
    let stl = read_stl(&std::fs::read(dir.join("out.stl")).unwrap()).unwrap();
    let three = read_3mf(&std::fs::read(dir.join("out.3mf")).unwrap()).unwrap();
    for info in [stl, three] {
        assert_eq!((info.triangles, info.corners), (12, 8));
        assert!(near(info.volume, 6.0e6), "{}", info.volume);
        assert!(near(info.area, 220_000.0), "{}", info.area);
        for (k, (lo, hi)) in [(5.0, 105.0), (0.0, 200.0), (0.0, 300.0)]
            .iter()
            .enumerate()
        {
            assert!(near(info.min[k], *lo) && near(info.max[k], *hi));
        }
    }
    // and what was written is read in again as the same mesh
    c.ok("part_new", json!({"title": "Again"}));
    c.ok("feature_add_mesh", json!({"path": "out.3mf"}));
    let again = c.ok("part_meshes", json!({}))["meshes"][0].clone();
    assert!(near(again["volume"].as_f64().unwrap(), 6.0e6), "{again}");
    assert_eq!(again["closed"], json!(true));
}

/// The picture of a `view_render` answer.
fn picture(c: &mut Client, args: Value) -> (String, Value) {
    let r = common::raw_call(c, "view_render", args);
    assert_ne!(r["isError"], json!(true), "{r}");
    let png = r["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "image")
        .unwrap()["data"]
        .as_str()
        .unwrap()
        .to_owned();
    (png, r["structuredContent"]["result"].clone())
}

#[test]
fn a_mesh_is_drawn_and_the_section_cuts_it() {
    let (mut c, dir) = start("mesh-draw");
    let look = json!({"view": "iso", "width": 200, "height": 150});
    std::fs::write(dir.join("block.stl"), stl([10.0, 20.0, 30.0])).unwrap();
    c.ok("feature_add_mesh", json!({"path": "block.stl"}));
    let (whole, said) = picture(&mut c, look.clone());
    assert!(
        said.to_string().contains("block"),
        "it says what it drew: {said}"
    );
    let mut cut = look;
    cut["section"] = json!({"axis": "z", "position": 15});
    let (half, _) = picture(&mut c, cut);
    assert_ne!(whole, half);
}

#[test]
fn files_that_are_broken_are_refused_with_a_reason_and_the_server_goes_on() {
    let (mut c, dir) = start("mesh-bad");
    let good = stl([10.0, 20.0, 30.0]);
    let mut huge = good.clone();
    huge[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut nan = good.clone();
    nan[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
    let mut half_zip = Vec::from(*b"PK\x03\x04");
    half_zip.extend([7u8; 300]);
    for (name, bytes) in [
        ("short.stl", good[..400].to_vec()),
        ("huge.stl", huge),
        ("nan.stl", nan),
        ("zip.3mf", half_zip),
        ("stl.3mf", good.clone()),
        ("none.obj", Vec::new()),
    ] {
        std::fs::write(dir.join(name), bytes).unwrap();
        let e = c.err("feature_add_mesh", json!({"path": name}));
        let said = e["message"].as_str().unwrap();
        assert!(said.contains(name), "{name}: {e}");
        assert!(!e["hint"].as_str().unwrap_or("").is_empty(), "{name}: {e}");
    }
    assert_eq!(c.ok("part_meshes", json!({}))["meshes"], json!([]));
    // still there, and still able
    std::fs::write(dir.join("good.stl"), good).unwrap();
    c.ok("feature_add_mesh", json!({"path": "good.stl"}));
}

#[test]
fn a_point_on_a_mesh_can_be_measured_from_and_a_face_of_it_cannot() {
    let (mut c, dir) = start("mesh-measure");
    std::fs::write(dir.join("block.stl"), stl([10.0, 20.0, 30.0])).unwrap();
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5}),
    );
    c.ok("feature_add_mesh", json!({"path": "block.stl", "dx": 50}));
    // from the corner (5, 5, 5) of the solid to the corner (50, 20, 30) of the mesh:
    // 45, 15, 25 apart, so the root of 2875
    let r = c.ok(
        "measure_entities",
        json!({"picks": [
            {"body": 0, "target": "vertex", "point": [5, 5, 5]},
            {"body": 1, "name": "block", "target": "point", "point": [50, 20, 30]}]}),
    );
    let d = r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["key"] == "distance")
        .unwrap();
    assert!(near(d["value"].as_f64().unwrap(), 2875.0_f64.sqrt()), "{r}");
    assert!(
        !r.to_string().contains("bodies_"),
        "no distance is made up between a solid and a mesh: {r}"
    );
    let e = c.err(
        "measure_entities",
        json!({"picks": [{"body": 1, "name": "block", "target": "face", "index": 0}]}),
    );
    assert_eq!(e["code"], "not_a_solid");
    assert!(e["message"].as_str().unwrap().contains("reference mesh"));
}

#[test]
fn a_pick_in_the_picture_names_the_mesh_and_never_calls_it_a_face() {
    let (mut c, dir) = start("mesh-pick");
    std::fs::write(dir.join("block.stl"), stl([10.0, 20.0, 30.0])).unwrap();
    c.ok("feature_add_mesh", json!({"path": "block.stl"}));
    // alone in the picture, so the middle of the picture is on it
    let at = |filter: &str| json!({"view": "top", "width": 200, "height": 200, "x": 100, "y": 100, "filter": filter});
    let r = c.ok("view_pick", at("anything"));
    // the top and the bottom are one object: it is there, front to back, and nothing else is
    assert!(r["count"].as_u64().unwrap() >= 1, "{r}");
    for f in r["found"].as_array().unwrap() {
        assert_eq!(
            (&f["kind"], &f["body"]),
            (&json!("mesh"), &json!("block")),
            "{r}"
        );
    }
    assert_eq!(c.ok("view_pick", at("bodies"))["count"], 1);
    assert_eq!(c.ok("view_pick", at("faces"))["count"], 0);
}

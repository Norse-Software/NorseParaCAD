#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The mesh and health commands: the summary of the evaluated mesh, the files written, and the
//! printing checks, with expectations worked out in the tests.

mod cmd_common;

use cmd_common::{Rig, close, num, scratch};
use serde_json::{Value, json};

fn block(rig: &mut Rig) {
    rig.ok(
        "sculpt.create",
        json!({"name": "block", "shape": "box", "width": 10, "depth": 20, "height": 30, "resolution": 4}),
    );
}

#[test]
fn the_mesh_summary_is_the_box_it_is() {
    let mut rig = Rig::new();
    block(&mut rig);
    let m = rig.ok("sculpt.mesh", json!({}));
    assert_eq!(m["vertices"], json!(6 * 16 + 2));
    assert_eq!(m["triangles"], json!(192));
    close(num(&m["volume"]), 6000.0, 1e-9, "volume");
    // surface area 2 (10 20 + 10 30 + 20 30)
    close(num(&m["area"]), 2.0 * (200.0 + 300.0 + 600.0), 1e-9, "area");
    assert_eq!(
        m["bbox"],
        json!({"min": [0.0, 0.0, 0.0], "max": [10.0, 20.0, 30.0]})
    );
    assert_eq!(m["watertight"], json!(true));
    assert!(m.get("points").is_none(), "the points only when asked for");
    let full = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    assert_eq!(full["points"].as_array().unwrap().len(), 98);
    assert_eq!(full["triangle_indices"].as_array().unwrap().len(), 192);
    // every index is a point
    for t in full["triangle_indices"].as_array().unwrap() {
        for i in t.as_array().unwrap() {
            assert!(i.as_u64().unwrap() < 98);
        }
    }
    // a stroke shows in the points
    rig.ok("sculpt.layer_add", json!({"name": "l"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "l", "centre": [0.5, 0.5, 1], "radius": 6, "depth": 4}),
    );
    let bumped = rig.ok("sculpt.mesh", json!({}));
    close(
        num(&bumped["bbox"]["max"][2]),
        34.0,
        1e-9,
        "the apex is 4 mm above the top",
    );
}

#[test]
fn the_mesh_is_written_in_every_format_inside_the_project_folder() {
    let dir = scratch("export");
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    block(&mut rig);
    let stl = rig.ok("sculpt.mesh", json!({"path": "block.stl"}));
    assert_eq!(stl["files"].as_array().unwrap().len(), 1);
    // binary STL: 80 byte header, a count, 50 bytes a triangle
    let bytes = std::fs::read(dir.join("block.stl")).unwrap();
    assert_eq!(bytes.len(), 84 + 50 * 192);
    assert_eq!(u32::from_le_bytes(bytes[80..84].try_into().unwrap()), 192);
    assert!(stl.get("points").is_none());

    rig.ok("sculpt.mesh", json!({"path": "block.3mf"}));
    let zip = zip::ZipArchive::new(std::fs::File::open(dir.join("block.3mf")).unwrap()).unwrap();
    assert!(
        zip.file_names()
            .any(|n| n.unwrap().contains("3dmodel.model"))
    );

    let obj = rig.ok("sculpt.mesh", json!({"path": "block.obj"}));
    assert_eq!(
        obj["files"].as_array().unwrap().len(),
        2,
        "the object and its material file"
    );
    let text = std::fs::read_to_string(dir.join("block.obj")).unwrap();
    assert_eq!(text.lines().filter(|l| l.starts_with("v ")).count(), 98);
    assert_eq!(text.lines().filter(|l| l.starts_with("f ")).count(), 192);
    assert!(dir.join("block.mtl").exists());

    rig.ok("sculpt.mesh", json!({"path": "block.glb"}));
    let glb = std::fs::read(dir.join("block.glb")).unwrap();
    assert_eq!(&glb[0..4], b"glTF");

    // the format from the argument beats the extension; the extension is set from it
    let both = rig.ok("sculpt.mesh", json!({"path": "other.dat", "format": "stl"}));
    assert!(both["files"][0].as_str().unwrap().ends_with("other.stl"));
    assert!(dir.join("other.stl").exists());

    // refusals: unknown format, a format without a path, and outside the project folder
    assert_eq!(
        rig.err("sculpt.mesh", json!({"path": "block.xyz"}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.mesh", json!({"format": "stl"}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.mesh", json!({"path": "../escape.stl"}))["code"],
        "outside_project"
    );
    assert!(!dir.parent().unwrap().join("escape.stl").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mesh_that_is_not_closed_is_written_with_a_warning() {
    let dir = scratch("open");
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    block(&mut rig);
    rig.ok("sculpt.resize_frame", json!({"removed_faces": ["max_z"]}));
    let v = rig.call("sculpt.mesh", json!({"path": "open.stl"}));
    assert_eq!(v["ok"], json!(true), "{v}");
    let w = v["warnings"][0].as_str().unwrap();
    // the missing top leaves a square hole of 4 x 4 edges, 16 in all; a corner triangle whose
    // three corners all lie on the rim is still there (it belongs to the sides too) and takes
    // two of the hole's edges for one of its own, so between 12 and 16 remain
    let open: usize = w
        .split(" open edges")
        .next()
        .unwrap()
        .rsplit('(')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((12..=16).contains(&open), "{w}");
    assert_eq!(v["result"]["watertight"], json!(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn health_of_a_box_is_clean_and_the_thinnest_wall_is_its_smallest_side() {
    let mut rig = Rig::new();
    block(&mut rig);
    let h = rig.ok("sculpt.health", json!({}));
    assert_eq!(h["printable"], json!(true));
    let hh = &h["health"];
    assert_eq!(hh["watertight"], json!(true));
    assert_eq!(hh["outward"], json!(true));
    assert_eq!(hh["shells"], json!(1));
    assert_eq!(hh["self_intersections"], json!(0));
    assert_eq!(hh["boundary_edges"], json!(0));
    assert_eq!(hh["degenerate_triangles"], json!(0));
    close(num(&hh["volume"]), 6000.0, 1e-9, "volume");
    // a ray from the middle of a triangle on the 10 mm side goes through to the other side
    close(
        num(&h["wall_thickness"]["min"]),
        10.0,
        1e-9,
        "thinnest wall",
    );
    assert_eq!(
        h["wall_thickness"]["thin_triangles"],
        json!(0),
        "10 mm is above the default 1.2"
    );
    // the two 20 x 30 faces have 2 x 16 cells x 2 triangles = 64 triangles that are 10 thick
    let thick = rig.ok("sculpt.health", json!({"min_wall": 12}));
    assert_eq!(thick["wall_thickness"]["thin_triangles"], json!(64));
    assert_eq!(thick["wall_thickness"]["limit"], json!(12.0));
    // on the bed, vertical sides: nothing needs support
    assert_eq!(h["overhang"]["triangles"], json!(0));
    assert_eq!(h["overhang"]["area"], json!(0.0));
}

#[test]
fn a_bump_under_the_floor_needs_support_and_a_cut_through_the_wall_is_not_printable() {
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "b", "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 8}));
    rig.ok("sculpt.layer_add", json!({"name": "l"}));
    // a bump that grows out of the bottom face: the flat bottom is now above the lowest point
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "l", "centre": [0.5, 0.5, 0.0], "radius": 4, "depth": 3}),
    );
    let h = rig.ok("sculpt.health", json!({}));
    // the flat bottom face points straight down and does not sit on the bed any more:
    // at least the cells away from the bump (the face is 20 x 20, the bump 4 mm round)
    let area = num(&h["overhang"]["area"]);
    assert!(area > 20.0 * 20.0 - 4.0 * 4.0 * 4.0, "overhang area {area}");
    assert!(area < 20.0 * 20.0 + 100.0);
    // printing the other way up the same shape stands on its flat top
    let up = rig.ok("sculpt.health", json!({"build_direction": [0, 0, -1]}));
    assert!(
        num(&up["overhang"]["area"]) < area,
        "flat top on the bed needs less support"
    );

    // a deep cut from the top through to below the bottom makes the skin cross itself (with
    // the brush told not to stop at surfaces: by default it would stop at the bottom)
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "b", "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 8}));
    rig.ok("sculpt.layer_add", json!({"name": "l"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "l", "centre": [0.5, 0.5, 1], "radius": 8, "depth": -30,
               "brush": {"collide": false}}),
    );
    let h = rig.ok("sculpt.health", json!({}));
    assert_eq!(h["printable"], json!(false));
    assert!(
        h["health"]["self_intersections"].as_u64().unwrap() > 0,
        "{h}"
    );
}

#[test]
fn health_options_are_checked_and_a_fine_mesh_skips_the_slow_check_with_a_note() {
    let mut rig = Rig::new();
    block(&mut rig);
    assert_eq!(
        rig.err("sculpt.health", json!({"min_wall": 0}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.health", json!({"max_overhang_angle": 120}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.health", json!({"build_direction": [0, 0, 0]}))["code"],
        "invalid_input"
    );
    // 12 n^2 triangles: n = 52 gives 32,448, above the limit of 30,000
    rig.ok("sculpt.create", json!({"name": "fine", "shape": "box", "width": 10, "depth": 10, "height": 10, "resolution": 52}));
    let v = rig.call("sculpt.health", json!({"sculpt": "fine"}));
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(v["result"]["wall_thickness"], Value::Null);
    assert!(v["warnings"][0].as_str().unwrap().contains("left out"));
    assert_eq!(v["result"]["health"]["watertight"], json!(true));
}

#[test]
fn health_and_mesh_read_the_visible_layers_only() {
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "b", "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 8}));
    rig.ok("sculpt.layer_add", json!({"name": "l"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "l", "centre": [0.5, 0.5, 1], "radius": 5, "depth": 2}),
    );
    let with = num(&rig.ok("sculpt.health", json!({}))["health"]["volume"]);
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "l", "visible": false}),
    );
    let without = num(&rig.ok("sculpt.health", json!({}))["health"]["volume"]);
    close(without, 8000.0, 1e-9, "the bare box");
    assert!(with > without + 10.0);
}

#[test]
fn the_overhang_defaults_are_forty_five_degrees_and_z_up() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 10, "resolution": 8}),
    );
    let by_default = rig.ok("sculpt.health", json!({}));
    let said = rig.ok(
        "sculpt.health",
        json!({"max_overhang_angle": 45, "build_direction": [0, 0, 1]}),
    );
    assert_eq!(by_default["overhang"], said["overhang"]);
    assert_eq!(by_default["overhang"]["max_angle_deg"], json!(45.0));
    // the limit is the angle from the vertical a wall may lean out at: 80 lets nearly
    // everything stand, 10 asks for support under all but the steepest walls
    let tolerant = rig.ok("sculpt.health", json!({"max_overhang_angle": 80}));
    let strict = rig.ok("sculpt.health", json!({"max_overhang_angle": 10}));
    let area = |v: &Value| num(&v["overhang"]["area"]);
    assert!(area(&tolerant) < area(&by_default) && area(&by_default) < area(&strict));
    // the lower cap within 45 degrees of straight down, of a sphere of radius 10: the area of a
    // cap is 2 pi r^2 (1 - cos 45), and the skin is a little smaller than the sphere
    let cap = 2.0 * std::f64::consts::PI * 100.0 * (1.0 - 45f64.to_radians().cos());
    close(area(&by_default), cap, cap * 0.2, "overhang area");
    // upside down it is the other cap
    let flipped = rig.ok("sculpt.health", json!({"build_direction": [0, 0, -1]}));
    close(
        area(&flipped),
        area(&by_default),
        area(&by_default) * 0.1,
        "symmetric sphere",
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An assembly honours the sculpts of the parts it places: the scene, the pictures and the mesh
//! files show the skins (placed, mirrored, cached), the solids stay what masses and interference
//! checks use.
//!
//! The assembly is built from two small parts made through commands: a 40 x 40 x 10 plate with
//! a sculpt on its body (a bump of 3 mm, radius 8 mm, on the top face at the plate's middle), and
//! the same plate without a sculpt.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use sf_assembly::commands::{skin_displays, skin_stats};
use sf_bridge::{Scene, scene_of};
use sf_core::host::SessionHost;
use sf_mcp::start_session;

struct W {
    host: Arc<SessionHost>,
    dir: PathBuf,
}

fn call(w: &SessionHost, name: &str, args: Value) -> Value {
    let r = w.call_as("gui", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn session(label: &str) -> W {
    let dir = std::env::temp_dir().join(format!("sf-bridge-asmsc-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    W {
        host: Arc::new(start_session(Some(dir.clone()))),
        dir,
    }
}

/// A plate `a` x 40 x 10 saved as `<file>.sforge`; with `bump` it has a sculpt on its body with
/// a bump 3 mm high and 8 mm in radius on the top face at (a/2, 20). Returns the part's document.
fn plate(w: &W, file: &str, a: f64, bump: bool) -> String {
    let d = call(&w.host, "part.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &w.host,
        "param.set",
        json!({"doc": d, "name": "a", "expression": a}),
    );
    call(
        &w.host,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": "a", "b": 40, "c": 10}),
    );
    if bump {
        call(
            &w.host,
            "sculpt.create",
            json!({"doc": d, "name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 20}),
        );
        call(
            &w.host,
            "sculpt.layer_add",
            json!({"doc": d, "name": "bump"}),
        );
        call(
            &w.host,
            "sculpt.stroke",
            json!({"doc": d, "layer": "bump", "at_point": [a / 2.0, 20, 10], "radius": 8, "depth": 3}),
        );
    }
    save(w, &d, file);
    d
}

fn save(w: &W, doc: &str, file: &str) {
    call(
        &w.host,
        "document.save",
        json!({"doc": doc, "path": format!("{file}.sforge"), "overwrite": true}),
    );
}

fn assembly(w: &W, files: &[&str]) -> String {
    let a = call(&w.host, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for f in files {
        call(
            &w.host,
            "assembly.place",
            json!({"doc": a, "path": format!("{f}.sforge")}),
        );
    }
    a
}

fn scene(w: &W, doc: &str) -> Scene {
    let d = doc.to_owned();
    w.host.run(move |s, _| scene_of(s, &d)).unwrap()
}

/// The skins of the components, as plain data (the display holds kernel shapes, which cannot
/// leave the session thread).
#[derive(Clone)]
struct Skin {
    component: String,
    points: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
    normals: Vec<f64>,
}

fn skins(w: &W, doc: &str) -> Vec<Skin> {
    let d = doc.to_owned();
    w.host
        .run(move |s, _| {
            skin_displays(s, Some(&d))
                .unwrap()
                .iter()
                .flat_map(|c| {
                    c.skins.iter().map(|k| Skin {
                        component: c.name.clone(),
                        points: k.points.clone(),
                        triangles: k.triangles.clone(),
                        normals: k.mesh.normals.clone(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap()
}

fn stats(w: &W) -> sf_assembly::skins::SkinStats {
    w.host.run(|s, _| skin_stats(s)).unwrap()
}

/// The part's own skin, as the part's scene gives it (single precision).
fn own_skin(w: &W, part: &str) -> Vec<[f64; 3]> {
    let s = scene(w, part);
    s.sculpts[0]
        .positions
        .iter()
        .map(|p| p.map(f64::from))
        .collect()
}

fn signed_volume(points: &[[f64; 3]], tris: &[[u32; 3]]) -> f64 {
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

fn bbox(points: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn png_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut r = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let f = r.next_frame(&mut buf).unwrap();
    buf.truncate(f.buffer_size());
    (f.width, f.height, buf)
}

// ------------------------------------------------------------------ placement

#[test]
fn a_placed_skin_is_the_part_skin_turned_and_shifted_by_the_placement() {
    let w = session("place");
    let part = plate(&w, "bump", 40.0, true);
    let own = own_skin(&w, &part);
    assert!(own.len() > 500, "a real skin: {}", own.len());
    let a = assembly(&w, &["bump"]);
    // 1) a shift only
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [100.0, 50.0, 20.0]}),
    );
    let s = skins(&w, &a);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].points.len(), own.len());
    for (k, p) in own.iter().enumerate() {
        let want = [p[0] + 100.0, p[1] + 50.0, p[2] + 20.0];
        assert!(
            near(s[0].points[k], want, 1e-3),
            "{k}: {:?} {want:?}",
            s[0].points[k]
        );
    }
    // 2) a quarter turn about Z, then the shift: (x, y, z) -> (-y, x, z) + t
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [100.0, 50.0, 20.0],
               "rotate": {"axis": [0, 0, 1], "angle_deg": 90.0}}),
    );
    let s = skins(&w, &a);
    for (k, p) in own.iter().enumerate() {
        let want = [-p[1] + 100.0, p[0] + 50.0, p[2] + 20.0];
        assert!(
            near(s[0].points[k], want, 1e-3),
            "{k}: {:?} {want:?}",
            s[0].points[k]
        );
    }
    // 3) 30 degrees about X: y' = y cos - z sin, z' = y sin + z cos
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [-5.0, 7.0, 9.0],
               "rotate": {"axis": [1, 0, 0], "angle_deg": 30.0}}),
    );
    let s = skins(&w, &a);
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    for (k, p) in own.iter().enumerate() {
        let want = [
            p[0] - 5.0,
            p[1] * c - p[2] * sn + 7.0,
            p[1] * sn + p[2] * c + 9.0,
        ];
        assert!(
            near(s[0].points[k], want, 1e-3),
            "{k}: {:?} {want:?}",
            s[0].points[k]
        );
    }
    // the skin agrees with the kernel's own placement of the solid: its box in x is the solid's
    let info = call(&w.host, "assembly.info", json!({"doc": a}));
    let b = &info["occurrences"][0]["bbox"];
    let (lo, hi) = bbox(&s[0].points);
    for k in 0..3 {
        let (slo, shi) = (b["min"][k].as_f64().unwrap(), b["max"][k].as_f64().unwrap());
        // the skin lies on the solid's faces (to a hair) and the bump sticks out of one of them
        assert!(
            lo[k] >= slo - 1e-3 && lo[k] <= slo + 4.0,
            "{k} min {} {slo}",
            lo[k]
        );
        assert!(
            hi[k] <= shi + 4.0 && hi[k] >= shi - 1e-3,
            "{k} max {} {shi}",
            hi[k]
        );
    }
    // the triangles still face outwards after the turn
    assert!(signed_volume(&s[0].points, &s[0].triangles) > 40.0 * 40.0 * 10.0);
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn a_mirrored_component_has_the_reflected_skin_wound_outwards() {
    let w = session("mirror");
    let part = plate(&w, "bump", 40.0, true);
    let own = own_skin(&w, &part);
    let a = assembly(&w, &["bump"]);
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [30.0, 5.0, 0.0]}),
    );
    call(
        &w.host,
        "assembly.mirror_components",
        json!({"doc": a, "components": ["bump:1"], "plane": "YZ"}),
    );
    let s = skins(&w, &a);
    assert_eq!(
        s.len(),
        2,
        "{:?}",
        s.iter().map(|k| &k.component).collect::<Vec<_>>()
    );
    let (orig, copy) = (&s[0], &s[1]);
    assert_ne!(orig.component, copy.component);
    assert_eq!(orig.points.len(), copy.points.len());
    // the copy is the original reflected in the plane x = 0: same y and z, opposite x
    for (k, p) in orig.points.iter().enumerate() {
        let want = [-p[0], p[1], p[2]];
        assert!(
            near(copy.points[k], want, 1e-3),
            "{k}: {:?} {want:?}",
            copy.points[k]
        );
    }
    // and the original is the part's skin shifted
    for (k, p) in own.iter().enumerate() {
        assert!(near(orig.points[k], [p[0] + 30.0, p[1] + 5.0, p[2]], 1e-3));
    }
    // the triangles of the mirror image are turned round: still outwards, so the volume is
    // positive and equal to the original's
    let (vo, vc) = (
        signed_volume(&orig.points, &orig.triangles),
        signed_volume(&copy.points, &copy.triangles),
    );
    assert!(vo > 16000.0 && vc > 16000.0, "{vo} {vc}");
    assert!((vo - vc).abs() < 1e-6 * vo, "{vo} {vc}");
    for (to, tc) in orig.triangles.iter().zip(&copy.triangles) {
        assert_eq!(*tc, [to[0], to[2], to[1]], "a mirror turns the winding");
    }
    // the drawn normals of the mirror image point outwards too: on the top of the bump, up
    let top = copy
        .points
        .iter()
        .enumerate()
        .max_by(|a, b| a.1[2].total_cmp(&b.1[2]))
        .unwrap()
        .0;
    // some corner of a triangle at the top vertex has a normal with a large +z
    let mut seen = false;
    for (c, t) in copy.triangles.iter().flatten().enumerate() {
        if *t as usize == top {
            assert!(
                copy.normals[3 * c + 2] > 0.9,
                "{:?}",
                &copy.normals[3 * c..3 * c + 3]
            );
            seen = true;
        }
    }
    assert!(seen);
    // the mirror image is a mirror image of the solid as well: its box is the reflected box
    let info = call(&w.host, "assembly.info", json!({"doc": a}));
    let (b0, b1) = (
        &info["occurrences"][0]["bbox"],
        &info["occurrences"][1]["bbox"],
    );
    assert!((b1["min"][0].as_f64().unwrap() + b0["max"][0].as_f64().unwrap()).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&w.dir);
}

// ------------------------------------------------------------------ the scene

#[test]
fn the_scene_draws_the_skin_in_place_of_the_component_and_picks_it_as_that_component() {
    let w = session("scene");
    plate(&w, "bump", 40.0, true);
    plate(&w, "flat", 40.0, false);
    let a = assembly(&w, &["flat", "bump"]);
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [100.0, 0.0, 0.0]}),
    );
    let sc = scene(&w, &a);
    assert_eq!(sc.bodies.len(), 2);
    let (flat, bump) = (&sc.bodies[0], &sc.bodies[1]);
    assert_eq!(
        (flat.name.as_str(), bump.name.as_str()),
        ("flat:1", "bump:1")
    );
    // the plain component is the solid as before: six faces and their edges
    assert_eq!(flat.faces.len(), 6);
    assert!(!flat.edges.is_empty());
    // the sculpted component is its skin: one drawn mesh, thousands of triangles, no edges
    assert_eq!(bump.faces.len(), 1);
    let tris = bump.faces[0].as_ref().unwrap().indices.len() / 3;
    assert!(tris > 1000, "{tris}");
    // it has the number and the colour the body had
    assert_eq!(bump.id, 1);
    // a ray down onto the bump's apex (the plate's middle, shifted by 100) hits the skin, 3 mm
    // above the plate's top at z = 10, and hits that component
    let (o, d) = ([120.0, 20.0, 80.0], [0.0, 0.0, -1.0]);
    let dist = bump.ray_distance(o, d).unwrap();
    let z = 80.0 - dist;
    assert!((z - 13.0).abs() < 0.3, "the skin's apex: {z}");
    // the plain plate beside it is 10 high there
    let flat_hit = flat.ray_distance([20.0, 20.0, 80.0], d).unwrap();
    assert!((80.0 - flat_hit - 10.0).abs() < 1e-6);
    // nothing of the bump component is where the flat solid would have been left standing
    assert!(bump.ray_distance([105.0, 5.0, 80.0], d).is_some());
    let hit = sf_viewport::bounds_of(&sc.bodies).unwrap();
    assert!(hit.1[2] > 12.9 && hit.1[0] > 139.0);
    // the revision follows the mesh: the same scene again has the same revisions
    let again = scene(&w, &a);
    assert_eq!(again.bodies[1].revision, bump.revision);
    assert_eq!(again.bodies[0].revision, flat.revision);
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn an_assembly_without_sculpts_is_as_it_was() {
    let w = session("plain");
    plate(&w, "p1", 40.0, false);
    plate(&w, "p2", 30.0, false);
    let a = assembly(&w, &["p1", "p2"]);
    let sc = scene(&w, &a);
    assert!(skins(&w, &a).is_empty());
    // every body is the solid meshed by the kernel, exactly as `placed_bodies` hands it over
    let d = a.clone();
    let wanted = w
        .host
        .run(move |s, _| {
            sf_assembly::commands::placed_bodies(s, Some(&d))
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, (name, shape))| {
                    let b =
                        sf_viewport::Body::from_shape(i as u32, name, [0; 3], 0, shape).unwrap();
                    (b.faces, b.edges)
                })
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(sc.bodies.len(), wanted.len());
    for (b, (faces, edges)) in sc.bodies.iter().zip(&wanted) {
        assert_eq!(&b.faces, faces);
        assert_eq!(&b.edges, edges);
    }
    // and the mesh export of it is the solids' meshes
    let r = call(
        &w.host,
        "assembly.export_mesh",
        json!({"doc": a, "path": "plain.stl"}),
    );
    assert!(
        r["components"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["from_sculpt"] == json!(false))
    );
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn a_hidden_or_suppressed_component_shows_no_skin() {
    let w = session("hidden");
    plate(&w, "bump", 40.0, true);
    let a = assembly(&w, &["bump"]);
    assert_eq!(skins(&w, &a).len(), 1);
    call(
        &w.host,
        "assembly.set_component",
        json!({"doc": a, "occurrence": "bump:1", "visible": false}),
    );
    assert!(skins(&w, &a).is_empty());
    call(
        &w.host,
        "assembly.set_component",
        json!({"doc": a, "occurrence": "bump:1", "visible": true, "suppressed": true}),
    );
    assert!(skins(&w, &a).is_empty());
    let _ = std::fs::remove_dir_all(&w.dir);
}

// ------------------------------------------------------------------ the caches

#[test]
fn a_camera_move_evaluates_nothing_and_a_change_of_the_part_does() {
    let w = session("cache");
    let part = plate(&w, "bump", 40.0, true);
    let a = assembly(&w, &["bump"]);
    let s0 = stats(&w);
    let first = scene(&w, &a);
    let s1 = stats(&w);
    assert_eq!(
        s1.part_misses,
        s0.part_misses + 1,
        "the sculpt is evaluated once"
    );
    assert_eq!(s1.placed_misses, s0.placed_misses + 1);
    // a camera move changes nothing in the session: the scene is built again, from the caches
    for _ in 0..3 {
        let again = scene(&w, &a);
        assert_eq!(again.bodies[0].revision, first.bodies[0].revision);
    }
    let s2 = stats(&w);
    assert_eq!(s2.part_misses, s1.part_misses, "no new evaluation");
    assert_eq!(s2.placed_misses, s1.placed_misses, "no new placing");
    assert_eq!(s2.placed_hits, s1.placed_hits + 3);
    // moving the component places the skin again, but does not evaluate the sculpt again
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "bump:1", "position": [10.0, 0.0, 0.0]}),
    );
    let moved = scene(&w, &a);
    let s3 = stats(&w);
    assert_eq!(s3.part_misses, s2.part_misses);
    assert_eq!(s3.placed_misses, s2.placed_misses + 1);
    assert_ne!(moved.bodies[0].revision, first.bodies[0].revision);
    // a parameter of the part changes and the part is saved: the skin follows when the assembly
    // is built again (the plate is 60 wide now, and the bump has moved to its middle, or the
    // old place; either way the skin is as wide as the plate)
    let before = bbox(&skins(&w, &a)[0].points);
    call(
        &w.host,
        "param.set",
        json!({"doc": part, "name": "a", "expression": 60}),
    );
    save(&w, &part, "bump");
    let after = bbox(&skins(&w, &a)[0].points);
    let s4 = stats(&w);
    assert_eq!(s4.part_misses, s3.part_misses + 1);
    assert!((before.1[0] - before.0[0] - 40.0).abs() < 1e-3);
    assert!((after.1[0] - after.0[0] - 60.0).abs() < 1e-3, "{after:?}");
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn a_skin_of_a_hundred_thousand_triangles_is_evaluated_once_and_the_scene_stays_quick() {
    let w = session("big");
    let d = call(&w.host, "part.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &w.host,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 40, "c": 40}),
    );
    call(
        &w.host,
        "sculpt.create",
        json!({"doc": d, "name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 96}),
    );
    call(
        &w.host,
        "sculpt.layer_add",
        json!({"doc": d, "name": "bump"}),
    );
    call(
        &w.host,
        "sculpt.stroke",
        json!({"doc": d, "layer": "bump", "at_point": [20, 20, 40], "radius": 8, "depth": 3}),
    );
    save(&w, &d, "big");
    let a = assembly(&w, &["big"]);
    let t = std::time::Instant::now();
    let first = scene(&w, &a);
    let miss = t.elapsed();
    let tris = first.bodies[0].faces[0].as_ref().unwrap().indices.len() / 3;
    assert!(tris >= 100_000, "{tris}");
    let t = std::time::Instant::now();
    let again = scene(&w, &a);
    let hit = t.elapsed();
    assert_eq!(again.bodies[0].revision, first.bodies[0].revision);
    eprintln!("100k skin: first scene {miss:?}, scene from the caches {hit:?}");
    // The first build pays for the sculpt (rebuild of the part, the skin, placing, creased
    // normals); the next ones only copy the mesh into the body and hash it for its revision.
    // Measured here: 2.8 s first and 0.11 s from the caches in a debug build, 0.74 s and 0.013 s
    // in a release build. Two guards with room for a slow or loaded machine: a scene from the
    // caches costs under a fifth of the first (evaluating again would cost all of it), and under
    // 1.5 s whatever the machine (13 times what a debug build needs).
    assert!(
        hit * 5 < miss,
        "a scene from the caches ({hit:?}) must be well under the first ({miss:?})"
    );
    assert!(
        hit < std::time::Duration::from_millis(1500),
        "a scene of a 100000 triangle skin from the caches took {hit:?}"
    );
    // and the count says the same without a clock
    assert_eq!(stats(&w).part_misses, 1);
    let _ = std::fs::remove_dir_all(&w.dir);
}

// ------------------------------------------------------------------ pictures

/// A camera straight down onto the middle of a 40 x 40 plate at (20, 20), 60 mm of the world in
/// the picture's height.
fn top_camera() -> Value {
    json!({"eye": [20, 20, 200], "target": [20, 20, 10], "up": [0, 1, 0], "ortho_height": 60})
}

fn render(w: &W, doc: &str, size: u32) -> (u32, u32, Vec<u8>) {
    let r = call(
        &w.host,
        "view.render_realistic",
        json!({"doc": doc, "width": size, "height": size, "samples": 1, "view": top_camera(),
               "ground": false, "shadows": false, "reflections": false,
               "ambient_occlusion": false, "background": "white"}),
    );
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(r["image"]["data_base64"].as_str().unwrap())
        .unwrap();
    png_rgba(&bytes)
}

#[test]
fn the_picture_of_a_bump_differs_from_the_plain_plate_exactly_at_the_bump() {
    let w = session("render");
    plate(&w, "bump", 40.0, true);
    plate(&w, "flat", 40.0, false);
    let size = 300u32;
    let with = assembly(&w, &["bump"]);
    let without = assembly(&w, &["flat"]);
    let (_, _, a) = render(&w, &with, size);
    let (_, _, b) = render(&w, &without, size);
    // the projected area of the bump: the camera looks straight down with 60 mm over the picture
    // height, so the world point (x, y) is at the pixel
    //   px = (x - 20) / 60 * size + size / 2,   py = size / 2 - (y - 20) / 60 * size
    // The bump is a disc of radius 8 around (20, 20); the cells of the skin are 2 mm, and a
    // triangle with one corner inside the disc reaches 2.83 mm further: 11 mm from the centre.
    let scale = f64::from(size) / 60.0;
    let (lo, hi) = (
        f64::from(size) / 2.0 - 11.0 * scale,
        f64::from(size) / 2.0 + 11.0 * scale,
    );
    let (mut inside, mut outside) = (0, 0);
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            if a[i..i + 4] != b[i..i + 4] {
                let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                if fx >= lo && fx <= hi && fy >= lo && fy <= hi {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    assert_eq!(
        outside, 0,
        "pixels differ outside the bump's projected area"
    );
    assert!(inside > 200, "the bump shows: {inside} pixels differ");
    // the picture of the part itself is the same picture as the assembly of that part
    let part = call(&w.host, "document.list", json!({}));
    let part_doc = part["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| {
            d["kind"] == "part"
                && d["path"]
                    .as_str()
                    .is_some_and(|p| p.ends_with("bump.sforge"))
        })
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .unwrap();
    let (_, _, p) = render(&w, &part_doc, size);
    assert!(
        p == a,
        "a part and an assembly of that part are drawn alike"
    );
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_turntable_of_an_assembly_draws_the_skin_too() {
    let w = session("anim");
    plate(&w, "bump", 40.0, true);
    plate(&w, "flat", 40.0, false);
    let with = assembly(&w, &["bump"]);
    let without = assembly(&w, &["flat"]);
    let mut frames = Vec::new();
    for (doc, dir) in [(&with, "anim_with"), (&without, "anim_without")] {
        let r = call(
            &w.host,
            "view.render_animation",
            json!({"doc": doc, "kind": "turntable", "frames": 2, "width": 160, "height": 120,
                   "directory": dir, "shadows": false, "ground": false,
                   "view": {"eye": [20, -120, 90], "target": [20, 20, 5], "up": [0, 0, 1]}}),
        );
        frames.push(r["files"].as_array().unwrap().clone());
    }
    for (k, (fa, fb)) in frames[0].iter().zip(&frames[1]).enumerate() {
        let read = |f: &Value| std::fs::read(f.as_str().unwrap()).unwrap();
        let (a, b) = (png_rgba(&read(fa)).2, png_rgba(&read(fb)).2);
        assert_ne!(a, b, "frame {k}: the bump changes the picture");
    }
    let _ = std::fs::remove_dir_all(&w.dir);
}

// ------------------------------------------------------------------ properties and export

#[test]
fn mass_and_interference_stay_with_the_solids() {
    let w = session("mass");
    plate(&w, "bump", 40.0, true);
    plate(&w, "flat", 40.0, false);
    let with = assembly(&w, &["bump"]);
    let without = assembly(&w, &["flat"]);
    let m1 = call(&w.host, "assembly.measure", json!({"doc": with}));
    let m2 = call(&w.host, "assembly.measure", json!({"doc": without}));
    assert_eq!(m1["volume"], m2["volume"]);
    assert!((m1["volume"].as_f64().unwrap() - 16000.0).abs() < 1e-6);
    let i = call(&w.host, "assembly.interference", json!({"doc": with}));
    assert_eq!(i["overlaps"], json!([]));
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_mesh_export_writes_the_skins_with_a_colour_for_each_component() {
    let w = session("export");
    plate(&w, "bump", 40.0, true);
    plate(&w, "flat", 40.0, false);
    let a = assembly(&w, &["bump", "flat"]);
    call(
        &w.host,
        "assembly.move",
        json!({"doc": a, "occurrence": "flat:1", "position": [100.0, 0.0, 0.0]}),
    );
    call(
        &w.host,
        "assembly.mirror_components",
        json!({"doc": a, "components": ["bump:1"], "plane": "YZ"}),
    );
    let s = skins(&w, &a);
    assert_eq!(s.len(), 2);
    let sum: usize = s.iter().map(|k| k.points.len()).sum();
    let tri_sum: usize = s.iter().map(|k| k.triangles.len()).sum();
    // the flat plate adds its solid's mesh to the file: 12 triangles on 24 nodes (six quads)
    let flat_tris = 12;
    // STL: one triangle record for every triangle
    let r = call(
        &w.host,
        "assembly.export_mesh",
        json!({"doc": a, "path": "all.stl"}),
    );
    let stl = std::fs::read(r["files"][0].as_str().unwrap()).unwrap();
    let n = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    assert_eq!(n, tri_sum + flat_tris);
    assert_eq!(r["triangles"].as_u64().unwrap() as usize, n);
    // every record points at real corners: the box of the corners is the box of the three
    // components (the bump plate 0..40, its mirror image -40..0, the flat plate 100..140)
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for t in 0..n {
        for c in 0..3 {
            let at = 84 + 50 * t + 12 + 12 * c;
            let x = f32::from_le_bytes(stl[at..at + 4].try_into().unwrap());
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    assert!(
        (lo + 40.0).abs() < 1e-3 && (hi - 140.0).abs() < 1e-3,
        "{lo} {hi}"
    );
    assert_eq!(stl.len(), 84 + 50 * n);
    // the vertex count of the skins is the sum of the skins' (the nodes of the solid come on top)
    let comps = r["components"].as_array().unwrap();
    let from_sculpt: u64 = comps
        .iter()
        .filter(|c| c["from_sculpt"] == json!(true))
        .map(|c| c["vertices"].as_u64().unwrap())
        .sum();
    assert_eq!(from_sculpt as usize, sum);
    assert_eq!(comps.len(), 3);
    assert_eq!(r["colours_in_file"], json!(false));
    // 3MF
    let r = call(
        &w.host,
        "assembly.export_mesh",
        json!({"doc": a, "path": "all", "format": "3mf"}),
    );
    let mut zip = zip_text(r["files"][0].as_str().unwrap());
    assert_eq!(
        zip.matches("<vertex ").count(),
        r["vertices"].as_u64().unwrap() as usize
    );
    assert_eq!(zip.matches("<triangle ").count(), n);
    zip.clear();
    // OBJ with a material for every component, in the colour of its component
    let r = call(
        &w.host,
        "assembly.export_mesh",
        json!({"doc": a, "path": "all", "format": "obj"}),
    );
    assert_eq!(r["files"].as_array().unwrap().len(), 2);
    let obj = std::fs::read_to_string(r["files"][0].as_str().unwrap()).unwrap();
    let mtl = std::fs::read_to_string(r["files"][1].as_str().unwrap()).unwrap();
    assert_eq!(
        obj.lines().filter(|l| l.starts_with("v ")).count(),
        r["vertices"].as_u64().unwrap() as usize
    );
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), n);
    assert_eq!(obj.lines().filter(|l| l.starts_with("usemtl ")).count(), 3);
    assert_eq!(mtl.matches("newmtl ").count(), 3);
    for c in comps {
        let rgb = c["colour"].as_array().unwrap();
        let kd = format!(
            "Kd {} {} {}",
            f64::from(rgb[0].as_u64().unwrap() as u8) / 255.0,
            f64::from(rgb[1].as_u64().unwrap() as u8) / 255.0,
            f64::from(rgb[2].as_u64().unwrap() as u8) / 255.0
        );
        assert!(mtl.contains(&kd), "{kd} in {mtl}");
    }
    // the faces index inside their own object (the second object's first face starts after the
    // first object's nodes)
    let max_index = obj
        .lines()
        .filter(|l| l.starts_with("f "))
        .flat_map(|l| {
            l[2..]
                .split(' ')
                .map(|t| t.split("//").next().unwrap().parse::<usize>().unwrap())
        })
        .max()
        .unwrap();
    assert_eq!(max_index, r["vertices"].as_u64().unwrap() as usize);
    // GLB: a primitive and a material for every component
    let r = call(
        &w.host,
        "assembly.export_mesh",
        json!({"doc": a, "path": "all", "format": "glb"}),
    );
    let glb = std::fs::read(r["files"][0].as_str().unwrap()).unwrap();
    assert_eq!(&glb[0..4], b"glTF");
    assert_eq!(
        u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize,
        glb.len()
    );
    let jl = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&glb[20..20 + jl]).unwrap();
    assert_eq!(doc["meshes"][0]["primitives"].as_array().unwrap().len(), 3);
    assert_eq!(doc["materials"].as_array().unwrap().len(), 3);
    let counts: usize = doc["accessors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["componentType"] == 5125)
        .map(|a| a["count"].as_u64().unwrap() as usize)
        .sum();
    assert_eq!(counts, 3 * n, "an index for every corner of every triangle");
    for k in 0..3 {
        assert_eq!(doc["meshes"][0]["primitives"][k]["material"], json!(k));
        let f = doc["materials"][k]["pbrMetallicRoughness"]["baseColorFactor"]
            .as_array()
            .unwrap();
        for ch in 0..3 {
            let want = comps[k]["colour"][ch].as_f64().unwrap();
            assert!(
                (f[ch].as_f64().unwrap() * 255.0 - want).abs() < 1e-6,
                "{k} {ch}"
            );
        }
    }
    let c0 = doc["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"]
        .as_array()
        .unwrap();
    let want = comps[0]["colour"].as_array().unwrap();
    assert!((c0[0].as_f64().unwrap() * 255.0 - want[0].as_f64().unwrap()).abs() < 1e-6);
    // an existing file is not replaced without being asked
    let again = w.host.call_as(
        "gui",
        "assembly.export_mesh",
        json!({"doc": a, "path": "all.stl"}),
    );
    assert_eq!(again["error"]["code"], json!("file_exists"));
    let _ = std::fs::remove_dir_all(&w.dir);
}

fn zip_text(path: &str) -> String {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}

#[test]
fn a_component_takes_the_look_of_its_part_and_keeps_the_bodies_no_skin_covers() {
    let w = session("look");
    // a plate with a sculpt on a box frame (it hangs on no body): the plate stays, the skin is added
    let d = plate(&w, "framed", 40.0, false);
    call(
        &w.host,
        "part.set_appearance",
        json!({"doc": d, "appearance": "#336699"}),
    );
    call(
        &w.host,
        "sculpt.create",
        json!({"doc": d, "name": "cube", "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 6}),
    );
    save(&w, &d, "framed");
    let a = assembly(&w, &["framed"]);
    let sc = scene(&w, &a);
    let b = &sc.bodies[0];
    assert_eq!(b.colour, [0x33, 0x66, 0x99], "the colour of the part");
    // the skin first, then the six faces of the plate that no skin covers, with their edges
    assert_eq!(b.faces.len(), 1 + 6);
    assert!(!b.edges.is_empty());
    let _ = std::fs::remove_dir_all(&w.dir);
}

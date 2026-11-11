#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Appearances, textures and surfaces assigned to bodies and faces, called the way an agent
//! calls them. A box 40 x 40 x 20 is used throughout: its top face is the one at z = 20.

use std::path::PathBuf;

use base64::Engine;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn message(v: &Value) -> String {
    v["error"]["message"].as_str().unwrap().to_owned()
}

fn dir(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-surfaces-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn block(dir: Option<&PathBuf>) -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    s.project_dir = dir.cloned();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    ));
    (r, s)
}

const TOP: [f64; 3] = [20.0, 20.0, 20.0];
const BOTTOM: [f64; 3] = [20.0, 20.0, 0.0];

fn surfaces(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.surfaces", json!({}))).clone()
}

fn png_file(dir: &std::path::Path, file: &str, w: u32, h: u32) -> Vec<u8> {
    let path = dir.join(file);
    let f = std::fs::File::create(&path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer
        .write_image_data(&vec![200u8; (w * h * 3) as usize])
        .unwrap();
    writer.finish().unwrap();
    std::fs::read(path).unwrap()
}

/// Just enough of a JPEG for its header to be read: start, one application segment, and a
/// baseline frame header of the given size.
fn jpeg_bytes(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    b.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    // a table segment before the frame: it has a length but no size in it
    b.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x04, 0x01, 0x02]);
    b.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 8]);
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    b.extend_from_slice(&[0xFF, 0xD9]);
    b
}

// ------------------------------------------------------------------ the library

#[test]
fn the_library_is_listed_and_can_be_cut_to_a_group() {
    let (r, mut s) = setup();
    let all = ok(&run(&r, &mut s, "appearance.list", json!({}))).clone();
    assert!(all["appearances"].as_array().unwrap().len() >= 24);
    assert_eq!(all["projections"], json!(["planar", "box", "cylindrical"]));
    let wood = ok(&run(
        &r,
        &mut s,
        "appearance.list",
        json!({"group": "Wood"}),
    ))
    .clone();
    let names: Vec<&str> = wood["appearances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Oak", "Walnut", "Pine"]);
    assert_eq!(wood["appearances"][0]["pattern"], "wood_grain");
    let bad = run(&r, &mut s, "appearance.list", json!({"group": "Gold"}));
    assert_eq!(code(&bad), "unknown_group");
    assert!(message(&bad).contains("not an appearance group"));
    // the older list keeps working
    let m = ok(&run(&r, &mut s, "material.list", json!({}))).clone();
    assert!(!m["materials"].as_array().unwrap().is_empty());
}

// ------------------------------------------------------------------ textures

#[test]
fn a_png_is_kept_in_the_part_with_its_size_and_bytes() {
    let d = dir("png");
    let bytes = png_file(&d, "t.png", 7, 3);
    let (r, mut s) = block(Some(&d));
    let got = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "bark"}),
    );
    let g = ok(&got);
    assert_eq!(
        (g["width"].as_u64(), g["height"].as_u64()),
        (Some(7), Some(3))
    );
    assert_eq!(g["format"], "png");
    let list = ok(&run(&r, &mut s, "texture.list", json!({}))).clone();
    assert_eq!(list["textures"].as_array().unwrap().len(), 1);
    let t = &list["textures"][0];
    assert_eq!(t["name"], "bark");
    assert_eq!(t["bytes"].as_u64().unwrap(), bytes.len() as u64);
    assert_eq!(t["used_by"], 0);
    let data = ok(&run(&r, &mut s, "texture.get", json!({"name": "bark"}))).clone();
    let back = base64::engine::general_purpose::STANDARD
        .decode(data["data_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(back, bytes);
}

#[test]
fn a_jpeg_is_recognised_by_its_header() {
    let d = dir("jpeg");
    std::fs::write(d.join("p.jpg"), jpeg_bytes(640, 480)).unwrap();
    let (r, mut s) = block(Some(&d));
    let got = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "p.jpg", "name": "photo"}),
    );
    let g = ok(&got);
    assert_eq!(g["format"], "jpeg");
    assert_eq!(
        (g["width"].as_u64(), g["height"].as_u64()),
        (Some(640), Some(480))
    );
}

#[test]
fn bad_images_names_and_files_are_refused_in_plain_english() {
    let d = dir("bad");
    png_file(&d, "t.png", 2, 2);
    std::fs::write(d.join("notes.txt"), "hello").unwrap();
    let mut big = vec![0x89, b'P', b'N', b'G'];
    big.resize(8 * 1024 * 1024 + 1, 0);
    std::fs::write(d.join("big.png"), &big).unwrap();
    // exactly at the limit is not too large (it is just not a picture)
    big.truncate(8 * 1024 * 1024);
    std::fs::write(d.join("edge.png"), &big).unwrap();
    let (r, mut s) = block(Some(&d));

    let e = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "notes.txt", "name": "a"}),
    );
    assert_eq!(code(&e), "unsupported_texture");
    assert!(message(&e).contains("not a PNG or JPEG image"));
    let e = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "big.png", "name": "a"}),
    );
    assert_eq!(code(&e), "texture_too_large");
    assert!(message(&e).contains("at most 8 MB"), "{}", message(&e));
    let e = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "edge.png", "name": "a"}),
    );
    assert_eq!(code(&e), "unsupported_texture");
    let e = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "missing.png", "name": "a"}),
    );
    assert_eq!(code(&e), "file_error");
    for name in ["", "   ", &"x".repeat(65), "a\nb"] {
        let e = run(
            &r,
            &mut s,
            "part.import_texture",
            json!({"path": "t.png", "name": name}),
        );
        assert_eq!(code(&e), "invalid_input", "{name:?}");
        assert!(message(&e).contains("1 to 64 characters"));
    }
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": &"x".repeat(64)}),
    ));
    let list = ok(&run(&r, &mut s, "texture.list", json!({}))).clone();
    assert_eq!(
        list["textures"].as_array().unwrap().len(),
        1,
        "only the good one"
    );

    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "one"}),
    ));
    let e = run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "one"}),
    );
    assert_eq!(code(&e), "texture_exists");
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": " one ", "overwrite": true}),
    ));
    let e = run(&r, &mut s, "texture.get", json!({"name": "nope"}));
    assert_eq!(code(&e), "unknown_texture");
}

// ------------------------------------------------------------------ assigning

#[test]
fn a_body_surface_shows_in_the_effective_look() {
    let (r, mut s) = block(None);
    let before = surfaces(&r, &mut s);
    assert_eq!(before["bodies"][0]["effective"]["source"], "default");
    assert_eq!(before["bodies"][0]["effective"]["colour"], Value::Null);
    assert_eq!(before["face_count"], 6);

    let name = before["bodies"][0]["name"].as_str().unwrap().to_owned();
    let set = run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": name, "appearance": "Copper"}),
    );
    assert_eq!(ok(&set)["target"], "body");
    let after = surfaces(&r, &mut s);
    let e = &after["bodies"][0]["effective"];
    assert_eq!(e["colour"], json!([184, 115, 51]));
    assert_eq!(e["metallic"], 1.0);
    assert_eq!(e["gloss"], 0.7);
    assert_eq!(e["source"], "body");
    assert_eq!(after["bodies"][0]["assigned"]["appearance"], "Copper");
}

#[test]
fn a_surface_with_no_body_and_no_face_covers_all_bodies_and_a_named_one_wins() {
    let (r, mut s) = block(None);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5, "operation": "new", "origin": [100, 0, 0]}),
    ));
    let names: Vec<String> = surfaces(&r, &mut s)["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 2);
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"colour": [1, 2, 3]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": names[1], "colour": [9, 8, 7]}),
    ));
    let v = surfaces(&r, &mut s);
    assert_eq!(v["bodies"][0]["effective"]["colour"], json!([1, 2, 3]));
    assert_eq!(v["bodies"][1]["effective"]["colour"], json!([9, 8, 7]));
    // taking the named one away gives the general one back
    ok(&run(
        &r,
        &mut s,
        "part.clear_surface",
        json!({"body": names[1]}),
    ));
    let v = surfaces(&r, &mut s);
    assert_eq!(v["bodies"][1]["effective"]["colour"], json!([1, 2, 3]));
}

#[test]
fn the_part_appearance_is_the_lowest_layer() {
    let (r, mut s) = block(None);
    ok(&run(
        &r,
        &mut s,
        "part.set_appearance",
        json!({"appearance": "#ff0000"}),
    ));
    let v = surfaces(&r, &mut s);
    assert_eq!(v["part"]["effective"]["colour"], json!([255, 0, 0]));
    assert_eq!(v["bodies"][0]["effective"]["source"], "part");
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "*", "gloss": 0.9}),
    ));
    let v = surfaces(&r, &mut s);
    let e = &v["bodies"][0]["effective"];
    assert_eq!(e["colour"], json!([255, 0, 0]), "the body only said gloss");
    assert_eq!(
        (e["gloss"].as_f64(), e["source"].as_str()),
        (Some(0.9), Some("body"))
    );
}

#[test]
fn the_older_library_entry_of_the_part_gives_gloss_and_metal() {
    let (r, mut s) = block(None);
    // roughness 0.16 in the library, so gloss is 1 - 0.16
    ok(&run(
        &r,
        &mut s,
        "part.set_appearance",
        json!({"appearance": "Steel, Polished"}),
    ));
    let e = surfaces(&r, &mut s)["part"]["effective"].clone();
    assert!((e["gloss"].as_f64().unwrap() - 0.84).abs() < 1e-9, "{e}");
    assert_eq!(e["metallic"], 1.0);
}

#[test]
fn the_ends_of_the_ranges_are_allowed() {
    let (r, mut s) = block(None);
    for args in [
        json!({"gloss": 0.0, "opacity": 1.0}),
        json!({"gloss": 1.0, "opacity": 0.0}),
    ] {
        ok(&run(&r, &mut s, "part.set_surface", args));
    }
}

#[test]
fn a_face_surface_wins_over_the_body_and_only_that_face_has_it() {
    let (r, mut s) = block(None);
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "*", "appearance": "Copper"}),
    ));
    let set = run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [0, 255, 0], "opacity": 0.5}),
    );
    let top = ok(&set)["face"].as_u64().unwrap();
    let v = surfaces(&r, &mut s);
    assert_eq!(v["faces"].as_array().unwrap().len(), 1);
    let f = &v["faces"][0];
    assert_eq!(f["index"].as_u64(), Some(top));
    assert_eq!(f["resolved"], true);
    assert_eq!(f["body"], v["bodies"][0]["name"]);
    assert_eq!(f["effective"]["colour"], json!([0, 255, 0]));
    assert_eq!(f["effective"]["opacity"], 0.5);
    assert_eq!(f["effective"]["source"], "face");
    // gloss and metal come from the body's Copper, as the face did not say them
    assert_eq!(f["effective"]["metallic"], 1.0);
    // the body is as it was
    assert_eq!(v["bodies"][0]["effective"]["colour"], json!([184, 115, 51]));
    assert_eq!(v["bodies"][0]["effective"]["opacity"], 1.0);
    // the top face is the one at z = 20
    let bottom = ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": BOTTOM}, "colour": [1, 1, 1]}),
    ))["face"]
        .as_u64()
        .unwrap();
    assert_ne!(top, bottom);
}

#[test]
fn setting_a_face_again_replaces_it_and_clearing_takes_it_away() {
    let (r, mut s) = block(None);
    let set = |colour: [u8; 3]| json!({"face": {"near": TOP}, "colour": colour});
    assert_eq!(
        ok(&run(&r, &mut s, "part.set_surface", set([1, 1, 1])))["replaced"],
        0
    );
    assert_eq!(
        ok(&run(&r, &mut s, "part.set_surface", set([2, 2, 2])))["replaced"],
        1
    );
    let v = surfaces(&r, &mut s);
    assert_eq!(v["faces"].as_array().unwrap().len(), 1);
    assert_eq!(v["faces"][0]["surface"]["colour"], json!([2, 2, 2]));
    // another face is another entry
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": BOTTOM}, "colour": [3, 3, 3]}),
    ));
    assert_eq!(surfaces(&r, &mut s)["faces"].as_array().unwrap().len(), 2);
    let c = run(
        &r,
        &mut s,
        "part.clear_surface",
        json!({"face": {"near": TOP}}),
    );
    assert_eq!(ok(&c)["cleared"], 1);
    let v = surfaces(&r, &mut s);
    assert_eq!(v["faces"].as_array().unwrap().len(), 1);
    assert_eq!(v["faces"][0]["surface"]["colour"], json!([3, 3, 3]));
    let c = run(
        &r,
        &mut s,
        "part.clear_surface",
        json!({"face": {"near": TOP}}),
    );
    assert_eq!(ok(&c)["cleared"], 0, "nothing was there");
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"colour": [4, 4, 4]}),
    ));
    let all = run(&r, &mut s, "part.clear_surface", json!({"all": true}));
    assert_eq!(ok(&all)["cleared"], 2);
    let v = surfaces(&r, &mut s);
    assert_eq!(v["faces"], json!([]));
    assert_eq!(v["bodies"][0]["assigned"], Value::Null);
}

#[test]
fn a_face_is_found_again_after_an_earlier_feature_moves_it() {
    let (r, mut s) = block(None);
    let top = ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [9, 9, 9]}),
    ))["face"]
        .as_u64()
        .unwrap();
    let before = surfaces(&r, &mut s);
    assert_eq!(before["faces"][0]["index"].as_u64(), Some(top));
    // the box becomes 30 tall: the top face is now at z = 30
    let upd = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": 30}}),
    );
    ok(&upd);
    let after = surfaces(&r, &mut s);
    let f = &after["faces"][0];
    assert_eq!(f["resolved"], true, "{after}");
    let now = f["index"].as_u64().unwrap();
    // picking the top face where it is now finds the same entry (and so replaces it) ...
    let again = run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": [20, 20, 30]}, "colour": [8, 8, 8]}),
    );
    assert_eq!(ok(&again)["face"].as_u64(), Some(now));
    assert_eq!(ok(&again)["replaced"], 1);
    // ... and the bottom face, which did not move, is a different one
    let other = run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": BOTTOM}, "colour": [7, 7, 7]}),
    );
    assert_eq!(ok(&other)["replaced"], 0);
    assert_ne!(ok(&other)["face"].as_u64(), Some(now));
}

#[test]
fn a_face_lost_to_a_rebuild_is_reported_not_guessed() {
    let (r, mut s) = block(None);
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [9, 9, 9]}),
    ));
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": 1})));
    let v = surfaces(&r, &mut s);
    assert_eq!(v["face_count"], 0);
    assert_eq!(v["faces"][0]["index"], Value::Null);
    assert_eq!(v["faces"][0]["resolved"], false);
}

#[test]
fn a_texture_is_assigned_with_its_mapping_and_counted_as_used() {
    let d = dir("map");
    png_file(&d, "t.png", 4, 4);
    let (r, mut s) = block(Some(&d));
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "tile"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "*", "texture": "tile", "colour": [10, 20, 30]}),
    ));
    let set = run(
        &r,
        &mut s,
        "part.set_surface",
        json!({
            "face": {"near": TOP}, "texture": "tile", "projection": "planar",
            "scale_mm": 12.5, "rotation_deg": 30, "offset_mm": [1.5, -2],
        }),
    );
    ok(&set);
    let v = surfaces(&r, &mut s);
    let e = &v["faces"][0]["effective"];
    assert_eq!(e["texture"], "tile");
    assert_eq!(e["projection"], "planar");
    assert_eq!(e["scale_mm"], 12.5);
    assert_eq!(e["rotation_deg"], 30.0);
    assert_eq!(e["offset_mm"], json!([1.5, -2.0]));
    // the body's own mapping is the default one
    let b = &v["bodies"][0]["effective"];
    assert_eq!(
        (b["projection"].as_str(), b["scale_mm"].as_f64()),
        (Some("box"), Some(50.0))
    );
    assert_eq!(b["colour"], json!([10, 20, 30]));
    assert_eq!(v["textures"][0]["name"], "tile");
    let list = ok(&run(&r, &mut s, "texture.list", json!({}))).clone();
    assert_eq!(list["textures"][0]["used_by"], 2);
    // paint on top of a textured body takes the texture away from that face
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": BOTTOM}, "appearance": "Red paint"}),
    ));
    let v = surfaces(&r, &mut s);
    let painted = v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["surface"]["appearance"] == "Red paint")
        .unwrap();
    assert_eq!(painted["effective"]["texture"], Value::Null);
}

#[test]
fn wrong_input_is_refused_in_clear_english_and_changes_nothing() {
    let (r, mut s) = block(None);
    let try_set =
        |r: &CommandRegistry, s: &mut Session, args: Value| run(r, s, "part.set_surface", args);
    let e = try_set(&r, &mut s, json!({"texture": "ghost"}));
    assert_eq!(code(&e), "unknown_texture");
    assert!(message(&e).contains("no texture called `ghost`"));
    let e = try_set(&r, &mut s, json!({"appearance": "Gold"}));
    assert_eq!(code(&e), "invalid_input");
    assert!(message(&e).contains("appearance library"));
    let e = try_set(
        &r,
        &mut s,
        json!({"colour": [1, 2, 3], "projection": "sphere"}),
    );
    assert!(message(&e).contains("planar, box or cylindrical"));
    let e = try_set(&r, &mut s, json!({"colour": [1, 2, 3], "scale_mm": 0}));
    assert!(message(&e).contains("scale_mm"));
    let e = try_set(&r, &mut s, json!({"gloss": 1.5}));
    assert!(message(&e).contains("between 0 and 1"));
    let e = try_set(&r, &mut s, json!({"opacity": -0.1}));
    assert!(message(&e).contains("opacity"));
    let e = try_set(&r, &mut s, json!({"colour": [1, 2, 300]}));
    assert_eq!(code(&e), "invalid_input");
    let e = try_set(&r, &mut s, json!({"projection": "box"}));
    assert!(message(&e).contains("Nothing to set"));
    let e = try_set(
        &r,
        &mut s,
        json!({"body": "Body1", "face": {"near": TOP}, "gloss": 0.5}),
    );
    assert!(message(&e).contains("a body or a face, not both"));
    let e = try_set(&r, &mut s, json!({"body": "Nobody", "gloss": 0.5}));
    assert_eq!(code(&e), "unknown_body");
    assert!(
        e["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("The bodies are")
    );
    let e = try_set(&r, &mut s, json!({"face": {"index": 99}, "gloss": 0.5}));
    assert!(message(&e).contains("no face 99"), "{}", message(&e));
    let e = try_set(
        &r,
        &mut s,
        json!({"face": {"where": {"type": "plane"}}, "gloss": 0.5}),
    );
    assert_eq!(code(&e), "ambiguous_pick");
    let e = run(
        &r,
        &mut s,
        "part.clear_surface",
        json!({"all": true, "body": "*"}),
    );
    assert_eq!(code(&e), "invalid_input");
    let v = surfaces(&r, &mut s);
    assert_eq!(v["faces"], json!([]));
    assert_eq!(v["bodies"][0]["assigned"], Value::Null);
}

#[test]
fn surfaces_need_a_part() {
    let (r, mut s) = setup();
    assert_eq!(
        code(&run(&r, &mut s, "part.surfaces", json!({}))),
        "no_document"
    );
}

// ------------------------------------------------------------------ undo and files

#[test]
fn set_and_clear_undo_and_redo_as_one_step_each() {
    let d = dir("undo");
    png_file(&d, "t.png", 2, 2);
    let (r, mut s) = block(Some(&d));
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "tile"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [5, 5, 5]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "*", "appearance": "Brass"}),
    ));
    assert_eq!(surfaces(&r, &mut s)["faces"].as_array().unwrap().len(), 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let v = surfaces(&r, &mut s);
    assert_eq!(
        v["bodies"][0]["assigned"],
        Value::Null,
        "the body step is gone"
    );
    assert_eq!(
        v["faces"].as_array().unwrap().len(),
        1,
        "the face step is not"
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(surfaces(&r, &mut s)["faces"], json!([]));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    let v = surfaces(&r, &mut s);
    assert_eq!(v["bodies"][0]["effective"]["colour"], json!([201, 169, 75]));
    assert_eq!(v["faces"][0]["surface"]["colour"], json!([5, 5, 5]));
    ok(&run(&r, &mut s, "part.clear_surface", json!({"all": true})));
    assert_eq!(surfaces(&r, &mut s)["faces"], json!([]));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(surfaces(&r, &mut s)["faces"].as_array().unwrap().len(), 1);
    // importing a texture is a step too
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let list = ok(&run(&r, &mut s, "texture.list", json!({}))).clone();
    assert_eq!(list["textures"], json!([]));
}

#[test]
fn textures_and_surfaces_travel_in_the_saved_file() {
    let d = dir("save");
    let bytes = png_file(&d, "t.png", 5, 6);
    let (r, mut s) = block(Some(&d));
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "t.png", "name": "tile"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "*", "appearance": "Oak"}),
    ));
    let face = ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"face": {"near": TOP}, "texture": "tile", "scale_mm": 20, "rotation_deg": 45}),
    ))["face"]
        .as_u64()
        .unwrap();
    ok(&run(&r, &mut s, "document.save", json!({"path": "keep"})));
    assert!(d.join("keep.sforge").exists());
    // delete the source image: what is opened must not need it
    std::fs::remove_file(d.join("t.png")).unwrap();
    let opened = run(&r, &mut s, "document.open", json!({"path": "keep.sforge"}));
    let id = ok(&opened)["doc"].as_str().unwrap().to_owned();
    let v = ok(&run(&r, &mut s, "part.surfaces", json!({"doc": id}))).clone();
    assert_eq!(v["faces"][0]["index"].as_u64(), Some(face));
    assert_eq!(v["faces"][0]["effective"]["texture"], "tile");
    assert_eq!(v["faces"][0]["effective"]["scale_mm"], 20.0);
    assert_eq!(v["faces"][0]["effective"]["rotation_deg"], 45.0);
    assert_eq!(v["bodies"][0]["effective"]["appearance"], "Oak");
    let t = ok(&run(
        &r,
        &mut s,
        "texture.get",
        json!({"doc": id, "name": "tile"}),
    ))
    .clone();
    assert_eq!(
        (t["width"].as_u64(), t["height"].as_u64()),
        (Some(5), Some(6))
    );
    let back = base64::engine::general_purpose::STANDARD
        .decode(t["data_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(back, bytes);
}

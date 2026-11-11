#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bridge puts the surfaces of a part into its scene: what `part.surfaces` says is drawn
//! becomes `Body::surface` and `Body::face_surfaces`, textures are decoded once, and a changed
//! surface changes the body's revision.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use sf_bridge::surfaces::{decode_png, pattern_tile};
use sf_bridge::{Scene, scene_of};
use sf_core::host::SessionHost;
use sf_mcp::start_session;
use sf_viewport::Projection;

struct W {
    host: Arc<SessionHost>,
    dir: PathBuf,
    doc: String,
}

fn world(label: &str) -> W {
    let dir = std::env::temp_dir().join(format!("sf-bridge-surf-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(start_session(Some(dir.clone())));
    let w = W {
        host,
        dir,
        doc: String::new(),
    };
    call(&w, "part.new", json!({}));
    call(
        &w,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    );
    let doc = w
        .host
        .run(|s, _| s.active().map(str::to_owned))
        .flatten()
        .unwrap();
    W { doc, ..w }
}

fn call(w: &W, name: &str, args: Value) -> Value {
    let r = w.host.call_as("gui", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn scene(w: &W) -> Scene {
    let d = w.doc.clone();
    w.host.run(move |s, _| scene_of(s, &d)).unwrap()
}

fn write_png(w: &W, file: &str, width: u32, height: u32, rgba: &[u8]) {
    let f = std::fs::File::create(w.dir.join(file)).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
    writer.finish().unwrap();
}

fn texels(width: u32, height: u32, seed: u8) -> Vec<u8> {
    (0..width * height * 4)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed))
        .collect()
}

const TOP: [f64; 3] = [20.0, 20.0, 20.0];

#[test]
fn a_part_without_an_appearance_has_no_surfaces() {
    let w = world("none");
    let s = scene(&w);
    assert_eq!(s.bodies.len(), 1);
    assert!(s.bodies[0].surface.is_none());
    assert!(s.bodies[0].face_surfaces.is_empty());
}

#[test]
fn a_colour_on_the_body_reaches_the_scene() {
    let w = world("colour");
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "colour": [10, 20, 30], "gloss": 0.8, "opacity": 0.5}),
    );
    let s = scene(&w);
    let sf = s.bodies[0].surface.as_ref().expect("a surface");
    assert_eq!(sf.colour, Some([10, 20, 30]));
    assert!((sf.gloss - 0.8).abs() < 1e-6);
    assert!((sf.opacity - 0.5).abs() < 1e-6);
    assert!(sf.texture.is_none());
    assert!(s.bodies[0].face_surfaces.is_empty());
}

#[test]
fn a_face_override_is_kept_under_the_face_number_only() {
    let w = world("face");
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "colour": [200, 0, 0]}),
    );
    call(
        &w,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [0, 255, 0]}),
    );
    let faces = call(&w, "part.surfaces", json!({}))["result"]["faces"].clone();
    let index = faces[0]["index"].as_u64().unwrap() as u32;
    let s = scene(&w);
    let b = &s.bodies[0];
    assert_eq!(b.surface.as_ref().unwrap().colour, Some([200, 0, 0]));
    assert_eq!(b.face_surfaces.len(), 1);
    assert_eq!(b.face_surfaces[&index].colour, Some([0, 255, 0]));
    // the number is the face at the top: its mesh sits at z = 20
    let mesh = b.faces[index as usize].as_ref().unwrap();
    assert!(mesh.positions.chunks(3).all(|p| (p[2] - 20.0).abs() < 1e-3));
}

#[test]
fn an_imported_png_comes_back_with_its_size_and_texels() {
    let w = world("png");
    let rgba = texels(5, 3, 1);
    write_png(&w, "t.png", 5, 3, &rgba);
    call(
        &w,
        "part.import_texture",
        json!({"path": "t.png", "name": "bark"}),
    );
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "texture": "bark", "projection": "planar", "scale_mm": 25, "rotation_deg": 30, "offset_mm": [1, 2]}),
    );
    let s = scene(&w);
    let sf = s.bodies[0].surface.as_ref().unwrap();
    let t = sf.texture.as_ref().expect("a texture");
    assert_eq!((t.width, t.height), (5, 3));
    assert_eq!(t.rgba, rgba);
    assert_eq!(sf.projection, Projection::Planar);
    assert_eq!(sf.scale_mm, 25.0);
    assert_eq!(sf.rotation_deg, 30.0);
    assert_eq!(sf.offset_mm, [1.0, 2.0]);
}

#[test]
fn texture_ids_are_stable_and_follow_the_image() {
    let w = world("ids");
    write_png(&w, "a.png", 4, 4, &texels(4, 4, 1));
    call(
        &w,
        "part.import_texture",
        json!({"path": "a.png", "name": "t"}),
    );
    call(&w, "part.set_surface", json!({"body": "*", "texture": "t"}));
    let id = |s: &Scene| {
        s.bodies[0]
            .surface
            .as_ref()
            .unwrap()
            .texture
            .as_ref()
            .unwrap()
            .id
    };
    let first = id(&scene(&w));
    assert_eq!(first, id(&scene(&w)), "scene built twice");
    // the same image again, same name
    call(
        &w,
        "part.import_texture",
        json!({"path": "a.png", "name": "t", "overwrite": true}),
    );
    assert_eq!(first, id(&scene(&w)));
    // a changed image
    write_png(&w, "b.png", 4, 4, &texels(4, 4, 9));
    call(
        &w,
        "part.import_texture",
        json!({"path": "b.png", "name": "t", "overwrite": true}),
    );
    let changed = id(&scene(&w));
    assert_ne!(first, changed);
    // the same image under another name is another texture
    call(
        &w,
        "part.import_texture",
        json!({"path": "b.png", "name": "u"}),
    );
    call(&w, "part.set_surface", json!({"body": "*", "texture": "u"}));
    assert_ne!(changed, id(&scene(&w)));
}

#[test]
fn clearing_goes_back_to_no_surface() {
    let w = world("clear");
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "colour": [1, 2, 3]}),
    );
    call(
        &w,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [4, 5, 6]}),
    );
    assert!(scene(&w).bodies[0].surface.is_some());
    call(&w, "part.clear_surface", json!({"all": true}));
    let s = scene(&w);
    assert!(s.bodies[0].surface.is_none());
    assert!(s.bodies[0].face_surfaces.is_empty());
}

#[test]
fn the_revision_follows_the_surface_and_nothing_else() {
    let w = world("revision");
    let plain = scene(&w).bodies[0].revision;
    assert_eq!(plain, scene(&w).bodies[0].revision, "nothing changed");
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "colour": [1, 2, 3]}),
    );
    let red = scene(&w).bodies[0].revision;
    assert_ne!(plain, red);
    assert_eq!(red, scene(&w).bodies[0].revision);
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "colour": [1, 2, 4]}),
    );
    let other = scene(&w).bodies[0].revision;
    assert_ne!(red, other);
    call(
        &w,
        "part.set_surface",
        json!({"face": {"near": TOP}, "colour": [9, 9, 9]}),
    );
    let faced = scene(&w).bodies[0].revision;
    assert_ne!(other, faced);
    call(&w, "part.clear_surface", json!({"all": true}));
    assert_eq!(plain, scene(&w).bodies[0].revision, "back to how it was");
}

fn hash32(x: u32, y: u32) -> u32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn texel(t: &sf_viewport::TextureImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * t.width + x) * 4) as usize;
    [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
}

#[test]
fn the_patterns_have_the_texels_their_formulas_give() {
    let checker = pattern_tile("checker").unwrap();
    assert_eq!((checker.width, checker.height), (128, 128));
    assert_eq!(checker.rgba.len(), 128 * 128 * 4);
    assert_eq!(texel(&checker, 0, 0), [255, 255, 255, 255]);
    assert_eq!(texel(&checker, 63, 63), [255, 255, 255, 255]);
    assert_eq!(texel(&checker, 64, 0), [191, 191, 191, 255]);
    assert_eq!(texel(&checker, 0, 64), [191, 191, 191, 255]);
    assert_eq!(texel(&checker, 127, 127), [255, 255, 255, 255]);

    let brushed = pattern_tile("brushed").unwrap();
    for y in [0u32, 1, 50, 127] {
        let v = 255 - (hash32(0, y) % 48) as u8;
        for x in [0u32, 17, 127] {
            assert_eq!(texel(&brushed, x, y), [v, v, v, 255], "{x},{y}");
        }
    }

    // ring phase r = 6y/128 + 0.1 sin(2 pi 2x/128): at x = 0 and y = 0, 32 and 64 the sine is 0
    // (v = 255 - 32); at y = 16 it is -1 (v = 255); at y = 48 it is +1 (v = 191)
    let wood = pattern_tile("wood_grain").unwrap();
    assert_eq!(texel(&wood, 0, 0)[0], 223);
    assert_eq!(texel(&wood, 0, 32)[0], 223);
    assert_eq!(texel(&wood, 0, 16)[0], 255);
    assert_eq!(texel(&wood, 0, 48)[0], 191);
    // at x = 32 the wobble is sin(pi) = 0 again, and at x = 16 it is +0.1
    assert_eq!(texel(&wood, 32, 16)[0], 255);
    // r = 0.75 + 0.1 = 0.85: sin(2 pi 0.85) = -0.80902, v = 255 - round(64 * 0.09549) = 249
    assert_eq!(texel(&wood, 16, 16)[0], 249);

    let noise = pattern_tile("noise").unwrap();
    for (x, y) in [(0u32, 0u32), (5, 9), (127, 127), (64, 3)] {
        let v = 255 - (hash32(x, y) % 64) as u8;
        assert_eq!(texel(&noise, x, y), [v, v, v, 255], "{x},{y}");
    }
    assert!(noise.rgba.chunks(4).all(|p| p[0] >= 192));
    assert_ne!(texel(&noise, 0, 0), texel(&noise, 1, 0));

    assert!(pattern_tile("none").is_none());
    assert!(pattern_tile("plaid").is_none());
    assert_eq!(checker.id, pattern_tile("checker").unwrap().id);
    assert_ne!(checker.id, noise.id);
}

#[test]
fn an_appearance_with_a_pattern_becomes_a_tinted_tile() {
    let w = world("pattern");
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "appearance": "Checker grid"}),
    );
    let s = scene(&w);
    let sf = s.bodies[0].surface.as_ref().unwrap();
    let t = sf.texture.as_ref().unwrap();
    assert_eq!(t.rgba, pattern_tile("checker").unwrap().rgba);
    assert_eq!(sf.colour, Some([235, 235, 235]));
    assert_eq!(sf.scale_mm, 20.0);
}

#[test]
fn png_colour_types_all_come_out_as_rgba() {
    fn encode(color: png::ColorType, depth: png::BitDepth, data: &[u8], w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(color);
        enc.set_depth(depth);
        let mut wr = enc.write_header().unwrap();
        wr.write_image_data(data).unwrap();
        wr.finish().unwrap();
        out
    }
    use png::{BitDepth::*, ColorType::*};
    let grey = encode(Grayscale, Eight, &[10, 200], 2, 1);
    assert_eq!(
        decode_png(&grey).unwrap(),
        (2, 1, vec![10, 10, 10, 255, 200, 200, 200, 255])
    );
    let ga = encode(GrayscaleAlpha, Eight, &[10, 20, 30, 40], 2, 1);
    assert_eq!(
        decode_png(&ga).unwrap(),
        (2, 1, vec![10, 10, 10, 20, 30, 30, 30, 40])
    );
    let rgb = encode(Rgb, Eight, &[1, 2, 3, 4, 5, 6], 2, 1);
    assert_eq!(
        decode_png(&rgb).unwrap(),
        (2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255])
    );
    // 16 bits per channel keep the high byte
    let wide = encode(Rgb, Sixteen, &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc], 1, 1);
    assert_eq!(
        decode_png(&wide).unwrap(),
        (1, 1, vec![0x12, 0x56, 0x9a, 255])
    );
    // a palette
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 1);
    enc.set_color(Indexed);
    enc.set_depth(Eight);
    enc.set_palette(vec![255, 0, 0, 0, 0, 255]);
    let mut wr = enc.write_header().unwrap();
    wr.write_image_data(&[1, 0]).unwrap();
    wr.finish().unwrap();
    assert_eq!(
        decode_png(&out).unwrap(),
        (2, 1, vec![0, 0, 255, 255, 255, 0, 0, 255])
    );
    assert!(decode_png(b"not a png").is_none());
}

#[test]
fn a_texture_that_cannot_be_decoded_is_drawn_without_it() {
    let w = world("badjpeg");
    // a header the importer accepts but no decoder can read
    let mut jpg = vec![
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x10, 0x00, 0x10, 0x01,
    ];
    jpg.extend_from_slice(&[0x01, 0x11, 0x00, 0xFF, 0xD9]);
    std::fs::write(w.dir.join("p.jpg"), &jpg).unwrap();
    call(
        &w,
        "part.import_texture",
        json!({"path": "p.jpg", "name": "photo"}),
    );
    call(
        &w,
        "part.set_surface",
        json!({"body": "*", "texture": "photo", "colour": [5, 5, 5]}),
    );
    let s = scene(&w);
    let sf = s.bodies[0].surface.as_ref().unwrap();
    assert!(sf.texture.is_none());
    assert_eq!(sf.colour, Some([5, 5, 5]));
}

#[test]
fn a_face_override_in_the_second_body_lands_on_that_bodys_own_face_number() {
    let w = world("two");
    // a second body, apart from the first: a box 10 x 10 x 5 at x = 100
    call(
        &w,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 5, "origin": [100, 0, 0], "operation": "new"}),
    );
    let s0 = scene(&w);
    assert_eq!(s0.bodies.len(), 2, "two bodies");
    // the top of the small box
    call(
        &w,
        "part.set_surface",
        json!({"face": {"near": [105.0, 5.0, 5.0]}, "colour": [0, 0, 255]}),
    );
    let s = scene(&w);
    let small = s
        .bodies
        .iter()
        .find(|b| b.faces.len() == 6 && b.bounds().unwrap().0[0] >= 99.0)
        .unwrap();
    let other = s
        .bodies
        .iter()
        .find(|b| b.bounds().unwrap().0[0] < 99.0)
        .unwrap();
    assert!(
        other.face_surfaces.is_empty(),
        "the first body has no override"
    );
    assert_eq!(
        small.face_surfaces.len(),
        1,
        "{:?}",
        small.face_surfaces.keys().collect::<Vec<_>>()
    );
    let (&index, surface) = small.face_surfaces.iter().next().unwrap();
    assert_eq!(surface.colour, Some([0, 0, 255]));
    let mesh = small.faces[index as usize]
        .as_ref()
        .expect("a face of its own");
    // the face is the top of the small box: its mesh lies at z = 5
    assert!(
        mesh.positions.chunks(3).all(|p| (p[2] - 5.0).abs() < 1e-3),
        "face {index} of the small body is not its top"
    );
}

//! How the bodies of a part look: what `part.surfaces` says is drawn, turned into the viewport's
//! `Surface`s, with the images decoded once and kept.
//!
//! A part with nothing assigned gives `None` for every body, so its pictures and its revision
//! hashes are what they were before surfaces existed.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use sf_core::session::Session;
use sf_viewport::{Body, Projection, Surface, TextureImage};

/// Larger images than this many pixels are not decoded.
const MAX_PIXELS: u64 = 36_000_000;
/// Side of a procedural tile, in texels.
pub const TILE: u32 = 128;
/// How many decoded images are kept.
const KEEP: usize = 64;

type Cache = Mutex<HashMap<(String, String, u64), Option<Arc<TextureImage>>>>;

fn cache() -> &'static Cache {
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stable_hash(parts: &[&str]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
        0xffu8.hash(&mut h);
    }
    h.finish()
}

/// Turn the bytes of a PNG into RGBA8 (grey, grey with alpha, RGB, palette and 16-bit are
/// converted). `None` when it is not a PNG, or too big.
pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let n = (w as usize) * (h as usize);
    let mut out = Vec::with_capacity(n * 4);
    match frame.color_type {
        png::ColorType::Rgba => out.extend_from_slice(data.get(..n * 4)?),
        png::ColorType::Rgb => {
            for p in data.get(..n * 3)?.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for g in data.get(..n)? {
                out.extend_from_slice(&[*g, *g, *g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in data.get(..n * 2)?.as_chunks::<2>().0 {
                out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some((w, h, out))
}

/// Turn the bytes of a JPEG into RGBA8 (opaque). `None` when it cannot be decoded.
pub fn decode_jpeg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes));
    dec.decode_headers().ok()?;
    let info = dec.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let px = dec.decode().ok()?;
    let n = (w as usize) * (h as usize);
    let mut out = Vec::with_capacity(n * 4);
    if px.len() == n * 3 {
        for p in px.as_chunks::<3>().0 {
            out.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
    } else if px.len() == n {
        for g in &px {
            out.extend_from_slice(&[*g, *g, *g, 255]);
        }
    } else {
        return None;
    }
    Some((w, h, out))
}

/// A texture kept in a part (`name`, `format`, `data_base64`), decoded. The id is a hash of the
/// name and the base64 text, so the same image under the same name keeps its id.
pub fn texture_from_model(name: &str, entry: &Value) -> Option<TextureImage> {
    let text = entry.get("data_base64")?.as_str()?;
    let bytes = STANDARD.decode(text).ok()?;
    let decoded = decode_png(&bytes).or_else(|| decode_jpeg(&bytes))?;
    Some(TextureImage {
        id: stable_hash(&["texture", name, text]),
        width: decoded.0,
        height: decoded.1,
        rgba: decoded.2,
    })
}

fn hash32(x: u32, y: u32) -> u32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// A procedural tile of 128 x 128 texels, grey so that the surface's colour multiplies it. Every
/// texel is (v, v, v, 255) with v as follows, x along the row and y down the column:
///
/// - `checker`: 2 x 2 blocks of 64 texels; v = 255 where (x / 64 + y / 64) is even, else 191
///   (the colour darkened by 25 %).
/// - `brushed`: lines along the row; v = 255 - hash32(0, y) % 48, the same along a whole row.
/// - `wood_grain`: rings; with r = 6 * y / 128 + 0.1 * sin(2 pi * 2x / 128), v = 255 - round(64 *
///   (0.5 + 0.5 * sin(2 pi r))). It repeats in both directions.
/// - `noise`: v = 255 - hash32(x, y) % 64.
///
/// where hash32(x, y) is h = x * 374761393 + y * 668265263 (wrapping, 32 bit); h = (h ^ h >> 13)
/// * 1274126177; h ^ h >> 16. `None` for any other name (and for `none`).
pub fn pattern_tile(pattern: &str) -> Option<TextureImage> {
    let value: fn(u32, u32) -> u8 = match pattern {
        "checker" => |x, y| if (x / 64 + y / 64) % 2 == 0 { 255 } else { 191 },
        "brushed" => |_, y| 255 - (hash32(0, y) % 48) as u8,
        "wood_grain" => |x, y| {
            let tau = std::f64::consts::TAU;
            let r = 6.0 * f64::from(y) / 128.0 + 0.1 * (tau * 2.0 * f64::from(x) / 128.0).sin();
            let dark = (64.0 * (0.5 + 0.5 * (tau * r).sin())).round();
            255 - dark as u8
        },
        "noise" => |x, y| 255 - (hash32(x, y) % 64) as u8,
        _ => return None,
    };
    let mut rgba = Vec::with_capacity((TILE * TILE * 4) as usize);
    for y in 0..TILE {
        for x in 0..TILE {
            let v = value(x, y);
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    Some(TextureImage {
        id: stable_hash(&["pattern", pattern]),
        width: TILE,
        height: TILE,
        rgba,
    })
}

/// The decoded image of a part's texture, from the cache when it was decoded before.
fn texture_cached(doc: &str, name: &str, entry: &Value) -> Option<Arc<TextureImage>> {
    let text = entry.get("data_base64")?.as_str()?;
    let id = stable_hash(&["texture", name, text]);
    let key = (doc.to_owned(), name.to_owned(), id);
    if let Ok(c) = cache().lock()
        && let Some(hit) = c.get(&key)
    {
        return hit.clone();
    }
    let img = texture_from_model(name, entry).map(Arc::new);
    if let Ok(mut c) = cache().lock() {
        if c.len() >= KEEP {
            c.clear();
        }
        c.insert(key, img.clone());
    }
    img
}

fn pattern_cached(pattern: &str) -> Option<Arc<TextureImage>> {
    let key = (String::new(), pattern.to_owned(), 0);
    if let Ok(c) = cache().lock()
        && let Some(hit) = c.get(&key)
    {
        return hit.clone();
    }
    let img = pattern_tile(pattern).map(Arc::new);
    if let Ok(mut c) = cache().lock() {
        c.insert(key, img.clone());
    }
    img
}

fn projection_of(name: &str) -> Projection {
    match name {
        "planar" => Projection::Planar,
        "cylindrical" => Projection::Cylindrical,
        _ => Projection::Box,
    }
}

/// An `effective` of `part.surfaces` that says something: it came from the part, a body or a
/// face, or it has an image or a pattern.
fn is_set(e: &Value) -> bool {
    e["source"].as_str() != Some("default")
        || !e["texture"].is_null()
        || e["pattern"].as_str().is_some_and(|p| p != "none")
}

fn surface_of(
    doc: &str,
    textures: Option<&serde_json::Map<String, Value>>,
    e: &Value,
    body_colour: [u8; 3],
) -> Surface {
    let colour = e["colour"].as_array().and_then(|c| {
        let v: Vec<u8> = c
            .iter()
            .filter_map(|x| x.as_u64())
            .map(|x| x as u8)
            .collect();
        <[u8; 3]>::try_from(v).ok()
    });
    let mut s = Surface {
        colour,
        projection: projection_of(e["projection"].as_str().unwrap_or("box")),
        scale_mm: e["scale_mm"].as_f64().unwrap_or(50.0),
        rotation_deg: e["rotation_deg"].as_f64().unwrap_or(0.0),
        offset_mm: [0, 1].map(|i| e["offset_mm"][i].as_f64().unwrap_or(0.0)),
        gloss: e["gloss"].as_f64().unwrap_or(0.0) as f32,
        metallic: e["metallic"].as_f64().unwrap_or(0.0) as f32,
        opacity: e["opacity"].as_f64().unwrap_or(1.0) as f32,
        ..Surface::default()
    };
    if let Some(name) = e["texture"].as_str() {
        s.texture = textures
            .and_then(|t| t.get(name))
            .and_then(|entry| texture_cached(doc, name, entry));
    } else if let Some(p) = e["pattern"].as_str().filter(|p| *p != "none") {
        s.texture = pattern_cached(p);
        if s.texture.is_some() {
            // the tile is grey: the colour tints it
            s.colour = Some(colour.unwrap_or(body_colour));
            if let Some(mm) = e["pattern_scale_mm"].as_f64().filter(|m| *m > 0.0) {
                s.scale_mm = mm;
            }
        }
    }
    s
}

/// Give the bodies of a part their surfaces. Runs on the session's thread. Nothing changes for
/// a part that has no appearance and no assignments.
pub fn apply(session: &mut Session, doc: &str, bodies: &mut [Body]) {
    let Some(reg) = session.registry() else {
        return;
    };
    let answer = reg
        .call(session, "part.surfaces", serde_json::json!({"doc": doc}))
        .0;
    let Some(r) = answer.get("result") else {
        return;
    };
    let textures = session.entry(Some(doc)).ok().and_then(|(_, e)| {
        e.doc
            .model
            .get("textures")
            .and_then(Value::as_object)
            .cloned()
    });
    let empty = Vec::new();
    let listed = r["bodies"].as_array().unwrap_or(&empty);
    let own = |name: &str| listed.iter().find(|b| b["name"].as_str() == Some(name));
    let mut base: BTreeMap<usize, &Value> = BTreeMap::new();
    for (i, b) in bodies.iter_mut().enumerate() {
        let e = own(&b.name).map_or(&r["part"]["effective"], |x| &x["effective"]);
        base.insert(i, e);
        if is_set(e) {
            b.surface = Some(surface_of(doc, textures.as_ref(), e, b.colour));
        }
    }
    for f in r["faces"].as_array().unwrap_or(&empty) {
        let (Some(index), true, Some(name)) = (
            f["index"].as_u64(),
            f["resolved"] == true,
            f["body"].as_str(),
        ) else {
            continue;
        };
        let Some(i) = bodies.iter().position(|b| b.name == name) else {
            continue;
        };
        // `part.surfaces` numbers the faces across the whole part, one body after the other; a
        // body's own faces are numbered from 0
        let before: u64 = bodies[..i].iter().map(|b| b.faces.len() as u64).sum();
        let Some(index) = index.checked_sub(before) else {
            continue;
        };
        let e = &f["effective"];
        if *e != *base[&i] {
            let colour = bodies[i].colour;
            bodies[i]
                .face_surfaces
                .insert(index as u32, surface_of(doc, textures.as_ref(), e, colour));
        }
    }
}

/// Mix a body's surfaces into a hash. A body without any adds nothing.
pub fn hash_into(b: &Body, h: &mut impl Hasher) {
    fn one(s: &Surface, h: &mut impl Hasher) {
        s.colour.hash(h);
        s.texture
            .as_ref()
            .map(|t| (t.id, t.width, t.height))
            .hash(h);
        (s.projection as u8).hash(h);
        s.scale_mm.to_bits().hash(h);
        s.rotation_deg.to_bits().hash(h);
        s.offset_mm.map(f64::to_bits).hash(h);
        s.gloss.to_bits().hash(h);
        s.metallic.to_bits().hash(h);
        s.opacity.to_bits().hash(h);
    }
    if let Some(s) = &b.surface {
        1u8.hash(h);
        one(s, h);
    }
    for (i, s) in &b.face_surfaces {
        2u8.hash(h);
        i.hash(h);
        one(s, h);
    }
}

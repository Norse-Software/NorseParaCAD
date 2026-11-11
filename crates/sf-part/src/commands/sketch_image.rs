//! Pictures under a sketch, to trace over. A picture (PNG or JPEG) is read when it is added and a
//! copy of the file is kept in the sketch itself (base64 in the sketch's `underlays`), so the part
//! needs nothing outside it. It is placed by its lower left corner and its size in millimetres,
//! has an opacity, can be hidden, and is never part of a profile. The window draws it behind the
//! grid; `sketch.underlay_data` hands it the bytes.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry};
use sf_core::session::Session;
use sf_sketch::Sketch;

use super::sketch::{Pt, edit, finite, invalid, positive};
use super::types::FeatureRef;

const MODULE: &str = "sketch";
/// The biggest picture file kept in a sketch.
const MAX_BYTES: usize = 12 * 1024 * 1024;

macro_rules! image_input {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct $name {
            /// The part's document id. The active document when left out.
            doc: Option<String>,
            /// The sketch feature, by id or name.
            sketch: FeatureRef,
            $($(#[$fm])* $f: $t,)*
        }
    };
}

image_input!(AddInput {
    /// The picture file (PNG or JPEG), relative to the project folder or absolute. A copy is kept in the sketch.
    path: String,
    /// The lower left corner of the picture in the sketch, in mm. The origin when left out.
    corner: Option<Pt>,
    /// The opposite corner of a box to fit the picture into: it keeps its shape, as large as fits the box,
    /// with its lower left corner at the box's lower left. Not together with `width`.
    corner2: Option<Pt>,
    /// How wide the picture is, in mm; its height follows the picture's shape unless `height` is given.
    /// 100 mm when neither this nor `corner2` is given.
    width: Option<f64>,
    height: Option<f64>,
    /// 0 (invisible) to 1 (solid). 0.5 when left out.
    opacity: Option<f64>,
    /// A name for the picture. The file's name when left out.
    name: Option<String>,
});
image_input!(SetInput {
    /// The picture, by the id the sketch gave it (see sketch.info `underlays`).
    underlay: u64,
    corner: Option<Pt>,
    width: Option<f64>,
    height: Option<f64>,
    opacity: Option<f64>,
    visible: Option<bool>,
    name: Option<String>,
});
image_input!(ScaleInput {
    underlay: u64,
    /// A place on the picture, as drawn in the sketch (mm). The picture is scaled about it.
    from: Pt,
    /// Another place on the picture.
    to: Pt,
    /// What the distance between the two places really is, in mm.
    distance: f64,
});
image_input!(RemoveInput { underlay: u64 });
image_input!(DataInput { underlay: u64 });

/// The kind of picture the bytes are, and its size in pixels.
fn probe(bytes: &[u8]) -> Result<(&'static str, u32, u32), String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .map_err(|e| format!("That PNG file cannot be read: {e}"))?;
        let info = reader.info();
        return Ok(("png", info.width, info.height));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return jpeg_size(bytes).map(|(w, h)| ("jpeg", w, h));
    }
    Err("Only PNG and JPEG pictures can be placed under a sketch.".into())
}

/// The size of a JPEG from its first frame header (the segments are walked, not the picture decoded).
fn jpeg_size(b: &[u8]) -> Result<(u32, u32), String> {
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xFF {
            return Err("That JPEG file is damaged.".into());
        }
        let marker = b[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        // a frame header (any kind except the table, arithmetic and reserved markers)
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let f = b
                .get(at + 4..at + 9)
                .ok_or("That JPEG file is cut short.")?;
            let (h, w) = (
                u32::from(u16::from_be_bytes([f[1], f[2]])),
                u32::from(u16::from_be_bytes([f[3], f[4]])),
            );
            return Ok((w, h));
        }
        at += 2 + len;
    }
    Err("That JPEG file has no picture size.".into())
}

fn list(s: &Sketch) -> Vec<Value> {
    s.extra
        .get("underlays")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn store(s: &mut Sketch, list: Vec<Value>) {
    if list.is_empty() {
        s.extra.remove("underlays");
    } else {
        s.extra.insert("underlays".into(), Value::Array(list));
    }
}

fn find(list: &mut [Value], id: u64) -> Result<&mut Map<String, Value>, CommandError> {
    list.iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|m| m.get("id").and_then(Value::as_u64) == Some(id))
        .ok_or_else(|| {
            invalid(format!("There is no picture {id} in this sketch."))
                .with_hint("List them with sketch.info (`underlays`).")
        })
}

/// What `sketch.info` says of the pictures: everything but the bytes.
pub(super) fn underlays_value(s: &Sketch) -> Value {
    Value::Array(
        list(s)
            .into_iter()
            .map(|mut v| {
                if let Some(m) = v.as_object_mut() {
                    m.remove("data_base64");
                }
                v
            })
            .collect(),
    )
}

fn number(m: &Map<String, Value>, key: &str) -> f64 {
    m.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn summary(m: &Map<String, Value>) -> Value {
    let mut v = m.clone();
    v.remove("data_base64");
    Value::Object(v)
}

fn unit_interval(what: &str, v: f64) -> Result<f64, CommandError> {
    if (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(invalid(format!("{what} is a number from 0 to 1.")))
    }
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "sketch.add_underlay", CommandKind::Write,
        "Put a picture (PNG or JPEG) under the sketch to trace over. The file is read and a copy is kept in the sketch, so the part does not depend on the file afterwards. Place it with `corner` (its lower left) and `width` (mm; the height follows the picture's shape), or fit it into the box between `corner` and `corner2`. It is drawn behind the grid, is never part of a profile, and can be set to a scale with sketch.scale_underlay. Returns its id, size and pixel size.",
        |s: &mut Session, i: AddInput| {
            let path = s.resolve_path(&i.path, false)?;
            let bytes = std::fs::read(&path).map_err(|e| {
                CommandError::new("read_failed", format!("Cannot read {}: {e}", path.display()))
            })?;
            if bytes.len() > MAX_BYTES {
                return Err(invalid(format!(
                    "That picture is {} MB; the most a sketch keeps is {} MB.",
                    bytes.len() / 1_048_576,
                    MAX_BYTES / 1_048_576
                )));
            }
            let (format, w, h) = probe(&bytes).map_err(invalid)?;
            if w == 0 || h == 0 {
                return Err(invalid("The picture has no size."));
            }
            let aspect = f64::from(w) / f64::from(h);
            let corner = i.corner.unwrap_or([0.0, 0.0]);
            finite("`corner`", corner)?;
            let opacity = unit_interval("`opacity`", i.opacity.unwrap_or(0.5))?;
            if i.corner2.is_some() && (i.width.is_some() || i.height.is_some()) {
                return Err(invalid("Give `corner2` or `width`, not both."));
            }
            let (corner, width, height) = if let Some(c2) = i.corner2 {
                finite("`corner2`", c2)?;
                let (bw, bh) = ((c2[0] - corner[0]).abs(), (c2[1] - corner[1]).abs());
                if bw < 1e-9 || bh < 1e-9 {
                    return Err(invalid("The two corners must be apart in both directions."));
                }
                let (pw, ph) = if bw / bh > aspect { (bh * aspect, bh) } else { (bw, bw / aspect) };
                ([corner[0].min(c2[0]), corner[1].min(c2[1])], pw, ph)
            } else {
                let width = i.width.unwrap_or(100.0);
                positive("`width`", width)?;
                let height = i.height.unwrap_or(width / aspect);
                positive("`height`", height)?;
                (corner, width, height)
            };
            let name = i.name.unwrap_or_else(|| {
                path.file_name().map_or_else(|| "Picture".to_owned(), |n| n.to_string_lossy().into_owned())
            });
            let data = STANDARD.encode(&bytes);
            // a short fingerprint of the bytes, so the window knows when it has the picture already
            let rev = bytes.iter().fold(bytes.len() as u64, |h, b| h.wrapping_mul(1_099_511_628_211).wrapping_add(u64::from(*b)));
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = list(sk);
                let id = all.iter().filter_map(|u| u["id"].as_u64()).max().unwrap_or(0) + 1;
                let entry = json!({
                    "id": id, "name": name, "format": format, "pixels": [w, h],
                    "corner": corner, "width": width, "height": height,
                    "opacity": opacity, "visible": true, "rev": rev, "data_base64": data,
                });
                let shown = summary(entry.as_object().expect("an object"));
                all.push(entry);
                store(sk, all);
                Ok(json!({"underlay": id, "picture": shown}))
            })
        });
    r.add(MODULE, "sketch.set_underlay", CommandKind::Write,
        "Change a picture under the sketch: where it is (`corner`, its lower left), how big (`width` and `height` in mm; giving only one keeps its shape), how solid (`opacity`, 0 to 1), whether it is shown, and its name.",
        |s: &mut Session, i: SetInput| {
            if let Some(c) = i.corner { finite("`corner`", c)?; }
            if let Some(w) = i.width { positive("`width`", w)?; }
            if let Some(h) = i.height { positive("`height`", h)?; }
            let opacity = i.opacity.map(|o| unit_interval("`opacity`", o)).transpose()?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = list(sk);
                let m = find(&mut all, i.underlay)?;
                let (w0, h0) = (number(m, "width"), number(m, "height"));
                match (i.width, i.height) {
                    (Some(w), Some(h)) => { m.insert("width".into(), json!(w)); m.insert("height".into(), json!(h)); }
                    (Some(w), None) => { m.insert("width".into(), json!(w)); m.insert("height".into(), json!(w * h0 / w0)); }
                    (None, Some(h)) => { m.insert("height".into(), json!(h)); m.insert("width".into(), json!(h * w0 / h0)); }
                    (None, None) => {}
                }
                if let Some(c) = i.corner { m.insert("corner".into(), json!(c)); }
                if let Some(o) = opacity { m.insert("opacity".into(), json!(o)); }
                if let Some(v) = i.visible { m.insert("visible".into(), json!(v)); }
                if let Some(n) = &i.name { m.insert("name".into(), json!(n)); }
                let shown = summary(m);
                store(sk, all);
                Ok(json!({"underlay": i.underlay, "picture": shown}))
            })
        });
    r.add(MODULE, "sketch.scale_underlay", CommandKind::Write,
        "Set a picture's scale from a known distance: two places on the picture, as drawn in the sketch, are really `distance` mm apart. The picture is scaled about the first place (which stays where it is) by distance / (the drawn distance between them).",
        |s: &mut Session, i: ScaleInput| {
            finite("`from`", i.from)?;
            finite("`to`", i.to)?;
            positive("`distance`", i.distance)?;
            let drawn = (i.to[0] - i.from[0]).hypot(i.to[1] - i.from[1]);
            if drawn < 1e-9 {
                return Err(invalid("The two places are the same point."));
            }
            let k = i.distance / drawn;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = list(sk);
                let m = find(&mut all, i.underlay)?;
                let c = m.get("corner").and_then(Value::as_array).map(|a| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)]).unwrap_or([0.0, 0.0]);
                m.insert("corner".into(), json!([i.from[0] + (c[0] - i.from[0]) * k, i.from[1] + (c[1] - i.from[1]) * k]));
                let (w, h) = (number(m, "width"), number(m, "height"));
                m.insert("width".into(), json!(w * k));
                m.insert("height".into(), json!(h * k));
                let shown = summary(m);
                store(sk, all);
                Ok(json!({"underlay": i.underlay, "factor": k, "picture": shown}))
            })
        });
    r.add(
        MODULE,
        "sketch.remove_underlay",
        CommandKind::Write,
        "Take a picture away from the sketch, with its copy of the file.",
        |s: &mut Session, i: RemoveInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = list(sk);
                find(&mut all, i.underlay)?;
                all.retain(|u| u["id"].as_u64() != Some(i.underlay));
                store(sk, all);
                Ok(json!({"removed": i.underlay}))
            })
        },
    );
    r.add(MODULE, "sketch.underlay_data", CommandKind::Read,
        "The kept copy of a picture under the sketch: its format (`png` or `jpeg`) and the file's bytes as base64 (`data_base64`).",
        |s: &mut Session, i: DataInput| {
            // read only: the sketch is looked at, not written back
            let doc = super::state::part_id(s, i.doc.as_deref())?;
            let (_, e) = s.entry(Some(&doc))?;
            let list_ = super::state::features(&e.doc.model);
            let at = super::state::find(list_, &i.sketch)?;
            let feature = &list_[at];
            if super::state::feature_type(feature) != "sketch" {
                return Err(invalid(format!("`{}` is not a sketch.", i.sketch)));
            }
            let sketch = Sketch::from_json(feature.get("sketch").unwrap_or(&Value::Null))
                .map_err(|e| invalid(e.to_string()))?;
            let mut all = list(&sketch);
            let m = find(&mut all, i.underlay)?;
            Ok(sf_core::command::Output::new(
                json!({"underlay": i.underlay, "format": m["format"], "data_base64": m["data_base64"], "rev": m["rev"]}),
            ))
        });
}

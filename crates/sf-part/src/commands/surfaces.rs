//! How the surfaces of a part look: the appearance library, textures kept inside the part, and
//! what is assigned to a body or to single faces. The assignments live in the model JSON, under
//! `surfaces` (`body`: name or `*` to a surface, `faces`: a list of `{ref, surface}`) and the
//! images under `textures`, so they travel in the file with nothing else needed. A face is kept
//! as a reference that finds it again after the part is rebuilt, the way a work plane's face is.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::appearances::{
    self as ap, Effective, GROUPS, PROJECTIONS, PartLook, Pattern, SURFACE_APPEARANCES, Surface,
};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_naming::ShapeRef;

use super::model::{FaceFilter, PartShape, Pick, capture_face};
use super::state::{part_id, rebuilt};

const MODULE: &str = "surface";

/// The biggest image a part will keep, in bytes of the file.
pub const MAX_TEXTURE_BYTES: u64 = 8 * 1024 * 1024;

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

// ------------------------------------------------------------------ the library

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// Only this group: Metal, Plastic, Wood, Rubber, Glass, Stone, Paint or Pattern.
    group: Option<String>,
}

fn appearance_json(a: &ap::SurfaceAppearance) -> Value {
    json!({
        "name": a.name, "group": a.group, "colour": a.colour, "gloss": a.gloss,
        "metallic": a.metallic, "opacity": a.opacity, "pattern": a.pattern.id(),
        "pattern_scale_mm": a.pattern_scale_mm,
    })
}

fn appearance_list(_: &mut Session, i: ListInput) -> CommandResult {
    if let Some(g) = &i.group
        && !GROUPS.contains(&g.as_str())
    {
        return Err(CommandError::new(
            "unknown_group",
            format!("`{g}` is not an appearance group."),
        )
        .with_hint(format!("The groups are: {}.", GROUPS.join(", "))));
    }
    let list: Vec<Value> = SURFACE_APPEARANCES
        .iter()
        .filter(|a| i.group.as_deref().is_none_or(|g| g == a.group))
        .map(appearance_json)
        .collect();
    Ok(Output::new(json!({
        "appearances": list,
        "groups": GROUPS,
        "patterns": Pattern::ALL.iter().map(|p| p.id()).collect::<Vec<_>>(),
        "projections": PROJECTIONS,
    })))
}

// ------------------------------------------------------------------ textures

/// The size of a PNG or JPEG file from its header, and which it is. `None` if it is neither
/// or the header is damaged.
fn image_info(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let reader = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
        let info = reader.info();
        return Some(("png", info.width, info.height));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut at = 2;
        while at + 4 <= bytes.len() {
            if bytes[at] != 0xFF {
                return None;
            }
            let marker = bytes[at + 1];
            if marker == 0xFF {
                at += 1;
                continue;
            }
            if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
                at += 2;
                continue;
            }
            let len = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
            // the frame headers carry the size
            if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
                let f = bytes.get(at + 5..at + 9)?;
                let h = u32::from(u16::from_be_bytes([f[0], f[1]]));
                let w = u32::from(u16::from_be_bytes([f[2], f[3]]));
                return (w > 0 && h > 0).then_some(("jpeg", w, h));
            }
            if len < 2 {
                return None;
            }
            at += 2 + len;
        }
    }
    None
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportTextureInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The image file, PNG or JPEG, at most 8 MB. Relative paths are from the project folder.
    path: String,
    /// The name the part will know it by (1 to 64 characters).
    name: String,
    /// Replace a texture that has this name.
    #[serde(default)]
    overwrite: bool,
}

fn textures_of(model: &Map<String, Value>) -> Option<&Map<String, Value>> {
    model.get("textures").and_then(Value::as_object)
}

fn has_texture(model: &Map<String, Value>, name: &str) -> bool {
    textures_of(model).is_some_and(|t| t.contains_key(name))
}

fn import_texture(s: &mut Session, i: ImportTextureInput) -> CommandResult {
    let name = i.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(invalid(
            "A texture name must be 1 to 64 characters, with no control characters.",
        ));
    }
    let doc = part_id(s, i.doc.as_deref())?;
    if !i.overwrite && has_texture(&s.entry(Some(&doc))?.1.doc.model, &name) {
        return Err(CommandError::new(
            "texture_exists",
            format!("The part already has a texture called `{name}`."),
        )
        .with_hint("Use another name, or set overwrite: true."));
    }
    let path = s.resolve_path(&i.path, false)?;
    let size = std::fs::metadata(&path)
        .map_err(|e| CommandError::new("file_error", format!("{}: {e}", path.display())))?
        .len();
    if size > MAX_TEXTURE_BYTES {
        return Err(CommandError::new(
            "texture_too_large",
            format!(
                "The image is {:.1} MB; a texture can be at most 8 MB.",
                size as f64 / 1_048_576.0
            ),
        )
        .with_hint("Scale the image down and import it again."));
    }
    let bytes = std::fs::read(&path)
        .map_err(|e| CommandError::new("file_error", format!("{}: {e}", path.display())))?;
    let Some((format, width, height)) = image_info(&bytes) else {
        return Err(CommandError::new(
            "unsupported_texture",
            format!("{} is not a PNG or JPEG image.", path.display()),
        )
        .with_hint("Only PNG and JPEG files can be used as textures."));
    };
    let model = &mut s.document_mut(Some(&doc))?.model;
    let textures = model
        .entry("textures")
        .or_insert_with(|| Value::Object(Map::new()));
    if !textures.is_object() {
        *textures = Value::Object(Map::new());
    }
    textures[&name] = json!({
        "format": format, "width": width, "height": height,
        "data_base64": STANDARD.encode(&bytes),
    });
    Ok(Output::new(json!({
        "doc": doc, "name": name, "format": format, "width": width, "height": height,
        "bytes": bytes.len(),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

/// The names of the textures that surfaces point at.
fn used_textures(model: &Map<String, Value>) -> Vec<String> {
    let mut used = Vec::new();
    let surfaces = model.get("surfaces");
    let bodies = surfaces
        .and_then(|s| s.get("body"))
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|m| m.values());
    let faces = surfaces
        .and_then(|s| s.get("faces"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("surface"));
    for s in bodies.chain(faces) {
        if let Some(t) = s.get("texture").and_then(Value::as_str) {
            used.push(t.to_owned());
        }
    }
    used
}

fn texture_list(s: &mut Session, i: DocInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let model = &s.entry(Some(&doc))?.1.doc.model;
    let used = used_textures(model);
    let list: Vec<Value> = textures_of(model)
        .into_iter()
        .flatten()
        .map(|(name, t)| {
            let b64 = t.get("data_base64").and_then(Value::as_str).unwrap_or("");
            json!({
                "name": name, "format": t["format"], "width": t["width"], "height": t["height"],
                "bytes": STANDARD.decode(b64).map_or(0, |d| d.len()),
                "used_by": used.iter().filter(|u| *u == name).count(),
            })
        })
        .collect();
    Ok(Output::new(json!({"doc": doc, "textures": list})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TextureGetInput {
    doc: Option<String>,
    /// A name from texture.list.
    name: String,
}

fn texture_get(s: &mut Session, i: TextureGetInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let model = &s.entry(Some(&doc))?.1.doc.model;
    let Some(t) = textures_of(model).and_then(|t| t.get(&i.name)) else {
        return Err(unknown_texture(&i.name));
    };
    let mut v = t.clone();
    v["name"] = json!(i.name);
    v["doc"] = json!(doc);
    Ok(Output::new(v))
}

fn unknown_texture(name: &str) -> CommandError {
    CommandError::new(
        "unknown_texture",
        format!("The part has no texture called `{name}`."),
    )
    .with_hint("List them with texture.list, or import one with part.import_texture.")
}

// ------------------------------------------------------------------ assigning

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetSurfaceInput {
    doc: Option<String>,
    /// A body, by name. `*` (or nothing, when no face is given) is every body that has no
    /// surface of its own.
    body: Option<String>,
    /// One face, picked as in the feature commands. Not together with `body`.
    face: Option<Pick<FaceFilter>>,
    /// A name from appearance.list.
    appearance: Option<String>,
    /// A colour as [r, g, b], each 0 to 255. Wins over the appearance's colour.
    colour: Option<[u8; 3]>,
    /// A name from texture.list.
    texture: Option<String>,
    /// How the texture is laid on: `planar`, `box` (the default) or `cylindrical`.
    projection: Option<String>,
    /// The size of one tile of the texture, in mm (default 50).
    scale_mm: Option<f64>,
    rotation_deg: Option<f64>,
    offset_mm: Option<[f64; 2]>,
    /// 0 to 1. Wins over the appearance's.
    opacity: Option<f64>,
    /// 0 to 1. Wins over the appearance's.
    gloss: Option<f64>,
    /// A material from material.list (library or your own): its colour, gloss and pattern are
    /// painted on this body or face, an appearance override that changes no mass. The fields
    /// above win over it.
    material: Option<String>,
    /// A procedural pattern: none, brushed, wood_grain, checker or noise. Wins over the material's.
    pattern: Option<String>,
    /// One repeat of the pattern in mm.
    pattern_scale_mm: Option<f64>,
}

/// The `surfaces` object of a model, made if it is not there.
fn surfaces_mut(model: &mut Map<String, Value>) -> &mut Map<String, Value> {
    let v = model
        .entry("surfaces")
        .or_insert_with(|| Value::Object(Map::new()));
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    let m = v.as_object_mut().expect("made an object above");
    for (key, empty) in [("body", json!({})), ("faces", json!([]))] {
        let ok = m
            .get(key)
            .is_some_and(|x| x.is_object() == empty.is_object());
        if !ok {
            m.insert(key.into(), empty);
        }
    }
    m
}

/// Where a stored face reference points now: its number in the part's list of faces, and whether
/// it was found with confidence.
fn locate(part: Option<&PartShape>, reference: &Value) -> (Option<usize>, bool) {
    let Some(part) = part else {
        return (None, false);
    };
    let mut r = ShapeRef::from_json(reference);
    let Ok(Some(face)) = r.resolve(&part.shape) else {
        return (None, false);
    };
    if !r.resolved {
        return (None, false);
    }
    (position(&part.face_pool, &face), true)
}

fn position(pool: &[Shape], face: &Shape) -> Option<usize> {
    pool.iter().position(|c| c.same_as(face))
}

fn body_names(r: &crate::Rebuilt) -> Vec<String> {
    r.bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| b.name.clone())
        .collect()
}

/// What a command says about where: one body (or `*`), or one face. `None` for the face
/// and the body both means the whole part.
enum Target {
    Body(String),
    Face { reference: Value, index: usize },
}

fn target(
    s: &mut Session,
    doc: &str,
    body: Option<String>,
    face: Option<&Pick<FaceFilter>>,
) -> Result<Target, CommandError> {
    match (body, face) {
        (Some(_), Some(_)) => Err(invalid("Give a body or a face, not both.")),
        (body, None) => {
            let name = body.unwrap_or_else(|| "*".to_owned());
            if name != "*" {
                let (_, built) = rebuilt(s, Some(doc))?;
                let names = body_names(&built);
                if built.meshes.iter().any(|m| m.name == name) {
                    return Err(CommandError::new(
                        "not_a_solid",
                        format!("`{name}` is a reference mesh, and a mesh has one colour here: it cannot be given a surface."),
                    )
                    .with_hint("The bodies of the part can."));
                }
                if !names.contains(&name) {
                    return Err(CommandError::new(
                        "unknown_body",
                        format!("The part has no body called `{name}`."),
                    )
                    .with_hint(if names.is_empty() {
                        "The part has no bodies yet.".to_owned()
                    } else {
                        format!("The bodies are: {}.", names.join(", "))
                    }));
                }
            }
            Ok(Target::Body(name))
        }
        (None, Some(pick)) => {
            let (_, built) = rebuilt(s, Some(doc))?;
            let (reference, face) = capture_face(&built, pick)?;
            let part = PartShape::new(&built)?;
            let index = part
                .as_ref()
                .and_then(|p| position(&p.face_pool, &face))
                .ok_or_else(|| invalid("That face could not be found in the part."))?;
            Ok(Target::Face { reference, index })
        }
    }
}

/// The numbers of the entries of `faces` that point at face `index` now.
fn entries_at(part: Option<&PartShape>, faces: &[Value], index: usize) -> Vec<usize> {
    faces
        .iter()
        .enumerate()
        .filter(|(_, f)| locate(part, &f["ref"]).0 == Some(index))
        .map(|(n, _)| n)
        .collect()
}

fn set_surface(s: &mut Session, i: SetSurfaceInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let from_material = match &i.material {
        Some(name) => Some(super::materials::look_of(name).ok_or_else(|| {
            CommandError::new("unknown_material", format!("`{name}` is not a material."))
                .with_hint("See material.list.")
        })?),
        None => None,
    };
    let surface = Surface {
        appearance: i.appearance,
        colour: i.colour.or(from_material.map(|l| l.colour)),
        gloss: i.gloss.or(from_material.map(|l| l.gloss)),
        pattern: i.pattern.or_else(|| {
            from_material
                .and_then(|l| l.pattern)
                .map(|p| p.0.id().to_owned())
        }),
        pattern_scale_mm: i
            .pattern_scale_mm
            .or_else(|| from_material.and_then(|l| l.pattern).map(|p| p.1)),
        texture: i.texture,
        projection: i
            .projection
            .unwrap_or_else(|| ap::DEFAULT_PROJECTION.to_owned()),
        scale_mm: i.scale_mm.unwrap_or(ap::DEFAULT_SCALE_MM),
        rotation_deg: i.rotation_deg.unwrap_or(0.0),
        offset_mm: i.offset_mm.unwrap_or([0.0, 0.0]),
        opacity: i.opacity,
    };
    if !surface.says_something() {
        return Err(invalid(
            "Nothing to set: give an appearance, colour, texture, opacity or gloss.",
        ));
    }
    {
        let model = &s.entry(Some(&doc))?.1.doc.model;
        if let Some(t) = &surface.texture
            && !has_texture(model, t)
        {
            return Err(unknown_texture(t));
        }
        if let Some(p) = surface.problem(|t| has_texture(model, t)) {
            return Err(invalid(p));
        }
    }
    let value = serde_json::to_value(&surface).expect("a surface is JSON");
    let place = target(s, &doc, i.body, i.face.as_ref())?;
    match place {
        Target::Body(name) => {
            let m = surfaces_mut(&mut s.document_mut(Some(&doc))?.model);
            m["body"][&name] = value;
            Ok(Output::new(
                json!({"doc": doc, "target": "body", "body": name, "surface": surface_json(&surface)}),
            ))
        }
        Target::Face { reference, index } => {
            let (_, built) = rebuilt(s, Some(&doc))?;
            let part = PartShape::new(&built)?;
            let faces: Vec<Value> = surfaces_mut(&mut s.document_mut(Some(&doc))?.model)["faces"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let old = entries_at(part.as_ref(), &faces, index);
            let mut kept: Vec<Value> = faces
                .into_iter()
                .enumerate()
                .filter(|(n, _)| !old.contains(n))
                .map(|(_, f)| f)
                .collect();
            kept.push(json!({"ref": reference, "surface": value}));
            let m = surfaces_mut(&mut s.document_mut(Some(&doc))?.model);
            m["faces"] = Value::Array(kept);
            Ok(Output::new(json!({
                "doc": doc, "target": "face", "face": index, "replaced": old.len(),
                "surface": surface_json(&surface),
            })))
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ClearSurfaceInput {
    doc: Option<String>,
    /// A body, by name, or `*` for the surface given to the whole part.
    body: Option<String>,
    /// One face, picked as in the feature commands.
    face: Option<Pick<FaceFilter>>,
    /// Take every assignment away, bodies and faces both.
    #[serde(default)]
    all: bool,
}

fn clear_surface(s: &mut Session, i: ClearSurfaceInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    if i.all {
        if i.body.is_some() || i.face.is_some() {
            return Err(invalid(
                "`all` cannot be given together with a body or a face.",
            ));
        }
        let model = &mut s.document_mut(Some(&doc))?.model;
        let n = surfaces_mut(model)["body"].as_object().map_or(0, Map::len)
            + surfaces_mut(model)["faces"].as_array().map_or(0, Vec::len);
        model.remove("surfaces");
        return Ok(Output::new(json!({"doc": doc, "cleared": n})));
    }
    let place = target(s, &doc, i.body, i.face.as_ref())?;
    match place {
        Target::Body(name) => {
            let m = surfaces_mut(&mut s.document_mut(Some(&doc))?.model);
            let had = m["body"]
                .as_object_mut()
                .is_some_and(|b| b.shift_remove(&name).is_some());
            Ok(Output::new(
                json!({"doc": doc, "target": "body", "body": name, "cleared": usize::from(had)}),
            ))
        }
        Target::Face { index, .. } => {
            let (_, built) = rebuilt(s, Some(&doc))?;
            let part = PartShape::new(&built)?;
            let m = surfaces_mut(&mut s.document_mut(Some(&doc))?.model);
            let faces: Vec<Value> = m["faces"].as_array().cloned().unwrap_or_default();
            let old = entries_at(part.as_ref(), &faces, index);
            let kept: Vec<Value> = faces
                .into_iter()
                .enumerate()
                .filter(|(n, _)| !old.contains(n))
                .map(|(_, f)| f)
                .collect();
            m["faces"] = Value::Array(kept);
            Ok(Output::new(
                json!({"doc": doc, "target": "face", "face": index, "cleared": old.len()}),
            ))
        }
    }
}

// ------------------------------------------------------------------ reading

fn surface_json(s: &Surface) -> Value {
    serde_json::to_value(s).expect("a surface is JSON")
}

fn effective_json(e: &Effective) -> Value {
    json!({
        "appearance": e.appearance, "colour": e.colour, "gloss": e.gloss, "metallic": e.metallic,
        "opacity": e.opacity, "pattern": e.pattern.id(), "pattern_scale_mm": e.pattern_scale_mm,
        "texture": e.texture, "projection": e.projection, "scale_mm": e.scale_mm,
        "rotation_deg": e.rotation_deg, "offset_mm": e.offset_mm, "source": e.source.id(),
    })
}

/// What the part itself says: the colour of its `appearance` (or its material's), with the
/// gloss and metal of the older library entry of that name.
fn part_look(model: &Map<String, Value>) -> PartLook {
    let text = model
        .get("appearance")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let material = model
        .get("material")
        .and_then(Value::as_str)
        .unwrap_or("Generic");
    let colour = sf_core::materials::colour_of(material, text);
    let name = if text.is_empty() && material != "Generic" {
        sf_core::materials::material(material).map(|m| m.appearance)
    } else {
        Some(text)
    };
    let lib = name.and_then(sf_core::materials::appearance);
    // a material of the person's own brings its whole look; a library material brings its
    // pattern (wood grain, brushing) when the part says no appearance of its own
    let own = (text.is_empty() || text == "Generic")
        .then(|| super::materials::look_of(material))
        .flatten();
    let own_user = own.filter(|_| {
        super::materials::user_materials()
            .iter()
            .any(|u| u.name == material)
    });
    PartLook {
        colour: own_user.map(|l| l.colour).or(colour),
        gloss: own_user.map(|l| l.gloss).or(lib.map(|a| 1.0 - a.roughness)),
        metallic: own_user
            .map(|l| l.metallic)
            .or(lib.map(|a| f64::from(u8::from(a.metallic)))),
        opacity: lib.map(|a| a.opacity),
        pattern: own.and_then(|l| l.pattern),
    }
}

/// Body names with a colour each (`None`: nothing says one).
pub type BodyColours = Vec<(String, Option<[u8; 3]>)>;

/// The colour each valid body of a part is shown in (its own surface, else the one for every
/// body, else the part's appearance or material), by name; `None` where nothing says one. What
/// a STEP file of the part carries as the colour of each body. Colours on single faces are not
/// in it.
pub fn body_colours(s: &mut Session, doc: Option<&str>) -> Result<BodyColours, CommandError> {
    let (id, built) = rebuilt(s, doc)?;
    let model = &s.entry(Some(&id))?.1.doc.model;
    let look = part_look(model);
    let body_map = model
        .get("surfaces")
        .and_then(|v| v.get("body"))
        .and_then(Value::as_object);
    Ok(body_names(&built)
        .into_iter()
        .map(|n| {
            let own = body_map
                .and_then(|m| m.get(n.as_str()).or_else(|| m.get("*")))
                .and_then(read_surface);
            let colour = ap::effective(&look, own.as_ref(), None).colour;
            (n, colour)
        })
        .collect())
}

fn read_surface(v: &Value) -> Option<Surface> {
    serde_json::from_value(v.clone()).ok()
}

fn part_surfaces(s: &mut Session, i: DocInput) -> CommandResult {
    let (doc, built) = rebuilt(s, i.doc.as_deref())?;
    let model = &s.entry(Some(&doc))?.1.doc.model;
    let part = PartShape::new(&built)?;
    let look = part_look(model);
    let stored = model.get("surfaces");
    let body_map = stored
        .and_then(|v| v.get("body"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let for_body = |name: &str| -> Option<Surface> {
        body_map
            .get(name)
            .or_else(|| body_map.get("*"))
            .and_then(read_surface)
    };
    let bodies: Vec<Value> = body_names(&built)
        .iter()
        .map(|n| {
            let own = for_body(n);
            json!({
                "name": n,
                "assigned": body_map.get(n.as_str()).or_else(|| body_map.get("*")).cloned(),
                "effective": effective_json(&ap::effective(&look, own.as_ref(), None)),
            })
        })
        .collect();
    let mut faces = Vec::new();
    for entry in stored
        .and_then(|v| v.get("faces"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(surface) = entry.get("surface").and_then(read_surface) else {
            continue;
        };
        let (index, resolved) = locate(part.as_ref(), &entry["ref"]);
        let body = index
            .and_then(|n| part.as_ref().and_then(|p| p.face_body(n)))
            .map(str::to_owned);
        let under = body.as_deref().and_then(for_body);
        faces.push(json!({
            "index": index, "resolved": resolved, "body": body,
            "surface": surface_json(&surface),
            "effective": effective_json(&ap::effective(&look, under.as_ref(), Some(&surface))),
        }));
    }
    let textures: Vec<Value> = textures_of(model)
        .into_iter()
        .flatten()
        .map(|(n, t)| json!({"name": n, "width": t["width"], "height": t["height"]}))
        .collect();
    Ok(Output::new(json!({
        "doc": doc,
        "part": {
            "appearance": model.get("appearance").cloned().unwrap_or(json!("")),
            "effective": effective_json(&ap::effective(&look, None, None)),
        },
        "bodies": bodies,
        "faces": faces,
        "face_count": part.as_ref().map_or(0, |p| p.face_pool.len()),
        "textures": textures,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "appearance.list", CommandKind::Read,
        "List the surface appearances (metals, plastics, woods, glass, paint ...) with colour, gloss, metallic, opacity and procedural pattern, optionally one group. Names from here go into part.set_surface (a body or a face); the looks of a whole part come from material.list and go into part.set_appearance.",
        appearance_list);
    r.add(MODULE, "part.import_texture", CommandKind::Write,
        "Keep an image file (PNG or JPEG, at most 8 MB) inside the part as a named texture. It is saved with the part. Use the name in part.set_surface.",
        import_texture);
    r.add(MODULE, "texture.list", CommandKind::Read,
        "List the textures kept in the part, with format, size in pixels, size in bytes and how many surfaces use each.",
        texture_list);
    r.add(
        MODULE,
        "texture.get",
        CommandKind::Read,
        "One texture of the part with its image as base64, for a viewer to draw.",
        texture_get,
    );
    r.add(MODULE, "part.set_surface", CommandKind::Write,
        "Give a body (by name, or * for all) or one face an appearance from appearance.list, a colour, opacity, gloss, or a texture from texture.list with a projection (planar, box, cylindrical), tile size in mm, rotation and offset. A face wins over its body, a body over the part's own appearance. Setting again replaces what was there.",
        set_surface);
    r.add(
        MODULE,
        "part.clear_surface",
        CommandKind::Write,
        "Take a surface assignment away from a body, a face, or (all: true) everything.",
        clear_surface,
    );
    r.add(MODULE, "part.surfaces", CommandKind::Read,
        "What is assigned to the part's bodies and faces. Every face is resolved against the rebuilt part to its face number, with the surface as given and the effective one (face over body over part) that is to be drawn.",
        part_surfaces);
}

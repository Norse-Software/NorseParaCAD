//! Realistic pictures and animation frames of a part or an assembly, traced on the processor by
//! `sf_render::trace`: soft shadows, reflections, see-through surfaces, a sky and a ground.
//!
//! The bodies look as the window draws them: each its colour from the window's palette (or the
//! part's own look), with the surfaces `part.surfaces` gives (colour, image or pattern, how it
//! is laid, gloss, metal, opacity). An assembly's components come from the assembly module,
//! which hands its function over with [`set_assembly_bodies`] (this crate cannot depend on it),
//! and are drawn in the palette's colours, as the window does.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::sync::{Arc, OnceLock};

use super::render_light::{Lighting, LightingSpec};
use base64::Engine as _;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_kernel::mesh::{self, FaceMesh};
use sf_render::{
    Background, Camera, Ground, Mapping, Material, Projection, StandardView, Texture, TraceOptions,
    TraceScene, TraceStats, encode_png_rgba, fit_camera, render_trace, standard_direction,
};

const MODULE: &str = "view";

/// The window's colours for bodies, in order (the same as the application's palette).
const PALETTE: [[u8; 3]; 6] = [
    [214, 164, 40],
    [60, 140, 200],
    [90, 170, 90],
    [190, 80, 120],
    [150, 150, 60],
    [120, 90, 190],
];
/// The floor's colour in the daylight look.
pub const GROUND_COLOUR: [u8; 3] = [226, 226, 230];
/// Larger images than this many pixels are not decoded.
const MAX_TEXTURE_PIXELS: u64 = 36_000_000;
const FOV: f64 = 35.0;
const MARGIN: f64 = 1.15;

/// What gives the components of an assembly, standing where it puts them, each with its name.
pub type AssemblyBodies =
    fn(&mut Session, Option<&str>) -> Result<Vec<(String, Shape)>, CommandError>;

static ASSEMBLY_BODIES: OnceLock<AssemblyBodies> = OnceLock::new();

/// Let the realistic pictures draw assemblies: the assembly module calls this when it registers
/// its commands. The first function given is kept.
pub fn set_assembly_bodies(f: AssemblyBodies) {
    let _ = ASSEMBLY_BODIES.set(f);
}

/// What gives the colour each component of an assembly is drawn in (the look its part says it
/// has), by the names [`AssemblyBodies`] gives. `None`: the part has said nothing about it.
pub type AssemblyColours = fn(&mut Session, Option<&str>) -> Result<ComponentColours, CommandError>;

/// A colour (or none) for each component of an assembly, by its name.
pub type ComponentColours = Vec<(String, Option<[u8; 3]>)>;

static ASSEMBLY_COLOURS: OnceLock<AssemblyColours> = OnceLock::new();

/// Let the realistic pictures draw each component of an assembly in its part's own colour: the
/// assembly module calls this when it registers its commands. The first function given is kept.
pub fn set_assembly_colours(f: AssemblyColours) {
    let _ = ASSEMBLY_COLOURS.set(f);
}

/// The sculpt skins of one component of an assembly, standing where the component sits: they are
/// drawn in place of the component's body (with the bodies of the part that no skin covers).
pub struct ComponentSkins {
    /// The component's name, as [`AssemblyBodies`] gives it.
    pub component: String,
    pub meshes: Vec<FaceMesh>,
    /// The bodies of the part that no skin covers, placed.
    pub rest: Option<Shape>,
}

/// What gives the sculpt skins of the components of an assembly that have any.
pub type AssemblySkins =
    fn(&mut Session, Option<&str>) -> Result<Vec<ComponentSkins>, CommandError>;

static ASSEMBLY_SKINS: OnceLock<AssemblySkins> = OnceLock::new();

/// Let the realistic pictures draw the sculpts of the parts an assembly places: the assembly
/// module calls this when it registers its commands. The first function given is kept.
pub fn set_assembly_skins(f: AssemblySkins) {
    let _ = ASSEMBLY_SKINS.set(f);
}

/// One sculpt of a part, as a mesh to trace.
pub struct PartSkinMesh {
    pub name: String,
    /// The body it takes the place of; none for a skin on a box, cylinder or sphere (drawn in
    /// addition to the bodies).
    pub body: Option<String>,
    /// The other bodies the skin covers (bodies that touch share one skin over their union):
    /// they are not drawn.
    pub covers: Vec<String>,
    pub mesh: FaceMesh,
}

/// What gives the sculpts of a part that is open in the session.
pub type PartSkinsFn = fn(&mut Session, Option<&str>) -> Result<Vec<PartSkinMesh>, CommandError>;

static PART_SKINS: OnceLock<PartSkinsFn> = OnceLock::new();

/// Let the realistic pictures of a part draw its sculpts. The first function given is kept.
pub fn set_part_skins(f: PartSkinsFn) {
    let _ = PART_SKINS.set(f);
}

/// The camera the window shows, when a front end tells the session (`view: "current"`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WindowCamera(pub Option<Camera>);

// ------------------------------------------------------------------ inputs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NamedView {
    Iso,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    /// The camera the window shows now (when the front end has told the session).
    Current,
    /// The camera of the document's Look (look.set).
    Look,
}

/// A camera given in full.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraSpec {
    /// Where the eye is, in millimetres.
    pub eye: [f64; 3],
    /// The point looked at.
    pub target: [f64; 3],
    /// Which way is up on the picture. Z when left out.
    pub up: Option<[f64; 3]>,
    /// Vertical field of view in degrees, for a perspective view. 35 when left out.
    pub fov_deg: Option<f64>,
    /// Give this (how much of the world the picture shows top to bottom, in mm) for a parallel
    /// view instead of a perspective one.
    pub ortho_height: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ViewSpec {
    /// iso, front, back, left, right, top, bottom or current.
    Named(NamedView),
    /// A camera given in full.
    Camera(CameraSpec),
}

impl Default for ViewSpec {
    fn default() -> Self {
        ViewSpec::Named(NamedView::Iso)
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum BackgroundSpec {
    /// `sky`, `white`, `transparent` or a colour like `#ffeedd`.
    Name(String),
    /// A colour as three numbers from 0 to 255.
    Rgb([u8; 3]),
}

impl Default for BackgroundSpec {
    fn default() -> Self {
        BackgroundSpec::Name("sky".to_owned())
    }
}

fn yes() -> bool {
    true
}
fn d_width() -> u32 {
    800
}
fn d_height() -> u32 {
    600
}
fn d_samples() -> u32 {
    4
}
fn d_seed() -> u64 {
    1
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RealInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
    /// Width in pixels, 1 to 4096.
    #[serde(default = "d_width")]
    width: u32,
    /// Height in pixels, 1 to 4096.
    #[serde(default = "d_height")]
    height: u32,
    /// Rays per pixel (smoother edges, softer shadows), 1 to 1024.
    #[serde(default = "d_samples")]
    samples: u32,
    /// A standard view, `current` (the window's camera), `look` (the camera of the document's
    /// Look) or a camera given in full. The Look's camera, else iso, when left out.
    view: Option<ViewSpec>,
    /// Perspective for the standard views; false gives a parallel view.
    #[serde(default = "yes")]
    perspective: bool,
    /// `sky`, `white`, `transparent`, `#rrggbb` or [r, g, b]. The Look's, else sky, when left
    /// out.
    background: Option<BackgroundSpec>,
    /// A floor under the model that catches its shadow. The Look's, else true, when left out.
    ground: Option<bool>,
    #[serde(default = "yes")]
    shadows: bool,
    /// Mirror reflections of glossy metal.
    #[serde(default = "yes")]
    reflections: bool,
    /// Darken corners and creases a little.
    #[serde(default = "yes")]
    ambient_occlusion: bool,
    /// Where the random sampling starts: the same seed gives the same picture.
    #[serde(default = "d_seed")]
    seed: u64,
    /// Save the PNG here, inside the project folder (`.png` is added if missing), instead of
    /// returning it.
    path: Option<String>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
    /// Draw an assembly pulled apart as one of its exploded views has it at `t`. The picture is
    /// framed on the assembled and the fully exploded model together, so pictures with different
    /// `t` share the same frame.
    explode: Option<ExplodeSpec>,
    /// How the picture is lit: a preset and changes to its sun, sky, exposure and lamps. The
    /// Look's, else the daylight look, when left out.
    lighting: Option<LightingSpec>,
    /// Take what is not given from the document's Look (look.set). True when left out.
    #[serde(default = "yes")]
    look: bool,
}

/// An exploded view to draw an assembly in.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExplodeSpec {
    /// The id or name of the exploded view (`explode.list` shows them).
    pub view: String,
    /// How far through the view, from 0 (assembled) to 1 (fully exploded). 1 when left out.
    pub t: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum AnimationKind {
    /// The camera goes once round the model about the vertical axis.
    Turntable,
    /// An exploded view plays from assembled (t = 0) to fully exploded (t = 1).
    Explode,
}

fn d_frames() -> u32 {
    36
}
fn d_anim_width() -> u32 {
    640
}
fn d_anim_height() -> u32 {
    480
}
fn one() -> u32 {
    1
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AnimationInput {
    doc: Option<String>,
    kind: AnimationKind,
    /// How many frames, 1 to 720.
    #[serde(default = "d_frames")]
    frames: u32,
    #[serde(default = "d_anim_width")]
    width: u32,
    #[serde(default = "d_anim_height")]
    height: u32,
    /// Rays per pixel; 1 (a quick preview) when left out.
    #[serde(default = "one")]
    samples: u32,
    /// Where the camera starts (turntable) or stays (explode). The Look's camera, else iso,
    /// when left out.
    view: Option<ViewSpec>,
    #[serde(default = "yes")]
    perspective: bool,
    /// The Look's, else sky, when left out.
    background: Option<BackgroundSpec>,
    /// The Look's, else true, when left out.
    ground: Option<bool>,
    #[serde(default = "yes")]
    shadows: bool,
    /// Off by default, for speed.
    #[serde(default)]
    reflections: bool,
    /// Off by default, for speed.
    #[serde(default)]
    ambient_occlusion: bool,
    #[serde(default = "d_seed")]
    seed: u64,
    /// The exploded view to play, by id or name (`kind: explode`).
    explosion: Option<Value>,
    /// The folder for the frames, inside the project folder: frame_0001.png, frame_0002.png ...
    directory: String,
    /// Replace frames that are there already.
    #[serde(default)]
    overwrite: bool,
    /// How the frames are lit (as for view.render_realistic). The Look's, else daylight, when
    /// left out.
    lighting: Option<LightingSpec>,
    /// Take what is not given from the document's Look (look.set). True when left out.
    #[serde(default = "yes")]
    look: bool,
}

// ------------------------------------------------------------------ what is drawn

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn kernel_error(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new("render_failed", e.to_string())
}

fn render_error(e: sf_render::RenderError) -> CommandError {
    invalid(e.to_string())
}

/// One body: its faces as the kernel lists them, its material and the faces that differ.
struct BodyMesh {
    name: String,
    faces: Vec<Option<FaceMesh>>,
    material: Material,
    face_materials: BTreeMap<usize, Material>,
}

/// A 3 x 4 matrix: a turn and then a shift.
type M34 = [[f64; 4]; 3];

fn decode_png(bytes: &[u8]) -> Option<Texture> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_TEXTURE_PIXELS {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let n = (w as usize) * (h as usize);
    let mut rgba = Vec::with_capacity(n * 4);
    match frame.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(data.get(..n * 4)?),
        png::ColorType::Rgb => {
            for p in data.get(..n * 3)?.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for g in data.get(..n)? {
                rgba.extend_from_slice(&[*g, *g, *g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in data.get(..n * 2)?.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some(Texture {
        width: w,
        height: h,
        rgba,
    })
}

fn hash32(x: u32, y: u32) -> u32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// The window's procedural tiles (128 x 128, grey so a colour tints them): the same texels the
/// application makes for `checker`, `brushed`, `wood_grain` and `noise`.
fn pattern_tile(pattern: &str) -> Option<Texture> {
    const TILE: u32 = 128;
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
    Some(Texture {
        width: TILE,
        height: TILE,
        rgba,
    })
}

/// Turns the `effective` of `part.surfaces` into a material, as the window does: a surface
/// colour replaces the body's, an image or pattern is tinted by it (an image without one is
/// shown as it is, a pattern takes the body's colour).
struct Looks {
    textures: Option<serde_json::Map<String, Value>>,
    decoded: HashMap<String, Option<Arc<Texture>>>,
    warnings: Vec<String>,
}

impl Looks {
    fn texture(&mut self, name: &str) -> Option<Arc<Texture>> {
        if let Some(t) = self.decoded.get(name) {
            return t.clone();
        }
        let entry = self.textures.as_ref().and_then(|t| t.get(name));
        let t = entry
            .and_then(|e| e.get("data_base64"))
            .and_then(Value::as_str)
            .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
            .and_then(|bytes| decode_png(&bytes))
            .map(Arc::new);
        if t.is_none() {
            self.warnings.push(format!(
                "The texture `{name}` is not a PNG this renderer can read, so its colour is used instead."
            ));
        }
        self.decoded.insert(name.to_owned(), t.clone());
        t
    }

    fn material(&mut self, e: &Value, body_colour: [u8; 3]) -> Material {
        let colour = e["colour"].as_array().and_then(|c| {
            let v: Vec<u8> = c
                .iter()
                .filter_map(Value::as_u64)
                .map(|x| x.min(255) as u8)
                .collect();
            <[u8; 3]>::try_from(v).ok()
        });
        let mut m = Material {
            colour: body_colour,
            texture: None,
            mapping: match e["projection"].as_str().unwrap_or("box") {
                "planar" => Mapping::Planar,
                "cylindrical" => Mapping::Cylindrical,
                _ => Mapping::Box,
            },
            scale_mm: e["scale_mm"].as_f64().unwrap_or(50.0),
            rotation_deg: e["rotation_deg"].as_f64().unwrap_or(0.0),
            offset_mm: [0, 1].map(|i| e["offset_mm"][i].as_f64().unwrap_or(0.0)),
            gloss: e["gloss"].as_f64().unwrap_or(0.0),
            metallic: e["metallic"].as_f64().unwrap_or(0.0),
            opacity: e["opacity"].as_f64().unwrap_or(1.0),
        };
        if let Some(name) = e["texture"].as_str() {
            m.texture = self.texture(name);
            m.colour = colour.unwrap_or(if m.texture.is_some() {
                [255; 3]
            } else {
                body_colour
            });
        } else if let Some(p) = e["pattern"].as_str().filter(|p| *p != "none") {
            m.texture = pattern_tile(p).map(Arc::new);
            m.colour = colour.unwrap_or(body_colour);
            if m.texture.is_some()
                && let Some(mm) = e["pattern_scale_mm"].as_f64().filter(|v| *v > 0.0)
            {
                m.scale_mm = mm;
            }
        } else {
            m.colour = colour.unwrap_or(body_colour);
        }
        m
    }
}

/// Whether an `effective` says anything: it came from the part, a body or a face, or it has an
/// image or a pattern.
fn is_set(e: &Value) -> bool {
    e["source"].as_str() != Some("default")
        || !e["texture"].is_null()
        || e["pattern"].as_str().is_some_and(|p| p != "none")
}

fn nothing_to_draw() -> CommandError {
    CommandError::new(
        "nothing_to_draw",
        "There is nothing to draw: the document has no bodies and no sculpts.",
    )
    .with_hint("Add a feature or a sculpt to the part, or place a component in the assembly.")
}

/// The bodies of a document with their looks, and the warnings met on the way.
fn bodies_of(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Vec<BodyMesh>, Vec<String>), CommandError> {
    let (id, kind) = {
        let (id, e) = session.entry(doc)?;
        (id.to_owned(), e.doc.kind)
    };
    let shapes = match kind {
        DocKind::Part => super::view::part_bodies(session, Some(&id))?,
        DocKind::Assembly => match ASSEMBLY_BODIES.get() {
            Some(f) => f(session, Some(&id))?,
            None => {
                return Err(CommandError::new(
                    "unsupported",
                    "Assemblies cannot be drawn here: the assembly commands are not loaded.",
                ));
            }
        },
        _ => {
            return Err(CommandError::new(
                "not_a_model",
                format!("`{id}` is not a part or an assembly, so it has no bodies to draw."),
            ));
        }
    };
    // (a part can hold a sculpt and no solid body: the sculpt is drawn, so it is looked for
    // before saying there is nothing)
    if shapes.is_empty() && kind != DocKind::Part {
        return Err(nothing_to_draw());
    }
    // a part that has been given a look is drawn in it; otherwise each body has a colour
    let given = if kind == DocKind::Part {
        let model = &session.entry(Some(&id))?.1.doc.model;
        let material = model["material"].as_str().unwrap_or("").to_owned();
        let appearance = model["appearance"].as_str().unwrap_or("").to_owned();
        sf_core::materials::colour_of(&material, &appearance)
    } else {
        None
    };
    // the components of an assembly are drawn in the colour their part says, else the palette
    let own: ComponentColours = match (kind, ASSEMBLY_COLOURS.get()) {
        (DocKind::Assembly, Some(f)) => f(session, Some(&id)).unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for (i, (name, shape)) in shapes.iter().enumerate() {
        let from_part = own.iter().find(|(n, _)| n == name).and_then(|(_, c)| *c);
        let colour = given.or(from_part).unwrap_or(PALETTE[i % PALETTE.len()]);
        out.push(BodyMesh {
            name: name.clone(),
            faces: mesh::mesh_data(shape, None).map_err(kernel_error)?.faces,
            material: Material::plain(colour),
            face_materials: BTreeMap::new(),
        });
    }
    let mut warnings = Vec::new();
    if kind == DocKind::Part {
        apply_surfaces(session, &id, &mut out, &mut warnings);
        // a sculpt takes the place of the body it hangs on (after the surfaces, whose face
        // numbers count the faces of the solid)
        if let Some(f) = PART_SKINS.get() {
            let mut replaced: Vec<String> = Vec::new();
            for s in f(session, Some(&id)).unwrap_or_default() {
                let target = s
                    .body
                    .as_ref()
                    .and_then(|n| out.iter().position(|b| &b.name == n));
                match target {
                    Some(i) if replaced.contains(&out[i].name) => out[i].faces.push(Some(s.mesh)),
                    Some(i) => {
                        replaced.push(out[i].name.clone());
                        out[i].faces = vec![Some(s.mesh)];
                        out[i].face_materials.clear();
                    }
                    None => out.push(BodyMesh {
                        name: format!("Sculpt {}", s.name),
                        faces: vec![Some(s.mesh)],
                        material: Material::plain(given.unwrap_or(PALETTE[out.len() % 6])),
                        face_materials: BTreeMap::new(),
                    }),
                }
                // the bodies under the same skin keep their place in the list, without faces
                for b in out.iter_mut() {
                    if s.covers.contains(&b.name) && !replaced.contains(&b.name) {
                        b.faces.clear();
                        b.face_materials.clear();
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err(nothing_to_draw());
    }
    // the components whose parts have sculpts are drawn as their skins
    if kind == DocKind::Assembly
        && let Some(f) = ASSEMBLY_SKINS.get()
    {
        for c in f(session, Some(&id))? {
            if let Some(b) = out.iter_mut().find(|b| b.name == c.component) {
                let mut faces: Vec<Option<FaceMesh>> = c.meshes.into_iter().map(Some).collect();
                if let Some(rest) = &c.rest {
                    faces.extend(mesh::mesh_data(rest, None).map_err(kernel_error)?.faces);
                }
                b.faces = faces;
            }
        }
    }
    Ok((id, out, warnings))
}

/// Give the bodies of a part the surfaces `part.surfaces` says they have.
fn apply_surfaces(
    session: &mut Session,
    doc: &str,
    bodies: &mut [BodyMesh],
    warnings: &mut Vec<String>,
) {
    let Some(reg) = session.registry() else {
        warnings.push(
            "The session has no command registry, so surfaces are not shown: plain colours are used."
                .to_owned(),
        );
        return;
    };
    let answer = reg.call(session, "part.surfaces", json!({"doc": doc})).0;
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
    let mut looks = Looks {
        textures,
        decoded: HashMap::new(),
        warnings: Vec::new(),
    };
    let empty = Vec::new();
    let listed = r["bodies"].as_array().unwrap_or(&empty);
    let mut base: Vec<Value> = Vec::new();
    for b in bodies.iter_mut() {
        let e = listed
            .iter()
            .find(|x| x["name"].as_str() == Some(b.name.as_str()))
            .map_or(&r["part"]["effective"], |x| &x["effective"]);
        base.push(e.clone());
        if is_set(e) {
            b.material = looks.material(e, b.material.colour);
        }
    }
    // a face's number in part.surfaces counts the faces of all bodies in turn
    let mut first = 0usize;
    let mut starts = Vec::new();
    for b in bodies.iter() {
        starts.push(first);
        first += b.faces.len();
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
        let local = (index as usize).saturating_sub(starts[i]);
        let e = &f["effective"];
        if *e != base[i] && local < bodies[i].faces.len() {
            let colour = bodies[i].material.colour;
            let m = looks.material(e, colour);
            bodies[i].face_materials.insert(local, m);
        }
    }
    warnings.extend(looks.warnings);
}

fn apply(m: &M34, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3])
}

fn turn(m: &M34, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2])
}

/// The scene of the bodies, each moved by its matrix when it has one.
fn scene_of(bodies: &[BodyMesh], moves: &HashMap<String, M34>) -> TraceScene {
    let mut s = TraceScene::default();
    for b in bodies {
        let own = s.add_material(b.material.clone());
        let m = moves.get(&b.name);
        for (k, face) in b.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            let mat = match b.face_materials.get(&k) {
                Some(fm) => s.add_material(fm.clone()),
                None => own,
            };
            match m {
                None => s.add_mesh(&face.positions, &face.normals, &face.indices, mat),
                Some(m) => {
                    let pos: Vec<f64> = face
                        .positions
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| apply(m, *p))
                        .collect();
                    let nor: Vec<f64> = face
                        .normals
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| turn(m, *p))
                        .collect();
                    s.add_mesh(&pos, &nor, &face.indices, mat);
                }
            }
        }
    }
    s
}

// ------------------------------------------------------------------ camera and settings

fn standard(v: NamedView) -> Option<StandardView> {
    Some(match v {
        NamedView::Iso => StandardView::Iso,
        NamedView::Front => StandardView::Front,
        NamedView::Back => StandardView::Back,
        NamedView::Left => StandardView::Left,
        NamedView::Right => StandardView::Right,
        NamedView::Top => StandardView::Top,
        NamedView::Bottom => StandardView::Bottom,
        NamedView::Current | NamedView::Look => return None,
    })
}

fn finite3(v: &[f64; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// The camera for a view of the box. A standard view frames all of it.
fn camera_of(
    session: &mut Session,
    view: &ViewSpec,
    perspective: bool,
    bounds: ([f64; 3], [f64; 3]),
    aspect: f64,
) -> Result<(Camera, String), CommandError> {
    let projection = if perspective {
        Projection::Perspective { fov_deg: FOV }
    } else {
        Projection::Orthographic
    };
    match view {
        ViewSpec::Named(n) => match standard(*n) {
            Some(sv) => {
                let (dir, up) = standard_direction(sv);
                let cam = fit_camera(bounds, dir, up, projection, aspect, MARGIN);
                Ok((cam, format!("{n:?}").to_lowercase()))
            }
            None => match session.ext::<WindowCamera>().0 {
                Some(c) => Ok((c, "current".to_owned())),
                None => Err(CommandError::new(
                    "no_window_camera",
                    "The window's camera is not known to the session.",
                )
                .with_hint(
                    "Give the camera in full: {\"eye\": [x, y, z], \"target\": [x, y, z]}, or a standard view.",
                )),
            },
        },
        ViewSpec::Camera(c) => {
            let up = c.up.unwrap_or([0.0, 0.0, 1.0]);
            if !finite3(&c.eye) || !finite3(&c.target) || !finite3(&up) {
                return Err(invalid("The camera's eye, target and up must be numbers."));
            }
            let projection = match c.ortho_height {
                Some(h) => {
                    if !(h.is_finite() && h > 0.0) {
                        return Err(invalid(format!(
                            "ortho_height must be above 0, not {h}."
                        )));
                    }
                    Projection::Orthographic
                }
                None => Projection::Perspective {
                    fov_deg: c.fov_deg.unwrap_or(FOV),
                },
            };
            Ok((
                Camera {
                    eye: c.eye,
                    target: c.target,
                    up,
                    projection,
                    ortho_height: c.ortho_height.unwrap_or(1.0),
                    near: 0.0,
                    far: 1.0,
                },
                "camera".to_owned(),
            ))
        }
    }
}

/// The background and the ground: the call's, else the Look's, else sky and a floor.
fn look_settings(
    look: &super::render_look::DocLook,
    background: &Option<BackgroundSpec>,
    ground: Option<bool>,
    from_look: &mut Vec<&'static str>,
) -> Result<(Background, bool), CommandError> {
    let b = match (background, &look.background) {
        (Some(b), _) => b.clone(),
        (None, Some(b)) => {
            from_look.push("background");
            b.clone()
        }
        (None, None) => BackgroundSpec::default(),
    };
    let g = match (ground, look.ground) {
        (Some(g), _) => g,
        (None, Some(g)) => {
            from_look.push("ground");
            g
        }
        (None, None) => true,
    };
    Ok((background_of(&b)?, g))
}

/// The view: the call's, else the Look's camera, else iso. `look` names the Look's camera.
/// True when the camera is the Look's.
fn look_view(
    look: &super::render_look::DocLook,
    view: Option<&ViewSpec>,
    from_look: &mut Vec<&'static str>,
) -> Result<(ViewSpec, bool), CommandError> {
    let wants_look = matches!(view, None | Some(ViewSpec::Named(NamedView::Look)));
    match (&look.camera, wants_look) {
        (Some(c), true) => {
            from_look.push("camera");
            Ok((ViewSpec::Camera(c.clone()), true))
        }
        (None, true) if view.is_some() => Err(super::render_look::no_camera()),
        (None, true) => Ok((ViewSpec::default(), false)),
        (_, false) => Ok((view.cloned().unwrap_or_default(), false)),
    }
}

fn background_of(b: &BackgroundSpec) -> Result<Background, CommandError> {
    match b {
        BackgroundSpec::Rgb(c) => Ok(Background::Colour(*c)),
        BackgroundSpec::Name(n) => {
            let t = n.trim().to_ascii_lowercase();
            match t.as_str() {
                "sky" => Ok(Background::Sky),
                "white" => Ok(Background::Colour([255, 255, 255])),
                "transparent" => Ok(Background::Transparent),
                _ => {
                    let hex = t.strip_prefix('#').unwrap_or("");
                    if hex.len() == 6
                        && let Ok(v) = u32::from_str_radix(hex, 16)
                    {
                        return Ok(Background::Colour([
                            (v >> 16) as u8,
                            (v >> 8) as u8,
                            v as u8,
                        ]));
                    }
                    Err(invalid(format!(
                        "The background `{n}` is not sky, white, transparent or a colour like #ffeedd."
                    )))
                }
            }
        }
    }
}

struct Settings {
    samples: u32,
    background: Background,
    ground: bool,
    shadows: bool,
    reflections: bool,
    ambient_occlusion: bool,
    seed: u64,
    width: u32,
    height: u32,
    lighting: Lighting,
}

/// The tracer's options for a camera and the box round the model, and what the lights are.
fn options(s: &Settings, cam: &Camera, bounds: ([f64; 3], [f64; 3])) -> (TraceOptions, Value) {
    let fine = s.samples > 1;
    let rig = s.lighting.rig(cam, bounds);
    let ground_z = bounds.0[2];
    let floor = rig.floor;
    let opts = TraceOptions {
        width: s.width,
        height: s.height,
        samples: s.samples,
        seed: s.seed,
        shadow_samples: if fine { 8 } else { 1 },
        ao_samples: if s.ambient_occlusion {
            if fine { 8 } else { 4 }
        } else {
            0
        },
        shadows: s.shadows,
        reflections: s.reflections,
        background: s.background,
        ground: s.ground.then_some(Ground {
            z: ground_z,
            colour: floor,
        }),
        lights: rig.lights,
        suns: rig.suns,
        environment: rig.environment,
        hdri: s.lighting.environment.clone(),
        point_lights: rig.points,
        exposure: rig.exposure,
        ..TraceOptions::new(s.width, s.height)
    };
    let mut report = rig.report;
    if let Some(h) = &s.lighting.environment {
        report["environment"] = super::render_env::report(h);
    }
    (opts, report)
}

fn camera_json(c: &Camera) -> Value {
    let mut v = json!({"eye": c.eye, "target": c.target, "up": c.up});
    match c.projection {
        Projection::Orthographic => {
            v["projection"] = json!("orthographic");
            v["ortho_height"] = json!(c.ortho_height);
        }
        Projection::Perspective { fov_deg } => {
            v["projection"] = json!("perspective");
            v["fov_deg"] = json!(fov_deg);
        }
    }
    v
}

fn stats_json(s: &TraceStats) -> Value {
    json!({
        "seconds": s.seconds, "rays": s.rays, "primary_rays": s.primary_rays,
        "rays_per_second": if s.seconds > 0.0 { (s.rays as f64 / s.seconds).round() } else { 0.0 },
        "triangles": s.triangles, "bvh_nodes": s.bvh_nodes, "threads": s.threads,
    })
}

fn check_size(width: u32, height: u32, samples: u32) -> Result<(), CommandError> {
    let max = sf_render::MAX_TRACE_SIDE;
    if width == 0 || height == 0 || width > max || height > max {
        return Err(invalid(format!(
            "width and height must be from 1 to {max} pixels, not {width} x {height}."
        )));
    }
    if !(1..=1024).contains(&samples) {
        return Err(invalid(format!(
            "samples must be from 1 to 1024, not {samples}."
        )));
    }
    Ok(())
}

fn write_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), CommandError> {
    std::fs::write(path, bytes).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", path.display()),
        )
    })
}

// ------------------------------------------------------------------ the still picture

fn render_real(session: &mut Session, i: RealInput) -> CommandResult {
    check_size(i.width, i.height, i.samples)?;
    let look = super::render_look::of(session, i.doc.as_deref(), i.look)?;
    let mut from_look = Vec::new();
    let (background, ground) = look_settings(&look, &i.background, i.ground, &mut from_look)?;
    let spec = look.lighting(i.lighting.as_ref(), &mut from_look);
    let mut lighting = Lighting::new(spec.as_ref())?;
    lighting.environment = super::render_env::load(session, spec.as_ref())?;
    let target = match &i.path {
        None => None,
        Some(p) => {
            let mut t = session.resolve_path(p, true)?;
            if t.extension().is_none_or(|e| !e.eq_ignore_ascii_case("png")) {
                let mut s = t.into_os_string();
                s.push(".png");
                t = s.into();
            }
            if t.exists() && !i.overwrite {
                return Err(CommandError::new(
                    "file_exists",
                    format!("{} already exists.", t.display()),
                )
                .with_hint("Choose another name, or set overwrite: true."));
            }
            Some(t)
        }
    };
    let (doc, bodies, warnings) = bodies_of(session, i.doc.as_deref())?;
    // an exploded view: the components stand where the view has them at `t`, and the picture is
    // framed on the assembled and the fully exploded model together
    let mut moves = HashMap::new();
    let mut framed = None;
    if let Some(e) = &i.explode {
        let t = e.t.unwrap_or(1.0);
        if !(0.0..=1.0).contains(&t) {
            return Err(invalid(format!("explode.t must be from 0 to 1, not {t}.")));
        }
        moves = exploded_moves(session, &doc, &json!(e.view), t)?;
        let full = exploded_moves(session, &doc, &json!(e.view), 1.0)?;
        for m in [&HashMap::new(), &full] {
            if let Some(b) = scene_of(&bodies, m).bounds() {
                framed = Some(framed.map_or(b, |a| union(a, b)));
            }
        }
    }
    let scene = scene_of(&bodies, &moves);
    let Some(mut bounds) = scene.bounds() else {
        return Err(CommandError::new(
            "nothing_to_draw",
            "There is nothing to draw: the bodies have no faces that could be meshed.",
        ));
    };
    if let Some(f) = framed {
        bounds = union(bounds, f);
    }
    let aspect = f64::from(i.width) / f64::from(i.height);
    let (view, by_look) = look_view(&look, i.view.as_ref(), &mut from_look)?;
    let (cam, mut view_name) = camera_of(session, &view, i.perspective, bounds, aspect)?;
    if by_look {
        view_name = "look".to_owned();
    }
    let settings = Settings {
        samples: i.samples,
        background,
        ground,
        shadows: i.shadows,
        reflections: i.reflections,
        ambient_occlusion: i.ambient_occlusion,
        seed: i.seed,
        width: i.width,
        height: i.height,
        lighting,
    };
    let (opts, lighting_used) = options(&settings, &cam, bounds);
    let (image, stats) = render_trace(&scene, &cam, &opts).map_err(render_error)?;
    let png = encode_png_rgba(&image).map_err(render_error)?;
    let mut v = json!({
        "doc": doc,
        "image": {"mime": "image/png", "width": image.width, "height": image.height},
        "view": view_name,
        "camera": camera_json(&cam),
        "bodies_drawn": bodies.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
        "bounds": {"min": bounds.0, "max": bounds.1},
        "lighting": lighting_used,
        "settings": {"samples": i.samples, "shadows": i.shadows, "reflections": i.reflections,
                     "ground": ground, "ambient_occlusion": i.ambient_occlusion, "seed": i.seed},
        "stats": stats_json(&stats),
        "look": look.report(&from_look),
    });
    if let Some(e) = &i.explode {
        v["explode"] = json!({"view": e.view, "t": e.t.unwrap_or(1.0)});
    }
    match target {
        Some(t) => {
            write_file(&t, &png)?;
            v["path"] = json!(t.display().to_string());
            v["bytes"] = json!(png.len());
        }
        None => {
            v["image"]["data_base64"] =
                json!(base64::engine::general_purpose::STANDARD.encode(&png));
        }
    }
    let mut out = Output::new(v);
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

// ------------------------------------------------------------------ animation

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// The matrix of a turn of `deg` degrees about `axis`, and then the shift to `at`.
fn turn_and_shift(axis: [f64; 3], deg: f64, at: [f64; 3]) -> M34 {
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let (x, y, z) = if n < 1e-12 {
        (0.0, 0.0, 1.0)
    } else {
        (axis[0] / n, axis[1] / n, axis[2] / n)
    };
    let (s, c) = deg.to_radians().sin_cos();
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k - z * s, x * z * k + y * s, at[0]],
        [y * x * k + z * s, c + y * y * k, y * z * k - x * s, at[1]],
        [z * x * k - y * s, z * y * k + x * s, c + z * z * k, at[2]],
    ]
}

/// The inverse of a turn and a shift.
fn inverse(m: &M34) -> M34 {
    let mut r = [[0.0; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = m[j][i];
        }
        r[i][3] = -(0..3).map(|j| m[j][i] * m[j][3]).sum::<f64>();
    }
    r
}

/// `a` after `b`: first `b`, then `a`.
fn after(a: &M34, b: &M34) -> M34 {
    let mut r = [[0.0; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
        r[i][3] = (0..3).map(|k| a[i][k] * b[k][3]).sum::<f64>() + a[i][3];
    }
    r
}

/// What `explode.positions` says, as the move each component makes from where it is assembled
/// to where it is now: the matrix now after the inverse of the assembled one.
fn deltas_of(result: &Value) -> HashMap<String, M34> {
    let mut out = HashMap::new();
    for c in result["components"].as_array().into_iter().flatten() {
        if c["moved"] != json!(true) {
            continue;
        }
        let Some(name) = c["name"].as_str() else {
            continue;
        };
        let m = &c["matrix"];
        let mut now = [[0.0; 4]; 3];
        for (i, row) in now.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = num(&m[i][j]);
            }
        }
        let a = &c["assembled"];
        let v3 = |v: &Value| [num(&v[0]), num(&v[1]), num(&v[2])];
        let was = turn_and_shift(
            v3(&a["rotation"]["axis"]),
            num(&a["rotation"]["angle_deg"]),
            v3(&a["position"]),
        );
        out.insert(name.to_owned(), after(&now, &inverse(&was)));
    }
    out
}

/// How an exploded view moves each component at `t`: what `explode.positions` says, as moves from
/// where the components are assembled.
fn exploded_moves(
    session: &mut Session,
    doc: &str,
    explosion: &Value,
    t: f64,
) -> Result<HashMap<String, M34>, CommandError> {
    let Some(reg) = session.registry() else {
        return Err(CommandError::new(
            "unsupported",
            "The session has no command registry, so the exploded view cannot be read.",
        ));
    };
    let answer = reg
        .call(
            session,
            "explode.positions",
            json!({"doc": doc, "explosion": explosion, "t": t}),
        )
        .0;
    if answer["ok"] != json!(true) {
        let e = &answer["error"];
        let mut err = CommandError::new(
            e["code"].as_str().unwrap_or("explode_failed"),
            e["message"].as_str().unwrap_or("explode.positions failed"),
        );
        if let Some(h) = e["hint"].as_str() {
            err = err.with_hint(h);
        }
        return Err(err);
    }
    Ok(deltas_of(&answer["result"]))
}

/// `p` turned by `deg` degrees about the vertical line through `about`.
fn yaw_point(p: [f64; 3], about: [f64; 3], deg: f64) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let (x, y) = (p[0] - about[0], p[1] - about[1]);
    [about[0] + c * x - s * y, about[1] + s * x + c * y, p[2]]
}

fn yaw_vector(v: [f64; 3], deg: f64) -> [f64; 3] {
    yaw_point(v, [0.0; 3], deg)
}

fn union(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> ([f64; 3], [f64; 3]) {
    (
        [0, 1, 2].map(|k| a.0[k].min(b.0[k])),
        [0, 1, 2].map(|k| a.1[k].max(b.1[k])),
    )
}

fn render_animation(session: &mut Session, i: AnimationInput) -> CommandResult {
    check_size(i.width, i.height, i.samples)?;
    if !(1..=720).contains(&i.frames) {
        return Err(invalid(format!(
            "frames must be from 1 to 720, not {}.",
            i.frames
        )));
    }
    let look = super::render_look::of(session, i.doc.as_deref(), i.look)?;
    let mut from_look = Vec::new();
    let (background, ground) = look_settings(&look, &i.background, i.ground, &mut from_look)?;
    let spec = look.lighting(i.lighting.as_ref(), &mut from_look);
    let mut lighting = Lighting::new(spec.as_ref())?;
    lighting.environment = super::render_env::load(session, spec.as_ref())?;
    let dir = session.resolve_path(&i.directory, true)?;
    let names: Vec<std::path::PathBuf> = (1..=i.frames)
        .map(|k| dir.join(format!("frame_{k:04}.png")))
        .collect();
    if !i.overwrite
        && let Some(there) = names.iter().find(|p| p.exists())
    {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", there.display()),
        )
        .with_hint("Choose another directory, or set overwrite: true."));
    }
    let (doc, bodies, warnings) = bodies_of(session, i.doc.as_deref())?;
    // where each frame puts the components, and the parameter of each
    let mut moves: Vec<HashMap<String, M34>> = Vec::new();
    let mut params: Vec<f64> = Vec::new();
    match i.kind {
        AnimationKind::Turntable => {
            for k in 0..i.frames {
                moves.push(HashMap::new());
                params.push(360.0 * f64::from(k) / f64::from(i.frames));
            }
        }
        AnimationKind::Explode => {
            let Some(explosion) = i.explosion.clone() else {
                return Err(invalid(
                    "An exploded animation needs `explosion`: the id or name of an exploded view.",
                )
                .with_hint("explode.list shows the exploded views of the assembly."));
            };
            for k in 0..i.frames {
                let t = if i.frames == 1 {
                    1.0
                } else {
                    f64::from(k) / f64::from(i.frames - 1)
                };
                moves.push(exploded_moves(session, &doc, &explosion, t)?);
                params.push(t);
            }
        }
    }
    let scenes: Vec<TraceScene> = match i.kind {
        AnimationKind::Turntable => vec![scene_of(&bodies, &HashMap::new())],
        AnimationKind::Explode => moves.iter().map(|m| scene_of(&bodies, m)).collect(),
    };
    let mut bounds: Option<([f64; 3], [f64; 3])> = None;
    for s in &scenes {
        if let Some(b) = s.bounds() {
            bounds = Some(bounds.map_or(b, |a| union(a, b)));
        }
    }
    let Some(bounds) = bounds else {
        return Err(CommandError::new(
            "nothing_to_draw",
            "There is nothing to draw: the bodies have no faces that could be meshed.",
        ));
    };
    let aspect = f64::from(i.width) / f64::from(i.height);
    // a turntable frames the ball round the model, so the picture does not zoom as it turns
    let framed = match i.kind {
        AnimationKind::Turntable => {
            let c = [0, 1, 2].map(|k| (bounds.0[k] + bounds.1[k]) / 2.0);
            let r = (0..3)
                .map(|k| (bounds.1[k] - bounds.0[k]).powi(2))
                .sum::<f64>()
                .sqrt()
                / 2.0;
            (c.map(|v| v - r), c.map(|v| v + r))
        }
        AnimationKind::Explode => bounds,
    };
    let (view, by_look) = look_view(&look, i.view.as_ref(), &mut from_look)?;
    let (start, mut view_name) = camera_of(session, &view, i.perspective, framed, aspect)?;
    if by_look {
        view_name = "look".to_owned();
    }
    let settings = Settings {
        samples: i.samples,
        background,
        ground,
        shadows: i.shadows,
        reflections: i.reflections,
        ambient_occlusion: i.ambient_occlusion,
        seed: i.seed,
        width: i.width,
        height: i.height,
        lighting,
    };
    std::fs::create_dir_all(&dir).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not make the folder {}: {e}", dir.display()),
        )
    })?;
    let (mut seconds, mut rays) = (0.0, 0u64);
    let mut lighting_used = Value::Null;
    let mut files = Vec::new();
    for (k, path) in names.iter().enumerate() {
        let (scene, cam) = match i.kind {
            AnimationKind::Turntable => {
                let deg = params[k];
                let cam = Camera {
                    eye: yaw_point(start.eye, start.target, deg),
                    up: yaw_vector(start.up, deg),
                    ..start
                };
                (&scenes[0], cam)
            }
            AnimationKind::Explode => (&scenes[k], start),
        };
        let (opts, used) = options(&settings, &cam, bounds);
        lighting_used = used;
        let (image, stats) = render_trace(scene, &cam, &opts).map_err(render_error)?;
        seconds += stats.seconds;
        rays += stats.rays;
        let png = encode_png_rgba(&image).map_err(render_error)?;
        write_file(path, &png)?;
        files.push(path.display().to_string());
    }
    let mut v = json!({
        "doc": doc,
        "kind": match i.kind { AnimationKind::Turntable => "turntable", AnimationKind::Explode => "explode" },
        "directory": dir.display().to_string(),
        "files": files,
        "frames": i.frames,
        "width": i.width,
        "height": i.height,
        "view": view_name,
        "camera": camera_json(&start),
        "seconds": seconds,
        "rays": rays,
        "lighting": lighting_used,
        "look": look.report(&from_look),
    });
    match i.kind {
        AnimationKind::Turntable => v["angles_deg"] = json!(params),
        AnimationKind::Explode => {
            v["t"] = json!(params);
            v["explosion"] = i.explosion.unwrap_or(Value::Null);
        }
    }
    let mut out = Output::new(v);
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "view.render_realistic", CommandKind::Session,
        "Trace a realistic picture of the part or assembly on the processor, for a report or a sales picture: the bodies' colours, images, gloss, metal and see-through surfaces, soft shadows, mirror reflections, a sky and a ground that catches the shadow. Choose the size, rays per pixel, a standard view or a camera, the background (sky, white, transparent or a colour) and what to leave out. Returns the PNG (or saves it at `path` inside the project folder) and how long it took. For an assembly, `explode` ({\"view\": \"View1\", \"t\": 0.5}) draws it pulled apart as that exploded view has it at t (0 assembled, 1 fully exploded), framed on the assembled and the exploded model together. `lighting` ({\"preset\": \"studio\"}: daylight, studio, overcast, night or custom; `sun` {azimuth_deg, elevation_deg, intensity, colour, softness}, `sky_intensity`, `exposure` in stops, and up to 4 `lights` of kind point or spot) lights the picture; the answer says the lighting used. `lighting.environment` ({\"path\": \"sky.hdr\", \"intensity\": 1, \"rotation_deg\": 0}) shows a Radiance .hdr picture as the sky and lights the model with it. Daylight, the default, is the look the picture has always had. What the call leaves out (lighting, environment, background, ground, the view) is taken from the document's Look (look.set) when it has one; `view: \"look\"` asks for its camera and `look: false` leaves the Look out.",
        render_real);
    r.add(MODULE, "view.render_animation", CommandKind::Session,
        "Trace the frames of an animation into a folder inside the project, as frame_0001.png, frame_0002.png ...: a turntable (the camera goes once round the model) or an exploded view of an assembly playing from assembled to fully exploded. Quick preview quality by default (one ray a pixel, no reflections). `lighting` is as for view.render_realistic, and so is the document's Look (look.set) for what is left out. Returns the list of files.",
        render_animation);
    r.mark_writes_files("view.render_realistic");
    r.mark_writes_files("view.render_animation");
}

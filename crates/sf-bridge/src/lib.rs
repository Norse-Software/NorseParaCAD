//! From the session to a window: what a front end draws, kept up to date as others change it.
//!
//! The session lives on a thread of its own and its shapes cannot leave it. A window needs
//! meshes, so the bridge asks the session thread to mesh the document the window shows, and
//! hands the window the result as bodies it can upload (`sf_viewport::Body`). It listens to what
//! happens in the session, whoever does it (the window itself or an agent over MCP), and when the
//! shown document has changed it makes a new scene and tells the window with a wake-up call, so a
//! window that sleeps until something happens (as egui does) wakes for it.
//!
//! The bridge has no window and no toolkit in it.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use sf_core::host::{Change, Event, SessionHost};
use sf_core::model::DocKind;
use sf_core::session::{HistoryItem, Session};
use sf_viewport::Body;

/// Colours for bodies, in order.
pub const PALETTE: [[u8; 3]; 6] = [
    [214, 164, 40],
    [60, 140, 200],
    [90, 170, 90],
    [190, 80, 120],
    [150, 150, 60],
    [120, 90, 190],
];

mod drawing;
pub use drawing::*;
pub mod component_skins;
pub mod meshes;
pub mod render_real;
pub mod sculpt;
pub mod surfaces;

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub expression: String,
    pub value: f64,
    /// The unit shown with it (`mm`, `deg`), or nothing.
    pub unit: String,
    /// Why it does not evaluate, or nothing.
    pub error: String,
    /// The values of a multi-value parameter (empty for a plain one) and the index in use.
    pub values: Vec<String>,
    pub selected: usize,
    /// Where a linked parameter is read from: (file, name in the file).
    pub link: Option<(String, String)>,
}

/// One feature of a part, as the tree lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRow {
    pub id: i64,
    /// `extrude`, `fillet`, `primitive` and so on.
    pub kind: String,
    pub name: String,
    pub suppressed: bool,
    /// Why it does not build, if it does not.
    pub error: Option<String>,
    /// A sketch that was drawn on a face of the part (not on a plane).
    pub on_face: bool,
    /// A sketch's plane: where its origin is and which way it faces.
    pub plane: Option<([f64; 3], [f64; 3])>,
    /// How many closed regions a sketch has (a sketch of an open path has none).
    pub closed_regions: Option<usize>,
    /// A later feature is built from this sketch (it is used).
    pub consumed: bool,
    /// A sketch as `sketch.info` describes it, for drawing it in the 3D view.
    pub outline: Option<serde_json::Value>,
    /// The template insertion this feature came with: the tree lists those features together.
    pub group: Option<String>,
    /// What the rebuild noted about it although it built: a reference that was guessed or
    /// partly lost (`sf_part::problems::notes_of`).
    pub notes: Vec<sf_part::problems::Note>,
}

/// A component of an assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub id: i64,
    pub name: String,
    /// The part file it is an instance of.
    pub file: String,
    pub grounded: bool,
    pub suppressed: bool,
    pub visible: bool,
    pub position: [f64; 3],
    /// Why it has no body, if it has none.
    pub error: Option<String>,
    /// The pattern that made it, when it is a pattern's copy.
    pub pattern: Option<String>,
    /// A mirror image of another component (it is the same file placed with a flip).
    pub mirrored: bool,
    /// The work planes, axes and points of its part, by name: what a constraint can hold.
    pub work: Vec<String>,
}

/// What a constraint holds on one side.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintSide {
    pub component: i64,
    pub name: String,
    /// `face` or `edge`, and what kind of frame it gives (a planar face, an axis …).
    pub piece: String,
    pub frame: String,
}

/// A constraint between two components.
#[derive(Debug, Clone, PartialEq)]
pub struct AssemblyConstraint {
    pub id: i64,
    pub name: String,
    /// `mate`, `flush`, `angle`, `tangent` or `insert`.
    pub kind: String,
    pub a: ConstraintSide,
    pub b: ConstraintSide,
    /// The distance or angle, as it is written (a number or an expression).
    pub offset: String,
    pub flip: bool,
    pub suppressed: bool,
    /// What it does, in a sentence.
    pub does: String,
    pub error: Option<String>,
    /// What it holds as `assembly.set_constraint` takes it (`a`, `b`, `offset`, `flip`, and `mid`,
    /// `least`, `most` when it has them): where a window that changes it starts.
    pub picks: serde_json::Value,
}

/// A pattern of an assembly: a component repeated in a grid or round an axis.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyPattern {
    pub id: i64,
    pub name: String,
    /// `rectangular` or `circular`.
    pub mode: String,
    /// The component repeated.
    pub source: String,
    /// How many instances there are, the source included.
    pub instances: i64,
    pub copies: Vec<String>,
    pub suppressed: bool,
    /// Circular: the count, and the angle they are spread over.
    pub count: Option<i64>,
    pub total_angle_deg: Option<f64>,
    /// Rectangular: counts and spacings along the two directions.
    pub count1: Option<i64>,
    pub spacing1: Option<f64>,
    pub count2: Option<i64>,
    pub spacing2: Option<f64>,
}

/// A joint of an assembly, as `assembly.info` briefly lists it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyJoint {
    pub id: i64,
    pub name: String,
    /// `fixed`, `revolute`, `slider`, `cylindrical`, `ball` or `planar`.
    pub kind: String,
    /// The component that stays and the one that moves.
    pub a: String,
    pub b: String,
    /// The turn in degrees (or the slide of a slider, millimetres) from where it was made.
    pub value: f64,
    pub slide: f64,
}

/// How the solver found the assembly.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyReport {
    pub ok: bool,
    pub message: String,
    /// Degrees of freedom left, when the solver says.
    pub dof: Option<i64>,
    pub placed: i64,
    pub missing: Vec<String>,
    pub errors: Vec<String>,
}

/// An assembly's components, constraints and state, as the tree lists them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyInfo {
    pub components: Vec<Component>,
    pub constraints: Vec<AssemblyConstraint>,
    pub report: AssemblyReport,
    pub patterns: Vec<AssemblyPattern>,
    pub joints: Vec<AssemblyJoint>,
    /// The bolted connections, each with whether it still fits.
    pub bolted: Vec<BoltedConnection>,
}

/// A bolted connection of an assembly, as `assembly.info` tells of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoltedConnection {
    pub id: i64,
    pub name: String,
    /// `ok`, `too_short`, `longer_than_needed`, `broken` ...
    pub state: String,
    /// The state in a sentence.
    pub says: String,
    /// The bolt there is ("ISO 4017 M6x35"), and the one it should be.
    pub title: String,
    pub should_be: String,
}

fn text_list(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Read `assembly.info`'s answer.
pub fn assembly_info_from(r: &serde_json::Value) -> Option<AssemblyInfo> {
    let r = r.get("result")?;
    let side = |s: &serde_json::Value| ConstraintSide {
        component: s["occurrence"].as_i64().unwrap_or(0),
        name: s["name"].as_str().unwrap_or("").to_owned(),
        piece: s["piece"].as_str().unwrap_or("").to_owned(),
        frame: s["frame"].as_str().unwrap_or("").to_owned(),
    };
    let components = r
        .get("occurrences")?
        .as_array()?
        .iter()
        .map(|o| Component {
            id: o["id"].as_i64().unwrap_or(0),
            name: o["name"].as_str().unwrap_or("").to_owned(),
            file: o["file"].as_str().unwrap_or("").to_owned(),
            grounded: o["grounded"].as_bool().unwrap_or(false),
            suppressed: o["suppressed"].as_bool().unwrap_or(false),
            visible: o["visible"].as_bool().unwrap_or(true),
            position: [0, 1, 2].map(|i| o["placement"]["position"][i].as_f64().unwrap_or(0.0)),
            error: o["error"].as_str().map(str::to_owned),
            pattern: o["pattern"].as_str().map(str::to_owned),
            mirrored: o["mirrored"].as_bool().unwrap_or(false),
            work: ["planes", "axes", "points"]
                .iter()
                .flat_map(|k| text_list(&o["work_geometry"][k]))
                .collect(),
        })
        .collect();
    let constraints = r
        .get("constraints")?
        .as_array()?
        .iter()
        .map(|c| AssemblyConstraint {
            id: c["id"].as_i64().unwrap_or(0),
            name: c["name"].as_str().unwrap_or("").to_owned(),
            kind: c["kind"].as_str().unwrap_or("").to_owned(),
            a: side(&c["a"]),
            b: side(&c["b"]),
            offset: match &c["offset"] {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            },
            flip: c["flip"].as_bool().unwrap_or(false),
            suppressed: c["suppressed"].as_bool().unwrap_or(false),
            does: c["does"].as_str().unwrap_or("").to_owned(),
            error: c["error"].as_str().map(str::to_owned),
            picks: c["picks"].clone(),
        })
        .collect();
    let rep = r.get("report")?;
    let patterns = r["patterns"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|p| AssemblyPattern {
                    id: p["id"].as_i64().unwrap_or(0),
                    name: p["name"].as_str().unwrap_or("").to_owned(),
                    mode: p["mode"].as_str().unwrap_or("").to_owned(),
                    source: p["source"].as_str().unwrap_or("").to_owned(),
                    instances: p["instances"].as_i64().unwrap_or(0),
                    copies: text_list(&p["copies"]),
                    suppressed: p["suppressed"].as_bool().unwrap_or(false),
                    count: p["count"].as_i64(),
                    total_angle_deg: p["total_angle_deg"].as_f64(),
                    count1: p["count1"].as_i64(),
                    spacing1: p["spacing1"].as_f64(),
                    count2: p["count2"].as_i64(),
                    spacing2: p["spacing2"].as_f64(),
                })
                .collect()
        })
        .unwrap_or_default();
    let joints = r["joints"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|j| AssemblyJoint {
                    id: j["id"].as_i64().unwrap_or(0),
                    name: j["name"].as_str().unwrap_or("").to_owned(),
                    kind: j["kind"].as_str().unwrap_or("").to_owned(),
                    a: j["a"].as_str().unwrap_or("").to_owned(),
                    b: j["b"].as_str().unwrap_or("").to_owned(),
                    value: j["value"].as_f64().unwrap_or(0.0),
                    slide: j["slide"].as_f64().unwrap_or(0.0),
                })
                .collect()
        })
        .unwrap_or_default();
    let bolted = r["bolted"]
        .as_array()
        .map(|l| {
            let t = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
            l.iter()
                .map(|c| BoltedConnection {
                    id: c["id"].as_i64().unwrap_or(0),
                    name: t(&c["name"]),
                    state: t(&c["state"]),
                    says: t(&c["says"]),
                    title: t(&c["title"]),
                    should_be: t(&c["should_be"]),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(AssemblyInfo {
        patterns,
        joints,
        bolted,
        components,
        constraints,
        report: AssemblyReport {
            ok: rep["ok"].as_bool().unwrap_or(false),
            message: rep["message"].as_str().unwrap_or("").to_owned(),
            dof: rep["dof"].as_i64(),
            placed: rep["placed"].as_i64().unwrap_or(0),
            missing: text_list(&rep["missing"]),
            errors: text_list(&rep["errors"]),
        },
    })
}

/// A document, meshed, as a window draws it.
#[derive(Clone)]
pub struct Scene {
    pub doc: String,
    pub kind: DocKind,
    pub generation: u64,
    /// Bodies numbered in order. A body whose mesh is the same as in the scene before has the
    /// same `revision`, so the viewport does not upload it again.
    pub bodies: Vec<Body>,
    /// The document's parameters: name, expression, value.
    pub params: Vec<Param>,
    /// A part's features in the order they are built.
    pub features: Vec<FeatureRow>,
    /// How many of them are built, when the part is rolled back to look at it as it was.
    pub rollback: Option<usize>,
    /// What a part is made of, and how it looks (a colour like `#9aa7b6`, a name, or nothing).
    pub material: String,
    pub density: f64,
    pub appearance: String,
    /// An assembly's components and constraints.
    pub assembly: Option<Box<AssemblyInfo>>,
    /// A drawing's sheets, views and notes, and the active sheet as things to draw.
    pub drawing: Option<Box<DrawingInfo>>,
    /// A cutting sheet: the stock, the parts laid on it and the toolpath.
    pub cam: Option<Box<sf_cam::commands::Picture>>,
    /// The sculpts of a part: the shape, normals, heat map, loose offsets and layers of each.
    pub sculpts: Vec<sculpt::SculptView>,
    /// Why there is nothing to draw, if that is so.
    pub note: Option<String>,
    /// How long the session thread took to rebuild and mesh.
    pub took: Duration,
}

/// What the window is told.
pub enum Update {
    Scene(Scene),
    /// A command ran in the session, for the window's history and logs.
    Event(Event),
    /// The steps that can be undone (latest last) and redone, with who made each, after a command.
    History(Vec<HistoryItem>, Vec<HistoryItem>),
    /// The document the window shows was closed and none other is open.
    Nothing,
    /// The open documents, after a command that opened, closed, saved, changed or switched one.
    Docs(Vec<DocInfo>),
}

enum Msg {
    Event(Event),
    Refresh,
    Watch(Option<String>),
    Stop,
}

fn revision_of(b: &Body) -> u64 {
    let mut h = DefaultHasher::new();
    for f in &b.faces {
        match f {
            None => 0u8.hash(&mut h),
            Some(f) => {
                1u8.hash(&mut h);
                f.positions.iter().for_each(|v| v.to_bits().hash(&mut h));
                f.indices.hash(&mut h);
            }
        }
    }
    for e in &b.edges {
        e.iter().flatten().for_each(|v| v.to_bits().hash(&mut h));
        u8::MAX.hash(&mut h);
    }
    b.colour.hash(&mut h);
    surfaces::hash_into(b, &mut h);
    h.finish()
}

/// The bodies of a document as they stand now. Runs on the session's thread.
pub fn scene_of(session: &mut Session, doc: &str) -> Scene {
    let t = Instant::now();
    let (kind, generation, params) = match session.entry(Some(doc)) {
        Ok((_, e)) => (
            e.doc.kind,
            e.generation,
            e.doc
                .parameters()
                .iter()
                .map(|p| Param {
                    name: p.name.clone(),
                    expression: p.expression.clone(),
                    value: p.value,
                    unit: p.unit.clone(),
                    error: p.error.clone(),
                    values: p.values().unwrap_or_default(),
                    selected: p.selected(),
                    link: p.link().map(|l| (l.file, l.name)),
                })
                .collect(),
        ),
        Err(e) => {
            return Scene {
                doc: doc.to_owned(),
                kind: DocKind::Part,
                generation: 0,
                bodies: Vec::new(),
                params: Vec::new(),
                features: Vec::new(),
                rollback: None,
                material: String::new(),
                density: 0.0,
                appearance: String::new(),
                assembly: None,
                drawing: None,
                cam: None,
                sculpts: Vec::new(),
                note: Some(e.message.clone()),
                took: t.elapsed(),
            };
        }
    };
    let mut features = Vec::new();
    let mut rollback = None;
    let (mut material, mut density, mut appearance) = (String::new(), 0.0, String::new());
    // the reference meshes of a part: they are drawn after its solids
    let mut meshes = Vec::new();
    let shapes = match kind {
        DocKind::Part => match sf_part::commands::rebuilt(session, Some(doc)) {
            Ok((_, built)) => {
                meshes.clone_from(&built.meshes);
                if let Ok((_, e)) = session.entry(Some(doc)) {
                    let model = &e.doc.model;
                    let all = sf_part::commands::features(model);
                    let names: Vec<(i64, &str)> = all
                        .iter()
                        .map(|f| {
                            (
                                sf_part::commands::feature_id(f),
                                f["name"].as_str().unwrap_or(""),
                            )
                        })
                        .collect();
                    let notes = sf_part::problems::notes_of(&built.log, &names);
                    for f in all {
                        let id = sf_part::commands::feature_id(f);
                        features.push(FeatureRow {
                            id,
                            kind: sf_part::commands::feature_type(f).to_owned(),
                            group: f["group"].as_str().map(str::to_owned),
                            name: f["name"].as_str().unwrap_or("").to_owned(),
                            suppressed: f["suppressed"].as_bool().unwrap_or(false),
                            on_face: f.get("face_ref").is_some_and(|v| !v.is_null()),
                            plane: built
                                .sketches
                                .get(&id)
                                .map(|sk| (sk.plane.origin, sk.plane.normal)),
                            closed_regions: built
                                .sketches
                                .get(&id)
                                .map(|sk| sf_profile::sketch_regions(sk).len()),
                            consumed: all.iter().any(|g| {
                                g["suppressed"] != serde_json::json!(true)
                                    && (sf_part::commands::depends_on(g).contains(&id)
                                        || g.get("sketch_id").and_then(|v| v.as_i64()) == Some(id))
                            }),
                            outline: built
                                .sketches
                                .get(&id)
                                .map(|sk| {
                                    let regions = sf_profile::sketch_regions(sk).len();
                                    sf_part::commands::sketch_info_value(
                                        sk,
                                        id,
                                        true,
                                        Some(regions),
                                    )
                                })
                                .or_else(|| {
                                    // a 3D sketch: its points and curves in space
                                    built.space_sketches.get(&id).map(|sk| {
                                        sf_part::commands::space_sketch::space_info_value(
                                            sk, id, true,
                                        )
                                    })
                                })
                                .or_else(|| {
                                    // a work plane, axis, point or coordinate system: what to draw
                                    built.work.outline(
                                        sf_part::commands::feature_type(f),
                                        f["name"].as_str().unwrap_or(""),
                                        &built.planes,
                                    )
                                })
                                .or_else(|| {
                                    // a thread that is only noted: the cosmetic threads its build
                                    // report holds, drawn as thin lines over the face
                                    built
                                        .reports
                                        .iter()
                                        .find(|(i, r)| {
                                            *i == id
                                                && r.get(sf_part::cosmetic::REPORT_KEY).is_some()
                                        })
                                        .map(|(_, r)| {
                                            serde_json::json!({
                                                sf_part::cosmetic::REPORT_KEY:
                                                    r[sf_part::cosmetic::REPORT_KEY].clone()
                                            })
                                        })
                                })
                                .or_else(|| {
                                    // a reference mesh: its measures, for the window to show
                                    built
                                        .meshes
                                        .iter()
                                        .find(|m| m.feature == id)
                                        .map(|m| serde_json::json!({"mesh": m.summary()}))
                                })
                                .map(|mut o| {
                                    // a plane the program made for its own construction is not
                                    // drawn until the person turns its eye on
                                    if f["internal"] == serde_json::json!(true) {
                                        o["internal"] = serde_json::json!(true);
                                    }
                                    o
                                }),
                            error: built
                                .errors
                                .iter()
                                .find(|(i, _)| *i == id)
                                .map(|(_, m)| m.clone()),
                            notes: notes
                                .iter()
                                .filter(|(i, _)| *i == id)
                                .map(|(_, n)| n.clone())
                                .collect(),
                        });
                    }
                    rollback = model["rollback"].as_u64().map(|n| n as usize);
                    material = model["material"].as_str().unwrap_or("").to_owned();
                    density = model["density"].as_f64().unwrap_or(0.0);
                    appearance = model["appearance"].as_str().unwrap_or("").to_owned();
                }
                Ok(built
                    .bodies
                    .iter()
                    .filter(|b| b.valid())
                    .map(|b| (b.name.clone(), b.shape.clone()))
                    .collect())
            }
            Err(e) => Err(e),
        },
        DocKind::Assembly => sf_assembly::commands::placed_bodies(session, Some(doc)),
        _ => Ok(Vec::new()),
    };
    // a part that has been given a look is drawn in it; otherwise each body has a colour of its own
    let given = (kind == DocKind::Part)
        .then(|| sf_core::materials::colour_of(&material, &appearance))
        .flatten();
    // an assembly says what it holds: asked of the commands, as an agent would ask
    let assembly = (kind == DocKind::Assembly)
        .then(|| session.registry())
        .flatten()
        .and_then(|reg| {
            let answer = reg
                .call(session, "assembly.info", serde_json::json!({"doc": doc}))
                .0;
            assembly_info_from(&answer).map(Box::new)
        });
    // a drawing is a sheet of lines, not bodies
    let drawing = (kind == DocKind::Drawing)
        .then(|| sf_drawing::commands::active_sheet(session, doc).ok())
        .flatten()
        .map(|(scene, info)| Box::new(drawing_info_from(&info, scene)));
    // a cutting sheet is flat outlines and a path
    let cam = (kind == DocKind::Cam)
        .then(|| sf_cam::commands::picture(session, doc).ok())
        .flatten()
        .map(Box::new);
    // the sculpts live in the part's document
    let sculpts = if kind == DocKind::Part {
        sculpt::views(session, doc)
    } else {
        Vec::new()
    };
    let mut note = None;
    let mut bodies = Vec::new();
    match shapes {
        Err(e) => note = Some(e.message.clone()),
        Ok(shapes) => {
            for (i, (name, shape)) in shapes.iter().enumerate() {
                match Body::from_shape(
                    i as u32,
                    name,
                    given.unwrap_or(PALETTE[i % PALETTE.len()]),
                    0,
                    shape,
                ) {
                    Ok(b) => bodies.push(b),
                    Err(e) => note = Some(format!("{name}: {e}")),
                }
            }
            if kind == DocKind::Part {
                surfaces::apply(session, doc, &mut bodies);
                bodies.extend(meshes::bodies(&meshes));
            }
            // the sculpts of the parts an assembly places
            if kind == DocKind::Assembly {
                component_skins::show(session, doc, &mut bodies);
                // the colour each component's part says it has (its appearance, else its
                // material), and first of all the one the active design view gives it; a part
                // that says nothing keeps the colour of its place in the palette
                if let Ok(colours) = sf_assembly::commands::placed_colours(session, Some(doc)) {
                    for (name, c) in colours {
                        let Some(c) = c else { continue };
                        for b in bodies.iter_mut().filter(|b| b.name == name) {
                            b.colour = c;
                        }
                    }
                }
                // a component the assembly keeps see-through is drawn blended
                if let Ok(faint) = sf_assembly::visibility::placed_opacity(session, Some(doc)) {
                    for (name, a) in faint {
                        for b in bodies.iter_mut().filter(|b| b.name == name) {
                            b.surface.get_or_insert_with(Default::default).opacity = a;
                        }
                    }
                }
            }
            for b in &mut bodies {
                b.revision = revision_of(b);
            }
        }
    }
    Scene {
        doc: doc.to_owned(),
        kind,
        generation,
        bodies,
        params,
        features,
        rollback,
        material,
        density,
        appearance,
        assembly,
        drawing,
        cam,
        sculpts,
        note,
        took: t.elapsed(),
    }
}

impl Scene {
    /// The nearest hit of a ray (millimetres) with a sculpt of this scene, with the sculpt, the
    /// point on its shape and the anchor and parameter nearest to it.
    pub fn pick_sculpt(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<sculpt::SculptPick> {
        sculpt::pick(&self.sculpts, origin, dir)
    }
}

/// One open document, as the session lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocInfo {
    pub id: String,
    pub kind: DocKind,
    /// The file it came from or was last saved to.
    pub path: Option<String>,
    /// There are changes that are not saved.
    pub dirty: bool,
    pub active: bool,
    /// The title kept in its properties, if it has one (a part made from the catalogue does).
    pub title: Option<String>,
    /// Where it is in its life: `Draft`, `In review` or `Released`.
    pub state: String,
    /// Edits are refused.
    pub read_only: bool,
    /// The unit its lengths are shown in (`mm` or `inch`), as the document keeps it.
    pub units: String,
}

/// The open documents, asked of the session.
pub fn doc_infos(host: &SessionHost) -> Option<Vec<DocInfo>> {
    let r = host.call_as("bridge", "document.list", serde_json::json!({}));
    let list = r["result"]["documents"].as_array()?;
    Some(
        list.iter()
            .filter_map(|d| {
                let kind = match d["kind"].as_str()? {
                    "part" => DocKind::Part,
                    "assembly" => DocKind::Assembly,
                    "drawing" => DocKind::Drawing,
                    "cam" => DocKind::Cam,
                    _ => return None,
                };
                Some(DocInfo {
                    id: d["id"].as_str()?.to_owned(),
                    kind,
                    path: d["path"].as_str().map(str::to_owned),
                    dirty: d["dirty"].as_bool().unwrap_or(false),
                    active: d["active"].as_bool().unwrap_or(false),
                    title: d["title"]
                        .as_str()
                        .filter(|t| !t.trim().is_empty())
                        .map(str::to_owned),
                    state: d["state"].as_str().unwrap_or("Draft").to_owned(),
                    read_only: d["read_only"].as_bool().unwrap_or(false),
                    units: d["units"].as_str().unwrap_or("mm").to_owned(),
                })
            })
            .collect(),
    )
}

pub struct Bridge {
    pub updates: Receiver<Update>,
    to_thread: Sender<Msg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Bridge {
    /// Start listening. `wake` is called, from the bridge's thread, after each update is queued.
    pub fn start(host: Arc<SessionHost>, wake: impl Fn() + Send + Sync + 'static) -> Bridge {
        let (updates_tx, updates) = channel();
        let (to_thread, from) = channel::<Msg>();
        let events = host.subscribe();
        let forward = to_thread.clone();
        std::thread::Builder::new()
            .name("bridge-events".to_owned())
            .spawn(move || {
                for e in events {
                    if forward.send(Msg::Event(e)).is_err() {
                        break;
                    }
                }
            })
            .expect("a thread can be started");
        let wake = Arc::new(wake);
        let thread = std::thread::Builder::new()
            .name("bridge".to_owned())
            .spawn(move || {
                // what is shown follows the active document unless told otherwise
                let mut current: Option<String> =
                    host.run(|s, _| s.active().map(str::to_owned)).flatten();
                let mut pinned = false;
                let mut dirty = current.is_some();
                // what is open already when the bridge starts
                if let Some(docs) = doc_infos(&host) {
                    let _ = updates_tx.send(Update::Docs(docs));
                }
                loop {
                    let msg = if dirty {
                        // let a burst of commands finish before meshing once
                        from.recv_timeout(Duration::from_millis(15)).ok()
                    } else {
                        match from.recv() {
                            Ok(m) => Some(m),
                            Err(_) => break,
                        }
                    };
                    match msg {
                        Some(Msg::Stop) => break,
                        Some(Msg::Refresh) => dirty = true,
                        Some(Msg::Watch(doc)) => {
                            pinned = doc.is_some();
                            current = doc.or_else(|| {
                                host.run(|s, _| s.active().map(str::to_owned)).flatten()
                            });
                            dirty = true;
                        }
                        Some(Msg::Event(e)) => {
                            for d in &e.docs {
                                match d.change {
                                    Change::Opened | Change::Activated if !pinned => {
                                        current = Some(d.doc.clone());
                                        dirty = true;
                                    }
                                    Change::Changed | Change::Opened | Change::Activated
                                        if current.as_deref() == Some(d.doc.as_str()) =>
                                    {
                                        dirty = true;
                                    }
                                    Change::Closed
                                        if current.as_deref() == Some(d.doc.as_str()) =>
                                    {
                                        current = host
                                            .run(|s, _| s.active().map(str::to_owned))
                                            .flatten();
                                        pinned = false;
                                        if current.is_none() {
                                            let _ = updates_tx.send(Update::Nothing);
                                            dirty = false;
                                        } else {
                                            dirty = true;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            let listed = !e.docs.is_empty();
                            if updates_tx.send(Update::Event(e)).is_err() {
                                break;
                            }
                            if listed
                                && let Some(docs) = doc_infos(&host)
                                && updates_tx.send(Update::Docs(docs)).is_err()
                            {
                                break;
                            }
                            if let Some((undo, redo)) = host.run(|s, _| s.history_detailed())
                                && updates_tx.send(Update::History(undo, redo)).is_err()
                            {
                                break;
                            }
                            wake();
                        }
                        None => {
                            if dirty {
                                dirty = false;
                                if let Some(doc) = current.clone() {
                                    let scene = host.run(move |s, _| scene_of(s, &doc));
                                    if let Some(scene) = scene
                                        && updates_tx.send(Update::Scene(scene)).is_err()
                                    {
                                        break;
                                    }
                                    wake();
                                }
                            }
                        }
                    }
                }
            })
            .expect("a thread can be started");
        Bridge {
            updates,
            to_thread,
            thread: Some(thread),
        }
    }

    /// Mesh the shown document again and send it.
    pub fn refresh(&self) {
        let _ = self.to_thread.send(Msg::Refresh);
    }

    /// Show this document, or (with `None`) follow the session's active document again.
    pub fn watch(&self, doc: Option<&str>) {
        let _ = self.to_thread.send(Msg::Watch(doc.map(str::to_owned)));
    }
}

impl Drop for Bridge {
    /// Stop, and wait until the thread has stopped: it holds the session, and a program that
    /// leaves while the session is still meshing can hang in the destructors of the geometry
    /// library.
    fn drop(&mut self) {
        let _ = self.to_thread.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

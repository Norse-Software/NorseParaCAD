//! Picking in a picture of `view.render`, as a person picks in the 3D view: everything under a
//! pixel front to back (select other), and what a window or crossing rectangle holds. The camera
//! is the one `view.render` draws with for the same view, size and bodies, so the pixels of a
//! picture the agent has looked at can be used as they are.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::mesh;
use sf_render::pick::{self, Grain, Lens, Mesh, Mode, Part};

use super::model::PartShape;
use super::state::rebuilt;
use super::view::{RenderInput, ViewName, picture};

const MODULE: &str = "view";

fn default_width() -> u32 {
    800
}
fn default_height() -> u32 {
    600
}
fn yes() -> bool {
    true
}
fn default_radius() -> f64 {
    6.0
}

/// What a pick keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum PickFilter {
    /// Faces and edges.
    #[default]
    Anything,
    Faces,
    Edges,
    /// Whole bodies (each once, where it is first met).
    Bodies,
}

/// What a rectangle selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum RectGrain {
    #[default]
    Faces,
    Edges,
    Bodies,
}

/// How a rectangle selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RectMode {
    /// Only what lies wholly inside.
    Window,
    /// Also what the rectangle's sides cross.
    Crossing,
}

macro_rules! pick_input {
    ($name:ident { $($extra:tt)* }) => {
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            /// The document's id. The active document when left out.
            pub doc: Option<String>,
            /// The view of the picture, as given to view.render. Iso when left out.
            #[serde(default)]
            pub view: ViewName,
            /// As in view.render: degrees round the vertical axis. Give `elevation_deg` too.
            pub azimuth_deg: Option<f64>,
            /// As in view.render: degrees above the horizontal.
            pub elevation_deg: Option<f64>,
            /// The picture's width in pixels, as given to view.render.
            #[serde(default = "default_width")]
            pub width: u32,
            /// The picture's height in pixels, as given to view.render.
            #[serde(default = "default_height")]
            pub height: u32,
            /// As in view.render.
            #[serde(default)]
            pub perspective: bool,
            /// As in view.render: only these bodies, by name.
            pub bodies: Option<Vec<String>>,
            /// As in view.render (they change how the picture is framed).
            pub sketches: Option<bool>,
            /// As in view.render (they change how the picture is framed).
            #[serde(default = "yes")]
            pub axes: bool,
            $($extra)*
        }
    };
}

pick_input!(PickInput {
    /// The pixel, from the left of the picture.
    pub x: f64,
    /// The pixel, from the top of the picture.
    pub y: f64,
    /// How many pixels from the pixel an edge may be. 6 when left out.
    #[serde(default = "default_radius")]
    pub radius: f64,
    /// What to keep: anything (faces and edges), faces, edges or bodies.
    #[serde(default)]
    pub filter: PickFilter,
});

pick_input!(WindowInput {
    /// Two opposite corners of the rectangle in pixels: [x0, y0, x1, y1], y from the top.
    pub rect: [f64; 4],
    /// window (only what is wholly inside) or crossing (also what its sides cross). When left
    /// out it follows the direction, as with the mouse: x1 >= x0 is a window, x1 < x0 a crossing.
    pub mode: Option<RectMode>,
    /// What to select: faces, edges or bodies.
    #[serde(default)]
    pub select: RectGrain,
});

/// The view of the picture, as `view.render` takes it.
fn render_input(i: ViewArgs) -> RenderInput {
    RenderInput {
        doc: i.doc,
        view: i.view,
        azimuth_deg: i.azimuth_deg,
        elevation_deg: i.elevation_deg,
        width: i.width,
        height: i.height,
        perspective: i.perspective,
        bodies: i.bodies,
        edges: true,
        sketches: i.sketches,
        axes: i.axes,
        section: None,
        label_faces: None,
        label_edges: None,
    }
}

struct ViewArgs {
    doc: Option<String>,
    view: ViewName,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
    width: u32,
    height: u32,
    perspective: bool,
    bodies: Option<Vec<String>>,
    sketches: Option<bool>,
    axes: bool,
}

macro_rules! view_args {
    ($i:expr) => {
        ViewArgs {
            doc: $i.doc.clone(),
            view: $i.view,
            azimuth_deg: $i.azimuth_deg,
            elevation_deg: $i.elevation_deg,
            width: $i.width,
            height: $i.height,
            perspective: $i.perspective,
            bodies: $i.bodies.clone(),
            sketches: $i.sketches,
            axes: $i.axes,
        }
    };
}

/// The bodies drawn, meshed as the window meshes them, with the number of their first face and
/// edge among the part's (model.faces, model.edges) when the part numbers them one body after
/// another.
struct Drawn {
    name: String,
    faces: Vec<Option<mesh::FaceMesh>>,
    edges: Vec<Vec<[f64; 3]>>,
    first: Option<(usize, usize)>,
    /// A reference mesh: it has no faces and edges of the part, and is picked as a whole.
    mesh: bool,
}

fn drawn(
    session: &mut Session,
    doc: Option<&str>,
    only: Option<&[String]>,
) -> Result<Vec<Drawn>, CommandError> {
    let (_, built) = rebuilt(session, doc)?;
    let ranges = PartShape::new(&built)?.and_then(|p| p.body_ranges());
    let kernel = |e: sf_kernel::KernelError| CommandError::new("pick_failed", e.to_string());
    let mut out = Vec::new();
    for (n, body) in built.bodies.iter().filter(|b| b.valid()).enumerate() {
        if only.is_some_and(|names| !names.contains(&body.name)) {
            continue;
        }
        out.push(Drawn {
            name: body.name.clone(),
            faces: mesh::mesh_data(&body.shape, None).map_err(kernel)?.faces,
            edges: mesh::edge_lines(&body.shape, mesh::deflection(&body.shape)).map_err(kernel)?,
            first: ranges
                .as_ref()
                .and_then(|r| r.get(n))
                .map(|(f, e)| (f.start, e.start)),
            mesh: false,
        });
    }
    for m in &built.meshes {
        if only.is_some_and(|names| !names.contains(&m.name)) {
            continue;
        }
        if let Some(p) = m.placed() {
            out.push(Drawn {
                name: m.name.clone(),
                faces: p.faces().into_iter().map(Some).collect(),
                edges: Vec::new(),
                first: None,
                mesh: true,
            });
        }
    }
    Ok(out)
}

fn meshes(drawn: &[Drawn]) -> Vec<Mesh<'_>> {
    drawn
        .iter()
        .enumerate()
        .map(|(k, d)| Mesh {
            id: k as u32,
            faces: d
                .faces
                .iter()
                .map(|f| {
                    f.as_ref()
                        .map(|f| (f.positions.as_slice(), f.indices.as_slice()))
                })
                .collect(),
            edges: &d.edges,
        })
        .collect()
}

/// One thing picked, as the answer gives it: the body, and the face or edge by its number among
/// the part's (as model.faces and model.edges number them) and within its body.
fn describe(drawn: &[Drawn], body: u32, part: Option<Part>) -> Value {
    let d = &drawn[body as usize];
    match part {
        _ if d.mesh => json!({"kind": "mesh", "body": d.name}),
        None => json!({"kind": "body", "body": d.name}),
        Some(Part::Face(k)) => json!({
            "kind": "face", "body": d.name, "number_in_body": k,
            "face": d.first.map(|(f, _)| f + k as usize),
        }),
        Some(Part::Edge(k)) => json!({
            "kind": "edge", "body": d.name, "number_in_body": k,
            "edge": d.first.map(|(_, e)| e + k as usize),
        }),
    }
}

fn check_size(w: u32, h: u32) -> Result<(), CommandError> {
    if w == 0 || h == 0 || w > sf_render::MAX_SIDE || h > sf_render::MAX_SIDE {
        return Err(CommandError::new(
            "invalid_input",
            format!("width and height must be 1 to {}.", sf_render::MAX_SIDE),
        ));
    }
    Ok(())
}

fn pick_command(session: &mut Session, i: PickInput) -> CommandResult {
    check_size(i.width, i.height)?;
    if !(i.x.is_finite() && i.y.is_finite() && i.radius.is_finite() && i.radius >= 0.0) {
        return Err(CommandError::new(
            "invalid_input",
            "x, y and radius must be numbers, radius 0 or more.",
        ));
    }
    let camera = picture(session, &render_input(view_args!(i)))?.camera;
    let drawn = drawn(session, i.doc.as_deref(), i.bodies.as_deref())?;
    let lens = Lens::new(&camera, f64::from(i.width), f64::from(i.height));
    let mut seen_bodies = Vec::new();
    let mut found = Vec::new();
    for u in pick::under(&meshes(&drawn), &lens, i.x, i.y, i.radius) {
        let keep = match (i.filter, u.part) {
            (PickFilter::Faces, _) if drawn[u.body as usize].mesh => None,
            (PickFilter::Anything, _) => Some(Some(u.part)),
            (PickFilter::Faces, Part::Face(_)) | (PickFilter::Edges, Part::Edge(_)) => {
                Some(Some(u.part))
            }
            (PickFilter::Bodies, _) if !seen_bodies.contains(&u.body) => {
                seen_bodies.push(u.body);
                Some(None)
            }
            _ => None,
        };
        if let Some(part) = keep {
            let mut v = describe(&drawn, u.body, part);
            v["depth"] = json!(u.depth);
            found.push(v);
        }
    }
    Ok(Output::new(json!({
        "found": found,
        "count": found.len(),
        "note": "Front to back: the first is what a click picks, the rest lie under it (hidden ones too). An edge comes before the face it lies on. `face` and `edge` are the numbers of model.faces and model.edges; depth is in millimetres from the eye along the view.",
    })))
}

fn window_command(session: &mut Session, i: WindowInput) -> CommandResult {
    check_size(i.width, i.height)?;
    if !i.rect.iter().all(|v| v.is_finite()) {
        return Err(CommandError::new(
            "invalid_input",
            "rect must be four numbers: [x0, y0, x1, y1].",
        ));
    }
    let camera = picture(session, &render_input(view_args!(i)))?.camera;
    let drawn = drawn(session, i.doc.as_deref(), i.bodies.as_deref())?;
    let lens = Lens::new(&camera, f64::from(i.width), f64::from(i.height));
    let mode = match i.mode {
        Some(RectMode::Window) => Mode::Window,
        Some(RectMode::Crossing) => Mode::Crossing,
        None => Mode::from_drag(i.rect[0], i.rect[2]),
    };
    let grain = match i.select {
        RectGrain::Faces => Grain::Faces,
        RectGrain::Edges => Grain::Edges,
        RectGrain::Bodies => Grain::Bodies,
    };
    let found: Vec<Value> = pick::in_rect(&meshes(&drawn), &lens, i.rect, mode, grain)
        .into_iter()
        .filter(|(b, _)| grain != Grain::Faces || !drawn[*b as usize].mesh)
        .map(|(b, p)| describe(&drawn, b, p))
        .collect();
    Ok(Output::new(json!({
        "mode": if mode == Mode::Window { "window" } else { "crossing" },
        "found": found,
        "count": found.len(),
        "note": "Hidden faces and edges count as well as those in front. `face` and `edge` are the numbers of model.faces and model.edges.",
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "view.pick", CommandKind::Read,
        "What is under a pixel of a view.render picture, front to back, as a person picks with the mouse and with Select other: every face the line of sight through it crosses and every edge within `radius` pixels, hidden ones too. Give the same view, size, perspective, bodies, axes and sketches as the picture. `filter` keeps faces, edges or whole bodies. Each answer names the body and the face or edge by its number in model.faces / model.edges; a reference mesh (kind `mesh`) is only named, and is no face.",
        pick_command);
    r.add(MODULE, "view.select_window", CommandKind::Read,
        "What a rectangle of a view.render picture selects, as dragging a selection box in the window does: `window` takes only what lies wholly inside, `crossing` also what its sides cross (left out: left to right is a window, right to left a crossing). `select` says faces, edges or bodies. Give the same view, size, perspective, bodies, axes and sketches as the picture. Hidden faces and edges count too.",
        window_command);
}

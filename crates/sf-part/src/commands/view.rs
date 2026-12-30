//! Pictures: the part from a chosen side, and a sketch with its numbers, so an
//! agent can look at what it has made. They are drawn by the CPU renderer of
//! `sf-render`, which needs no screen.

use base64::Engine as _;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::look::{LookLink, ViewPalette};
use sf_core::session::Session;
use sf_kernel::{BoolOp, Shape, mesh};
use sf_render::{
    Camera, Label, Marker, Options, Polyline, Projection, Scene, StandardView, Triangle,
    encode_png, fit_camera, render, standard_direction,
};
use sf_sketch::Sketch;

use super::model::{
    EdgeFilter, FaceFilter, PartShape, describe_edge, describe_face, matching_edges, matching_faces,
};
use super::state::{feature_type, features, find, part_id, rebuilt};
use super::types::FeatureRef;

const MODULE: &str = "view";

const BODY_COLOURS: [[u8; 3]; 6] = [
    [150, 168, 198],
    [200, 164, 122],
    [132, 182, 142],
    [192, 142, 172],
    [172, 172, 122],
    [122, 172, 192],
];
const EDGE: [u8; 3] = [34, 38, 46];
const SKETCH: [u8; 3] = [20, 100, 230];
const CONSTRUCTION: [u8; 3] = [120, 134, 160];
const FACE_NUMBER: [u8; 3] = [180, 70, 0];
const EDGE_NUMBER: [u8; 3] = [0, 90, 160];

// ------------------------------------------------------------------ inputs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum ViewName {
    /// From front, right and above.
    #[default]
    Iso,
    /// From the negative Y side: X to the right, Z up.
    Front,
    /// From the positive Y side.
    Back,
    /// From the negative X side.
    Left,
    /// From the positive X side: Y to the right, Z up.
    Right,
    /// From above: X to the right, Y up.
    Top,
    /// From below.
    Bottom,
}

impl ViewName {
    fn standard(self) -> StandardView {
        match self {
            ViewName::Iso => StandardView::Iso,
            ViewName::Front => StandardView::Front,
            ViewName::Back => StandardView::Back,
            ViewName::Left => StandardView::Left,
            ViewName::Right => StandardView::Right,
            ViewName::Top => StandardView::Top,
            ViewName::Bottom => StandardView::Bottom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    /// Keep the side with the smaller coordinate, cut away the rest.
    #[default]
    Below,
    /// Keep the side with the larger coordinate.
    Above,
}

/// A cut through the part, to see inside: everything on one side of a plane
/// across an axis is left out.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// The axis the cutting plane is square to.
    axis: Axis,
    /// Where along that axis, in millimetres.
    position: f64,
    #[serde(default)]
    keep: Keep,
}

fn default_width() -> u32 {
    800
}
fn default_height() -> u32 {
    600
}
fn yes() -> bool {
    true
}

macro_rules! view_input {
    ($name:ident { $($extra:tt)* }) => {
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            /// The document's id. The active document when left out.
            pub doc: Option<String>,
            /// A standard view. Iso when left out. Overridden by `azimuth_deg` and `elevation_deg`.
            #[serde(default)]
            pub view: ViewName,
            /// Look from this direction instead, in degrees round the vertical axis: 0 is from the
            /// front (negative Y), 90 from the right (positive X). Give `elevation_deg` too.
            pub azimuth_deg: Option<f64>,
            /// Degrees above the horizontal: 0 level, 90 straight down.
            pub elevation_deg: Option<f64>,
            /// Width in pixels, 1 to 2048.
            #[serde(default = "default_width")]
            pub width: u32,
            /// Height in pixels, 1 to 2048.
            #[serde(default = "default_height")]
            pub height: u32,
            /// Perspective (things farther away look smaller) instead of a drawing-style parallel view.
            #[serde(default)]
            pub perspective: bool,
            /// Only these bodies, by name. All when left out.
            pub bodies: Option<Vec<String>>,
            /// Draw the edges of the model as dark lines.
            #[serde(default = "yes")]
            pub edges: bool,
            /// Draw the sketches over the model, in blue. By default they are drawn only when
            /// the part has no bodies to show.
            pub sketches: Option<bool>,
            /// Draw the X (red), Y (green) and Z (blue) axes from the origin.
            #[serde(default = "yes")]
            pub axes: bool,
            /// Cut the part open to see inside.
            pub section: Option<Section>,
            /// Write the number of every face the description fits (`{}` for all) on it, in orange:
            /// the numbers of model.faces. A number is left out when the face is hidden.
            pub label_faces: Option<FaceFilter>,
            /// Write the number of every edge the description fits (`{}` for all) on it, in blue:
            /// the numbers of model.edges.
            pub label_edges: Option<EdgeFilter>,
            $($extra)*
        }
    };
}

view_input!(RenderInput {});
view_input!(SaveInput {
    /// Where to save the PNG, inside the project folder. `.png` is added if missing.
    path: String,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
});

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SketchRenderInput {
    doc: Option<String>,
    /// The sketch feature, by id or name.
    sketch: FeatureRef,
    #[serde(default = "default_width")]
    width: u32,
    #[serde(default = "default_height")]
    height: u32,
    /// Write the number of every point (blue) and every line, circle, arc and spline (dark green)
    /// beside it, to use in sketch.constrain.
    #[serde(default = "yes")]
    labels: bool,
    /// Fill the closed regions with colour and write their numbers (orange), to use as `regions`.
    #[serde(default = "yes")]
    regions: bool,
    /// Draw a grid and the sketch's X (red) and Y (green) axes.
    #[serde(default = "yes")]
    grid: bool,
}

// ------------------------------------------------------------------ the scene

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn render_error(e: sf_render::RenderError) -> CommandError {
    invalid(e.to_string())
}

fn kernel_error(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new("render_failed", e.to_string())
}

fn add_shape(
    scene: &mut Scene,
    shape: &Shape,
    colour: [u8; 3],
    edges: bool,
    palette: Option<ViewPalette>,
) -> Result<(), CommandError> {
    let m = mesh::mesh_data(shape, None).map_err(kernel_error)?;
    for face in m.faces.iter().flatten() {
        let node = |i: u32, from: &[f64]| {
            let k = i as usize * 3;
            [from[k], from[k + 1], from[k + 2]]
        };
        for t in face.indices.as_chunks::<3>().0 {
            scene.triangles.push(Triangle {
                p: [0, 1, 2].map(|c| node(t[c], &face.positions)),
                n: [0, 1, 2].map(|c| node(t[c], &face.normals)),
                colour,
            });
        }
    }
    if edges {
        for points in mesh::edge_lines(shape, mesh::deflection(shape)).map_err(kernel_error)? {
            if points.len() >= 2 {
                scene.lines.push(Polyline {
                    points,
                    colour: palette.map_or(EDGE, |p| p.edge),
                    width: 1.5,
                });
            }
        }
    }
    Ok(())
}

/// A reference mesh, cut open as the bodies are. False when nothing of it is left.
fn add_mesh(scene: &mut Scene, m: &crate::meshref::MeshBody, section: Option<&Section>) -> bool {
    let Some(p) = m.placed() else { return false };
    let before = scene.triangles.len();
    let colour = crate::meshref::COLOUR;
    if let Some(s) = section {
        let cut = p.cut_open(s.axis as usize, s.position, s.keep == Keep::Below);
        scene.triangles.extend(
            cut.triangles
                .into_iter()
                .map(|(p, n)| Triangle { p, n, colour }),
        );
    } else {
        for face in p.faces() {
            let node = |i: u32, from: &[f64]| {
                let k = i as usize * 3;
                [from[k], from[k + 1], from[k + 2]]
            };
            for t in face.indices.as_chunks::<3>().0 {
                scene.triangles.push(Triangle {
                    p: t.map(|i| node(i, &face.positions)),
                    n: t.map(|i| node(i, &face.normals)),
                    colour,
                });
            }
        }
    }
    scene.triangles.len() > before
}

/// Cut a shape open as `section` says: what lies on the far side of the plane is taken away
/// (`None` when nothing is left). An assembly's section view cuts each component with it.
///
/// A shape of several bodies is cut one body at a time: a boolean on bodies that run into each
/// other (a screw in its tapped hole, inside a placed sub-assembly) loses some of them.
pub fn cut_open(shape: &Shape, s: &Section) -> Result<Option<Shape>, CommandError> {
    let pieces = shape.pieces();
    if pieces.len() < 2 {
        return cut_one(shape, s);
    }
    let mut left = Vec::new();
    for piece in &pieces {
        left.extend(cut_one(piece, s)?);
    }
    Ok((!left.is_empty()).then(|| sf_kernel::compound(&left.iter().collect::<Vec<_>>())))
}

fn cut_one(shape: &Shape, s: &Section) -> Result<Option<Shape>, CommandError> {
    let Some(b) = shape.bounding_box().map_err(kernel_error)? else {
        return Ok(None);
    };
    let a = s.axis as usize;
    let pad = 10.0 + b.size().into_iter().fold(0.0_f64, f64::max);
    let (mut lo, mut hi) = (b.min, b.max);
    for i in 0..3 {
        lo[i] -= pad;
        hi[i] += pad;
    }
    // the slab to remove
    match s.keep {
        Keep::Below => lo[a] = s.position,
        Keep::Above => hi[a] = s.position,
    }
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let slab = sf_kernel::box_shape(size[0], size[1], size[2], lo, false).map_err(kernel_error)?;
    match sf_kernel::boolean(shape, &slab, BoolOp::Cut) {
        Ok(cut) => Ok(Some(cut)),
        // the whole body was on the removed side, or the cut lost it
        Err(e) if e.0.contains("removed all material") => {
            let (mut point, mut normal) = ([0.0; 3], [0.0; 3]);
            point[a] = s.position;
            normal[a] = match s.keep {
                Keep::Below => 1.0,
                Keep::Above => -1.0,
            };
            if sf_kernel::reaches_behind(shape, point, normal) {
                return Err(CommandError::new(
                    "render_failed",
                    "A body was lost when it was cut open.",
                )
                .with_hint("Move the cut a little and try again."));
            }
            Ok(None)
        }
        Err(e) => Err(kernel_error(e)),
    }
}

fn sketch_lines(scene: &mut Scene, sketch: &Sketch, width: f64) {
    for (id, e) in &sketch.entities {
        let points: Vec<[f64; 3]> = sketch
            .entity_polyline(*id, 64)
            .into_iter()
            .map(|p| sketch.plane.to_3d(p[0], p[1]))
            .collect();
        if points.len() >= 2 {
            let colour = if e.construction { CONSTRUCTION } else { SKETCH };
            scene.lines.push(Polyline {
                points,
                colour,
                width,
            });
        }
    }
}

fn direction(i: &RenderInput) -> Result<([f64; 3], [f64; 3], String), CommandError> {
    match (i.azimuth_deg, i.elevation_deg) {
        (None, None) => {
            let (d, up) = standard_direction(i.view.standard());
            Ok((d, up, format!("{:?}", i.view).to_lowercase()))
        }
        (Some(az), Some(el)) => {
            if !az.is_finite() || !el.is_finite() || !(-90.0..=90.0).contains(&el) {
                return Err(invalid(
                    "azimuth_deg and elevation_deg must be numbers, elevation from -90 to 90.",
                ));
            }
            let (a, e) = (az.to_radians(), el.to_radians());
            let d = [a.sin() * e.cos(), -a.cos() * e.cos(), e.sin()];
            let up = if el.abs() > 89.9 {
                [0.0, 1.0, 0.0]
            } else {
                [0.0, 0.0, 1.0]
            };
            Ok((d, up, "custom".to_owned()))
        }
        _ => Err(invalid(
            "Give both azimuth_deg and elevation_deg, or neither.",
        )),
    }
}

/// A point on a face where its number can be written: the middle of the mesh triangle
/// nearest the face's centre, so it is on the face even when the centre is not.
fn on_face(face: &Shape, centre: [f64; 3]) -> Result<[f64; 3], CommandError> {
    let m = mesh::mesh_data(face, None).map_err(kernel_error)?;
    let mut best: Option<(f64, [f64; 3])> = None;
    for f in m.faces.iter().flatten() {
        let node = |k: u32| {
            let k = k as usize * 3;
            [f.positions[k], f.positions[k + 1], f.positions[k + 2]]
        };
        for t in f.indices.as_chunks::<3>().0 {
            let p = [node(t[0]), node(t[1]), node(t[2])];
            let mid: [f64; 3] = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
            let d: f64 = (0..3).map(|k| (mid[k] - centre[k]).powi(2)).sum();
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, mid));
            }
        }
    }
    Ok(best.map_or(centre, |(_, p)| p))
}

/// Put the numbers of faces and edges in the picture, for the bodies that are drawn.
fn number_parts(
    scene: &mut Scene,
    built: &crate::Rebuilt,
    drawn_at: &[usize],
    i: &RenderInput,
) -> Result<Value, CommandError> {
    if i.label_faces.is_none() && i.label_edges.is_none() {
        return Ok(Value::Null);
    }
    if i.section.is_some() {
        return Err(invalid(
            "label_faces and label_edges cannot be used together with `section`: the cut changes the faces.",
        ));
    }
    let Some(part) = PartShape::new(built)? else {
        return Ok(Value::Null);
    };
    let Some(ranges) = part.body_ranges() else {
        return Err(CommandError::new(
            "labels_unavailable",
            "The bodies share faces, so their faces cannot be numbered one by one.",
        ));
    };
    let shown = |faces: bool, n: usize| {
        drawn_at.iter().any(|b| {
            ranges
                .get(*b)
                .is_some_and(|r| if faces { &r.0 } else { &r.1 }.contains(&n))
        })
    };
    let (mut faces, mut edges) = (Vec::new(), Vec::new());
    let (mut face_at, mut edge_at) = (Vec::new(), Vec::new());
    if let Some(filter) = &i.label_faces {
        let edges_of = part.face_edges();
        for n in matching_faces(&part, filter)? {
            if !shown(true, n) {
                continue;
            }
            let info = describe_face(&part, &edges_of, n)?;
            let at = on_face(&part.face_pool[n], info.centre)?;
            face_at.push(at);
            scene.labels.push(Label {
                at,
                text: n.to_string(),
                colour: FACE_NUMBER,
                depth_test: true,
            });
            faces.push(n);
        }
    }
    if let Some(filter) = &i.label_edges {
        for n in matching_edges(&part, filter)? {
            if !shown(false, n) {
                continue;
            }
            let edge = &part.edge_pool[n];
            let lines = mesh::edge_lines(edge, mesh::deflection(edge)).map_err(kernel_error)?;
            let at = match lines.first().and_then(|l| halfway(l)) {
                Some(p) => p,
                None => describe_edge(&part, n)?.centre,
            };
            edge_at.push(at);
            scene.labels.push(Label {
                at,
                text: n.to_string(),
                colour: EDGE_NUMBER,
                depth_test: true,
            });
            edges.push(n);
        }
    }
    Ok(
        json!({"faces": faces, "edges": edges, "face_points": face_at, "edge_points": edge_at,
        "note": "Faces in orange, edges in blue. The lists are what was asked for: a number is not drawn when its face or edge is hidden from this side."}),
    )
}

pub(super) struct Picture {
    json: Value,
    png: Vec<u8>,
    /// The camera the picture was drawn with (view.pick finds what is under its pixels).
    pub(super) camera: Camera,
}

pub(super) fn picture(session: &mut Session, i: &RenderInput) -> Result<Picture, CommandError> {
    let (doc, built) = rebuilt(session, i.doc.as_deref())?;
    let (towards_eye, up, view_name) = direction(i)?;
    // drawn in the colours of the window's view when a window shows one (its look and mode)
    let palette = session.ext::<LookLink>().get().view;
    let mut scene = Scene::default();

    let mut drawn = Vec::new();
    let mut drawn_at = Vec::new();
    for (n, body) in built.bodies.iter().filter(|b| b.valid()).enumerate() {
        if i.bodies
            .as_ref()
            .is_some_and(|names| !names.contains(&body.name))
        {
            continue;
        }
        let shape = match &i.section {
            Some(s) => match cut_open(&body.shape, s)? {
                Some(c) => c,
                None => continue,
            },
            None => body.shape.clone(),
        };
        add_shape(
            &mut scene,
            &shape,
            BODY_COLOURS[n % BODY_COLOURS.len()],
            i.edges,
            palette,
        )?;
        drawn.push(body.name.clone());
        drawn_at.push(n);
    }
    for m in &built.meshes {
        if i.bodies.as_ref().is_none_or(|n| n.contains(&m.name))
            && add_mesh(&mut scene, m, i.section.as_ref())
        {
            drawn.push(m.name.clone());
        }
    }
    if let Some(names) = &i.bodies
        && drawn.is_empty()
        && i.section.is_none()
    {
        let have: Vec<String> = built
            .bodies
            .iter()
            .filter(|b| b.valid())
            .map(|b| b.name.clone())
            .chain(built.meshes.iter().map(|m| m.name.clone()))
            .collect();
        return Err(CommandError::new(
            "unknown_body",
            format!("The part has none of the bodies {}.", names.join(", ")),
        )
        .with_hint(format!("The bodies are: {}.", have.join(", "))));
    }
    let numbered = number_parts(&mut scene, &built, &drawn_at, i)?;
    let show_sketches = i.sketches.unwrap_or(drawn.is_empty());
    if show_sketches {
        let (_, entry) = session.entry(Some(&doc))?;
        let suppressed: Vec<i64> = features(&entry.doc.model)
            .iter()
            .filter(|f| {
                f.get("suppressed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
            .map(super::state::feature_id)
            .collect();
        for (id, sketch) in &built.sketches {
            if !suppressed.contains(id) {
                sketch_lines(&mut scene, sketch, 2.0);
            }
        }
    }

    let display = session.ext::<super::view_display::DisplayLink>().get();
    finish(
        scene,
        drawn,
        numbered,
        i,
        towards_eye,
        up,
        view_name,
        palette,
        display,
    )
}

/// Frame the scene, draw the axes, render and describe the picture.
#[allow(clippy::too_many_arguments)]
fn finish(
    mut scene: Scene,
    drawn: Vec<String>,
    numbered: Value,
    i: &RenderInput,
    towards_eye: [f64; 3],
    up: [f64; 3],
    view_name: String,
    palette: Option<ViewPalette>,
    display: sf_render::display::DisplaySettings,
) -> Result<Picture, CommandError> {
    let Some(mut bounds) = scene.bounds() else {
        return Err(CommandError::new(
            "nothing_to_draw",
            "There is nothing to draw: there are no bodies, and no sketches to show.",
        )
        .with_hint("Add a feature first, or ask for `sketches: true` if the part has sketches."));
    };
    if i.axes {
        // from the origin, as long as a third of the model; the picture takes them in
        let size = (0..3)
            .map(|k| bounds.1[k] - bounds.0[k])
            .fold(0.0_f64, f64::max)
            .max(10.0)
            * 0.35;
        for (axis, colour) in [
            ([1.0, 0.0, 0.0], [220, 50, 50]),
            ([0.0, 1.0, 0.0], [40, 170, 60]),
            ([0.0, 0.0, 1.0], [50, 80, 230]),
        ] {
            let end = axis.map(|c| c * size);
            scene.lines.push(Polyline {
                points: vec![[0.0; 3], end],
                colour,
                width: 2.0,
            });
            for (k, e) in end.iter().enumerate() {
                bounds.0[k] = bounds.0[k].min(*e).min(0.0);
                bounds.1[k] = bounds.1[k].max(*e).max(0.0);
            }
        }
    }

    if display.shadows {
        // the picture takes the shadow in too, so it is not cut off at the edge
        let shadow = sf_render::display::extras(&scene.triangles, bounds, &display).shadow;
        for p in shadow.iter().flat_map(|t| t.p.iter()) {
            for k in 0..3 {
                bounds.0[k] = bounds.0[k].min(p[k]);
                bounds.1[k] = bounds.1[k].max(p[k]);
            }
        }
    }
    let perspective = i.perspective || display.perspective;
    let projection = if perspective {
        Projection::Perspective {
            fov_deg: display.fov_deg,
        }
    } else {
        Projection::Orthographic
    };
    let aspect = f64::from(i.width.max(1)) / f64::from(i.height.max(1));
    let camera = fit_camera(bounds, towards_eye, up, projection, aspect, 1.15);
    let mut options = Options {
        width: i.width,
        height: i.height,
        ..Options::default()
    };
    if let Some(p) = palette {
        // the window's ground: a gradient from its top colour to its bottom one
        options.background = p.top;
        options.background_bottom = Some(p.bottom);
    }
    if let Some((top, bottom)) = display.sky.backdrop() {
        options.background = top;
        options.background_bottom = Some(bottom);
    }
    let (image, dressing) = sf_render::display::render_dressed(&scene, &camera, &options, &display)
        .map_err(render_error)?;
    let png = encode_png(&image).map_err(render_error)?;
    let json = json!({
        "display": super::view_display::describe(&display, dressing.note.as_deref()),
        "image": {"mime": "image/png", "width": image.width, "height": image.height,
                  "data_base64": base64::engine::general_purpose::STANDARD.encode(&png)},
        "view": view_name,
        "projection": if perspective { "perspective" } else { "orthographic" },
        "bodies_drawn": drawn,
        "triangles": scene.triangles.len(),
        "bounds": {"min": bounds.0, "max": bounds.1},
        "section": i.section.as_ref().map(|s| json!({"axis": format!("{:?}", s.axis).to_lowercase(), "position": s.position, "keep": format!("{:?}", s.keep).to_lowercase()})),
        "axes": "X red, Y green, Z blue",
        "numbered": numbered,
        "colours": if palette.is_some() { "the window's look" } else { "the default" },
    });
    Ok(Picture { json, png, camera })
}

/// A picture of bodies that already stand where they are to be seen, each with its name:
/// what an assembly is drawn from. Each body gets its own colour, in order. `bodies` of the
/// input picks some by name, `section` cuts them, and numbers on faces and edges, which
/// belong to a part's own lists, are refused.
pub fn render_placed(
    bodies: &[(String, Shape)],
    i: &RenderInput,
) -> Result<(Value, Vec<u8>), CommandError> {
    placed_picture(
        bodies,
        i,
        None,
        sf_render::display::DisplaySettings::default(),
    )
}

/// [`render_placed`] in the colours of the window's view when a window shows one (its look and
/// mode), as `view.render` draws a part: what `assembly.render` and `cam.render` give an agent.
pub fn render_placed_in(
    session: &mut Session,
    bodies: &[(String, Shape)],
    i: &RenderInput,
) -> Result<(Value, Vec<u8>), CommandError> {
    let palette = session.ext::<LookLink>().get().view;
    let display = session.ext::<super::view_display::DisplayLink>().get();
    placed_picture(bodies, i, palette, display)
}

fn placed_picture(
    bodies: &[(String, Shape)],
    i: &RenderInput,
    palette: Option<ViewPalette>,
    display: sf_render::display::DisplaySettings,
) -> Result<(Value, Vec<u8>), CommandError> {
    if i.label_faces.is_some() || i.label_edges.is_some() {
        return Err(invalid(
            "label_faces and label_edges are for a part: number the faces of one part, not of an assembly.",
        ));
    }
    let (towards_eye, up, view_name) = direction(i)?;
    let mut scene = Scene::default();
    let mut drawn = Vec::new();
    for (n, (name, shape)) in bodies.iter().enumerate() {
        if i.bodies.as_ref().is_some_and(|names| !names.contains(name)) {
            continue;
        }
        let shape = match &i.section {
            Some(s) => match cut_open(shape, s)? {
                Some(c) => c,
                None => continue,
            },
            None => shape.clone(),
        };
        add_shape(
            &mut scene,
            &shape,
            BODY_COLOURS[n % BODY_COLOURS.len()],
            i.edges,
            palette,
        )?;
        drawn.push(name.clone());
    }
    if let Some(names) = &i.bodies
        && drawn.is_empty()
        && i.section.is_none()
    {
        let have: Vec<&str> = bodies.iter().map(|(n, _)| n.as_str()).collect();
        return Err(CommandError::new(
            "unknown_body",
            format!("There is none of {} to draw.", names.join(", ")),
        )
        .with_hint(format!("What can be drawn: {}.", have.join(", "))));
    }
    let p = finish(
        scene,
        drawn,
        Value::Null,
        i,
        towards_eye,
        up,
        view_name,
        palette,
        display,
    )?;
    Ok((p.json, p.png))
}

/// The bodies of a part as they stand now, each with its name: what a window draws.
pub fn part_bodies(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<(String, Shape)>, CommandError> {
    let (_, built) = rebuilt(session, doc)?;
    Ok(built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| (b.name.clone(), b.shape.clone()))
        .collect())
}

fn render_command(session: &mut Session, i: RenderInput) -> CommandResult {
    Ok(Output::new(picture(session, &i)?.json))
}

fn save_command(session: &mut Session, i: SaveInput) -> CommandResult {
    let target = {
        let mut p = session.resolve_path(&i.path, true)?;
        if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("png")) {
            let mut s = p.into_os_string();
            s.push(".png");
            p = s.into();
        }
        p
    };
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let r = RenderInput {
        doc: i.doc,
        view: i.view,
        azimuth_deg: i.azimuth_deg,
        elevation_deg: i.elevation_deg,
        width: i.width,
        height: i.height,
        perspective: i.perspective,
        bodies: i.bodies,
        edges: i.edges,
        sketches: i.sketches,
        axes: i.axes,
        section: i.section,
        label_faces: i.label_faces,
        label_edges: i.label_edges,
    };
    let pic = picture(session, &r)?;
    std::fs::write(&target, &pic.png).map_err(|e| {
        CommandError::new(
            "file_error",
            format!("could not write {}: {e}", target.display()),
        )
    })?;
    let mut v = pic.json;
    v["image"].as_object_mut().map(|m| m.remove("data_base64"));
    v["path"] = json!(target.display().to_string());
    v["bytes"] = json!(pic.png.len());
    Ok(Output::new(v))
}

// ------------------------------------------------------------------ the sketch

/// The point halfway along a polyline, by length.
fn halfway<const N: usize>(points: &[[f64; N]]) -> Option<[f64; N]> {
    let dist =
        |a: &[f64; N], b: &[f64; N]| (0..N).map(|k| (b[k] - a[k]).powi(2)).sum::<f64>().sqrt();
    let total: f64 = points.windows(2).map(|w| dist(&w[0], &w[1])).sum();
    if points.len() < 2 || total <= 0.0 {
        return points.first().copied();
    }
    let mut left = total / 2.0;
    for w in points.windows(2) {
        let len = dist(&w[0], &w[1]);
        if left <= len && len > 0.0 {
            let t = left / len;
            return Some(std::array::from_fn(|k| w[0][k] + (w[1][k] - w[0][k]) * t));
        }
        left -= len;
    }
    points.last().copied()
}

/// A step of 1, 2 or 5 times a power of ten, giving at least `lines` lines across `extent`.
fn grid_step(extent: f64, lines: f64) -> f64 {
    let raw = (extent / lines).max(1e-9);
    let pow = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * pow)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * pow)
}

const REGION_FILLS: [[u8; 3]; 6] = [
    [190, 214, 250],
    [250, 214, 170],
    [196, 236, 200],
    [240, 200, 226],
    [236, 236, 170],
    [190, 232, 240],
];

fn sketch_picture(session: &mut Session, i: &SketchRenderInput) -> Result<Value, CommandError> {
    let (doc, built) = rebuilt(session, i.doc.as_deref())?;
    let (_, entry) = session.entry(Some(&doc))?;
    let list = features(&entry.doc.model);
    let at = find(list, &i.sketch)?;
    if feature_type(&list[at]) != "sketch" {
        return Err(CommandError::new(
            "not_a_sketch",
            format!("`{}` is not a sketch.", i.sketch),
        ));
    }
    let id = super::state::feature_id(&list[at]);
    let Some(sketch) = built.sketches.get(&id) else {
        return Err(CommandError::new(
            "not_built",
            format!("Sketch {id} did not build, so it cannot be drawn."),
        )
        .with_hint("It may be suppressed, or its plane may not exist; see part.rebuild."));
    };
    let plane = &sketch.plane;
    let mut scene = Scene::default();

    // the extent in sketch coordinates, with the origin always in view
    let [mut u0, mut v0, mut u1, mut v1] = sketch.bounds();
    if sketch.points.is_empty() {
        (u0, v0, u1, v1) = (-10.0, -10.0, 10.0, 10.0);
    }
    (u0, v0, u1, v1) = (u0.min(0.0), v0.min(0.0), u1.max(0.0), v1.max(0.0));
    let (w, h) = ((u1 - u0).max(1e-3), (v1 - v0).max(1e-3));
    let step = grid_step(w.max(h), 8.0);
    let at3 = |u: f64, v: f64| plane.to_3d(u, v);

    let (pad_u, pad_v) = (w * 0.12 + step, h * 0.12 + step);
    if i.grid {
        let mut u = ((u0 - pad_u) / step).floor() * step;
        while u <= u1 + pad_u {
            scene.lines.push(Polyline {
                points: vec![at3(u, v0 - pad_v), at3(u, v1 + pad_v)],
                colour: [214, 218, 226],
                width: 1.0,
            });
            u += step;
        }
        let mut v = ((v0 - pad_v) / step).floor() * step;
        while v <= v1 + pad_v {
            scene.lines.push(Polyline {
                points: vec![at3(u0 - pad_u, v), at3(u1 + pad_u, v)],
                colour: [214, 218, 226],
                width: 1.0,
            });
            v += step;
        }
        scene.lines.push(Polyline {
            points: vec![at3(u0 - pad_u, 0.0), at3(u1 + pad_u, 0.0)],
            colour: [220, 50, 50],
            width: 1.5,
        });
        scene.lines.push(Polyline {
            points: vec![at3(0.0, v0 - pad_v), at3(0.0, v1 + pad_v)],
            colour: [40, 170, 60],
            width: 1.5,
        });
    }

    let mut region_count = 0;
    if i.regions {
        let regions = sf_profile::sketch_regions(sketch);
        region_count = regions.len();
        for (n, r) in regions.iter().enumerate() {
            let fill = REGION_FILLS[n % REGION_FILLS.len()];
            if let Ok(m) = mesh::mesh_data(&r.face, None) {
                for face in m.faces.iter().flatten() {
                    for t in face.triangles() {
                        scene.triangles.push(Triangle {
                            p: t,
                            n: [plane.normal; 3],
                            colour: fill,
                        });
                    }
                }
            }
            scene.labels.push(Label {
                at: at3(r.centre[0], r.centre[1]),
                text: n.to_string(),
                colour: [230, 110, 0],
                depth_test: false,
            });
        }
    }
    sketch_lines(&mut scene, sketch, 2.0);
    for p in sketch.points.values() {
        let colour = if p.origin {
            [40, 160, 60]
        } else if p.fixed {
            [200, 30, 30]
        } else {
            [30, 34, 44]
        };
        scene.markers.push(Marker {
            at: at3(p.x, p.y),
            colour,
            radius: 3.0,
        });
        if i.labels && !p.origin {
            scene.labels.push(Label {
                at: at3(p.x, p.y),
                text: p.id.to_string(),
                colour: [30, 60, 200],
                depth_test: false,
            });
        }
    }
    if i.labels {
        for eid in sketch.entities.keys() {
            // a curve's number sits halfway along it, so it is not on top of an end point's
            if let Some(mid) = halfway(&sketch.entity_polyline(*eid, 64)) {
                scene.labels.push(Label {
                    at: at3(mid[0], mid[1]),
                    text: eid.to_string(),
                    colour: [10, 110, 50],
                    depth_test: false,
                });
            }
        }
    }

    // frame exactly the area the grid covers, looking square onto the plane
    let corners = [at3(u0 - pad_u, v0 - pad_v), at3(u1 + pad_u, v1 + pad_v)];
    let bounds = {
        let mut lo = corners[0];
        let mut hi = corners[0];
        for c in [
            at3(u0 - pad_u, v1 + pad_v),
            at3(u1 + pad_u, v0 - pad_v),
            corners[1],
        ] {
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        (lo, hi)
    };
    let up = plane.ydir();
    let aspect = f64::from(i.width.max(1)) / f64::from(i.height.max(1));
    let camera: Camera = fit_camera(
        bounds,
        plane.normal,
        up,
        Projection::Orthographic,
        aspect,
        1.0,
    );
    let options = Options {
        width: i.width,
        height: i.height,
        label_scale: 3,
        ..Options::default()
    };
    let image = render(&scene, &camera, &options).map_err(render_error)?;
    let png = encode_png(&image).map_err(render_error)?;
    Ok(json!({
        "image": {"mime": "image/png", "width": image.width, "height": image.height,
                  "data_base64": base64::engine::general_purpose::STANDARD.encode(&png)},
        "sketch": id,
        "plane": plane.name,
        "grid_mm": step,
        "shown": {"u": [u0 - pad_u, u1 + pad_u], "v": [v0 - pad_v, v1 + pad_v]},
        "closed_regions": region_count,
        "legend": {
            "red dot": "fixed point", "green dot": "the origin", "dark dot": "free point",
            "blue number": "point id", "dark green number": "line, circle, arc or spline id",
            "orange number": "closed region number (for `regions`)", "grey line": "construction geometry",
            "red / green axis": "the sketch's X / Y",
        },
    }))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "view.render", CommandKind::Read,
        "Draw the part and return a PNG picture to look at. Choose a standard view (iso, front, back, left, right, top, bottom) or give azimuth and elevation, the size, perspective or parallel, which bodies, and whether to show edges and sketches. A `section` cuts the part open. The X, Y and Z axes are drawn from the origin in red, green and blue. The answer also gives the bounding box and what was drawn.",
        render_command);
    r.add(MODULE, "view.save_image", CommandKind::Session,
        "Draw the part as view.render does and save the PNG to a file inside the project folder, for a person to look at.",
        save_command);
    r.add(MODULE, "sketch.render", CommandKind::Read,
        "Draw a sketch square-on as a PNG: its lines, circles and arcs, a grid with the X axis (red) and Y axis (green), and the numbers you need to constrain it: points (blue), curves (dark green) and closed regions (orange, in colour, to pick with `regions`). The answer says the grid spacing and the area shown.",
        |s: &mut Session, i: SketchRenderInput| {
            part_id(s, i.doc.as_deref())?;
            Ok(Output::new(sketch_picture(s, &i)?))
        });
    r.mark_writes_files("view.save_image");
}

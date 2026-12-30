//! Where the sculpts of a document are kept, and the helpers every command shares.
//!
//! A document keeps its sculpts in one extra member of the project file, `extra/sculpt.json`
//! (the document's `extra` map, which `.sforge` already writes and reads): the list of named
//! sculpts, each in its document form (frame, resolution, layers with their strokes). Because
//! it sits inside the document, undo and redo carry it, a save writes it, and a file without
//! the member simply has no sculpts.
//!
//! In memory the member is kept as the typed [`Store`] (see `sf_core::extra`): a command reads
//! and changes the typed store, and the JSON is made from it only when something asks for the
//! JSON (a save). A store read from a file is parsed once, by the first command that looks at
//! it. The copies of the document an undo step keeps share the store until it changes.

use crate::export::Mesh;
use crate::frame::{BoxFrame, CylinderFrame, FrameSpec, SphereFrame};
use crate::rig::{Rig, rig_of};
use crate::{Document as Sculpt, Layer, StretchMode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::model::Document as Doc;
use sf_core::session::Session;
use std::sync::Arc;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "sculpt.json";

/// The newest layout of the member this build reads and writes.
pub const STORE_VERSION: u32 = 1;

/// The finest skin a command will make: 96 cells along a box edge is already over 55,000
/// points, and every edit walks them all.
pub const MAX_RESOLUTION: u32 = 96;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub sculpt: Sculpt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Store {
    pub version: u32,
    pub sculpts: Vec<Entry>,
}

impl Default for Store {
    fn default() -> Self {
        Store {
            version: STORE_VERSION,
            sculpts: Vec::new(),
        }
    }
}

fn bad_data(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_sculpt_data",
        format!("The sculpt data of this document cannot be read: {detail}"),
    )
    .with_hint(
        "The member `extra/sculpt.json` of the file is damaged or was written by a newer version.",
    )
}

impl Store {
    /// The sculpts a document holds (none when it has no member), shared with the document:
    /// nothing is copied or parsed again.
    pub fn shared(doc: &Doc) -> Result<Arc<Store>, CommandError> {
        let Some(read) = doc.extra.typed::<Store>(MEMBER) else {
            return Ok(Arc::new(Store::default()));
        };
        let store = read.map_err(bad_data)?;
        store.check()?;
        Ok(store)
    }

    /// The sculpts a document holds (none when it has no member), as a copy to change.
    pub fn read(doc: &Doc) -> Result<Store, CommandError> {
        Store::shared(doc).map(Arc::unwrap_or_clone)
    }

    fn check(&self) -> Result<(), CommandError> {
        if self.version > STORE_VERSION {
            return Err(bad_data(format!(
                "version {} is newer than {STORE_VERSION}",
                self.version
            )));
        }
        for e in &self.sculpts {
            if e.sculpt.n == 0 {
                return Err(bad_data(format!("sculpt `{}` has resolution zero", e.name)));
            }
        }
        Ok(())
    }

    /// Put the sculpts back; a document without any has no member at all.
    pub fn write(&self, doc: &mut Doc) -> Result<(), CommandError> {
        self.clone().put(doc)
    }

    /// As `write`, without a copy.
    pub fn put(self, doc: &mut Doc) -> Result<(), CommandError> {
        if self.sculpts.is_empty() {
            doc.extra.shift_remove(MEMBER);
            return Ok(());
        }
        doc.extra.insert_typed(MEMBER.to_owned(), self);
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        self.sculpts.iter().map(|e| e.name.clone()).collect()
    }

    /// The sculpt called `name`, or the only one when no name is given.
    pub fn find(&self, name: Option<&str>) -> Result<usize, CommandError> {
        match name {
            Some(n) => self
                .sculpts
                .iter()
                .position(|e| e.name == n)
                .ok_or_else(|| {
                    CommandError::new(
                        "unknown_sculpt",
                        format!("There is no sculpt called `{n}`."),
                    )
                    .with_hint(if self.sculpts.is_empty() {
                        "This document has no sculpts. Make one with sculpt.create.".to_owned()
                    } else {
                        format!("Sculpts: {}.", self.names().join(", "))
                    })
                }),
            None => match self.sculpts.len() {
                0 => Err(
                    CommandError::new("no_sculpt", "This document has no sculpt.")
                        .with_hint("Make one with sculpt.create."),
                ),
                1 => Ok(0),
                _ => Err(CommandError::new(
                    "ambiguous_sculpt",
                    "The document has more than one sculpt, so `sculpt` must say which.",
                )
                .with_hint(format!("Sculpts: {}.", self.names().join(", ")))),
            },
        }
    }
}

/// Change one sculpt of a document. The change is part of the command's undo step, and an error
/// from `f` leaves the document as it was (the session puts it back).
pub fn edit<R>(
    s: &mut Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
    f: impl FnOnce(&mut Entry) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    let d = s.document_mut(doc)?;
    let at = Store::shared(d)?.find(sculpt)?;
    // the store is changed where it is kept: the copies of the document (the state before the
    // command, the undo steps) keep the version they share
    let store = d
        .extra
        .typed_mut::<Store>(MEMBER)
        .ok_or_else(|| bad_data("the sculpts went while they were changed"))?
        .map_err(bad_data)?;
    f(&mut store.sculpts[at])
}

/// The frame and skin of one sculpt: made from the document for a box, cylinder or sphere, and
/// from the body (rebuilt by the part engine, or taken from the cache) for a sculpt on a body.
pub fn rig_for(
    s: &mut Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
) -> Result<Rig, CommandError> {
    let id = s.resolve(doc)?;
    let (name, light) = {
        let (_, entry) = s.entry(Some(&id))?;
        let store = Store::shared(&entry.doc)?;
        let at = store.find(sculpt)?;
        let e = &store.sculpts[at];
        (e.name.clone(), without_layers(&e.sculpt))
    };
    rig_of(s, &id, &name, &light)
}

/// A sculpt without its layers (what a rig is made from), made without copying the layers.
fn without_layers(sc: &Sculpt) -> Sculpt {
    Sculpt {
        version: sc.version,
        frame: sc.frame,
        n: sc.n,
        layers: Vec::new(),
        brep: sc.brep.clone(),
        rest: sc.rest,
    }
}

/// The rig of an entry already read from a document.
pub fn rig_of_entry(s: &mut Session, doc: &str, e: &Entry) -> Result<Rig, CommandError> {
    rig_of(s, doc, &e.name, &without_layers(&e.sculpt))
}

/// As `edit`, with the rig of the sculpt. On a body the offsets whose place has gone are
/// marked loose first (and those whose place came back are attached again).
pub fn edit_rig<R>(
    s: &mut Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
    f: impl FnOnce(&mut Entry, &Rig) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    let rig = rig_for(s, doc, sculpt)?;
    edit_on(s, doc, sculpt, &rig, f)
}

/// As `edit_rig`, with a rig the caller has made already.
pub fn edit_on<R>(
    s: &mut Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
    rig: &Rig,
    f: impl FnOnce(&mut Entry, &Rig) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    edit(s, doc, sculpt, |e| {
        if rig.is_body() {
            for l in &mut e.sculpt.layers {
                l.update_loose(&rig.skin, &*rig.frame);
            }
        }
        f(e, rig)
    })
}

/// Look at one sculpt of a document without changing anything.
pub fn look<R>(
    s: &Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
    f: impl FnOnce(&Entry) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    let (_, entry) = s.entry(doc)?;
    let store = Store::shared(&entry.doc)?;
    let at = store.find(sculpt)?;
    f(&store.sculpts[at])
}

/// The index of the layer called `name`.
pub fn layer_index(sc: &Sculpt, name: &str) -> Result<usize, CommandError> {
    sc.layers
        .iter()
        .position(|l| l.name == name)
        .ok_or_else(|| {
            CommandError::new(
                "unknown_layer",
                format!("There is no layer called `{name}`."),
            )
            .with_hint(if sc.layers.is_empty() {
                "This sculpt has no layers. Add one with sculpt.layer_add.".to_owned()
            } else {
                format!("Layers: {}.", layer_names(sc).join(", "))
            })
        })
}

pub fn layer_names(sc: &Sculpt) -> Vec<String> {
    sc.layers.iter().map(|l| l.name.clone()).collect()
}

/// The layers a command acts on: the one named, or all of them.
pub fn layer_targets(sc: &Sculpt, layer: Option<&str>) -> Result<Vec<usize>, CommandError> {
    match layer {
        Some(n) => Ok(vec![layer_index(sc, n)?]),
        None => Ok((0..sc.layers.len()).collect()),
    }
}

/// A layer name must be something and must not be taken.
pub fn check_new_layer_name(sc: &Sculpt, name: &str) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(CommandError::new(
            "invalid_input",
            "The layer name is empty.",
        ));
    }
    if sc.layers.iter().any(|l| l.name == name) {
        return Err(CommandError::new(
            "layer_exists",
            format!("A layer called `{name}` already exists."),
        )
        .with_hint(format!("Layers: {}.", layer_names(sc).join(", "))));
    }
    Ok(())
}

pub fn mode_name(m: StretchMode) -> &'static str {
    match m {
        StretchMode::AbsoluteDepth => "keep_depth",
        StretchMode::Proportional => "keep_proportions",
        StretchMode::Free => "free",
    }
}

/// The evaluated shape as a plain mesh: the points of every anchor whose place exists, the
/// triangles whose corners all exist, outward wound.
pub fn mesh_of(sc: &Sculpt, rig: &Rig) -> Mesh {
    let skin = &rig.skin;
    let points = sc.evaluate_on(rig);
    let tris = skin.live_triangles(&*rig.frame);
    let mut map = vec![u32::MAX; points.len()];
    let mut kept = Vec::new();
    let mut out = Vec::with_capacity(tris.len());
    for t in tris {
        let mut n = [0u32; 3];
        for (k, &i) in t.iter().enumerate() {
            let slot = &mut map[i as usize];
            if *slot == u32::MAX {
                *slot = kept.len() as u32;
                kept.push(points[i as usize]);
            }
            n[k] = *slot;
        }
        out.push(n);
    }
    Mesh::new(kept, out)
}

/// The frame in the words of the commands.
pub fn frame_json(sc: &Sculpt) -> Value {
    match &sc.frame {
        FrameSpec::Box(f) => json!({
            "shape": "box", "width": f.size[0], "depth": f.size[1], "height": f.size[2],
            "removed_faces": removed_faces(f),
        }),
        FrameSpec::Cylinder(f) => json!({
            "shape": "cylinder", "radius": f.radius, "height": f.height,
            "removed_faces": removed_cylinder(f),
        }),
        FrameSpec::Sphere(f) => json!({"shape": "sphere", "radius": f.radius, "removed_faces": []}),
        FrameSpec::Brep(f) => json!({
            "shape": "body", "body": sc.brep.as_ref().map(|b| b.body.clone()),
            "edge_mm": f.edge_mm,
            "faces": sc.brep.as_ref().map_or(0, |b| b.faces.len()),
        }),
    }
}

pub const BOX_FACES: [&str; 6] = ["min_x", "max_x", "min_y", "max_y", "min_z", "max_z"];
pub const CYLINDER_FACES: [&str; 3] = ["side", "top", "bottom"];

fn removed_faces(f: &BoxFrame) -> Vec<&'static str> {
    (0..6)
        .filter(|&i| f.removed[i])
        .map(|i| BOX_FACES[i])
        .collect()
}

fn removed_cylinder(f: &CylinderFrame) -> Vec<&'static str> {
    (0..3)
        .filter(|&i| f.removed[i])
        .map(|i| CYLINDER_FACES[i])
        .collect()
}

/// How a layer is told to a caller.
pub fn layer_json(l: &Layer, rig: &Rig) -> Value {
    let mut v = json!({
        "name": l.name, "mode": mode_name(l.mode), "weight": l.weight, "visible": l.visible,
        "offsets": l.offset_count(), "strokes": l.strokes().len(),
        "loose": l.loose_on(&rig.skin, &*rig.frame).len(),
    });
    // only a layer with a mask says so (the number of points whose mask is not 1)
    if l.masked_count() > 0 {
        v["masked"] = json!(l.masked_count());
    }
    v
}

/// The short description of a sculpt every answer carries.
pub fn summary(name: &str, sc: &Sculpt, rig: &Rig) -> Value {
    let mesh = mesh_of(sc, rig);
    summary_of(name, sc, rig, mesh.triangles.len(), mesh.signed_volume())
}

/// As `summary`, with the number of triangles and the volume already known (a brush command
/// keeps them up to date, see `live`).
pub fn summary_of(name: &str, sc: &Sculpt, rig: &Rig, triangles: usize, volume: f64) -> Value {
    let mut out = json!({
        "sculpt": name,
        "frame": frame_json(sc),
        "resolution": sc.n,
        "anchors": rig.skin.len(),
        "triangles": triangles,
        "volume": volume,
        "layers": sc.layers.iter().map(|l| layer_json(l, rig)).collect::<Vec<_>>(),
    });
    // a skin over bodies that touch is one skin over their union: say which bodies it covers
    let covers = rig.frame.covers();
    if !covers.is_empty() {
        out["covers"] = json!(covers);
    }
    let not_fused = rig.frame.not_fused();
    if !not_fused.is_empty() {
        out["not_fused"] = json!(not_fused);
    }
    out
}

/// A number that must be above zero and finite.
pub fn positive(what: &str, v: f64) -> Result<f64, CommandError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(CommandError::new(
            "invalid_input",
            format!("`{what}` must be a number above zero, not {v}."),
        ))
    }
}

pub fn finite3(what: &str, v: [f64; 3]) -> Result<[f64; 3], CommandError> {
    if v.iter().all(|x| x.is_finite()) {
        Ok(v)
    } else {
        Err(CommandError::new(
            "invalid_input",
            format!("`{what}` must be three finite numbers."),
        ))
    }
}

pub fn resolution(n: u32) -> Result<u32, CommandError> {
    if (1..=MAX_RESOLUTION).contains(&n) {
        Ok(n)
    } else {
        Err(CommandError::new(
            "invalid_input",
            format!("`resolution` must be from 1 to {MAX_RESOLUTION}, not {n}."),
        )
        .with_hint("The resolution is the number of cells along an edge of a box, or along the height of a cylinder."))
    }
}

/// Whether a parameter is a place on the surface of the frame.
pub fn on_surface(frame: &FrameSpec, p: [f64; 3]) -> bool {
    let tol = 1e-9;
    let inside = |x: f64| (-tol..=1.0 + tol).contains(&x);
    let coords = if matches!(frame, FrameSpec::Brep(_)) {
        &p[1..]
    } else {
        &p[..]
    };
    if !coords.iter().all(|&x| inside(x)) {
        return false;
    }
    let at = |x: f64, edge: f64| (x - edge).abs() <= tol;
    match frame {
        FrameSpec::Box(_) => p.iter().any(|&x| at(x, 0.0) || at(x, 1.0)),
        FrameSpec::Cylinder(_) => at(p[2], 1.0) || at(p[1], 0.0) || at(p[1], 1.0),
        FrameSpec::Sphere(_) => at(p[2], 1.0),
        // the face number is a whole number; the rig says whether the face exists
        FrameSpec::Brep(_) => p[0] >= 0.0 && (p[0] - p[0].round()).abs() <= tol,
    }
}

/// What to say when a parameter is not on the surface.
pub fn surface_error(frame: &FrameSpec, p: [f64; 3]) -> CommandError {
    let how = match frame {
        FrameSpec::Box(_) => {
            "each of the three numbers from 0 to 1, and at least one of them 0 or 1"
        }
        FrameSpec::Cylinder(_) => {
            "[turn, height, radius] from 0 to 1, with radius 1 on the side or height 0 or 1 on a cap"
        }
        FrameSpec::Sphere(_) => "[turn, latitude, 1] with turn and latitude from 0 to 1",
        FrameSpec::Brep(_) => "[face number, u, v] with u and v from 0 to 1 on that face",
    };
    CommandError::new(
        "not_on_surface",
        format!("{p:?} is not a place on the surface of the frame."),
    )
    .with_hint(format!("For this frame `centre` is {how}. Or give a world `point`, which is moved to the nearest surface place."))
}

/// The place a command means, from a parameter `centre` or a world `point`.
pub fn place(
    sc: &Sculpt,
    rig: &Rig,
    centre: Option<[f64; 3]>,
    point: Option<[f64; 3]>,
) -> Result<[f64; 3], CommandError> {
    let frame = &sc.frame;
    match (centre, point) {
        (Some(_), Some(_)) => Err(CommandError::new(
            "invalid_input",
            "Give `centre` or `point`, not both.",
        )),
        (Some(c), None) => {
            finite3("centre", c)?;
            if on_surface(frame, c) && rig.frame.exists_at(c) {
                Ok(c)
            } else {
                Err(surface_error(frame, c))
            }
        }
        (None, Some(p)) => {
            // the point is on the shape as it is seen: a part pulled away from the frame is
            // found where it came from (see `pick`)
            let q =
                crate::pick::frame_place(&rig.skin, &*rig.frame, &sc.layers, finite3("point", p)?);
            if rig.frame.exists_at(q) {
                Ok(q)
            } else {
                Err(CommandError::new(
                    "not_on_surface",
                    "No place of the frame lies near that point (the frame has no surface left).",
                ))
            }
        }
        (None, None) => Err(CommandError::new(
            "invalid_input",
            "Say where: `centre` (a place on the frame in its parameters) or `point` (a world point).",
        )),
    }
}

/// The frame of a kind from sizes (each optional, those that do not apply must be left out).
pub fn frame_from(
    shape: &str,
    width: Option<f64>,
    depth: Option<f64>,
    height: Option<f64>,
    radius: Option<f64>,
) -> Result<FrameSpec, CommandError> {
    let need = |what: &str, v: Option<f64>| {
        v.ok_or_else(|| CommandError::new("invalid_input", format!("A {shape} needs `{what}`.")))
            .and_then(|v| positive(what, v))
    };
    let refuse = |what: &str, v: Option<f64>| {
        if v.is_some() {
            Err(CommandError::new(
                "invalid_input",
                format!("`{what}` does not apply to a {shape}."),
            ))
        } else {
            Ok(())
        }
    };
    match shape {
        "box" => {
            refuse("radius", radius)?;
            Ok(FrameSpec::Box(BoxFrame::new(
                need("width", width)?,
                need("depth", depth)?,
                need("height", height)?,
            )))
        }
        "cylinder" => {
            refuse("width", width)?;
            refuse("depth", depth)?;
            Ok(FrameSpec::Cylinder(CylinderFrame::new(
                need("radius", radius)?,
                need("height", height)?,
            )))
        }
        _ => {
            refuse("width", width)?;
            refuse("depth", depth)?;
            refuse("height", height)?;
            Ok(FrameSpec::Sphere(SphereFrame::new(need("radius", radius)?)))
        }
    }
}

/// The names of the faces a frame has.
pub fn faces_of(frame: &FrameSpec) -> &'static [&'static str] {
    match frame {
        FrameSpec::Box(_) => &BOX_FACES,
        FrameSpec::Cylinder(_) => &CYLINDER_FACES,
        FrameSpec::Sphere(_) | FrameSpec::Brep(_) => &[],
    }
}

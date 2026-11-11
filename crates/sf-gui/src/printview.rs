//! The 3D view of the Print tab (F16, preview): with "Show on plate" ticked the bodies are drawn
//! where `print.get` says they stand on the plate (turned, dropped, moved) and in the display
//! colour of their filament slot. A body that has colour regions or an interface is drawn as the
//! solids it is cut into (`print.region_preview`), each in the colour of its own slot.
//!
//! Only the picture changes. The solids drawn for a cut body have no face numbers of the part, so
//! faces are picked in the modelled view (the box is unticked); the window says so.

use serde_json::Value;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::Body;

use crate::docs::Doc;
use crate::explodeui::{M34, moved};

/// Where one body stands and how it is coloured.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateBody {
    pub name: String,
    pub matrix: M34,
    pub colour: [u8; 3],
    pub include: bool,
}

/// One solid of a cut body.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatePart {
    pub body: String,
    pub name: String,
    pub colour: [u8; 3],
    pub faces: Vec<FaceMesh>,
}

/// What one cavity kind took out of a body, in plate coordinates (for the x-ray view).
#[derive(Debug, Clone, PartialEq)]
pub struct CavitySolid {
    pub body: String,
    pub kind: String,
    pub faces: Vec<FaceMesh>,
}

/// What the view needs to draw the plate.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlateView {
    pub bodies: Vec<PlateBody>,
    pub parts: Vec<PlatePart>,
    pub cavity_solids: Vec<CavitySolid>,
    /// The print bed (from the plate of `print.get`); drawn when the Print tab is in front.
    pub bed: Option<crate::printbed::Bed>,
}

/// The numbers of the bodies the cut view adds (the cap, the cavity solids).
pub const CUTS_BODY: u32 = 0x7A00_0000;

/// Bodies from this number up are the view's own (supports, overhang, the cut view), not the
/// printed object's.
const SHAPES_FROM: u32 = 0x7000_0000;

/// The colour of the cut face in the section view, and of the cavity solids in the x-ray view.
pub const CAP_COLOUR: [u8; 3] = [244, 204, 120];
pub const XRAY_COLOUR: [u8; 3] = [0, 200, 220];

/// How the printed object is cut open to show its cavities ("Show cuts").
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CutsMode {
    /// Cut across Z at this height over the plate (mm): the cut face is drawn as a cap, the
    /// cavities are dark gaps in it.
    Section(f64),
    /// The body see-through, the cavity solids solid inside it.
    Xray,
}

/// Something of the print recipe drawn with the bodies: a support (as `print.support_list`
/// makes it) or the overhang of a body. Its triangles are in the body's coordinates as modelled.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The number of the drawn body (see `printsupport::SUPPORT_BODY`).
    pub id: u32,
    /// The body it belongs to.
    pub body: String,
    pub name: String,
    /// Its colour on the plate, and as modelled (a lighter ghost of it).
    pub colour: [u8; 3],
    pub ghost: [u8; 3],
    /// Corner positions (x, y, z in a row) and corner indices (three per triangle).
    pub positions: Vec<f64>,
    pub indices: Vec<u32>,
    /// Drawn this far out along each triangle's normal (an overhang lies on the model's face).
    pub lift: f64,
}

/// The state the document keeps for the plate view.
#[derive(Default)]
pub struct PlateState {
    /// The bodies as modelled, kept while the plate or a shape is shown.
    pub modelled: Option<Vec<Body>>,
    pub view: Option<PlateView>,
    /// The supports and the overhang drawn with the bodies.
    pub shapes: Vec<Shape>,
    /// The cut view of the printed object, if on.
    pub cuts: Option<CutsMode>,
    /// The Print tab is in front: the bed is drawn with the plate.
    pub bed_on: bool,
    /// The layer preview (printlayers.rs): its state and the cut it makes in the picture.
    pub layers_ui: crate::printlayers::LayersState,
    pub layer_view: Option<crate::printlayers::LayerView>,
    tag: u64,
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn colour(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    [b(0), b(2), b(4)]
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(num).collect())
        .unwrap_or_default()
}

fn mesh_faces(v: &Value) -> Vec<FaceMesh> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|f| FaceMesh {
            deflection: 0.0,
            positions: floats(&f["positions"]),
            normals: floats(&f["normals"]),
            indices: floats(&f["indices"]).iter().map(|&i| i as u32).collect(),
        })
        .collect()
}

/// The view from the answers of `print.get` (`state`) and `print.region_preview` (`parts`).
pub fn view_from(state: &Value, parts: Option<&Value>) -> PlateView {
    let mut v = PlateView {
        bed: crate::printbed::Bed::from_json(&state["plate"]),
        ..PlateView::default()
    };
    for b in state["bodies"].as_array().into_iter().flatten() {
        let Some(name) = b["body"].as_str() else {
            continue;
        };
        if b.get("translation").is_none() {
            // not on the plate: nothing is drawn for it
            v.bodies.push(PlateBody {
                name: name.to_owned(),
                matrix: [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
                colour: [200, 200, 200],
                include: false,
            });
            continue;
        }
        let r = &b["rotation"];
        let t = &b["translation"];
        // the body is drawn at its print scale (the scale is about the model origin, before the
        // turn)
        let k = b["scale"].as_f64().unwrap_or(1.0);
        let mut m = [[0.0; 4]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, c) in row.iter_mut().take(3).enumerate() {
                *c = num(&r[i][j]) * k;
            }
            row[3] = num(&t[i]);
        }
        v.bodies.push(PlateBody {
            name: name.to_owned(),
            matrix: m,
            colour: colour(b["colour"].as_str().unwrap_or("#D9D9D9")),
            include: b["include"] != serde_json::json!(false),
        });
    }
    for c in parts
        .and_then(|p| p["cavity_solids"].as_array())
        .into_iter()
        .flatten()
    {
        v.cavity_solids.push(CavitySolid {
            body: c["body"].as_str().unwrap_or("").to_owned(),
            kind: c["kind"].as_str().unwrap_or("").to_owned(),
            faces: mesh_faces(&c["faces"]),
        });
    }
    for p in parts
        .and_then(|p| p["parts"].as_array())
        .into_iter()
        .flatten()
    {
        let faces = mesh_faces(&p["faces"]);
        v.parts.push(PlatePart {
            body: p["body"].as_str().unwrap_or("").to_owned(),
            name: p["name"].as_str().unwrap_or("").to_owned(),
            colour: colour(p["colour"].as_str().unwrap_or("#D9D9D9")),
            faces,
        });
    }
    v
}

/// The bodies as drawn on the plate: every body of `modelled` that is on the plate, moved and
/// coloured; a cut body as its solids.
pub fn build(modelled: &[Body], v: &PlateView, tag: u64) -> Vec<Body> {
    let mut out = Vec::new();
    let mut next_id = modelled.iter().map(|b| b.id).max().unwrap_or(0) + 1000;
    for b in modelled {
        let Some(pb) = v.bodies.iter().find(|p| p.name == b.name) else {
            out.push(b.clone());
            continue;
        };
        if !pb.include {
            continue;
        }
        let cut: Vec<&PlatePart> = v.parts.iter().filter(|p| p.body == b.name).collect();
        if cut.is_empty() {
            let mut m = moved(b, &pb.matrix, b.revision ^ tag);
            m.colour = pb.colour;
            m.surface = None;
            m.face_surfaces.clear();
            out.push(m);
        } else {
            for p in cut {
                let whole = Body {
                    id: next_id,
                    name: p.name.clone(),
                    colour: p.colour,
                    revision: tag ^ u64::from(next_id),
                    faces: p.faces.iter().cloned().map(Some).collect(),
                    edges: Vec::new(),
                    surface: None,
                    face_surfaces: Default::default(),
                };
                next_id += 1;
                out.push(moved(&whole, &pb.matrix, whole.revision));
            }
        }
    }
    out
}

/// The cut face of the bodies at height `z` (all in plate coordinates): the triangles of the
/// cross-section, found by cutting every triangle with the plane and filling what the segments
/// enclose with the even-odd rule, so a cavity that the plane runs through is a hole in it. The
/// section is drawn at `z` itself, facing up. `None` when the plane meets nothing.
pub fn cap_faces(bodies: &[Body], z: f64) -> Option<FaceMesh> {
    // segments of the plane with the triangles; a vertex at or over the plane counts as over, so
    // a flat face lying exactly in it makes no segment and the two sides agree on every edge
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for b in bodies {
        for f in b.faces.iter().flatten() {
            let p = |k: u32| {
                let o = k as usize * 3;
                [f.positions[o], f.positions[o + 1], f.positions[o + 2]]
            };
            for t in f.indices.as_chunks::<3>().0 {
                let v = [p(t[0]), p(t[1]), p(t[2])];
                let over: Vec<bool> = v.iter().map(|q| q[2] >= z).collect();
                let n_over = over.iter().filter(|o| **o).count();
                if n_over == 0 || n_over == 3 {
                    continue;
                }
                // the two edges that cross; the crossing is worked out from the endpoint that
                // sorts first, so neighbouring triangles get the same bits
                let mut pts: Vec<[f64; 2]> = Vec::with_capacity(2);
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    if over[i] == over[j] {
                        continue;
                    }
                    let (a, c) = if v[i].partial_cmp(&v[j]) == Some(std::cmp::Ordering::Less) {
                        (v[i], v[j])
                    } else {
                        (v[j], v[i])
                    };
                    let u = (z - a[2]) / (c[2] - a[2]);
                    pts.push([a[0] + u * (c[0] - a[0]), a[1] + u * (c[1] - a[1])]);
                }
                if pts.len() == 2 {
                    segs.push((pts[0], pts[1]));
                }
            }
        }
    }
    if segs.is_empty() {
        return None;
    }
    // scanline: between two neighbouring heights no two edges cross, so the edges sorted by x
    // pair up (in, out, in, out) into trapezoids
    let mut ys: Vec<f64> = segs.iter().flat_map(|s| [s.0[1], s.1[1]]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let mut edges: Vec<(f64, f64, f64, f64)> = segs
        .iter()
        .filter(|s| (s.0[1] - s.1[1]).abs() >= 1e-7)
        .map(|s| {
            if s.0[1] < s.1[1] {
                (s.0[0], s.0[1], s.1[0], s.1[1])
            } else {
                (s.1[0], s.1[1], s.0[0], s.0[1])
            }
        })
        .collect();
    edges.sort_by(|a, b| a.1.total_cmp(&b.1));
    let at = |e: &(f64, f64, f64, f64), y: f64| e.0 + (y - e.1) / (e.3 - e.1) * (e.2 - e.0);
    let mut positions: Vec<f64> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut active: Vec<usize> = Vec::new();
    let mut next = 0;
    for w in ys.windows(2) {
        let (y0, y1) = (w[0], w[1]);
        if y1 - y0 < 1e-7 {
            continue;
        }
        let mid = 0.5 * (y0 + y1);
        while next < edges.len() && edges[next].1 <= y0 + 1e-7 {
            active.push(next);
            next += 1;
        }
        active.retain(|&k| edges[k].3 >= y1 - 1e-7);
        let mut row: Vec<usize> = active.clone();
        row.sort_by(|&a, &b| at(&edges[a], mid).total_cmp(&at(&edges[b], mid)));
        for pair in row.as_chunks::<2>().0 {
            let (l, r) = (&edges[pair[0]], &edges[pair[1]]);
            let base = (positions.len() / 3) as u32;
            for (x, y) in [
                (at(l, y0), y0),
                (at(r, y0), y0),
                (at(r, y1), y1),
                (at(l, y1), y1),
            ] {
                positions.extend([x, y, z]);
            }
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    if indices.is_empty() {
        return None;
    }
    let normals = positions
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|_| [0.0, 0.0, 1.0])
        .collect();
    Some(FaceMesh {
        deflection: 0.0,
        positions,
        normals,
        indices,
    })
}

/// A shape as a body of the view: flat-shaded triangles, moved by `matrix` (plate) or as
/// modelled (`None`).
pub fn shape_body(s: &Shape, matrix: Option<&M34>, revision: u64) -> Body {
    let at = |k: u32| {
        let o = k as usize * 3;
        [
            s.positions.get(o).copied().unwrap_or(0.0),
            s.positions.get(o + 1).copied().unwrap_or(0.0),
            s.positions.get(o + 2).copied().unwrap_or(0.0),
        ]
    };
    let turn = |p: [f64; 3], with_t: bool| match matrix {
        None => p,
        Some(m) => [0, 1, 2].map(|i| {
            m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + if with_t { m[i][3] } else { 0.0 }
        }),
    };
    let mut positions = Vec::with_capacity(s.indices.len() * 3);
    let mut normals = Vec::with_capacity(s.indices.len() * 3);
    for t in s.indices.as_chunks::<3>().0 {
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l < 1e-12 {
            continue;
        }
        let n = n.map(|x| x / l);
        for p in [a, b, c] {
            let q = [0, 1, 2].map(|i| p[i] + s.lift * n[i]);
            positions.extend(turn(q, true));
            normals.extend(turn(n, false));
        }
    }
    let count = (positions.len() / 3) as u32;
    Body {
        id: s.id,
        name: s.name.clone(),
        colour: if matrix.is_some() { s.colour } else { s.ghost },
        revision,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions,
            normals,
            indices: (0..count).collect(),
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

/// The box round what is drawn, as `sf_viewport::bounds_of` gives it.
pub type Extents = Option<([f64; 3], [f64; 3])>;

/// Whether what is drawn now reaches out of the box it was framed on (`old`), by more than
/// `ROOM` mm. A body that only moves inside the old box, or a box that only shrinks, does not
/// need the camera moved; one that grows, or goes elsewhere, does. A first box (`old` None)
/// is framed by the first fit and is not counted here.
pub fn outgrown(old: Extents, new: Extents) -> bool {
    const ROOM: f64 = 1e-3;
    match (old, new) {
        (Some((lo, hi)), Some((nlo, nhi))) => {
            (0..3).any(|k| nlo[k] < lo[k] - ROOM || nhi[k] > hi[k] + ROOM)
        }
        _ => false,
    }
}

impl Doc {
    /// Draw these supports and this overhang with the bodies (on the plate when it is shown,
    /// else as modelled); an empty list takes them away.
    pub fn set_print_shapes(&mut self, shapes: Vec<Shape>) {
        if shapes == self.plate.shapes {
            return;
        }
        let before = self.bounds;
        self.plate.shapes = shapes;
        if self.plate.view.is_none() && self.plate.shapes.is_empty() {
            if let Some(b) = self.plate.modelled.take() {
                self.bodies = b;
                self.view_gen += 1;
            }
        } else {
            if self.plate.modelled.is_none() {
                self.plate.modelled = Some(self.bodies.clone());
            }
            self.show_plate();
        }
        self.bounds = sf_viewport::bounds_of(&self.bodies);
        // supports (a raft among them) that reach out of the picture: frame it again
        if self.shown_placed() && outgrown(before, self.bounds) {
            self.fitted = false;
        }
        self.dirty = true;
    }

    /// Draw the plate (`Some`) or the part as modelled (`None`). When the plate was already
    /// drawn and the bodies now reach out of the box the view was framed on (a raft, a lift, a
    /// turn, a move), the view is framed again; an orbit or a zoom changes nothing here.
    pub fn set_plate_view(&mut self, view: Option<PlateView>) {
        let before = self.bounds;
        let was_plate = self.plate.view.is_some();
        let now_plate = view.is_some();
        match view {
            None => {
                self.plate.view = None;
                if self.plate.shapes.is_empty() {
                    if let Some(b) = self.plate.modelled.take() {
                        self.bodies = b;
                        self.view_gen += 1;
                    }
                } else {
                    self.show_plate();
                }
            }
            Some(v) => {
                if self.plate.modelled.is_none() {
                    self.plate.modelled = Some(self.bodies.clone());
                }
                self.plate.view = Some(v);
                self.show_plate();
            }
        }
        self.bounds = sf_viewport::bounds_of(&self.bodies);
        if was_plate && now_plate && outgrown(before, self.bounds) {
            self.fitted = false;
        }
        self.dirty = true;
    }

    /// Show the printed object cut open (`Some`) or plain (`None`). The section is the view's
    /// own cut across Z, set a hair above the cut face so the face itself is not clipped.
    pub fn set_print_cuts(&mut self, mode: Option<CutsMode>) {
        if mode == self.plate.cuts {
            return;
        }
        let had_section = matches!(self.plate.cuts, Some(CutsMode::Section(_)));
        self.plate.cuts = mode;
        match mode {
            Some(CutsMode::Section(z)) => {
                self.section = Some(sf_viewport::Section {
                    axis: 2,
                    position: z + 0.01,
                    keep_below: true,
                });
            }
            _ if had_section => self.section = None,
            _ => {}
        }
        if self.plate.view.is_some() {
            self.show_plate();
            self.bounds = sf_viewport::bounds_of(&self.bodies);
        }
        self.dirty = true;
    }

    /// Whether the placed bodies (or supports on them) are drawn instead of the part as modelled.
    fn shown_placed(&self) -> bool {
        self.plate.view.is_some() || !self.plate.shapes.is_empty()
    }

    pub(crate) fn show_plate(&mut self) {
        let Some(base) = &self.plate.modelled else {
            return;
        };
        self.plate.tag += 1;
        let tag = self.plate.tag << 40;
        let mut bodies = match &self.plate.view {
            Some(v) => build(base, v, tag),
            None => base.clone(),
        };
        for s in &self.plate.shapes {
            let revision = tag ^ u64::from(s.id);
            match &self.plate.view {
                Some(v) => {
                    // on the plate: moved with its body, and only when the body is on it
                    if let Some(pb) = v.bodies.iter().find(|p| p.name == s.body && p.include) {
                        bodies.push(shape_body(s, Some(&pb.matrix), revision));
                    }
                }
                None => bodies.push(shape_body(s, None, revision)),
            }
        }
        // the cut view of the printed object
        // (the layer preview puts the cut view away)
        let cuts = self.plate.cuts.filter(|_| self.plate.layer_view.is_none());
        if let (Some(mode), Some(v)) = (cuts, &self.plate.view) {
            let mut id = CUTS_BODY;
            let mut extra: Vec<Body> = Vec::new();
            let plain = |name: &str, colour: [u8; 3], faces: Vec<FaceMesh>, id: u32| Body {
                id,
                name: name.to_owned(),
                colour,
                revision: tag ^ u64::from(id),
                faces: faces.into_iter().map(Some).collect(),
                edges: Vec::new(),
                surface: None,
                face_surfaces: Default::default(),
            };
            match mode {
                CutsMode::Section(z) => {
                    // the cut face in a light colour, the body darker: the gaps in the cut face
                    // are the body's dark insides
                    if let Some(cap) = cap_faces(&bodies, z) {
                        extra.push(plain("Cut face", CAP_COLOUR, vec![cap], id));
                    }
                    for b in &mut bodies {
                        if b.id < SHAPES_FROM {
                            b.colour = b.colour.map(|c| (u16::from(c) * 55 / 100) as u8);
                        }
                    }
                }
                CutsMode::Xray => {
                    for b in &mut bodies {
                        if b.id < SHAPES_FROM {
                            b.surface = Some(sf_viewport::Surface {
                                opacity: 0.2,
                                ..Default::default()
                            });
                        }
                    }
                    for c in &v.cavity_solids {
                        if v.bodies.iter().any(|p| p.name == c.body && p.include) {
                            id += 1;
                            extra.push(plain(&c.body, XRAY_COLOUR, c.faces.clone(), id));
                        }
                    }
                }
            }
            bodies.extend(extra);
        }
        // the layer preview: solid under the layer, its cut face, a ghost above
        if let (Some(lv), Some(_)) = (self.plate.layer_view, &self.plate.view) {
            bodies = crate::printlayers::layered(bodies, &lv, tag);
        }
        // the bed, when the Print tab is in front
        if self.plate.bed_on
            && let Some(bed) = self.plate.view.as_ref().and_then(|v| v.bed.as_ref())
        {
            bodies.extend(crate::printbed::bodies(bed, tag));
        }
        self.bodies = bodies;
        self.view_gen += 1;
    }

    /// Draw the bed with the plate (`true`: the Print tab is in front) or not. The view is framed
    /// again, on the bed and the bodies, or on the bodies alone.
    pub fn set_bed_on(&mut self, on: bool) {
        if self.plate.bed_on == on {
            return;
        }
        self.plate.bed_on = on;
        if self.plate.view.is_some() {
            self.show_plate();
            self.bounds = sf_viewport::bounds_of(&self.bodies);
            self.fitted = false;
            self.dirty = true;
        }
    }

    /// Whether the bed is in the picture now.
    pub fn bed_shown(&self) -> bool {
        self.plate.bed_on && self.plate.view.as_ref().is_some_and(|v| v.bed.is_some())
    }

    /// A new scene from the session replaced the bodies: draw the plate and the shapes again if
    /// they are shown.
    pub fn reapply_plate(&mut self) {
        if self.plate.view.is_some() || !self.plate.shapes.is_empty() {
            self.plate.modelled = Some(self.bodies.clone());
            self.show_plate();
        }
    }

    /// A feature dialog's preview (bodies as modelled) moved into the frame the view draws now:
    /// on the plate, each body where its namesake stands, and a body the plate does not know (a
    /// new one, like the halves of a mould) where the first body on the plate stands, so that it
    /// stays round the part it was made from. As modelled when the plate is not drawn. Without
    /// this the preview lands where the part is modelled, out of the picture framed on the plate,
    /// and the view looks empty.
    pub fn placed_preview(&self, bodies: Vec<Body>, tag: u64) -> Vec<Body> {
        let Some(v) = self.plate.view.as_ref() else {
            return bodies;
        };
        let first = v.bodies.iter().find(|p| p.include).map(|p| p.matrix);
        bodies
            .into_iter()
            .map(|b| {
                let m = v
                    .bodies
                    .iter()
                    .find(|p| p.name == b.name && p.include)
                    .map(|p| p.matrix)
                    .or(first);
                match m {
                    Some(m) => moved(&b, &m, b.revision ^ tag),
                    None => b,
                }
            })
            .collect()
    }

    /// Whether the plate is drawn instead of the part as modelled.
    pub fn on_plate(&self) -> bool {
        self.plate.view.is_some()
    }
}

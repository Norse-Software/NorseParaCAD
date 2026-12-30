//! The documents the spike shows: a part (the bucket), an assembly (the excavator) and a
//! tree of 1000 nodes for the speed of the tree view.

use std::collections::HashSet;
use std::path::Path;

use serde_json::json;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_viewport::{Body, Element, OrbitCamera};

/// A body, and a face or edge of it when one is meant.
pub type Sel = (u32, Option<Element>);

/// What a preview is coloured.
pub const PREVIEW_COLOUR: [u8; 3] = [236, 150, 52];

/// The preview of a mould split: the cavity half (see-through, this opaque) and the core half.
pub const MOULD_CAVITY_COLOUR: [u8; 3] = [70, 130, 210];
pub const MOULD_CAVITY_OPACITY: f32 = 0.3;
pub const MOULD_CORE_COLOUR: [u8; 3] = [80, 165, 90];

pub const PALETTE: [[u8; 3]; 6] = [
    [214, 164, 40],
    [60, 140, 200],
    [90, 170, 90],
    [190, 80, 120],
    [150, 150, 60],
    [120, 90, 190],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Part,
    Assembly,
    Stress,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: u32,
    pub depth: u32,
    pub label: String,
    pub icon: &'static str,
    pub body: Option<u32>,
    pub has_children: bool,
    /// The feature it stands for, as its place in the list of features.
    pub feature: Option<usize>,
    /// The mark at the end of what is built (the end of the part, or where it is rolled back to).
    pub end_mark: bool,
}

pub struct Doc {
    pub title: String,
    pub kind: Kind,
    pub bodies: Vec<Body>,
    /// How an exploded view moves each part from where it is assembled (empty: not exploded).
    pub explosion: Vec<(String, crate::explodeui::M34)>,
    /// The parts as the session builds them, kept while a view is shown pulled apart.
    pub assembled: Option<Vec<Body>>,
    explosions: u64,
    /// Bumped whenever the bodies are replaced here, not by the session (the plate view, the
    /// pulled-apart view), so the 3D view sends the new bodies to the card.
    pub view_gen: u64,
    /// The Print tab's plate view (see `printview.rs`).
    pub plate: crate::printview::PlateState,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    /// The tree flattened in order, with depth.
    pub nodes: Vec<Node>,
    pub expanded: HashSet<u32>,
    /// The selection that counts most: the one clicked last (a mate, an appearance and the
    /// properties take this one).
    pub selected: Option<Sel>,
    /// Everything selected, with `selected` last. When `selected` is not in it (it was set on its
    /// own), `selected` alone is the selection: see [`Doc::selected_set`].
    pub selection: Vec<Sel>,
    pub hovered: Option<Sel>,
    pub hidden: HashSet<u32>,
    pub camera: OrbitCamera,
    pub fitted: bool,
    /// The camera the program framed the view with and the view's size then, while nobody has
    /// moved it since: when the view's size changes (the window settles after a new tab's first
    /// picture, the person resizes it) such a camera is framed again for the new size. A camera
    /// that was turned, zoomed or set by a button is left alone. The box it was framed round is
    /// kept too: when the model grows out of it while nobody has moved the camera (a part made
    /// from the catalogue whose full scene arrives after the first frame, a body an agent adds
    /// while the tab is open), it is framed again, however little it grew (`autofit.rs`).
    pub auto_fit: Option<crate::autofit::Framed>,
    /// The model became much bigger or smaller with the last scene (`apply_scene`): the view
    /// decides whether to frame it again (`autofit::after_change`: always for a camera the
    /// program framed, for one the person moved only when the model runs out of the view).
    pub changed_much: bool,
    pub dirty: bool,
    pub comment: String,
    /// Counts up each time a scene from the session replaced the bodies.
    pub scene_gen: u64,
    /// The part as a feature being made would leave it, shown in place of the real one until the
    /// person says yes or no.
    pub preview: Option<Vec<Body>>,
    /// A cutting sheet: the stock, the parts on it and the toolpath.
    pub cam: Option<sf_cam::commands::Picture>,
    /// The sheet as the window being filled in would leave it.
    pub cam_preview: Option<sf_cam::commands::Picture>,
    /// A drawing as a view or a note being made would leave it.
    pub drawing_preview: Option<sf_bridge::DrawingInfo>,
    /// A drawing's sheets, views and notes, and its active sheet as things to draw.
    pub drawing: Option<sf_bridge::DrawingInfo>,
    /// An assembly's components and constraints, as the session lists them.
    pub assembly: Option<sf_bridge::AssemblyInfo>,
    /// Counts previews, so the card can tell a new one from the one it has.
    pub preview_gen: u64,
    /// The session holds this document: the buttons work on it, and what the session says it is
    /// replaces what is drawn.
    pub session: bool,
    /// The session's id for it (`doc1`), once the session has said.
    pub id: Option<String>,
    /// What the session says kind of document it is (a drawing or a cutting sheet is shown as a
    /// part until their own windows exist).
    pub session_kind: Option<sf_core::model::DocKind>,
    /// The file it came from or was last saved to.
    pub path: Option<String>,
    /// There are changes that are not saved.
    pub modified: bool,
    /// Where it is in its life (`Draft`, `In review`, `Released`).
    pub state: String,
    /// Edits are refused.
    pub read_only: bool,
    /// Its number among the documents that have no file yet, of its kind (Part1, Part2).
    pub untitled: usize,
    /// A part's features, as the session lists them.
    pub features: Vec<sf_bridge::FeatureRow>,
    /// How many of them are built, when the part is rolled back.
    pub rollback: Option<usize>,
    /// The document's parameters.
    pub params: Vec<sf_bridge::Param>,
    /// What the part is made of and how it looks.
    pub material: String,
    pub density: f64,
    pub appearance: String,
    /// The feature picked in the tree.
    pub selected_feature: Option<i64>,
    /// The cut through the model that is shown, if any.
    pub section: Option<sf_viewport::Section>,
    /// The planes after the first, the caps and what is left whole (`sectionstyleui`).
    pub cut_more: crate::sectionstyleui::CutMore,
    /// The points of the measurement being made: none, one, or two.
    pub measure: Vec<[f64; 3]>,
    /// What the measurement being made picked (a corner, an edge, a face) and what it came to.
    pub measured: crate::measureui::Measured,
    /// The unit the document shows its lengths in (`document.set_units`).
    pub units: sf_core::units::LengthUnit,
    /// The unit it shows its angles in (the second part of the document's `units`).
    pub angle: sf_core::units::AngleUnit,
    /// The sculpts of the part: the skins the view shows in place of the bodies they hang on.
    pub sculpts: Vec<sf_bridge::sculpt::SculptView>,
    /// The crease passes of the skins, kept from one scene to the next (a scene after a brush
    /// stroke works out only what moved).
    pub skins: crate::sculptview::SkinCache,
    /// Finished sketches drawn dashed in the 3D view, and the eyes of the tree.
    pub sketch3d: crate::sketch3d::Sketch3d,
}

impl Doc {
    /// The units the document shows its values in.
    pub fn system(&self) -> sf_core::units::UnitSystem {
        sf_core::units::UnitSystem::new(self.units, self.angle)
    }

    /// The title with what matters about the document's life: its state when it is past Draft
    /// and a note when edits are refused.
    pub fn tagged(&self) -> String {
        let mut t = self.title.clone();
        if !self.state.is_empty() && self.state != "Draft" {
            t.push_str(&format!(" - {}", self.state));
        }
        if self.read_only {
            t.push_str(" (read-only)");
        }
        t
    }

    /// What the Home page says about an open document: its state when past Draft, and whether
    /// edits are refused. Empty for an ordinary draft.
    pub fn life_tag(&self) -> String {
        let mut parts = Vec::new();
        if !self.state.is_empty() && self.state != "Draft" {
            parts.push(self.state.clone());
        }
        if self.read_only {
            parts.push("read-only".to_owned());
        }
        parts.join(", ")
    }

    /// The text of the document's tab.
    pub fn label(&self) -> String {
        if self.modified {
            format!("{} (unsaved)", self.tagged())
        } else {
            self.tagged()
        }
    }

    pub fn new(title: &str, kind: Kind, bodies: Vec<Body>, nodes: Vec<Node>) -> Doc {
        let expanded = nodes
            .iter()
            .filter(|n| n.has_children)
            .map(|n| n.id)
            .collect();
        Doc {
            title: title.to_owned(),
            kind,
            explosion: Vec::new(),
            assembled: None,
            explosions: 0,
            view_gen: 0,
            bounds: sf_viewport::bounds_of(&bodies),
            bodies,
            plate: Default::default(),
            nodes,
            expanded,
            selected: None,
            selection: Vec::new(),
            hovered: None,
            hidden: HashSet::new(),
            camera: OrbitCamera::default(),
            fitted: false,
            auto_fit: None,
            changed_much: false,
            dirty: true,
            comment: String::new(),
            scene_gen: 0,
            preview: None,
            drawing_preview: None,
            cam: None,
            cam_preview: None,
            drawing: None,
            assembly: None,
            preview_gen: 0,
            session: false,
            id: None,
            session_kind: None,
            path: None,
            modified: false,
            state: "Draft".to_owned(),
            read_only: false,
            untitled: 0,
            features: Vec::new(),
            rollback: None,
            params: Vec::new(),
            material: String::new(),
            density: 0.0,
            appearance: String::new(),
            selected_feature: None,
            section: None,
            cut_more: Default::default(),
            measure: Vec::new(),
            measured: Default::default(),
            units: Default::default(),
            angle: Default::default(),
            sculpts: Vec::new(),
            skins: Default::default(),
            sketch3d: crate::sketch3d::Sketch3d::default(),
        }
    }

    /// Show the parts pulled apart as `moves` says, or assembled again when it is empty.
    pub fn set_explosion(&mut self, moves: Vec<(String, crate::explodeui::M34)>) {
        if moves.is_empty() {
            if let Some(b) = self.assembled.take() {
                self.bodies = b;
            }
            self.explosion.clear();
            self.view_gen += 1;
        } else {
            if self.assembled.is_none() {
                self.assembled = Some(self.bodies.clone());
            }
            self.explosion = moves;
            self.show_explosion();
        }
        self.dirty = true;
    }

    fn show_explosion(&mut self) {
        let Some(base) = &self.assembled else {
            return;
        };
        self.explosions += 1;
        self.view_gen += 1;
        let tag = self.explosions << 32;
        self.bodies = base
            .iter()
            .map(
                |b| match self.explosion.iter().find(|(n, _)| *n == b.name) {
                    Some((_, m)) => crate::explodeui::moved(b, m, b.revision ^ tag),
                    None => b.clone(),
                },
            )
            .collect();
    }

    /// What the session says the document is now.
    pub fn apply_scene(&mut self, scene: sf_bridge::Scene) {
        let radius = |b: Option<([f64; 3], [f64; 3])>| {
            b.map_or(0.0, |(lo, hi)| {
                (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt()
            })
        };
        let before = radius(self.bounds);
        // where the selected faces and edges are now, to tell after the rebuild whether the same
        // number still names the same face (a part that changed numbers its faces anew)
        let marks: Vec<(Sel, Option<[f64; 3]>)> = self
            .selected
            .iter()
            .chain(&self.selection)
            .map(|s| (*s, self.point_of(*s)))
            .collect();
        self.kind = if scene.kind == sf_core::model::DocKind::Assembly {
            Kind::Assembly
        } else {
            Kind::Part
        };
        // (the meshes of the skin bodies are written again into the next scene's skins)
        self.skins.recycle(&mut self.bodies);
        self.bodies = scene.bodies;
        self.sculpts = scene.sculpts;
        let given = sf_core::materials::colour_of(&scene.material, &scene.appearance);
        crate::sculptview::show_skins_kept(&mut self.bodies, &self.sculpts, given, &mut self.skins);
        self.reapply_plate();
        // a view that is shown pulled apart stays so when the session builds again
        if !self.explosion.is_empty() {
            self.assembled = Some(self.bodies.clone());
            self.show_explosion();
        } else {
            self.assembled = None;
        }
        self.bounds = sf_viewport::bounds_of(&self.bodies);
        // the model became much bigger or smaller: see all of it again
        let after = radius(self.bounds);
        if before == 0.0 || (after > before * 1.15 || after < before * 0.6) {
            self.changed_much = true;
        }
        let root = self
            .title
            .trim_end_matches(".pdat")
            .trim_end_matches(".adat")
            .to_owned();
        self.assembly = scene.assembly.map(|b| *b);
        self.drawing = scene.drawing.map(|b| *b);
        self.cam = scene.cam.map(|b| *b);
        self.features = scene.features;
        self.rollback = scene.rollback;
        self.params = scene.params;
        self.material = scene.material;
        self.density = scene.density;
        self.appearance = scene.appearance;
        if scene.kind == sf_core::model::DocKind::Part && self.session {
            self.nodes = feature_nodes(&root, &self.features, self.rollback);
            // (a part with no body yet is drawn with its origin planes: they are not hidden)
            if self.bodies.is_empty() {
                for n in self
                    .nodes
                    .iter_mut()
                    .filter(|n| n.icon == "plane" && n.depth == 2)
                {
                    n.label = n.label.trim_end_matches(" (hidden)").to_owned();
                }
            }
            let names: Vec<&str> = self.sculpts.iter().map(|s| s.name.as_str()).collect();
            add_sculpt_nodes(&mut self.nodes, &names);
        } else {
            self.nodes = assembly_nodes(&root, &self.bodies);
        }
        if let Some(f) = self.selected_feature
            && !self.features.iter().any(|r| r.id == f)
        {
            self.selected_feature = None;
        }
        self.expanded = self
            .nodes
            .iter()
            .filter(|n| n.has_children)
            .map(|n| n.id)
            .collect();
        if let Some((b, _)) = self.selected
            && self.body(b).is_none()
        {
            self.selected = None;
        }
        let bodies: HashSet<u32> = self.bodies.iter().map(|b| b.id).collect();
        self.selection.retain(|(b, _)| bodies.contains(b));
        // a face or edge whose number now names another one is let go (a sketch started on the
        // "selected" face went onto a side face after the part changed: real window, round 32)
        let moved: Vec<Sel> = marks
            .into_iter()
            .filter(|(s, was)| {
                s.1.is_some()
                    && match (was, self.point_of(*s)) {
                        (Some(a), Some(b)) => (0..3).any(|k| (a[k] - b[k]).abs() > 1e-6),
                        _ => true,
                    }
            })
            .map(|(s, _)| s)
            .collect();
        if self.selected.is_some_and(|s| moved.contains(&s)) {
            self.selected = None;
        }
        self.selection.retain(|s| !moved.contains(s));
        self.hovered = None;
        self.scene_gen += 1;
        self.dirty = true;
    }

    /// What a measurement of two points comes to: the distance and the steps along x, y and z.
    pub fn measurement(&self) -> Option<(f64, [f64; 3])> {
        let [a, b] = [*self.measure.first()?, *self.measure.get(1)?];
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        Some(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(), d))
    }

    /// Show these bodies in place of the real ones (tinted, so they are not taken for them).
    pub fn set_preview(&mut self, mut bodies: Vec<Body>) {
        for b in &mut bodies {
            b.colour = PREVIEW_COLOUR;
        }
        self.show_preview(bodies);
    }

    /// The preview of a mould split: the core half solid in its colour, the cavity half
    /// see-through (`MOULD_CAVITY_OPACITY`) so that the part and the core's pin inside it show,
    /// and the part in its own colour. Every other body is coloured as any preview.
    pub fn set_mould_preview(&mut self, mut bodies: Vec<Body>) {
        for b in &mut bodies {
            if b.name.ends_with(" Cavity") {
                b.colour = MOULD_CAVITY_COLOUR;
                b.surface = Some(sf_viewport::Surface {
                    opacity: MOULD_CAVITY_OPACITY,
                    ..Default::default()
                });
                b.face_surfaces.clear();
            } else if b.name.ends_with(" Core") {
                b.colour = MOULD_CORE_COLOUR;
                b.surface = None;
                b.face_surfaces.clear();
            } else if !self.bodies.iter().any(|o| o.name == b.name) {
                b.colour = PREVIEW_COLOUR;
            }
        }
        self.show_preview(bodies);
    }

    fn show_preview(&mut self, bodies: Vec<Body>) {
        self.preview_gen += 1;
        // drawn in the frame the view shows now (on the print plate, where the part stands there);
        // the number keeps a moved body apart from the one as modelled
        let tag = (1 << 62) ^ (self.preview_gen << 40);
        self.preview = Some(self.placed_preview(bodies, tag));
        self.dirty = true;
    }

    /// What the 3D view draws: what the open dialog would make, once it has come back and has
    /// something in it; the part itself in every other case (while the try is in flight, after
    /// it failed, or when it came back with no body), so the view is never blank for want of a
    /// preview.
    pub fn shown_bodies(&self) -> &[Body] {
        match &self.preview {
            Some(p) if !p.is_empty() => p,
            _ => &self.bodies,
        }
    }

    /// The box round what the view shows now: the preview that stands in for the part (a feature
    /// being made, the flat blank of a sheet), else the part.
    pub fn shown_bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        self.preview
            .as_ref()
            .and_then(sf_viewport::bounds_of)
            .or(self.bounds)
    }

    /// The box the near and far planes of the camera must hold: the part and the preview both,
    /// so that neither is cut off by the other's depth.
    pub fn clip_bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        match (
            self.bounds,
            self.preview.as_ref().and_then(sf_viewport::bounds_of),
        ) {
            (Some((a, b)), Some((c, d))) => Some((
                [0, 1, 2].map(|i| a[i].min(c[i])),
                [0, 1, 2].map(|i| b[i].max(d[i])),
            )),
            (a, b) => a.or(b),
        }
    }

    pub fn clear_preview(&mut self) {
        if self.preview.take().is_some() {
            self.dirty = true;
        }
        self.drawing_preview = None;
        self.cam_preview = None;
        self.sketch3d.work_preview = None;
    }

    pub fn set_drawing_preview(&mut self, info: sf_bridge::DrawingInfo) {
        self.drawing_preview = Some(info);
    }

    /// A place on a selected face or edge, to name it to the session by position.
    /// None on a reference mesh: a place on one would be taken for the nearest face of a solid.
    pub fn element_point(&self) -> Option<[f64; 3]> {
        self.selected
            .filter(|(b, _)| !sf_bridge::meshes::is_mesh(*b))
            .and_then(|s| self.point_of(s))
    }

    /// A place on a face or an edge, to name it to the session by position.
    pub fn point_of(&self, (body, el): Sel) -> Option<[f64; 3]> {
        let b = self.body(body)?;
        match el? {
            Element::Face(k) => {
                let m = b.faces.get(k as usize)?.as_ref()?;
                let tri = m.indices.get(..3)?;
                let at = |i: u32| {
                    let o = i as usize * 3;
                    Some([
                        *m.positions.get(o)?,
                        *m.positions.get(o + 1)?,
                        *m.positions.get(o + 2)?,
                    ])
                };
                let (a, b2, c) = (at(tri[0])?, at(tri[1])?, at(tri[2])?);
                Some([
                    (a[0] + b2[0] + c[0]) / 3.0,
                    (a[1] + b2[1] + c[1]) / 3.0,
                    (a[2] + b2[2] + c[2]) / 3.0,
                ])
            }
            Element::Edge(k) => {
                let l = b.edges.get(k as usize)?;
                if l.len() == 2 {
                    Some([
                        (l[0][0] + l[1][0]) / 2.0,
                        (l[0][1] + l[1][1]) / 2.0,
                        (l[0][2] + l[1][2]) / 2.0,
                    ])
                } else {
                    l.get(l.len() / 2).copied()
                }
            }
        }
    }

    /// One line for the log about each selected face, as "Add selected face" sends it: the body,
    /// the face number the pick gave, how many faces the body has, the point sent (the middle of
    /// the face's first triangle), that triangle's normal and how far the normal is from the
    /// vertical (0 for a face the tool looks straight down on, 90 for a side).
    pub fn selected_face_report(&self) -> Vec<String> {
        self.selected_set()
            .into_iter()
            .filter_map(|(body, el)| {
                let Some(Element::Face(k)) = el else {
                    return None;
                };
                let b = self.body(body)?;
                let at = self.point_of((body, el));
                let tilt = b
                    .faces
                    .get(k as usize)
                    .and_then(Option::as_ref)
                    .and_then(|m| {
                        let p = |i: u32| {
                            let o = i as usize * 3;
                            Some([
                                *m.positions.get(o)?,
                                *m.positions.get(o + 1)?,
                                *m.positions.get(o + 2)?,
                            ])
                        };
                        let t = m.indices.get(..3)?;
                        let (a, b2, c) = (p(t[0])?, p(t[1])?, p(t[2])?);
                        let u = [b2[0] - a[0], b2[1] - a[1], b2[2] - a[2]];
                        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                        let n = [
                            u[1] * v[2] - u[2] * v[1],
                            u[2] * v[0] - u[0] * v[2],
                            u[0] * v[1] - u[1] * v[0],
                        ];
                        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                        (len > 0.0).then(|| {
                            let nz = n[2] / len;
                            (n.map(|x| x / len), nz.abs().clamp(0.0, 1.0).acos().to_degrees())
                        })
                    });
                Some(format!(
                    "add selected face: body {body} ({}) face {k} of {} bodies {} faces, point {at:?}, triangle normal {:?}, tilt from XY {:?} deg, selected {} items",
                    b.name,
                    self.bodies.len(),
                    b.faces.len(),
                    tilt.map(|t| t.0.map(|x| (x * 1000.0).round() / 1000.0)),
                    tilt.map(|t| (t.1 * 10.0).round() / 10.0),
                    self.selected_set().len(),
                ))
            })
            .collect()
    }

    /// Whether an edge is the selection.
    pub fn edge_selected(&self) -> bool {
        matches!(self.selected, Some((_, Some(Element::Edge(_)))))
    }

    /// Whether a face of a solid is the selection.
    pub fn face_selected(&self) -> bool {
        matches!(self.selected, Some((b, Some(Element::Face(_))))
            if !sf_bridge::meshes::is_mesh(b))
    }

    /// The first thing under a ray among the bodies that are shown.
    pub fn ray_point(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<[f64; 3]> {
        sf_viewport::ray_hit(
            self.bodies
                .iter()
                .filter(|b| !self.hidden.contains(&b.id) && !crate::printbed::is_bed(b.id)),
            origin,
            dir,
        )
        .map(|h| h.point)
    }

    /// How near the pointer must be to a corner (in screen pixels) for a measuring click to take
    /// the corner itself.
    pub const SNAP_PX: f64 = 12.0;

    /// A measuring click at pixel `(px, py)` of a view `w` by `h` pixels that hit the model at
    /// `hit`: the end of an edge (a corner) when one is within [`Self::SNAP_PX`] of the pointer
    /// and on the side of the model facing the eye, else the point that was hit. A corner is
    /// exact, so a measured edge gives the length of the edge, not the length between two points
    /// a pixel or two off it.
    pub fn snap_to_corner(&self, hit: [f64; 3], px: f64, py: f64, w: f64, h: f64) -> [f64; 3] {
        let Some((_, _, depth)) = self.camera.project(hit, w, h) else {
            return hit;
        };
        let mut best: Option<(f64, [f64; 3])> = None;
        for b in self.bodies.iter().filter(|b| !self.hidden.contains(&b.id)) {
            for line in &b.edges {
                for end in [line.first(), line.last()].into_iter().flatten() {
                    let Some((x, y, z)) = self.camera.project(*end, w, h) else {
                        continue;
                    };
                    // not a corner on the far side of the model
                    if z > depth + 0.01 * depth.abs() + 1e-6 {
                        continue;
                    }
                    let d = (x - px).hypot(y - py);
                    if d <= Self::SNAP_PX && best.is_none_or(|(e, _)| d < e) {
                        best = Some((d, *end));
                    }
                }
            }
        }
        best.map_or(hit, |(_, p)| p)
    }

    /// Where the cut is when it is first asked for: through the middle of what is shown, across x.
    pub fn default_section(&self) -> Option<sf_viewport::Section> {
        let (lo, hi) = self.bounds?;
        Some(sf_viewport::Section {
            axis: 0,
            position: (lo[0] + hi[0]) / 2.0,
            keep_below: true,
        })
    }

    /// The bodies that are solids: what a feature can work on (not the reference meshes).
    pub fn solids(&self) -> impl Iterator<Item = &Body> {
        self.bodies
            .iter()
            .filter(|b| !sf_bridge::meshes::is_mesh(b.id))
    }

    pub fn body(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.id == id)
    }

    /// The rows the tree shows now: a node is shown when all its parents are open.
    pub fn visible_rows(&self) -> Vec<usize> {
        let mut rows = Vec::with_capacity(self.nodes.len());
        let mut skip_below: Option<u32> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(d) = skip_below {
                if n.depth > d {
                    continue;
                }
                skip_below = None;
            }
            rows.push(i);
            if n.has_children && !self.expanded.contains(&n.id) {
                skip_below = Some(n.depth);
            }
        }
        rows
    }

    pub fn select(&mut self, pick: Option<Sel>) {
        let set: Vec<Sel> = pick.into_iter().collect();
        if self.selected != pick || self.selection != set {
            self.selected = pick;
            self.selection = set;
            self.dirty = true;
        }
    }

    /// Everything selected, the one that counts most last.
    pub fn selected_set(&self) -> Vec<Sel> {
        match self.selected {
            None => Vec::new(),
            Some(p) if self.selection.contains(&p) => self.selection.clone(),
            Some(p) => vec![p],
        }
    }

    /// Make these the selection; the last counts most.
    pub fn select_all(&mut self, set: Vec<Sel>) {
        let mut unique: Vec<Sel> = Vec::with_capacity(set.len());
        for s in set {
            if !unique.contains(&s) {
                unique.push(s);
            }
        }
        self.selected = unique.last().copied();
        self.selection = unique;
        self.dirty = true;
    }

    /// Add a face, an edge or a body to the selection, or take it out when it is in already.
    pub fn toggle_select(&mut self, s: Sel) {
        let mut set = self.selected_set();
        crate::selection::toggle(&mut set, s);
        self.select_all(set);
    }

    /// Places on the selected edges, in the order they were selected.
    pub fn selected_edge_points(&self) -> Vec<[f64; 3]> {
        self.points_where(|e| matches!(e, Element::Edge(_)))
    }

    /// Places on the selected faces, in the order they were selected.
    pub fn selected_face_points(&self) -> Vec<[f64; 3]> {
        self.points_where(|e| matches!(e, Element::Face(_)))
    }

    fn points_where(&self, f: fn(&Element) -> bool) -> Vec<[f64; 3]> {
        self.selected_set()
            .into_iter()
            .filter(|(b, e)| e.as_ref().is_some_and(f) && !sf_bridge::meshes::is_mesh(*b))
            .filter_map(|s| self.point_of(s))
            .collect()
    }

    /// What the view lights up: what is under the pointer, and everything selected (nothing while
    /// a preview is shown).
    pub fn highlights(&self) -> Vec<sf_viewport::Highlight> {
        use sf_viewport::{Highlight, Mark};
        if self.preview.as_ref().is_some_and(|p| !p.is_empty()) {
            return Vec::new();
        }
        let hover = self.hovered.map(|(body, element)| Highlight {
            body,
            element,
            mark: Mark::Hover,
        });
        hover
            .into_iter()
            .chain(
                self.selected_set()
                    .into_iter()
                    .map(|(body, element)| Highlight {
                        body,
                        element,
                        mark: Mark::Selected,
                    }),
            )
            .collect()
    }

    pub fn hover(&mut self, pick: Option<Sel>) {
        // the print bed is a picture, not something to pick
        let pick = pick.filter(|(b, _)| !crate::printbed::is_bed(*b));
        if self.hovered != pick {
            self.hovered = pick;
            self.dirty = true;
        }
    }

    pub fn properties(&self) -> Vec<(String, String)> {
        let mut rows = vec![("Document".to_owned(), self.title.clone())];
        let Some((body, element)) = self.selected else {
            rows.push(("Selection".into(), "nothing selected".into()));
            return rows;
        };
        let Some(b) = self.body(body) else {
            return rows;
        };
        rows.push(("Body".into(), b.name.clone()));
        rows.push((
            "Element".into(),
            match element {
                Some(Element::Face(i)) => format!("Face {i}"),
                Some(Element::Edge(i)) => format!("Edge {i}"),
                None => "whole body".to_owned(),
            },
        ));
        rows.push(("Faces".into(), b.faces.iter().flatten().count().to_string()));
        rows.push(("Edges".into(), b.edges.len().to_string()));
        rows.push(("Triangles".into(), b.triangle_count().to_string()));
        if let Some((lo, hi)) = b.bounds() {
            for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                rows.push((
                    format!("Size {axis}"),
                    sf_core::units::length(hi[i] - lo[i], self.units),
                ));
            }
        }
        rows.extend(crate::meshui::rows(self, body));
        rows.push(("Colour".into(), format!("{:?}", b.colour)));
        rows
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("make folder");
    for e in std::fs::read_dir(from).expect("read folder") {
        let e = e.expect("entry");
        let target = to.join(e.file_name());
        if e.file_type().expect("type").is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).expect("copy");
        }
    }
}

/// The excavator's components as meshed bodies, standing where the assembly puts them.
pub fn excavator_bodies(root: &Path) -> Vec<Body> {
    sf_kernel::init();
    let dir = std::env::temp_dir().join(format!("sf-gui-egui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(
        &root.join("oracle/examples/excavator"),
        &dir.join("excavator"),
    );
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    let opened = r.call(
        &mut s,
        "document.open",
        json!({"path": "excavator/Excavator.adat"}),
    );
    assert_eq!(opened.0["ok"], json!(true), "{}", opened.0);
    let placed = sf_assembly::commands::placed_bodies(&mut s, None).expect("placed bodies");
    let bodies = placed
        .iter()
        .enumerate()
        .map(|(i, (name, shape))| {
            Body::from_shape(i as u32, name, PALETTE[i % PALETTE.len()], 1, shape).expect("mesh")
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    bodies
}

fn assembly_nodes(title: &str, bodies: &[Body]) -> Vec<Node> {
    let mut nodes = vec![Node {
        id: 0,
        depth: 0,
        label: title.to_owned(),
        icon: "assembly",
        body: None,
        has_children: true,
        feature: None,
        end_mark: false,
    }];
    for b in bodies {
        nodes.push(Node {
            id: 1 + b.id,
            depth: 1,
            label: b.name.clone(),
            icon: "box",
            body: Some(b.id),
            has_children: false,
            feature: None,
            end_mark: false,
        });
    }
    nodes
}

/// What a feature of each kind is drawn with in the tree.
fn feature_icon(kind: &str) -> &'static str {
    match kind {
        "primitive" => "box",
        "workplane" => "plane",
        "pattern" => "pattern",
        "move" => "move",
        "import" => "import",
        "code" => "code",
        "sketch" => "sketch",
        "extrude" => "extrude",
        "revolve" => "revolve",
        "sweep" => "sweep",
        "loft" => "loft",
        "hole" => "hole",
        "thread" => "thread",
        "coil" => "coil",
        "fillet" => "fillet",
        "chamfer" => "chamfer",
        "shell" => "shell",
        "draft" => "draft",
        "split" => "split",
        "thicken" => "thicken",
        "combine" => "combine",
        "rib" => "rib",
        "emboss" => "emboss",
        "scale" => "scale",
        "bend_body" => "bend",
        "derived" | "mesh" => "import",
        "face_edit" => "face_move",
        "mirror" => "mirror",
        "work_axis" => "work_axis",
        "work_point" => "work_point",
        "ucs" => "ucs",
        _ => "feature",
    }
}

/// The tree of a part the session holds: the part, its origin (with the three planes), then the
/// features in the order they are built, and the mark where the build ends (the end of the part, or
/// the place it is rolled back to).
pub fn feature_nodes(
    title: &str,
    features: &[sf_bridge::FeatureRow],
    rollback: Option<usize>,
) -> Vec<Node> {
    let mut nodes = vec![Node {
        id: 0,
        depth: 0,
        label: title.to_owned(),
        icon: "feature",
        body: None,
        has_children: true,
        feature: None,
        end_mark: false,
    }];
    nodes.push(Node {
        id: 1,
        depth: 1,
        label: "Origin".into(),
        icon: "point",
        body: None,
        has_children: true,
        feature: None,
        end_mark: false,
    });
    for (k, plane) in ["XY Plane", "XZ Plane", "YZ Plane"].iter().enumerate() {
        nodes.push(Node {
            id: 2 + k as u32,
            depth: 2,
            label: format!("{plane} (hidden)"),
            icon: "plane",
            body: None,
            has_children: false,
            feature: None,
            end_mark: false,
        });
    }
    let built = rollback.map_or(features.len(), |n| n.min(features.len()));
    for (i, f) in features.iter().enumerate() {
        if i == built {
            nodes.push(end_node(100_000, rollback.is_some()));
        }
        // the features of one template insertion stand together under its name
        let grouped = f.group.as_deref().filter(|g| !g.is_empty());
        if let Some(g) = grouped
            && (i == 0 || features[i - 1].group.as_deref() != Some(g))
        {
            nodes.push(Node {
                id: 200_000 + i as u32,
                depth: 1,
                label: g.to_owned(),
                icon: "feature",
                body: None,
                has_children: true,
                feature: None,
                end_mark: false,
            });
        }
        nodes.push(Node {
            id: 1000 + i as u32,
            depth: if grouped.is_some() { 2 } else { 1 },
            label: f.name.clone(),
            icon: feature_icon(&f.kind),
            body: None,
            has_children: false,
            feature: Some(i),
            end_mark: false,
        });
    }
    if built >= features.len() {
        nodes.push(end_node(100_000, false));
    }
    nodes
}

/// The first number of the rows of the sculpts (the "Sculpts" group, then one row per sculpt).
pub const SCULPT_NODE: u32 = 300_000;

/// Whether a row of the tree stands for a sculpt of the part (and not the group).
pub fn is_sculpt_node(n: &Node) -> bool {
    n.id > SCULPT_NODE && n.id < SCULPT_NODE + 100_000
}

/// The sculpts of the part are not features, so they are listed on their own, after the features:
/// a "Sculpts" group with a row for each.
pub fn add_sculpt_nodes(nodes: &mut Vec<Node>, names: &[&str]) {
    if names.is_empty() {
        return;
    }
    nodes.push(Node {
        id: SCULPT_NODE,
        depth: 1,
        label: "Sculpts".into(),
        icon: "feature",
        body: None,
        has_children: true,
        feature: None,
        end_mark: false,
    });
    for (k, name) in names.iter().enumerate() {
        nodes.push(Node {
            id: SCULPT_NODE + 1 + k as u32,
            depth: 2,
            label: (*name).to_owned(),
            icon: "feature",
            body: None,
            has_children: false,
            feature: None,
            end_mark: false,
        });
    }
}

fn end_node(id: u32, rolled_back: bool) -> Node {
    Node {
        id,
        depth: 1,
        label: if rolled_back {
            "Rolled back to here".into()
        } else {
            "End of Part".into()
        },
        icon: "rollback",
        body: None,
        has_children: false,
        feature: None,
        end_mark: true,
    }
}

/// The part tree the old program's screen shows, for the same part.
fn part_nodes(title: &str, body: &Body) -> Vec<Node> {
    let mut id = 0;
    let mut n =
        |depth: u32, label: &str, icon: &'static str, has_children: bool, body: Option<u32>| {
            id += 1;
            Node {
                id,
                depth,
                label: label.to_owned(),
                icon,
                body,
                has_children,
                feature: None,
                end_mark: false,
            }
        };
    vec![
        n(0, title, "feature", true, Some(body.id)),
        n(1, "Origin", "point", true, None),
        n(2, "XY Plane (hidden)", "plane", false, None),
        n(2, "XZ Plane (hidden)", "plane", false, None),
        n(2, "YZ Plane (hidden)", "plane", false, None),
        n(1, "Bucket Section1", "extrude", true, None),
        n(2, "Bucket Section", "sketch", false, None),
        n(1, "Bucket Pocket1", "extrude_cut", true, None),
        n(2, "Bucket Pocket", "sketch", false, None),
        n(1, "Ear Plate1", "extrude", true, None),
        n(2, "Ear Plate", "sketch", false, None),
        n(1, "Pin Bores1", "hole", true, None),
        n(2, "Pin Bores", "sketch", false, None),
        n(1, "End of Part", "rollback", false, None),
    ]
}

/// A tree of exactly 1000 nodes: ten groups, each with ninety-nine features.
pub fn stress_nodes() -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut id = 0;
    for g in 0..10 {
        nodes.push(Node {
            id,
            depth: 0,
            label: format!("Group {g}"),
            icon: "file",
            body: None,
            has_children: true,
            feature: None,
            end_mark: false,
        });
        id += 1;
        for i in 0..99 {
            nodes.push(Node {
                id,
                depth: 1,
                label: format!("Feature {g}.{i}"),
                icon: "feature",
                body: None,
                has_children: false,
                feature: None,
                end_mark: false,
            });
            id += 1;
        }
    }
    assert_eq!(nodes.len(), 1000);
    nodes
}

pub fn open_all(root: &Path) -> Vec<Doc> {
    let bodies = excavator_bodies(root);
    let bucket = bodies
        .iter()
        .find(|b| b.name.starts_with("Bucket") && !b.name.starts_with("Bucket "))
        .expect("a bucket")
        .clone();
    let mut bucket_alone = bucket.clone();
    bucket_alone.id = 0;
    let part = Doc::new(
        "Bucket.pdat",
        Kind::Part,
        vec![bucket_alone.clone()],
        part_nodes("Bucket", &bucket_alone),
    );
    let assembly = Doc::new(
        "Excavator.adat",
        Kind::Assembly,
        bodies.clone(),
        assembly_nodes("Excavator", &bodies),
    );
    let stress = Doc::new("Stress.pdat", Kind::Stress, vec![], stress_nodes());
    // a new part with nothing in it, as the program starts one
    let fresh = Doc::new(
        "Part1.pdat",
        Kind::Part,
        vec![],
        vec![
            Node {
                id: 1,
                depth: 0,
                label: "Part1".into(),
                icon: "feature",
                body: None,
                has_children: true,
                feature: None,
                end_mark: false,
            },
            Node {
                id: 2,
                depth: 1,
                label: "Origin".into(),
                icon: "point",
                body: None,
                has_children: true,
                feature: None,
                end_mark: false,
            },
            Node {
                id: 3,
                depth: 1,
                label: "End of Part".into(),
                icon: "rollback",
                body: None,
                has_children: false,
                feature: None,
                end_mark: false,
            },
        ],
    );
    vec![assembly, part, stress, fresh]
}

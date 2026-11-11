//! A sculpt skin on a real body: an OpenCASCADE B-rep as the frame (F14.1, "all kinds of faces").
//!
//! `BrepFrame` implements `sf_sculpt::Frame` for any shape. Its skin is a closed mesh over the
//! faces. Every skin point is anchored to a place on a face: a stable reference to the face
//! (from `sf-naming`) and (u, v) normalised to the face's parameter bounds, so a face that
//! grows keeps the point at the same relative place. Points on shared edges, seams and poles
//! are one point that remembers its place on every face it belongs to, so there are no seams
//! in the skin.
//!
//! A parameter (`Param`) of this frame is `[face number, u, v]`: the face number counted in
//! the order the frame found the faces when it was made, and u and v in 0..=1 over the face's
//! bounds. The anchors of the skin are `[point number, 0, 0]`.
//!
//! When the body is rebuilt with other dimensions, `replace_shape` finds the faces again and
//! the points follow. A point whose faces have all gone has no place (`exists_at` is false), so
//! the layers' `update_loose` turns its offsets loose.
//!
//! When a feature gives the body other faces than the skin was made on (a cylinder joined on, a
//! hole cut through), `grow` makes a fresh skin over the new body at the same detail and carries
//! the sculpt onto it by position; `register_hooks` does that inside the undo step of the command
//! that changed the body.
//!
//! What is not followed: the skin keeps its triangulation (no remesh), so a face that grows a
//! lot gets longer cells; and on a trimmed face (a plate with a hole) a point keeps its relative
//! place in the face's parameter box, so the skin near the hole is not re-fitted to a hole that
//! kept its size, except for the points on the hole's own edge, which belong to the hole wall.
//! A point that would land off the trimmed face (inside the hole, beyond a rounded corner) is
//! put at the nearest point of the trimmed face instead; its layer offsets stay depths along
//! the normal there.

mod grow;
mod install;
mod mesh;

pub use grow::{register as register_hooks, topology_changed};
pub use install::install;

use mesh::{FaceGeo, build_grid};
use sf_kernel::{FaceEval, KernelError, Shape};
use sf_naming::{RefKind, ShapeRef};
use sf_sculpt::{BrepBinding, Frame, FrameKind, Param, Skin};
use std::cell::RefCell;
use std::collections::HashMap;

pub type V3 = [f64; 3];

#[derive(Debug, Clone, PartialEq)]
pub struct BrepError(pub String);

impl std::fmt::Display for BrepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for BrepError {}

impl From<KernelError> for BrepError {
    fn from(e: KernelError) -> Self {
        BrepError(e.to_string())
    }
}

/// A place on a face with u and v normalised to the face's bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub face: usize,
    pub u: f64,
    pub v: f64,
}

struct FaceSlot {
    reference: ShapeRef,
    /// The face in the current shape, or None when it has gone.
    shape: Option<Shape>,
    bounds: [f64; 4],
}

impl FaceSlot {
    fn denorm(&self, u: f64, v: f64) -> (f64, f64) {
        let b = self.bounds;
        (b[0] + u * (b[1] - b[0]), b[2] + v * (b[3] - b[2]))
    }

    fn norm(&self, u: f64, v: f64) -> (f64, f64) {
        let b = self.bounds;
        let f = |x: f64, lo: f64, hi: f64| {
            if (hi - lo).abs() > 1e-300 {
                (x - lo) / (hi - lo)
            } else {
                0.5
            }
        };
        (f(u, b[0], b[1]), f(v, b[2], b[3]))
    }

    /// The face evaluated at a normalised place, with the derivatives per unit of the
    /// normalised parameters.
    fn eval(&self, u: f64, v: f64) -> Option<FaceEval> {
        let shape = self.shape.as_ref()?;
        let (ru, rv) = self.denorm(u, v);
        let mut e = shape.face_eval(ru, rv).ok()?;
        let (su, sv) = (
            self.bounds[1] - self.bounds[0],
            self.bounds[3] - self.bounds[2],
        );
        e.du = e.du.map(|c| c * su);
        e.dv = e.dv.map(|c| c * sv);
        Some(e)
    }
}

impl FaceSlot {
    /// `e`, the face evaluated at the normalised place (u, v), moved onto the trimmed face: a
    /// place keeps its relative position in the face's parameter box, so after the face has
    /// changed size it can lie in a hole or beyond a rounded corner. Then the nearest point of
    /// the trimmed face takes its place (the skin offsets are depths along the normal there, so
    /// they follow). `tolerance` is the distance that still counts as on the face.
    fn fitted(&self, e: FaceEval, tolerance: f64) -> FaceEval {
        let Some(shape) = &self.shape else { return e };
        let Ok(q) = shape.face_project(e.point) else {
            return e;
        };
        if q.distance <= tolerance {
            return e;
        }
        let (nu, nv) = self.norm(q.u, q.v);
        // a projection that came back outside the box (a periodic seam) is not trusted
        if !(nu.is_finite() && nv.is_finite()) {
            return e;
        }
        self.eval(nu, nv).unwrap_or(e)
    }
}

struct PointEval {
    live: bool,
    pos: V3,
    normal: V3,
    tangents: [V3; 2],
}

pub struct BrepFrame {
    shape: Shape,
    resolution: f64,
    faces: Vec<FaceSlot>,
    places: Vec<Vec<Place>>,
    lookup: HashMap<[u64; 3], usize>,
    eval: Vec<PointEval>,
    scale: V3,
    skin: Skin,
    /// Evaluations of places that are not anchors (a brush centre), until the shape changes.
    spare: RefCell<HashMap<[u64; 3], Option<FaceEval>>>,
}

fn key(p: Param) -> [u64; 3] {
    p.map(f64::to_bits)
}

fn norm(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn unit_or(a: V3, fallback: V3) -> V3 {
    let l = norm(a);
    if l > 1e-12 {
        a.map(|c| c / l)
    } else {
        fallback
    }
}

fn faces_geometry(shape: &Shape) -> Result<Vec<(Shape, [f64; 4], bool)>, BrepError> {
    shape
        .faces()?
        .into_iter()
        .map(|f| {
            let bounds = f.face_uv_bounds()?;
            let curved = !f.face_is_planar()?;
            Ok((f, bounds, curved))
        })
        .collect()
}

impl BrepFrame {
    /// A frame on `shape` with a skin whose edges are no longer than `resolution` (in the
    /// units of the shape).
    pub fn new(shape: Shape, resolution: f64) -> Result<BrepFrame, BrepError> {
        if !resolution.is_finite() || resolution <= 0.0 {
            return Err(BrepError("the skin resolution must be positive".to_owned()));
        }
        let found = faces_geometry(&shape)?;
        if found.is_empty() {
            return Err(BrepError("the shape has no faces".to_owned()));
        }
        let bbox = shape
            .bounding_box()?
            .ok_or_else(|| BrepError("the shape has no extent".to_owned()))?;
        let size = bbox.size();
        let diagonal = norm(size);
        let mut faces = Vec::new();
        for (i, (f, bounds, _)) in found.iter().enumerate() {
            faces.push(FaceSlot {
                reference: ShapeRef::capture(f, RefKind::Face, i, Some(&shape))?,
                shape: Some(f.clone()),
                bounds: *bounds,
            });
        }
        let geo: Vec<FaceGeo> = found
            .iter()
            .map(|(f, bounds, curved)| FaceGeo {
                shape: f,
                bounds: *bounds,
                curved: *curved,
            })
            .collect();
        let grid = build_grid(&shape, &geo, resolution, diagonal)?;
        let places: Vec<Vec<Place>> = grid
            .places
            .iter()
            .map(|list| {
                list.iter()
                    .map(|r| {
                        let (u, v) = faces[r.slot].norm(r.u, r.v);
                        Place { face: r.slot, u, v }
                    })
                    .collect()
            })
            .collect();
        let params: Vec<Param> = places
            .iter()
            .map(|l| [l[0].face as f64, l[0].u, l[0].v])
            .collect();
        let anchors: Vec<[u32; 3]> = (0..places.len()).map(|k| [k as u32, 0, 0]).collect();
        let lookup = params
            .iter()
            .enumerate()
            .map(|(k, p)| (key(*p), k))
            .collect();
        let cells = (diagonal / resolution).ceil().max(1.0) as u32;
        let skin = Skin::from_parts(FrameKind::Brep, cells, anchors, params, grid.triangles);
        let eval = grid
            .positions
            .iter()
            .map(|&pos| PointEval {
                live: true,
                pos,
                normal: [0.0, 0.0, 1.0],
                tangents: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            })
            .collect();
        let mut frame = BrepFrame {
            shape,
            resolution,
            faces,
            places,
            lookup,
            eval,
            scale: size,
            skin,
            spare: RefCell::new(HashMap::new()),
        };
        frame.refresh();
        Ok(frame)
    }

    /// What a saved sculpt needs to find this skin again: the face references, the places of
    /// every point, the triangles and where the points lie now (the rest positions).
    pub fn to_binding(&self, body: &str, uid: u64) -> BrepBinding {
        BrepBinding {
            body: body.to_owned(),
            uid,
            edge_mm: self.resolution,
            faces: self.faces.iter().map(|f| f.reference.to_json()).collect(),
            places: self
                .places
                .iter()
                .map(|l| l.iter().map(|p| [p.face as f64, p.u, p.v]).collect())
                .collect(),
            triangles: self.skin.triangles.clone(),
            rest: self.eval.iter().map(|e| e.pos).collect(),
        }
    }

    /// The frame of a saved binding on the shape as it is now: the faces are found again by
    /// their references, so a body that has been rebuilt with other parameters carries the skin
    /// with it. Returns the frame and the numbers of the faces that were not found.
    pub fn restore(b: &BrepBinding, shape: Shape) -> Result<(BrepFrame, Vec<usize>), BrepError> {
        if b.places.is_empty() || b.places.iter().any(Vec::is_empty) {
            return Err(BrepError("the saved skin has no points".to_owned()));
        }
        let faces: Vec<FaceSlot> = b
            .faces
            .iter()
            .map(|v| FaceSlot {
                reference: ShapeRef::from_json(v),
                shape: None,
                bounds: [0.0, 1.0, 0.0, 1.0],
            })
            .collect();
        if b.places.iter().flatten().any(|p| {
            p[0] < 0.0 || (p[0] - p[0].round()).abs() > 1e-9 || p[0].round() as usize >= faces.len()
        }) {
            return Err(BrepError(
                "the saved skin names a face that is not in its list".to_owned(),
            ));
        }
        let places: Vec<Vec<Place>> = b
            .places
            .iter()
            .map(|l| {
                l.iter()
                    .map(|p| Place {
                        face: p[0].round() as usize,
                        u: p[1],
                        v: p[2],
                    })
                    .collect()
            })
            .collect();
        let params: Vec<Param> = places
            .iter()
            .map(|l| [l[0].face as f64, l[0].u, l[0].v])
            .collect();
        let lookup = params
            .iter()
            .enumerate()
            .map(|(k, p)| (key(*p), k))
            .collect();
        let skin = b.skin(1);
        let eval = b
            .rest
            .iter()
            .chain(std::iter::repeat(&[0.0; 3]))
            .take(places.len())
            .map(|&pos| PointEval {
                live: false,
                pos,
                normal: [0.0, 0.0, 1.0],
                tangents: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            })
            .collect();
        let mut frame = BrepFrame {
            shape: shape.clone(),
            resolution: b.edge_mm,
            faces,
            places,
            lookup,
            eval,
            scale: [1.0; 3],
            skin,
            spare: RefCell::new(HashMap::new()),
        };
        let lost = frame.replace_shape(shape)?;
        Ok((frame, lost))
    }

    /// The skin: anchors `[point number, 0, 0]` and the triangles, wound outwards.
    pub fn skin(&self) -> &Skin {
        &self.skin
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    pub fn resolution(&self) -> f64 {
        self.resolution
    }

    /// The number of faces the frame found when it was made (also those that have gone).
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    /// Whether the face with this number exists in the current shape.
    pub fn face_exists(&self, face: usize) -> bool {
        self.faces.get(face).is_some_and(|f| f.shape.is_some())
    }

    /// The face with this number in the current shape, if it was found.
    pub fn face_shape(&self, face: usize) -> Option<&Shape> {
        self.faces.get(face).and_then(|f| f.shape.as_ref())
    }

    /// The numbers of the faces that were not found in the current shape.
    pub fn lost_faces(&self) -> Vec<usize> {
        (0..self.faces.len())
            .filter(|&i| !self.face_exists(i))
            .collect()
    }

    /// The stable reference the frame keeps for a face.
    pub fn face_reference(&self, face: usize) -> Option<&ShapeRef> {
        self.faces.get(face).map(|f| &f.reference)
    }

    /// The places of a skin point on the faces it belongs to (the first is the owner).
    pub fn places_of(&self, anchor: [u32; 3]) -> &[Place] {
        self.places
            .get(anchor[0] as usize)
            .map_or(&[], Vec::as_slice)
    }

    /// The parameter of a place on a face, as the frame's `Param`.
    pub fn param_on_face(&self, face: usize, u: f64, v: f64) -> Param {
        [face as f64, u, v]
    }

    /// Put a rebuilt shape in place of the old one: the faces are found again by their
    /// references and every point is re-evaluated. Returns the numbers of the faces that were
    /// not found. A face that was lost and is found again comes back.
    pub fn replace_shape(&mut self, shape: Shape) -> Result<Vec<usize>, BrepError> {
        let found = faces_geometry(&shape)?;
        let list: Vec<&Shape> = found.iter().map(|(f, _, _)| f).collect();
        let mut taken = vec![false; list.len()];
        for slot in &mut self.faces {
            slot.shape = None;
            let Some(sub) = slot.reference.rebind(&shape)? else {
                continue;
            };
            if !slot.reference.resolved {
                continue;
            }
            let Some(i) = list.iter().position(|f| f.same_as(&sub)) else {
                continue;
            };
            if taken[i] {
                // another face already is this one
                continue;
            }
            taken[i] = true;
            slot.bounds = found[i].1;
            slot.shape = Some(found[i].0.clone());
        }
        if let Some(b) = shape.bounding_box()? {
            self.scale = b.size();
        }
        self.shape = shape;
        self.spare.borrow_mut().clear();
        self.refresh();
        Ok(self.lost_faces())
    }

    fn refresh(&mut self) {
        let tolerance = 1e-9 * norm(self.scale).max(1.0);
        for k in 0..self.places.len() {
            let live: Vec<Place> = self.places[k]
                .iter()
                .copied()
                .filter(|p| self.faces[p.face].shape.is_some())
                .collect();
            let Some(first) = live.first() else {
                self.eval[k].live = false;
                continue;
            };
            let Some(e) = self.faces[first.face].eval(first.u, first.v) else {
                self.eval[k].live = false;
                continue;
            };
            let e = self.faces[first.face].fitted(e, tolerance);
            // the normal leans out between the faces that meet here (once for each face)
            let mut sum = e.normal;
            let mut seen = vec![first.face];
            for p in &live {
                if seen.contains(&p.face) {
                    continue;
                }
                seen.push(p.face);
                if let Some(o) = self.faces[p.face].eval(p.u, p.v) {
                    for (s, c) in sum.iter_mut().zip(o.normal) {
                        *s += c;
                    }
                }
            }
            self.eval[k] = PointEval {
                live: true,
                pos: e.point,
                normal: unit_or(sum, e.normal),
                tangents: [e.du, e.dv],
            };
        }
    }

    fn point_of(&self, p: Param) -> Option<usize> {
        self.lookup.get(&key(p)).copied()
    }

    /// The face evaluated at a parameter that is not an anchor's.
    fn spare_eval(&self, p: Param) -> Option<FaceEval> {
        let k = key(p);
        if let Some(e) = self.spare.borrow().get(&k) {
            return *e;
        }
        let face = self.faces.get(p[0].round() as usize)?;
        let e = face.eval(p[1], p[2]);
        self.spare.borrow_mut().insert(k, e);
        e
    }
}

impl Frame for BrepFrame {
    fn kind(&self) -> FrameKind {
        FrameKind::Brep
    }

    fn at(&self, p: Param) -> V3 {
        match self.point_of(p) {
            Some(k) => self.eval[k].pos,
            None => self.spare_eval(p).map_or([0.0; 3], |e| e.point),
        }
    }

    fn normal_at(&self, p: Param) -> V3 {
        match self.point_of(p) {
            Some(k) => self.eval[k].normal,
            None => self.spare_eval(p).map_or([0.0, 0.0, 1.0], |e| e.normal),
        }
    }

    fn raw_tangents(&self, p: Param) -> [V3; 2] {
        match self.point_of(p) {
            Some(k) => self.eval[k].tangents,
            None => self
                .spare_eval(p)
                .map_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], |e| [e.du, e.dv]),
        }
    }

    fn param_of(&self, point: V3) -> Param {
        let mut best: Option<(f64, Param)> = None;
        for (i, f) in self.faces.iter().enumerate() {
            let Some(shape) = &f.shape else { continue };
            let Ok(q) = shape.face_project(point) else {
                continue;
            };
            if best.is_none_or(|(d, _)| q.distance < d) {
                let (u, v) = f.norm(q.u, q.v);
                best = Some((q.distance, [i as f64, u, v]));
            }
        }
        best.map_or([0.0; 3], |(_, p)| p)
    }

    fn scales(&self) -> V3 {
        self.scale
    }

    fn exists_at(&self, p: Param) -> bool {
        match self.point_of(p) {
            Some(k) => self.eval[k].live,
            None => self
                .faces
                .get(p[0].round() as usize)
                .is_some_and(|f| f.shape.is_some()),
        }
    }
}

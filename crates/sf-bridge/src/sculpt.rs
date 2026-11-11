//! The sculpts of a part, as a window draws and picks them: for each sculpt the shape (the frame
//! plus the visible layers) as a triangle mesh with per-vertex normals and stretch ratio (the
//! heat map), the loose offsets and the layers. Built with the rest of the scene whenever the
//! document changes, so a stroke, a layer switch or a rebuilt body shows at once.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use sf_core::session::Session;
use sf_sculpt::commands::store::{Store, mode_name, rig_of_entry};
use sf_sculpt::eval::evaluated;

/// A layer of a sculpt, as the layer list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptLayer {
    pub name: String,
    /// `keep_depth`, `keep_proportions` or `free`.
    pub mode: String,
    pub weight: f64,
    pub visible: bool,
    pub offsets: usize,
    pub strokes: usize,
    /// Offsets whose place on the frame has gone.
    pub loose: usize,
    /// Points whose mask is not 1.
    pub masked: usize,
}

/// A loose offset: it belongs to `layer` and would show at `position`.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptLoose {
    pub layer: String,
    pub anchor: [u32; 3],
    pub position: [f32; 3],
}

/// The mask of a layer at every vertex of the sculpt (0 protects, 1 is free). Only layers that
/// have a mask are listed.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptMask {
    pub layer: String,
    /// One value for each vertex, same index as `SculptView::positions`.
    pub values: Vec<f32>,
}

/// One sculpt of the part.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptView {
    pub name: String,
    /// The body of the part the skin hangs on, when it hangs on a body; none for a box,
    /// cylinder or sphere.
    pub body: Option<String>,
    /// `box`, `cylinder`, `sphere` or `body`.
    pub frame: String,
    /// The same for the same mesh: the window uploads again only when it changes.
    pub revision: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// The stretch ratio at each vertex, 1 (untouched) or more (the heat map).
    pub heat: Vec<f32>,
    /// The anchor of each vertex (what `sculpt.*` commands call a place on the skin).
    pub anchors: Vec<[u32; 3]>,
    /// The parameter of each vertex on the frame (box: unit cube; body: face number, u, v).
    pub params: Vec<[f64; 3]>,
    /// Triangles over the vertices, wound outwards.
    pub triangles: Vec<[u32; 3]>,
    pub loose: Vec<SculptLoose>,
    pub layers: Vec<SculptLayer>,
    /// The masks of the layers that have one.
    pub masks: Vec<SculptMask>,
    /// The enclosed volume of the shape.
    pub volume: f64,
    /// Why the sculpt cannot be shown (its body is gone, say), if that is so. The mesh is then
    /// empty.
    pub error: Option<String>,
}

/// Where a ray met a sculpt.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptPick {
    /// The sculpt's name and its place in `Scene::sculpts`.
    pub sculpt: String,
    pub index: usize,
    /// The point on the shape (millimetres) and the unit normal of the triangle there.
    pub point: [f64; 3],
    pub normal: [f64; 3],
    /// How far along the ray.
    pub distance: f64,
    pub triangle: usize,
    /// The nearest vertex of the triangle: its anchor and its parameter on the frame.
    pub anchor: [u32; 3],
    pub param: [f64; 3],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn wide(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

impl SculptView {
    /// The nearest hit of a ray (origin and direction in millimetres) with this sculpt's
    /// shape, from the front or the back. The direction need not be a unit vector.
    pub fn pick(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<SculptPick> {
        let len = dot(dir, dir).sqrt();
        if len == 0.0 || !len.is_finite() {
            return None;
        }
        let d = dir.map(|c| c / len);
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        for (k, t) in self.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| wide(self.positions[i as usize]));
            // Moeller-Trumbore
            let (e1, e2) = (sub(b, a), sub(c, a));
            let p = cross(d, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-18 {
                continue;
            }
            let inv = 1.0 / det;
            let s = sub(origin, a);
            let u = dot(s, p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = dot(d, q) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let dist = dot(e2, q) * inv;
            if dist >= 0.0 && best.is_none_or(|(bd, _, _)| dist < bd) {
                best = Some((dist, k, [1.0 - u - v, u, v]));
            }
        }
        let (distance, k, w) = best?;
        let t = self.triangles[k];
        let point = [0, 1, 2].map(|c| origin[c] + d[c] * distance);
        let [a, b, c] = t.map(|i| wide(self.positions[i as usize]));
        let n = cross(sub(b, a), sub(c, a));
        let nl = dot(n, n).sqrt();
        let normal = if nl > 0.0 {
            n.map(|x| x / nl)
        } else {
            [0.0, 0.0, 1.0]
        };
        let near = (0..3).max_by(|&i, &j| w[i].total_cmp(&w[j])).unwrap_or(0);
        let vertex = t[near] as usize;
        Some(SculptPick {
            sculpt: self.name.clone(),
            index: 0,
            point,
            normal,
            distance,
            triangle: k,
            anchor: self.anchors[vertex],
            param: self.params[vertex],
        })
    }
}

/// The nearest hit of a ray with any of the sculpts.
pub fn pick(views: &[SculptView], origin: [f64; 3], dir: [f64; 3]) -> Option<SculptPick> {
    let mut best: Option<SculptPick> = None;
    for (i, v) in views.iter().enumerate() {
        if let Some(mut p) = v.pick(origin, dir)
            && best.as_ref().is_none_or(|b| p.distance < b.distance)
        {
            p.index = i;
            best = Some(p);
        }
    }
    best
}

fn revision_of(v: &SculptView) -> u64 {
    let mut h = DefaultHasher::new();
    v.name.hash(&mut h);
    for p in &v.positions {
        p.iter().for_each(|c| c.to_bits().hash(&mut h));
    }
    v.triangles.hash(&mut h);
    for x in &v.heat {
        x.to_bits().hash(&mut h);
    }
    v.loose.len().hash(&mut h);
    for m in &v.masks {
        m.layer.hash(&mut h);
        m.values.iter().for_each(|x| x.to_bits().hash(&mut h));
    }
    h.finish()
}

fn f32s(p: [f64; 3]) -> [f32; 3] {
    p.map(|c| c as f32)
}

/// The sculpts of a document, evaluated. Runs on the session's thread. A document without
/// sculpts gives an empty list; a sculpt that cannot be evaluated gives a view with `error`.
pub fn views(session: &mut Session, doc: &str) -> Vec<SculptView> {
    let store = match session.entry(Some(doc)) {
        Ok((_, e)) => match Store::read(&e.doc) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for e in &store.sculpts {
        let frame = match e.sculpt.frame {
            sf_sculpt::FrameSpec::Box(_) => "box",
            sf_sculpt::FrameSpec::Cylinder(_) => "cylinder",
            sf_sculpt::FrameSpec::Sphere(_) => "sphere",
            sf_sculpt::FrameSpec::Brep(_) => "body",
        };
        let mut v = SculptView {
            name: e.name.clone(),
            body: e.sculpt.brep.as_ref().map(|b| b.body.clone()),
            frame: frame.to_owned(),
            revision: 0,
            positions: Vec::new(),
            normals: Vec::new(),
            heat: Vec::new(),
            anchors: Vec::new(),
            params: Vec::new(),
            triangles: Vec::new(),
            loose: Vec::new(),
            layers: Vec::new(),
            masks: Vec::new(),
            volume: 0.0,
            error: None,
        };
        match rig_of_entry(session, doc, e) {
            Err(er) => v.error = Some(er.message.clone()),
            Ok(rig) => {
                let ev = evaluated(&e.sculpt, &rig);
                v.volume = sf_sculpt::volume(&ev.points, &ev.triangles);
                v.positions = ev.points.iter().map(|p| f32s(*p)).collect();
                v.normals = ev.normals.iter().map(|p| f32s(*p)).collect();
                v.heat = ev.heat.iter().map(|h| *h as f32).collect();
                v.masks = e
                    .sculpt
                    .layers
                    .iter()
                    .filter(|l| l.masked_count() > 0)
                    .map(|l| SculptMask {
                        layer: l.name.clone(),
                        values: ev.anchors.iter().map(|&a| l.mask_at(a) as f32).collect(),
                    })
                    .collect();
                v.anchors = ev.anchors;
                v.params = ev.params;
                v.triangles = ev.triangles;
                v.loose = ev
                    .loose
                    .iter()
                    .map(|l| SculptLoose {
                        layer: l.layer.clone(),
                        anchor: l.anchor,
                        position: f32s(l.position),
                    })
                    .collect();
                v.layers = e
                    .sculpt
                    .layers
                    .iter()
                    .map(|l| SculptLayer {
                        name: l.name.clone(),
                        mode: mode_name(l.mode).to_owned(),
                        weight: l.weight,
                        visible: l.visible,
                        offsets: l.offset_count(),
                        strokes: l.strokes().len(),
                        loose: l.loose_on(&rig.skin, &*rig.frame).len(),
                        masked: l.masked_count(),
                    })
                    .collect();
            }
        }
        if v.layers.is_empty() {
            v.layers = e
                .sculpt
                .layers
                .iter()
                .map(|l| SculptLayer {
                    name: l.name.clone(),
                    mode: mode_name(l.mode).to_owned(),
                    weight: l.weight,
                    visible: l.visible,
                    offsets: l.offset_count(),
                    strokes: l.strokes().len(),
                    loose: l.loose_anchors().len(),
                    masked: l.masked_count(),
                })
                .collect();
        }
        v.revision = revision_of(&v);
        out.push(v);
    }
    out
}

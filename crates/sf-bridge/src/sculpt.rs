//! The sculpts of a part, as a window draws and picks them: for each sculpt the shape (the frame
//! plus the visible layers) as a triangle mesh with per-vertex normals and stretch ratio (the
//! heat map), the loose offsets and the layers. Built with the rest of the scene whenever the
//! document changes, so a stroke, a layer switch or a rebuilt body shows at once.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use sf_core::session::Session;
use sf_sculpt::commands::store::{Entry, MEMBER, Store, mode_name, rig_of_entry};
use sf_sculpt::eval::evaluated;
use sf_sculpt::spatial::{Aabb, Bvh};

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
    /// Every body of the part the skin covers (bodies that touch or overlap share one skin over
    /// their union), `body` among them; the window draws none of them as CAD faces. Empty for a
    /// box, cylinder or sphere.
    pub covers: Vec<String>,
    /// `box`, `cylinder`, `sphere` or `body`.
    pub frame: String,
    /// The same for the same mesh: the window uploads again only when it changes.
    pub revision: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// The stretch ratio at each vertex, 1 (untouched) or more (the heat map).
    pub heat: Vec<f32>,
    /// The anchor of each vertex (what `sculpt.*` commands call a place on the skin). Shared
    /// between the views of one skin (a stroke does not change it).
    pub anchors: Arc<Vec<[u32; 3]>>,
    /// The parameter of each vertex on the frame (box: unit cube; body: face number, u, v).
    pub params: Arc<Vec<[f64; 3]>>,
    /// Triangles over the vertices, wound outwards.
    pub triangles: Arc<Vec<[u32; 3]>>,
    pub loose: Vec<SculptLoose>,
    pub layers: Vec<SculptLayer>,
    /// The masks of the layers that have one.
    pub masks: Vec<SculptMask>,
    /// The enclosed volume of the shape.
    pub volume: f64,
    /// Why the sculpt cannot be shown (its body is gone, say), if that is so. The mesh is then
    /// empty.
    pub error: Option<String>,
    /// The boxes of runs of triangles at `positions` in a tree, for `pick` (made by `views`).
    pick_tree: PickTree,
}

/// The tree of a view's triangles: an item of the tree is a run of `RUN` triangles that follow
/// each other in `triangles` (on a skin they lie side by side), with the box round them, so the
/// tree is small and quick to bring up to date for a new view of the same skin. It is worked out
/// from `positions` and `triangles`, so two views with the same mesh are equal whatever their
/// trees.
#[derive(Clone, Default)]
struct PickTree(Option<Arc<Bvh>>);

impl PartialEq for PickTree {
    fn eq(&self, _: &PickTree) -> bool {
        true
    }
}

impl std::fmt::Debug for PickTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PickTree({})", self.0.as_ref().map_or(0, |t| t.len()))
    }
}

/// The triangles in one item of a pick tree.
const RUN: usize = 16;

/// The box of run `r` of the triangles, at the positions a pick works with.
fn run_box(positions: &[[f32; 3]], triangles: &[[u32; 3]], r: usize) -> Aabb {
    let mut b = Aabb::EMPTY;
    for &t in &triangles[r * RUN..((r + 1) * RUN).min(triangles.len())] {
        b = b.union(&Aabb::triangle(t.map(|i| wide(positions[i as usize]))));
    }
    b
}

fn runs(triangles: &[[u32; 3]]) -> usize {
    triangles.len().div_ceil(RUN)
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

/// Where the ray `origin + t d` (`d` a unit vector) meets triangle `t` at the positions, from
/// the front or the back (Moeller-Trumbore): the distance along the ray and the weights of the
/// corners.
fn ray_hits(
    positions: &[[f32; 3]],
    t: [u32; 3],
    origin: [f64; 3],
    d: [f64; 3],
) -> Option<(f64, [f64; 3])> {
    let [a, b, c] = t.map(|i| wide(positions[i as usize]));
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-18 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(origin, a);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let dist = dot(e2, q) * inv;
    (dist >= 0.0).then_some((dist, [1.0 - u - v, u, v]))
}

impl SculptView {
    /// The nearest hit of a ray (origin and direction in millimetres) with this sculpt's
    /// shape, from the front or the back. The direction need not be a unit vector. The
    /// triangles near the ray are found through the view's tree (the first of the nearest, as
    /// a test of every triangle finds it).
    pub fn pick(&self, origin: [f64; 3], dir: [f64; 3]) -> Option<SculptPick> {
        let len = dot(dir, dir).sqrt();
        if len == 0.0 || !len.is_finite() {
            return None;
        }
        let d = dir.map(|c| c / len);
        let best = match &self.pick_tree.0 {
            Some(tree) if tree.len() == runs(&self.triangles) => {
                // how far a hit worked out may lie before the box of its triangle (rounding)
                let root = tree.root();
                let size = (0..3)
                    .map(|k| {
                        (root.lo[k] - origin[k])
                            .abs()
                            .max((root.hi[k] - origin[k]).abs())
                    })
                    .fold(0.0, f64::max);
                let slack = 1e-9 * (1.0 + if size.is_finite() { size } else { 0.0 });
                // the runs are numbered in the order of their triangles, so the first nearest
                // run holds the first nearest triangle
                tree.ray(origin, d, slack, |r| {
                    self.pick_run(origin, d, r as usize).map(|h| h.0)
                })
                .and_then(|(r, _)| self.pick_run(origin, d, r as usize))
            }
            _ => self.pick_all(origin, d),
        };
        self.picked(origin, d, best)
    }

    /// The first nearest hit of the ray among the triangles of run `r` of the pick tree.
    fn pick_run(&self, origin: [f64; 3], d: [f64; 3], r: usize) -> Option<(f64, usize, [f64; 3])> {
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        for k in r * RUN..((r + 1) * RUN).min(self.triangles.len()) {
            if let Some((dist, w)) = ray_hits(&self.positions, self.triangles[k], origin, d)
                && best.is_none_or(|(bd, _, _)| dist < bd)
            {
                best = Some((dist, k, w));
            }
        }
        best
    }

    /// The first nearest hit of the ray (`d` a unit vector) by a test of every triangle (for a
    /// view without a tree; and the oracle of the tests).
    fn pick_all(&self, origin: [f64; 3], d: [f64; 3]) -> Option<(f64, usize, [f64; 3])> {
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        for (k, t) in self.triangles.iter().enumerate() {
            if let Some((dist, w)) = ray_hits(&self.positions, *t, origin, d)
                && best.is_none_or(|(bd, _, _)| dist < bd)
            {
                best = Some((dist, k, w));
            }
        }
        best
    }

    fn picked(
        &self,
        origin: [f64; 3],
        d: [f64; 3],
        best: Option<(f64, usize, [f64; 3])>,
    ) -> Option<SculptPick> {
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

/// The view of a sculpt the session keeps: for the version of the sculpt's document member it
/// was made for, on one skin and frame, with what `sf_sculpt::eval::Kept` keeps of the
/// evaluation. The next scene after a brush stroke (or its undo) works out only the points the
/// steps between the two versions touched (`commands::live::touched_between`).
struct KeptView {
    doc: String,
    sculpt: String,
    rev: u64,
    skin: Rc<sf_sculpt::Skin>,
    frame: Rc<dyn sf_sculpt::Frame>,
    eval: sf_sculpt::eval::Kept,
    view: SculptView,
}

#[derive(Default)]
struct KeptViews {
    kept: Vec<KeptView>,
    /// How many views were followed through the steps instead of made in full.
    followed: u64,
}

/// How many views of sculpts this session has followed through the steps of brush commands
/// instead of making them in full (for the tests).
pub fn followed(session: &mut Session) -> u64 {
    session.ext::<KeptViews>().followed
}

const KEPT_VIEWS: usize = 8;

/// Above this share of the skin's points touched, the view is made anew.
const FOLLOW_SHARE: usize = 4;

/// The layers of a sculpt as the layer list shows them, with the number of loose offsets of each.
fn layer_rows(e: &Entry, loose: impl Fn(&sf_sculpt::Layer) -> usize) -> Vec<SculptLayer> {
    e.sculpt
        .layers
        .iter()
        .map(|l| SculptLayer {
            name: l.name.clone(),
            mode: mode_name(l.mode).to_owned(),
            weight: l.weight,
            visible: l.visible,
            offsets: l.offset_count(),
            strokes: l.strokes().len(),
            loose: loose(l),
            masked: l.masked_count(),
        })
        .collect()
}

fn masks_of(e: &Entry, anchors: &[[u32; 3]]) -> Vec<SculptMask> {
    e.sculpt
        .layers
        .iter()
        .filter(|l| l.masked_count() > 0)
        .map(|l| SculptMask {
            layer: l.name.clone(),
            values: anchors.iter().map(|&a| l.mask_at(a) as f32).collect(),
        })
        .collect()
}

fn loose_of(ev: &[sf_sculpt::eval::LoosePoint]) -> Vec<SculptLoose> {
    ev.iter()
        .map(|l| SculptLoose {
            layer: l.layer.clone(),
            anchor: l.anchor,
            position: f32s(l.position),
        })
        .collect()
}

fn empty_view(e: &Entry) -> SculptView {
    let frame = match e.sculpt.frame {
        sf_sculpt::FrameSpec::Box(_) => "box",
        sf_sculpt::FrameSpec::Cylinder(_) => "cylinder",
        sf_sculpt::FrameSpec::Sphere(_) => "sphere",
        sf_sculpt::FrameSpec::Brep(_) => "body",
    };
    SculptView {
        name: e.name.clone(),
        body: e.sculpt.brep.as_ref().map(|b| b.body.clone()),
        covers: Vec::new(),
        frame: frame.to_owned(),
        revision: 0,
        positions: Vec::new(),
        normals: Vec::new(),
        heat: Vec::new(),
        anchors: Arc::default(),
        params: Arc::default(),
        triangles: Arc::default(),
        loose: Vec::new(),
        layers: Vec::new(),
        masks: Vec::new(),
        volume: 0.0,
        error: None,
        pick_tree: PickTree::default(),
    }
}

/// The view of a sculpt made in full, and what is kept of it. `tree` is a pick tree of the same
/// skin to bring up to date instead of making one.
fn full_view(
    e: &Entry,
    rig: &sf_sculpt::Rig,
    tree: Option<Arc<Bvh>>,
) -> (SculptView, sf_sculpt::eval::Kept) {
    let mut v = empty_view(e);
    v.covers = rig.frame.covers();
    let (ev, kept) = sf_sculpt::eval::Kept::new(&e.sculpt, rig);
    v.volume = kept.volume();
    v.positions = ev.points.iter().map(|p| f32s(*p)).collect();
    v.normals = ev.normals.iter().map(|p| f32s(*p)).collect();
    v.heat = ev.heat.iter().map(|h| *h as f32).collect();
    v.masks = masks_of(e, &ev.anchors);
    v.anchors = Arc::new(ev.anchors);
    v.params = Arc::new(ev.params);
    v.triangles = Arc::new(ev.triangles);
    let tree = match tree.filter(|t| t.len() == runs(&v.triangles)) {
        Some(mut t) => {
            Arc::make_mut(&mut t).refit_all(|r| run_box(&v.positions, &v.triangles, r as usize));
            t
        }
        None => Arc::new(Bvh::new_fine(
            (0..runs(&v.triangles))
                .map(|r| run_box(&v.positions, &v.triangles, r))
                .collect(),
        )),
    };
    v.pick_tree = PickTree(Some(tree));
    v.loose = loose_of(&ev.loose);
    let skin = &*rig.skin;
    let frame = &*rig.frame;
    v.layers = layer_rows(e, |l| l.loose_on(skin, frame).len());
    v.revision = revision_of(&v);
    (v, kept)
}

/// Bring a kept view up to date with a change of the skin points `touched` (see `KeptView`).
fn follow_view(k: &mut KeptView, e: &Entry, rig: &sf_sculpt::Rig, touched: &[u32]) -> SculptView {
    let (f, loose) = k.eval.follow(&e.sculpt, rig, touched);
    let v = &mut k.view;
    let mut h = DefaultHasher::new();
    v.revision.hash(&mut h);
    v.name.hash(&mut h);
    // whether anything the revision is made of changed
    let mut changed = false;
    let bits = |p: [f32; 3]| p.map(f32::to_bits);
    for &i in &f.points {
        let (p, _, _) = k.eval.vertex(i);
        let p = f32s(p);
        changed |= bits(v.positions[i as usize]) != bits(p);
        v.positions[i as usize] = p;
        i.hash(&mut h);
        p.iter().for_each(|c| c.to_bits().hash(&mut h));
    }
    for &i in &f.normals {
        v.normals[i as usize] = f32s(k.eval.vertex(i).1);
    }
    u8::MAX.hash(&mut h);
    for &i in &f.heat {
        let x = k.eval.vertex(i).2 as f32;
        changed |= v.heat[i as usize].to_bits() != x.to_bits();
        v.heat[i as usize] = x;
        i.hash(&mut h);
        x.to_bits().hash(&mut h);
    }
    v.volume = k.eval.volume();
    // the masks: the layers that have one now, the values at the touched points
    let masked: Vec<&sf_sculpt::Layer> = e
        .sculpt
        .layers
        .iter()
        .filter(|l| l.masked_count() > 0)
        .collect();
    let same_layers = masked.len() == v.masks.len()
        && masked.iter().zip(&v.masks).all(|(l, m)| l.name == m.layer);
    if same_layers {
        for (l, m) in masked.iter().zip(&mut v.masks) {
            for &i in &f.points {
                let x = l.mask_at(v.anchors[i as usize]) as f32;
                if m.values[i as usize].to_bits() != x.to_bits() {
                    changed = true;
                    m.values[i as usize] = x;
                    (&m.layer, i, x.to_bits()).hash(&mut h);
                }
            }
        }
    } else {
        changed = true;
        v.masks = masks_of(e, &v.anchors);
        for m in &v.masks {
            m.layer.hash(&mut h);
            m.values.iter().for_each(|x| x.to_bits().hash(&mut h));
        }
    }
    // the pick tree: the runs with a triangle that moved
    if let Some(tree) = &mut v.pick_tree.0
        && !f.triangles.is_empty()
    {
        let t = Arc::make_mut(tree);
        let mut last = u32::MAX;
        for &tri in &f.triangles {
            let r = tri / RUN as u32;
            if r != last {
                t.set(r, run_box(&v.positions, &v.triangles, r as usize));
                last = r;
            }
        }
        t.refit();
    }
    v.covers = rig.frame.covers();
    let loose = loose_of(&loose);
    changed |= loose.len() != v.loose.len();
    v.loose = loose;
    v.loose.len().hash(&mut h);
    let skin = &*rig.skin;
    let frame = &*rig.frame;
    v.layers = layer_rows(e, |l| l.loose_on(skin, frame).len());
    // the same mesh keeps its revision: the window uploads only what changed
    if changed {
        v.revision = h.finish();
    }
    v.clone()
}

/// The view of one sculpt, through the view the session kept when it can follow the change.
fn view_of(session: &mut Session, doc: &str, e: &Entry, rev: Option<u64>) -> SculptView {
    let rig = match rig_of_entry(session, doc, e) {
        Ok(rig) => rig,
        Err(er) => {
            let mut v = empty_view(e);
            v.error = Some(er.message.clone());
            v.layers = layer_rows(e, |l| l.loose_anchors().len());
            v.revision = revision_of(&v);
            return v;
        }
    };
    let kept = {
        let list = &mut session.ext::<KeptViews>().kept;
        list.iter()
            .position(|k| k.doc == doc && k.sculpt == e.name)
            .map(|at| list.remove(at))
            .filter(|k| Rc::ptr_eq(&k.skin, &rig.skin) && Rc::ptr_eq(&k.frame, &rig.frame))
    };
    let touched = match (&kept, rev) {
        (Some(k), Some(rev)) => {
            sf_sculpt::commands::live::touched_between(session, doc, &e.name, &rig.skin, k.rev, rev)
                .filter(|t| t.len() <= rig.skin.len() / FOLLOW_SHARE)
        }
        _ => None,
    };
    // whether the view was followed through steps that moved points (checked below)
    let mut moved = false;
    let (view, kept) = match (kept, touched) {
        (Some(mut k), Some(touched)) => {
            session.ext::<KeptViews>().followed += 1;
            moved = !touched.is_empty();
            let v = follow_view(&mut k, e, &rig, &touched);
            (v, Some(k))
        }
        (k, _) => {
            let tree = k.and_then(|k| k.view.pick_tree.0);
            let (v, eval) = full_view(e, &rig, tree);
            let kept = rev.map(|rev| KeptView {
                doc: doc.to_owned(),
                sculpt: e.name.clone(),
                rev,
                skin: Rc::clone(&rig.skin),
                frame: Rc::clone(&rig.frame),
                eval,
                view: v.clone(),
            });
            (v, kept)
        }
    };
    // a view followed through steps that moved points is the view made in full, to the bit (but
    // its revision); not for a view that was kept as it was, so a scene from the caches stays
    // cheap in a debug build too
    #[cfg(debug_assertions)]
    if moved {
        let (mut full, _) = full_view(e, &rig, None);
        full.revision = view.revision;
        assert!(
            full == view && full.volume.to_bits() == view.volume.to_bits(),
            "the view of `{}` followed through the steps is not the view made in full",
            e.name
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = moved;
    if let Some(mut k) = kept {
        if let Some(rev) = rev {
            k.rev = rev;
        }
        let list = &mut session.ext::<KeptViews>().kept;
        if list.len() >= KEPT_VIEWS {
            list.remove(0);
        }
        list.push(k);
    }
    view
}

/// The sculpts of a document, evaluated. Runs on the session's thread. A document without
/// sculpts gives an empty list; a sculpt that cannot be evaluated gives a view with `error`.
/// After a brush stroke (or its undo) only the points the stroke touched are worked out again
/// (see `KeptView`).
pub fn views(session: &mut Session, doc: &str) -> Vec<SculptView> {
    let (store, rev) = match session.entry(Some(doc)) {
        Ok((_, e)) => match Store::shared(&e.doc) {
            Ok(s) => (s, e.doc.extra.rev(MEMBER)),
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };
    store
        .sculpts
        .iter()
        .map(|e| view_of(session, doc, e, rev))
        .collect()
}

/// The sculpts of a document, each view made in full (the oracle of the tests).
pub fn views_full(session: &mut Session, doc: &str) -> Vec<SculptView> {
    let store = match session.entry(Some(doc)) {
        Ok((_, e)) => match Store::shared(&e.doc) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for e in &store.sculpts {
        let mut v = empty_view(e);
        match rig_of_entry(session, doc, e) {
            Err(er) => {
                v.error = Some(er.message.clone());
                v.layers = layer_rows(e, |l| l.loose_anchors().len());
            }
            Ok(rig) => {
                let ev = evaluated(&e.sculpt, &rig);
                v = full_view(e, &rig, None).0;
                // (the evaluation the views are made from is the one `evaluated` gives)
                debug_assert!(
                    ev.points
                        .iter()
                        .map(|p| f32s(*p))
                        .eq(v.positions.iter().copied())
                        && sf_sculpt::volume(&ev.points, &ev.triangles).to_bits()
                            == v.volume.to_bits()
                        && ev.triangles == *v.triangles
                );
            }
        }
        v.revision = revision_of(&v);
        out.push(v);
    }
    out
}

#[cfg(test)]
mod tests {
    //! The pick through the tree against the test of every triangle it replaced, on meshes made
    //! here (a ball with bumps, a folded strip, a grid with triangles edge-on): the same
    //! triangle, distance and point for every ray.
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn view(positions: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>) -> SculptView {
        let n = positions.len();
        let tree = Bvh::new_fine(
            (0..runs(&triangles))
                .map(|r| run_box(&positions, &triangles, r))
                .collect(),
        );
        SculptView {
            name: "s".into(),
            body: None,
            covers: Vec::new(),
            frame: "sphere".into(),
            revision: 0,
            positions,
            normals: Vec::new(),
            heat: Vec::new(),
            anchors: Arc::new((0..n as u32).map(|i| [i, 0, 0]).collect()),
            params: Arc::new(vec![[0.0; 3]; n]),
            triangles: Arc::new(triangles),
            loose: Vec::new(),
            layers: Vec::new(),
            masks: Vec::new(),
            volume: 0.0,
            error: None,
            pick_tree: PickTree(Some(Arc::new(tree))),
        }
    }

    /// A ball of `n` rings with bumps (and points on the poles, where many triangles meet).
    fn ball(rng: &mut Rng, n: u32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let turns = 2 * n;
        let mut p = vec![[0.0, 0.0, -30.0f32]];
        for i in 1..n {
            let th = std::f64::consts::PI * f64::from(i) / f64::from(n);
            for j in 0..turns {
                let ph = std::f64::consts::TAU * f64::from(j) / f64::from(turns);
                let r = 30.0 * (1.0 + 0.08 * (rng.next() - 0.5));
                p.push([
                    (r * th.sin() * ph.cos()) as f32,
                    (r * th.sin() * ph.sin()) as f32,
                    (-r * th.cos()) as f32,
                ]);
            }
        }
        p.push([0.0, 0.0, 30.0]);
        let at = |i: u32, j: u32| 1 + (i - 1) * turns + j % turns;
        let top = p.len() as u32 - 1;
        let mut t = Vec::new();
        for j in 0..turns {
            t.push([0, at(1, j + 1), at(1, j)]);
            t.push([top, at(n - 1, j), at(n - 1, j + 1)]);
            for i in 1..n - 1 {
                t.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
                t.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
            }
        }
        (p, t)
    }

    /// A flat grid on z = 0 with a second, folded copy over it (hits that tie and sheets the
    /// ray grazes).
    fn sheets() -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let n = 24u32;
        let mut p = Vec::new();
        for layer in 0..2 {
            for i in 0..=n {
                for j in 0..=n {
                    let z = if layer == 0 {
                        0.0
                    } else {
                        (i as f32 * 0.7).sin() * 3.0
                    };
                    p.push([i as f32, j as f32, z]);
                }
            }
        }
        let at = |l: u32, i: u32, j: u32| l * (n + 1) * (n + 1) + i * (n + 1) + j;
        let mut t = Vec::new();
        for l in 0..2 {
            for i in 0..n {
                for j in 0..n {
                    t.push([at(l, i, j), at(l, i + 1, j), at(l, i + 1, j + 1)]);
                    t.push([at(l, i, j), at(l, i + 1, j + 1), at(l, i, j + 1)]);
                }
            }
        }
        // the same triangle twice (an exact tie: the first must win)
        t.push(t[100]);
        (p, t)
    }

    fn compare(v: &SculptView, origin: [f64; 3], dir: [f64; 3]) -> bool {
        let len = dot(dir, dir).sqrt();
        let d = dir.map(|c| c / len);
        let want = v.picked(origin, d, v.pick_all(origin, d));
        let got = v.pick(origin, dir);
        assert_eq!(got, want, "ray from {origin:?} along {dir:?}");
        got.is_some()
    }

    #[test]
    fn the_tree_picks_the_triangle_every_triangle_picked() {
        let mut rng = Rng(7);
        let (p, t) = ball(&mut rng, 40);
        let v = view(p, t);
        let mut hits = 0;
        for k in 0..400 {
            let th = std::f64::consts::TAU * rng.next();
            let ph = std::f64::consts::PI * rng.next();
            let r = if k % 7 == 0 { 10.0 } else { 150.0 };
            let o = [
                r * ph.sin() * th.cos(),
                r * ph.sin() * th.sin(),
                r * ph.cos(),
            ];
            let target = [0, 1, 2].map(|_| (rng.next() - 0.5) * 70.0);
            let mut dir = [0, 1, 2].map(|i| target[i] - o[i]);
            if k % 11 == 0 {
                dir[k % 3] = 0.0;
            }
            if k % 13 == 0 {
                // straight at a vertex of the mesh
                let q = wide(v.positions[(k * 31) % v.positions.len()]);
                dir = [0, 1, 2].map(|i| q[i] - o[i]);
            }
            hits += usize::from(compare(&v, o, dir));
        }
        assert!(hits > 100, "{hits} hits");
    }

    #[test]
    fn grazing_rays_and_ties_pick_the_same() {
        let (p, t) = sheets();
        let v = view(p, t);
        let mut rng = Rng(8);
        let mut hits = 0;
        for k in 0..400 {
            let o = [
                rng.next() * 30.0 - 3.0,
                rng.next() * 30.0 - 3.0,
                20.0 * rng.next() - 5.0,
            ];
            let dir = match k % 4 {
                // down onto the sheets
                0 => [0.0, 0.0, -1.0],
                // along the flat sheet, in its plane
                1 => [1.0, 0.3, 0.0],
                // nearly in the plane
                2 => [1.0, 0.2, -1e-7],
                _ => [rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5],
            };
            let o = if k % 4 == 1 { [o[0], o[1], 0.0] } else { o };
            hits += usize::from(compare(&v, o, dir));
        }
        assert!(hits > 50, "{hits} hits");
    }
}

//! What a brush command keeps between one command and the next, and what its undo step holds.
//!
//! * [`SculptDelta`]: what a command changed in the layers of one sculpt, anchor by anchor (the
//!   old and the new offset, base and mask of every anchor that changed, and the strokes it
//!   added). It is the undo step of a stroke (`sf_core::session::MemberDelta`): undo puts the old
//!   values back, redo the new ones, and the history keeps only what changed instead of a copy of
//!   the whole sculpt. A command whose change is anything else (a layer added, a frame resized, a
//!   remesh) gives no delta, and its undo step is a copy of the document as before.
//! * [`Shape`]: the evaluated points of a sculpt and its volume, kept by the session for the
//!   version of the sculpt they were worked out for. The next stroke on that version moves only
//!   the points it changed and works out the change of volume from the triangles around them,
//!   instead of evaluating the whole skin twice.
//! * [`Guards`]: the collision guard (`collide::Guard`) of a sculpt, kept by the session for the
//!   version of the sculpt it is up to date for, so the next stroke that stops at surfaces does
//!   not make it anew over the whole skin.

use super::store::{Entry, MEMBER, Store, edit_on, mesh_of};
use crate::V3;
use crate::collide::Guard;
use crate::export::{cross, dot};
use crate::layer::{Base, Layer, Offset, Stroke};
use crate::rig::{Around, Rig, around_of};
use crate::skin::Anchor;
use sf_core::command::{CommandError, CommandResult, Output};
use sf_core::extra::Extra;
use sf_core::session::{MemberDelta, Session};
use std::collections::HashMap;
use std::rc::Rc;

/// The old and the new value of one anchor of a map of a layer (None: no entry).
type Change<T> = (Option<T>, Option<T>);

/// What changed in one layer.
#[derive(Clone, Debug, Default)]
struct LayerDelta {
    /// The index of the layer and its name (checked before the delta is applied).
    at: usize,
    name: String,
    offsets: HashMap<Anchor, Change<Offset>>,
    base: HashMap<Anchor, Change<Base>>,
    mask: HashMap<Anchor, Change<f64>>,
    /// The strokes the layer had before, and those added after them.
    strokes_before: usize,
    added: Vec<Stroke>,
}

/// What a command changed in the layers of one sculpt of a document (see the module text).
#[derive(Clone, Debug)]
pub struct SculptDelta {
    /// The index of the sculpt in the store and its name.
    at: usize,
    name: String,
    layers: Vec<LayerDelta>,
}

fn diff_map<T: Copy + PartialEq>(
    old: &HashMap<Anchor, T>,
    new: &HashMap<Anchor, T>,
) -> HashMap<Anchor, Change<T>> {
    let mut out = HashMap::new();
    for (a, o) in old {
        match new.get(a) {
            Some(n) if n == o => {}
            n => {
                out.insert(*a, (Some(*o), n.copied()));
            }
        }
    }
    for (a, n) in new {
        if !old.contains_key(a) {
            out.insert(*a, (None, Some(*n)));
        }
    }
    out
}

fn put<T: Copy>(map: &mut HashMap<Anchor, T>, a: Anchor, v: Option<T>) {
    match v {
        Some(v) => {
            map.insert(a, v);
        }
        None => {
            map.remove(&a);
        }
    }
}

/// The value after the change (`forward`) or before it.
fn pick<T: Copy>(c: &Change<T>, forward: bool) -> Option<T> {
    if forward { c.1 } else { c.0 }
}

/// Fold a later change of a map into an earlier one: the old value of the earlier, the new of
/// the later.
fn fold<T: Copy + PartialEq>(
    into: &mut HashMap<Anchor, Change<T>>,
    later: &HashMap<Anchor, Change<T>>,
) {
    for (a, &(old, new)) in later {
        match into.get_mut(a) {
            Some(c) => c.1 = new,
            None => {
                into.insert(*a, (old, new));
            }
        }
    }
    into.retain(|_, (old, new)| old != new);
}

impl SculptDelta {
    /// What changed from `old` to `new` (the same sculpt, `at` in its store), or None when more
    /// changed than the layers' offsets, bases, masks and added strokes.
    pub fn between(at: usize, old: &Entry, new: &Entry) -> Option<SculptDelta> {
        let (o, n) = (&old.sculpt, &new.sculpt);
        if old.name != new.name
            || o.version != n.version
            || o.frame != n.frame
            || o.n != n.n
            || o.rest != n.rest
            || o.layers.len() != n.layers.len()
            || !same_binding(o, n)
        {
            return None;
        }
        let mut layers = Vec::new();
        for (k, (lo, ln)) in o.layers.iter().zip(&n.layers).enumerate() {
            if lo.name != ln.name
                || lo.mode != ln.mode
                || lo.weight != ln.weight
                || lo.visible != ln.visible
                || ln.strokes.len() < lo.strokes.len()
                || ln.strokes[..lo.strokes.len()] != lo.strokes[..]
            {
                return None;
            }
            let d = LayerDelta {
                at: k,
                name: lo.name.clone(),
                offsets: diff_map(&lo.offsets, &ln.offsets),
                base: diff_map(&lo.base, &ln.base),
                mask: diff_map(&lo.mask, &ln.mask),
                strokes_before: lo.strokes.len(),
                added: ln.strokes[lo.strokes.len()..].to_vec(),
            };
            if !(d.offsets.is_empty()
                && d.base.is_empty()
                && d.mask.is_empty()
                && d.added.is_empty())
            {
                layers.push(d);
            }
        }
        Some(SculptDelta {
            at,
            name: old.name.clone(),
            layers,
        })
    }

    /// The anchors whose offset changed (where the shape may have moved).
    pub fn moved(&self) -> impl Iterator<Item = Anchor> + '_ {
        self.layers.iter().flat_map(|l| l.offsets.keys().copied())
    }

    /// The anchors whose offset or mask changed: everything of the evaluated sculpt (points,
    /// normals, heat, masks) that the change can have moved is at them or next to them.
    pub fn touched(&self) -> impl Iterator<Item = Anchor> + '_ {
        self.layers
            .iter()
            .flat_map(|l| l.offsets.keys().chain(l.mask.keys()).copied())
    }

    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    fn check(&self, store: &Store, forward: bool) -> Result<(), String> {
        let e = store
            .sculpts
            .get(self.at)
            .filter(|e| e.name == self.name)
            .ok_or_else(|| format!("the sculpt `{}` is not where the step left it", self.name))?;
        for d in &self.layers {
            let l = e
                .sculpt
                .layers
                .get(d.at)
                .filter(|l| l.name == d.name)
                .ok_or_else(|| format!("the layer `{}` is not where the step left it", d.name))?;
            let want = if forward {
                d.strokes_before
            } else {
                d.strokes_before + d.added.len()
            };
            if l.strokes.len() != want {
                return Err(format!(
                    "the layer `{}` has {} strokes, the step expected {want}",
                    d.name,
                    l.strokes.len()
                ));
            }
        }
        Ok(())
    }

    fn apply(&self, extra: &mut Extra, forward: bool) -> Result<(), String> {
        // checked on the shared store first: a delta that does not fit changes nothing, not
        // even the version of the member
        let shared = extra
            .typed::<Store>(MEMBER)
            .ok_or("the document has no sculpts")?
            .map_err(|e| e.to_string())?;
        self.check(&shared, forward)?;
        drop(shared);
        let store = extra
            .typed_mut::<Store>(MEMBER)
            .ok_or("the document has no sculpts")?
            .map_err(|e| e.to_string())?;
        let layers = &mut store.sculpts[self.at].sculpt.layers;
        for d in &self.layers {
            let l: &mut Layer = &mut layers[d.at];
            for (a, c) in &d.offsets {
                put(&mut l.offsets, *a, pick(c, forward));
            }
            for (a, c) in &d.base {
                put(&mut l.base, *a, pick(c, forward));
            }
            for (a, c) in &d.mask {
                put(&mut l.mask, *a, pick(c, forward));
            }
            l.strokes.truncate(d.strokes_before);
            if forward {
                l.strokes.extend_from_slice(&d.added);
            }
        }
        Ok(())
    }
}

/// Whether two versions of a sculpt are bound to the same body skin (shared, or equal).
fn same_binding(o: &crate::Document, n: &crate::Document) -> bool {
    match (&o.brep, &n.brep) {
        (None, None) => true,
        (Some(a), Some(b)) => a.ptr_eq(b) || **a == **b,
        _ => false,
    }
}

impl MemberDelta for SculptDelta {
    fn undo(&self, extra: &mut Extra) -> Result<(), String> {
        self.apply(extra, false)
    }

    fn redo(&self, extra: &mut Extra) -> Result<(), String> {
        self.apply(extra, true)
    }

    fn then(&self, later: &dyn MemberDelta) -> Option<Rc<dyn MemberDelta>> {
        let later = later.as_any().downcast_ref::<SculptDelta>()?;
        if later.at != self.at || later.name != self.name {
            return None;
        }
        let mut out = self.clone();
        for d in &later.layers {
            match out.layers.iter_mut().find(|l| l.at == d.at) {
                None => out.layers.push(d.clone()),
                Some(l) => {
                    if l.name != d.name || d.strokes_before != l.strokes_before + l.added.len() {
                        return None;
                    }
                    fold(&mut l.offsets, &d.offsets);
                    fold(&mut l.base, &d.base);
                    fold(&mut l.mask, &d.mask);
                    l.added.extend_from_slice(&d.added);
                }
            }
        }
        Some(Rc::new(out))
    }

    fn bytes(&self) -> usize {
        use std::mem::size_of;
        self.layers
            .iter()
            .map(|l| {
                l.offsets.len() * size_of::<(Anchor, Change<Offset>)>()
                    + l.base.len() * size_of::<(Anchor, Change<Base>)>()
                    + l.mask.len() * size_of::<(Anchor, Change<f64>)>()
                    + l.added.len() * size_of::<Stroke>()
            })
            .sum()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The evaluated shape of one sculpt for one version of its document member (see the module
/// text): the points, and for each triangle whose corners all exist its share of the signed
/// volume. The volume is the sum of the shares in the order `mesh_of` takes the triangles, so it
/// is the same number, to the bit, as the volume of the mesh worked out in full.
pub struct Shape {
    doc: String,
    sculpt: String,
    rev: u64,
    skin: Rc<crate::Skin>,
    frame: Rc<dyn crate::Frame>,
    points: Vec<V3>,
    shares: Vec<f64>,
    pub volume: f64,
}

/// The shapes the session keeps (one per sculpt that was stroked lately).
#[derive(Default)]
struct Shapes {
    kept: Vec<Shape>,
}

const KEPT_SHAPES: usize = 4;

/// A triangle's share of the signed volume, as `Mesh::signed_volume` works it out.
fn share(points: &[V3], t: [u32; 3]) -> f64 {
    let [a, b, c] = t.map(|i| points[i as usize]);
    dot(a, cross(b, c)) / 6.0
}

fn total(shares: &[f64]) -> f64 {
    shares.iter().copied().sum()
}

impl Shape {
    /// The shape of a sculpt worked out in full.
    pub fn full(doc: &str, e: &Entry, rig: &Rig, around: &Around) -> Shape {
        let points = e.sculpt.evaluate_on(rig);
        let shares: Vec<f64> = around.tris.iter().map(|&t| share(&points, t)).collect();
        Shape {
            doc: doc.to_owned(),
            sculpt: e.name.clone(),
            rev: 0,
            skin: Rc::clone(&rig.skin),
            frame: Rc::clone(&rig.frame),
            points,
            volume: total(&shares),
            shares,
        }
    }

    /// The number of triangles whose corners all exist.
    pub fn triangles(&self) -> usize {
        self.shares.len()
    }

    /// The shape kept for this version of the sculpt on this rig, taken out of the session (put
    /// it back with `keep`).
    pub fn take(
        s: &mut Session,
        doc: &str,
        sculpt: &str,
        rev: Option<u64>,
        rig: &Rig,
    ) -> Option<Shape> {
        let rev = rev?;
        let kept = &mut s.ext::<Shapes>().kept;
        let at = kept
            .iter()
            .position(|k| k.doc == doc && k.sculpt == sculpt)?;
        let k = kept.remove(at);
        (k.rev == rev && Rc::ptr_eq(&k.skin, &rig.skin) && Rc::ptr_eq(&k.frame, &rig.frame))
            .then_some(k)
    }

    /// Keep the shape for the version of the sculpt it is now right for.
    pub fn keep(mut self, s: &mut Session, rev: Option<u64>) {
        let Some(rev) = rev else {
            return;
        };
        self.rev = rev;
        let kept = &mut s.ext::<Shapes>().kept;
        kept.retain(|k| !(k.doc == self.doc && k.sculpt == self.sculpt));
        if kept.len() >= KEPT_SHAPES {
            kept.remove(0);
        }
        kept.push(self);
    }

    /// Follow a change: the points of the anchors whose offsets changed are evaluated again (as
    /// `evaluate` does) and the shares of the triangles around them worked out again; the rest
    /// stays. The volume is then added up again from the shares (a pass over one number per
    /// triangle, so it stays the number a full evaluation gives).
    pub fn follow(&mut self, e: &Entry, rig: &Rig, around: &Around, delta: &SculptDelta) {
        let skin = &*rig.skin;
        let frame = &*rig.frame;
        let mut moved: Vec<u32> = delta.moved().filter_map(|a| skin.number_of(a)).collect();
        moved.sort_unstable();
        moved.dedup();
        for &i in &moved {
            let a = skin.anchors[i as usize];
            let mut p = skin.point(frame, a);
            for layer in e.sculpt.layers.iter().filter(|l| l.visible) {
                let o = layer.offset_at(a, skin, frame);
                for k in 0..3 {
                    p[k] += o[k];
                }
            }
            self.points[i as usize] = p;
        }
        for &i in &moved {
            for &t in around.of(i) {
                self.shares[t as usize] = share(&self.points, around.tris[t as usize]);
            }
        }
        self.volume = total(&self.shares);
    }
}

/// The collision guards the session keeps: for a document and a sculpt, the guard that is up to
/// date for one version of the sculpt on one skin and frame, and the steps that led there.
#[derive(Default)]
struct Guards {
    kept: Vec<KeptGuard>,
}

struct KeptGuard {
    doc: String,
    sculpt: String,
    rev: u64,
    skin: Rc<crate::Skin>,
    frame: Rc<dyn crate::Frame>,
    guard: Guard,
    /// The steps the guard followed to get to `rev`, oldest first: the version of the sculpt
    /// before each and the anchors (numbers) whose offsets it changed. After an undo the sculpt
    /// is at one of those versions again, and the guard is brought back to it by working out
    /// only the anchors the steps since then changed.
    back: Vec<(u64, Vec<u32>)>,
}

/// How many guards the session keeps (each holds a copy of the evaluated skin).
const KEPT_GUARDS: usize = 2;
/// How many steps back a guard can go, and how many anchors those steps may list in all.
const BACK_STEPS: usize = 400;
const BACK_ANCHORS: usize = 4_000_000;

/// A guard taken out of the session: the guard, the anchors to work out again before it is right
/// for the version asked for (after an undo), and the steps that led to that version.
type Taken = (Guard, Vec<u32>, Vec<(u64, Vec<u32>)>);

impl Guards {
    /// The guard kept for this sculpt on this rig, taken out of the session, when it is for this
    /// version of the sculpt or followed the steps from it.
    fn take(
        s: &mut Session,
        doc: &str,
        sculpt: &str,
        rev: Option<u64>,
        rig: &Rig,
    ) -> Option<Taken> {
        let rev = rev?;
        let kept = &mut s.ext::<Guards>().kept;
        let at = kept
            .iter()
            .position(|k| k.doc == doc && k.sculpt == sculpt)?;
        let mut k = kept.remove(at);
        if !(Rc::ptr_eq(&k.skin, &rig.skin) && Rc::ptr_eq(&k.frame, &rig.frame)) {
            return None;
        }
        if k.rev == rev {
            return Some((k.guard, Vec::new(), k.back));
        }
        let from = k.back.iter().position(|(r, _)| *r == rev)?;
        let mut redo: Vec<u32> = k.back.drain(from..).flat_map(|(_, m)| m).collect();
        redo.sort_unstable();
        redo.dedup();
        Some((k.guard, redo, k.back))
    }

    /// Keep a guard for the version of the sculpt it is now up to date for.
    fn keep(
        s: &mut Session,
        doc: &str,
        sculpt: &str,
        rev: Option<u64>,
        rig: &Rig,
        guard: Guard,
        mut back: Vec<(u64, Vec<u32>)>,
    ) {
        let Some(rev) = rev else {
            return;
        };
        while back.len() > BACK_STEPS
            || back.iter().map(|(_, m)| m.len()).sum::<usize>() > BACK_ANCHORS
        {
            back.remove(0);
        }
        let kept = &mut s.ext::<Guards>().kept;
        kept.retain(|k| !(k.doc == doc && k.sculpt == sculpt));
        if kept.len() >= KEPT_GUARDS {
            kept.remove(0);
        }
        kept.push(KeptGuard {
            doc: doc.to_owned(),
            sculpt: sculpt.to_owned(),
            rev,
            skin: Rc::clone(&rig.skin),
            frame: Rc::clone(&rig.frame),
            guard,
            back,
        });
    }
}

/// The steps of the brush commands on each sculpt: the version of the sculpt before and after
/// each step and the anchors (numbers in the skin) whose offset or mask it changed. What a front
/// end works out from a sculpt (the window's view of it, `sf-bridge` `sculpt::views`) is kept for
/// one version; with these steps it finds which anchors changed since then, forwards or back
/// (after an undo the sculpt has an older version number again), and works out only those.
#[derive(Default)]
struct Steps {
    kept: Vec<StepLog>,
}

struct StepLog {
    doc: String,
    sculpt: String,
    skin: Rc<crate::Skin>,
    /// From, to, the anchors changed.
    steps: Vec<(u64, u64, Rc<Vec<u32>>)>,
}

/// How many sculpts have their steps kept, how many steps each, and how many anchors those steps
/// may list in all.
const LOGGED_SCULPTS: usize = 8;
const LOG_STEPS: usize = 400;
const LOG_ANCHORS: usize = 4_000_000;

impl Steps {
    fn note(
        s: &mut Session,
        doc: &str,
        sculpt: &str,
        skin: &Rc<crate::Skin>,
        step: (u64, u64, Vec<u32>),
    ) {
        let kept = &mut s.ext::<Steps>().kept;
        let at = kept.iter().position(|k| k.doc == doc && k.sculpt == sculpt);
        let mut log = match at.map(|at| kept.remove(at)) {
            Some(l) if Rc::ptr_eq(&l.skin, skin) => l,
            _ => StepLog {
                doc: doc.to_owned(),
                sculpt: sculpt.to_owned(),
                skin: Rc::clone(skin),
                steps: Vec::new(),
            },
        };
        log.steps.push((step.0, step.1, Rc::new(step.2)));
        while log.steps.len() > LOG_STEPS
            || log.steps.iter().map(|(_, _, m)| m.len()).sum::<usize>() > LOG_ANCHORS
        {
            log.steps.remove(0);
        }
        if kept.len() >= LOGGED_SCULPTS {
            kept.remove(0);
        }
        kept.push(log);
    }
}

/// The anchors (numbers in `skin`, sorted, each once) whose offset or mask the brush commands
/// changed between version `from` of a sculpt and version `to`, forwards or back through undo and
/// redo; empty when the two are the same version. None when the way from one to the other is not
/// known (another command changed the sculpt, the skin is another one, the steps were dropped):
/// then everything may have changed.
pub fn touched_between(
    s: &mut Session,
    doc: &str,
    sculpt: &str,
    skin: &Rc<crate::Skin>,
    from: u64,
    to: u64,
) -> Option<Vec<u32>> {
    if from == to {
        return Some(Vec::new());
    }
    let log = s
        .ext::<Steps>()
        .kept
        .iter()
        .find(|k| k.doc == doc && k.sculpt == sculpt && Rc::ptr_eq(&k.skin, skin))?;
    // every version is made once, by one step from the version before it, so the steps are a
    // tree: the way between two versions is the one walk through it
    let mut came: HashMap<u64, Option<usize>> = HashMap::from([(from, None)]);
    let mut todo = vec![from];
    while let Some(r) = todo.pop() {
        if r == to {
            break;
        }
        for (k, (a, b, _)) in log.steps.iter().enumerate() {
            let next = if *a == r {
                *b
            } else if *b == r {
                *a
            } else {
                continue;
            };
            if let std::collections::hash_map::Entry::Vacant(e) = came.entry(next) {
                e.insert(Some(k));
                todo.push(next);
            }
        }
    }
    let mut out = Vec::new();
    let mut at = to;
    loop {
        match came.get(&at)? {
            None => break,
            Some(k) => {
                let (a, b, m) = &log.steps[*k];
                out.extend_from_slice(m);
                at = if *a == at { *b } else { *a };
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

/// The volumes a brush command tells: before the change, and the number of triangles and the
/// volume after it.
#[derive(Clone, Copy)]
pub struct Volumes {
    pub before: f64,
    pub triangles: usize,
    pub after: f64,
}

/// Run a command that changes only the layers of one sculpt (strokes, a mask): `change` makes
/// the change, `answer` says what was done. The undo step of the command keeps what changed
/// ([`SculptDelta`]), not a copy of the sculpt. With `volumes` the answer gets the volume before
/// and after, from the shape the session keeps for the sculpt (see [`Shape`]). With `guard`
/// `change` gets the collision guard the session kept for this version of the sculpt (or None,
/// for `change` to make one when it needs it); a guard it leaves there is kept for the version
/// after the change (`change` must bring it up to date with every change it makes, as
/// `brush::apply_with` does).
#[allow(clippy::too_many_arguments)]
pub fn brush_edit<R>(
    s: &mut Session,
    doc: Option<&str>,
    sculpt: Option<&str>,
    rig: &Rig,
    volumes: bool,
    guard: bool,
    change: impl FnOnce(&mut Entry, &Rig, &mut Option<Guard>) -> Result<R, CommandError>,
    answer: impl FnOnce(R, &Entry, &Rig, Option<Volumes>) -> Output,
) -> CommandResult {
    let id = s.resolve(doc)?;
    let old = Store::shared(&s.entry(Some(&id))?.1.doc)?;
    let at = old.find(sculpt)?;
    let name = old.sculpts[at].name.clone();
    let rev = s.entry(Some(&id))?.1.doc.extra.rev(MEMBER);
    let around = if volumes {
        Some(around_of(s, rig))
    } else {
        None
    };
    let kept = if volumes {
        Shape::take(s, &id, &name, rev, rig)
    } else {
        None
    };
    let (mut guard, redo, mut back) = match guard.then(|| Guards::take(s, &id, &name, rev, rig)) {
        Some(Some((g, redo, back))) => (Some(g), redo, back),
        _ => (None, Vec::new(), Vec::new()),
    };
    let (out, shape, delta) = edit_on(s, doc, sculpt, rig, |e, rig| {
        // the shape as the change finds it: the one kept for this version, or worked out now
        let mut shape = match (&around, kept) {
            (None, _) => None,
            (Some(_), Some(k)) => Some(k),
            (Some(around), None) => Some(Shape::full(&id, e, rig, around)),
        };
        let before = shape.as_ref().map(|k| k.volume);
        // a guard kept for a later version (the step was undone): the anchors the steps since
        // changed are worked out again
        if let Some(g) = &mut guard
            && !redo.is_empty()
        {
            g.refresh(&rig.skin, &*rig.frame, &e.sculpt.layers, &redo);
        }
        let r = change(e, rig, &mut guard)?;
        // a guard kept between commands is the guard made anew, to the bit
        debug_assert!(
            guard.as_ref().is_none_or(|g| g.is_up_to_date(
                &rig.skin,
                &*rig.frame,
                &e.sculpt.layers
            )),
            "the collision guard of `{}` is not up to date",
            e.name
        );
        let delta = SculptDelta::between(at, &old.sculpts[at], e);
        if let (Some(k), Some(around)) = (&mut shape, &around) {
            match &delta {
                Some(d) => k.follow(e, rig, around, d),
                None => *k = Shape::full(&id, e, rig, around),
            }
            // the shape kept is the shape worked out in full, to the bit
            debug_assert_eq!(
                k.volume.to_bits(),
                mesh_of(&e.sculpt, rig).signed_volume().to_bits(),
                "the kept volume of `{}` is not the volume of its mesh",
                e.name
            );
        }
        let v = shape.as_ref().zip(before).map(|(k, before)| Volumes {
            before,
            triangles: k.triangles(),
            after: k.volume,
        });
        Ok((answer(r, e, rig, v), shape, delta))
    })?;
    drop(old);
    // the step the guard followed, to go back over it after an undo
    match (&delta, rev) {
        (Some(d), _) if d.is_empty() => {}
        (Some(d), Some(from)) => {
            let skin = &*rig.skin;
            back.push((from, d.moved().filter_map(|a| skin.number_of(a)).collect()));
        }
        _ => back.clear(),
    }
    let now = match &delta {
        // nothing changed: the session puts the version it had back (see `Session::settle`)
        Some(d) if d.is_empty() => rev,
        _ => s.entry(Some(&id))?.1.doc.extra.rev(MEMBER),
    };
    if let (Some(d), Some(from)) = (delta, rev)
        && !d.is_empty()
    {
        if let Some(to) = now {
            let skin = &*rig.skin;
            let mut touched: Vec<u32> = d.touched().filter_map(|a| skin.number_of(a)).collect();
            touched.sort_unstable();
            touched.dedup();
            Steps::note(s, &id, &name, &rig.skin, (from, to, touched));
        }
        s.offer_delta(&id, MEMBER, from, Rc::new(d));
    }
    if let Some(k) = shape {
        k.keep(s, now);
    }
    if let Some(g) = guard {
        Guards::keep(s, &id, &name, now, rig, g, back);
    }
    Ok(out)
}

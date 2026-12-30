use serde_json::{Map, Value, json};
use sf_kernel::{KernelError, Shape};

use crate::fingerprint::{Fingerprint, face_normal, normalise_geom};
use crate::{POSITION_TOLERANCE, SIZE_TOLERANCE, VERTEX_TOLERANCE};

type V3 = [f64; 3];
/// A shape's box: the corner with the smallest coordinates, then the largest.
type Box6 = [f64; 6];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Face,
    Edge,
    Vertex,
}

impl RefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RefKind::Face => "face",
            RefKind::Edge => "edge",
            RefKind::Vertex => "vertex",
        }
    }

    pub fn parse(text: &str) -> Option<RefKind> {
        match text {
            "face" => Some(RefKind::Face),
            "edge" => Some(RefKind::Edge),
            "vertex" => Some(RefKind::Vertex),
            _ => None,
        }
    }

    fn slot(self) -> usize {
        match self {
            RefKind::Face => 0,
            RefKind::Edge => 1,
            RefKind::Vertex => 2,
        }
    }
}

fn dist(a: V3, b: V3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Where a point sits inside a box, 0 to 1 along each axis. This is what makes a
/// corner recognisable after an edit: a box's far corner is at (1, 0, 0) whether it
/// is sixty millimetres long or two hundred and fifty.
fn within_box(point: V3, b: Box6) -> V3 {
    [0, 1, 2].map(|i| {
        let extent = b[3 + i] - b[i];
        if extent > 1e-9 {
            (point[i] - b[i]) / extent
        } else {
            0.5
        }
    })
}

/// How big a box is overall, as its diagonal, and never less than the position
/// tolerance.
fn span(b: Option<Box6>) -> f64 {
    match b {
        Some(b) => {
            let diagonal = (0..3)
                .map(|i| (b[3 + i] - b[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            POSITION_TOLERANCE.max(diagonal)
        }
        None => POSITION_TOLERANCE,
    }
}

fn box_of(shape: &Shape) -> Option<Box6> {
    let b = shape.bounding_box().ok().flatten()?;
    Some([b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]])
}

/// The sub-shapes of a shape and their centres, worked out once, for the references
/// that look through the same part.
#[derive(Default)]
pub(crate) struct Cache {
    parent: Option<Option<Box6>>,
    pools: [Option<Vec<Shape>>; 3],
    centres: [Vec<Option<V3>>; 3],
}

impl Cache {
    fn parent(&mut self, shape: &Shape) -> Option<Box6> {
        *self.parent.get_or_insert_with(|| box_of(shape))
    }

    fn pool(&mut self, shape: &Shape, kind: RefKind) -> Result<&[Shape], KernelError> {
        let slot = kind.slot();
        if self.pools[slot].is_none() {
            let items = match kind {
                RefKind::Face => shape.faces()?,
                RefKind::Edge => shape.edges()?,
                RefKind::Vertex => shape.vertices()?,
            };
            self.centres[slot] = vec![None; items.len()];
            self.pools[slot] = Some(items);
        }
        Ok(self.pools[slot].as_deref().unwrap_or_default())
    }

    fn centre(&mut self, shape: &Shape, kind: RefKind, i: usize) -> Result<V3, KernelError> {
        self.pool(shape, kind)?;
        let slot = kind.slot();
        if let Some(c) = self.centres[slot][i] {
            return Ok(c);
        }
        let c = self.pools[slot].as_ref().expect("filled above")[i].centre()?;
        self.centres[slot][i] = Some(c);
        Ok(c)
    }
}

/// A reference to one face, edge or corner of a model, that finds it again after the
/// model changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeRef {
    pub kind: RefKind,
    /// Where it was in the list of such sub-shapes when it was made: the tie-breaker
    /// of last resort.
    pub index: usize,
    pub centre: V3,
    pub size: f64,
    /// A plain word for the kind of surface or curve, or `vertex`, or `?`.
    pub geom: String,
    /// Where it sat inside the part's own box.
    pub local: Option<V3>,
    pub normal: Option<V3>,
    /// False when the last look found something but was not sure it was the same.
    pub resolved: bool,
    /// Keys the file had that this version does not know, kept for writing back.
    pub extra: Map<String, Value>,
}

fn triple(v: Option<&Value>) -> Option<V3> {
    let a = v?.as_array()?;
    (a.len() >= 3).then_some(())?;
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

impl ShapeRef {
    /// A reference to `shape`, which is item `index` among the sub-shapes of its kind.
    /// With `within`, it also remembers where it sits inside that part's box.
    pub fn capture(
        shape: &Shape,
        kind: RefKind,
        index: usize,
        within: Option<&Shape>,
    ) -> Result<ShapeRef, KernelError> {
        let fp = Fingerprint::of(shape, kind, index)?;
        let local = within.and_then(box_of).map(|b| within_box(fp.centre, b));
        Ok(ShapeRef {
            kind,
            index,
            centre: fp.centre,
            size: fp.size,
            geom: fp.geom,
            local,
            normal: fp.normal,
            resolved: true,
            extra: Map::new(),
        })
    }

    pub fn to_json(&self) -> Value {
        let list = |v: V3| json!([v[0], v[1], v[2]]);
        let mut m = Map::new();
        m.insert("kind".into(), json!(self.kind.as_str()));
        m.insert("index".into(), json!(self.index));
        m.insert("centre".into(), list(self.centre));
        m.insert("size".into(), json!(self.size));
        m.insert("geom".into(), json!(self.geom));
        m.insert("local".into(), self.local.map_or(Value::Null, list));
        if let Some(n) = self.normal {
            m.insert("normal".into(), list(n));
        }
        for (k, v) in &self.extra {
            m.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(m)
    }

    /// Read a reference from a document, tolerantly: a missing key takes the old
    /// default, and the old program's names for surface and curve kinds are turned
    /// into plain ones.
    pub fn from_json(v: &Value) -> ShapeRef {
        let known = ["kind", "index", "centre", "size", "geom", "local", "normal"];
        let extra = v
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(k, _)| !known.contains(&k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        ShapeRef {
            kind: v
                .get("kind")
                .and_then(Value::as_str)
                .and_then(RefKind::parse)
                .unwrap_or(RefKind::Edge),
            index: v
                .get("index")
                .and_then(Value::as_u64)
                .map_or(0, |i| i as usize),
            centre: triple(v.get("centre")).unwrap_or([0.0; 3]),
            size: v.get("size").and_then(Value::as_f64).unwrap_or(0.0),
            geom: normalise_geom(v.get("geom").and_then(Value::as_str).unwrap_or("?")),
            local: triple(v.get("local")),
            normal: triple(v.get("normal")),
            resolved: true,
            extra,
        }
    }

    /// How well a candidate fits. Lower is better; infinity means it is definitely
    /// not this one.
    fn score(
        &self,
        candidate: &Shape,
        index: usize,
        centre: V3,
        parent: Option<Box6>,
    ) -> Result<f64, KernelError> {
        let d = dist(centre, self.centre);
        let near_index = |bonus: f64| if index == self.index { bonus } else { 0.0 };

        match self.kind {
            RefKind::Vertex => Ok(match (self.local, parent) {
                (Some(local), Some(b)) => dist(within_box(centre, b), local) - near_index(0.05),
                _ => d - near_index(2.0),
            }),
            RefKind::Face => {
                let geom = candidate.surface_type()?.as_str();
                if self.geom != "?" && geom != self.geom {
                    return Ok(f64::INFINITY);
                }
                let mut norm_penalty = 0.0;
                if let (Some(want), Some(have)) = (self.normal, face_normal(candidate)) {
                    let dot: f64 = (0..3).map(|i| have[i] * want[i]).sum();
                    if dot < 0.6 {
                        return Ok(f64::INFINITY);
                    }
                    norm_penalty = (1.0 - dot) * 25.0;
                }
                let spread = if parent.is_some() {
                    span(parent)
                } else {
                    100.0
                };
                let norm_dist = d / spread.max(1.0);
                let local_offset = match (self.local, parent) {
                    (Some(local), Some(b)) => dist(within_box(centre, b), local),
                    _ => 0.0,
                };
                let reference = self.size.max(1e-6);
                let size_err = (candidate.area()? - self.size).abs() / reference;
                let score =
                    norm_penalty + local_offset * 15.0 + norm_dist * 8.0 + size_err.min(3.0) * 3.0;
                Ok(score - near_index(0.5))
            }
            RefKind::Edge => {
                let geom = candidate.curve_type()?.as_str();
                let reference = self.size.max(1e-6);
                let size_err = (candidate.length()? - self.size).abs() / reference;

                if let (Some(local), Some(b)) = (self.local, parent) {
                    let local_offset = dist(within_box(centre, b), local);
                    if local_offset < 0.25 {
                        let mut score = local_offset * 15.0
                            + (d / POSITION_TOLERANCE.max(1.0)) * 2.0
                            + size_err * 2.0;
                        if geom != self.geom {
                            score += 6.0;
                        }
                        return Ok(score - near_index(0.5));
                    }
                }
                if d > POSITION_TOLERANCE {
                    return Ok(f64::INFINITY);
                }
                if size_err > SIZE_TOLERANCE && d > 1e-6 {
                    return Ok(f64::INFINITY);
                }
                let mut score = d * 10.0 + size_err * 4.0;
                if geom != self.geom {
                    score += 6.0;
                }
                Ok(score - near_index(0.5))
            }
        }
    }

    pub(crate) fn resolve_in(
        &mut self,
        shape: &Shape,
        cache: &mut Cache,
    ) -> Result<Option<Shape>, KernelError> {
        let parent = cache.parent(shape);
        let count = cache.pool(shape, self.kind)?.len();
        if count == 0 {
            self.resolved = false;
            return Ok(None);
        }
        let mut best: Option<usize> = None;
        let mut best_score = f64::INFINITY;
        for i in 0..count {
            let candidate = cache.pool(shape, self.kind)?[i].clone();
            let centre = cache.centre(shape, self.kind, i)?;
            let s = self.score(&candidate, i, centre, parent)?;
            if s < best_score {
                best = Some(i);
                best_score = s;
            }
        }

        if let Some(b) = best {
            if self.kind == RefKind::Vertex {
                // the nearest corner always exists, so nearness alone would accept any
                // shape at all: a corner that is nowhere near the same place within the
                // part is not that corner
                let limit = if self.local.is_some() && parent.is_some() {
                    VERTEX_TOLERANCE
                } else {
                    span(parent)
                };
                if best_score > limit {
                    self.resolved = false;
                    return Ok(None);
                }
            }
            if self.kind == RefKind::Face {
                // found, but placed impossibly far off: still handed back, marked unsure
                let centre = cache.centre(shape, self.kind, b)?;
                if best_score > 30.0
                    || dist(centre, self.centre)
                        > (POSITION_TOLERANCE * 10.0).max(span(parent) * 2.0)
                {
                    self.resolved = false;
                    return Ok(Some(cache.pool(shape, self.kind)?[b].clone()));
                }
            }
            self.resolved = true;
            return Ok(Some(cache.pool(shape, self.kind)?[b].clone()));
        }

        // last resort: the raw index, if it still exists
        self.resolved = false;
        let pool = cache.pool(shape, self.kind)?;
        Ok(pool.get(self.index).cloned())
    }

    /// Whether `face` can be the face this reference was taken from: a surface of the same kind
    /// that looks much the same way. What [`ShapeRef::resolve`] hands back when nothing fits is
    /// only the face that has the old number now, and this tells the two apart.
    pub fn could_be(&self, face: &Shape) -> Result<bool, KernelError> {
        if self.geom != "?" && face.surface_type()?.as_str() != self.geom {
            return Ok(false);
        }
        Ok(match (self.normal, face_normal(face)) {
            (Some(want), Some(have)) => (0..3).map(|i| have[i] * want[i]).sum::<f64>() >= 0.6,
            _ => true,
        })
    }

    /// Find this reference's sub-shape in `shape` after a rebuild.
    pub fn resolve(&mut self, shape: &Shape) -> Result<Option<Shape>, KernelError> {
        self.resolve_in(shape, &mut Cache::default())
    }

    pub(crate) fn rebind_in(
        &mut self,
        shape: &Shape,
        cache: &mut Cache,
    ) -> Result<Option<Shape>, KernelError> {
        let found = self.resolve_in(shape, cache)?;
        if let Some(f) = &found
            && self.resolved
        {
            let position = cache
                .pool(shape, self.kind)?
                .iter()
                .position(|c| c.same_as(f));
            if let Some(i) = position {
                let fp = Fingerprint::of(f, self.kind, i)?;
                self.index = i;
                self.centre = fp.centre;
                self.size = fp.size;
                self.geom = fp.geom;
                if fp.normal.is_some() {
                    self.normal = fp.normal;
                }
                self.local = cache.parent(shape).map(|b| within_box(self.centre, b));
            }
        }
        Ok(found)
    }

    /// Resolve, then refresh what is remembered from what was found, so the next
    /// rebuild starts from where the thing is now.
    pub fn rebind(&mut self, shape: &Shape) -> Result<Option<Shape>, KernelError> {
        self.rebind_in(shape, &mut Cache::default())
    }
}

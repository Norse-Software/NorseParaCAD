use serde_json::Value;
use sf_kernel::{KernelError, Shape};

use crate::shape_ref::{Cache, RefKind, ShapeRef};

/// An ordered collection of references, as a fillet or a shell keeps its picks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefSet {
    pub refs: Vec<ShapeRef>,
}

impl RefSet {
    pub fn new() -> Self {
        RefSet::default()
    }

    pub fn len(&self) -> usize {
        self.refs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.refs.is_empty()
    }

    /// Add a reference, unless one of the same kind is already at the same place.
    pub fn add(&mut self, r: ShapeRef) {
        let at = |a: &ShapeRef| {
            (0..3)
                .map(|i| (a.centre[i] - r.centre[i]).powi(2))
                .sum::<f64>()
                .sqrt()
                < 1e-6
        };
        if self.refs.iter().any(|e| e.kind == r.kind && at(e)) {
            return;
        }
        self.refs.push(r);
    }

    /// Record references to the `picked` edges or faces, relative to `shape`.
    ///
    /// The picked ones usually belong to `shape`, but not always: a feature's dialog
    /// shows the result it would give, so the next pick can land on a body one
    /// operation ahead of the one the reference is stored against. When the pick is
    /// not found in `shape` by identity, its fingerprint is taken from itself and only
    /// the index is recovered, by looking for it.
    pub fn capture_from(
        &mut self,
        shape: &Shape,
        kind: RefKind,
        picked: &[Shape],
    ) -> Result<(), KernelError> {
        if kind == RefKind::Vertex {
            return Err(KernelError("corners are not picked this way".to_owned()));
        }
        let pool = if kind == RefKind::Edge {
            shape.edges()?
        } else {
            shape.faces()?
        };
        for target in picked {
            if let Some(index) = pool.iter().position(|c| c.same_as(target)) {
                self.add(ShapeRef::capture(&pool[index], kind, index, Some(shape))?);
                continue;
            }
            let mut r = ShapeRef::capture(target, kind, 0, Some(shape))?;
            if let Some(found) = r.resolve(shape)? {
                r.index = pool.iter().position(|c| c.same_as(&found)).unwrap_or(0);
            }
            self.add(r);
        }
        Ok(())
    }

    /// Find every reference in `shape`. Returns the sub-shapes found (each once) and
    /// the positions in this set of the references that were lost or not sure.
    pub fn resolve_all(&mut self, shape: &Shape) -> Result<(Vec<Shape>, Vec<usize>), KernelError> {
        let mut found: Vec<Shape> = Vec::new();
        let mut lost = Vec::new();
        // every reference looks through the same faces and edges of the same shape, so
        // they are listed and measured once for all of them
        let mut cache = Cache::default();
        for (n, r) in self.refs.iter_mut().enumerate() {
            match r.rebind_in(shape, &mut cache)? {
                None => lost.push(n),
                Some(sub) => {
                    if !found.iter().any(|f| sub.same_as(f)) {
                        found.push(sub);
                    }
                    if !r.resolved {
                        lost.push(n);
                    }
                }
            }
        }
        Ok((found, lost))
    }

    pub fn to_json(&self) -> Vec<Value> {
        self.refs.iter().map(ShapeRef::to_json).collect()
    }

    pub fn from_json(list: &[Value]) -> RefSet {
        RefSet {
            refs: list.iter().map(ShapeRef::from_json).collect(),
        }
    }
}

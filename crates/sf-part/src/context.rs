//! The state threaded through a rebuild.

use std::collections::HashMap;

use indexmap::IndexMap;
use sf_core::expr;
use sf_kernel::{BoolOp, Shape};
use sf_sketch::{Plane, Sketch};

use crate::error::{Built, FeatureError, fail};
use crate::planes::standard_planes;

/// How a new solid meets the ones already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Join,
    Cut,
    Intersect,
    /// Leave it as a separate solid in the same part.
    NewBody,
}

impl Operation {
    pub fn parse(text: &str) -> Option<Operation> {
        match text {
            "join" => Some(Operation::Join),
            "cut" => Some(Operation::Cut),
            "intersect" => Some(Operation::Intersect),
            "new" => Some(Operation::NewBody),
            _ => None,
        }
    }

    /// The boolean that replays a feature's tool elsewhere: a body made "new" is
    /// joined when copied.
    pub fn replay_op(self) -> BoolOp {
        self.bool_op().unwrap_or(BoolOp::Join)
    }

    fn bool_op(self) -> Option<BoolOp> {
        match self {
            Operation::Join => Some(BoolOp::Join),
            Operation::Cut => Some(BoolOp::Cut),
            Operation::Intersect => Some(BoolOp::Intersect),
            Operation::NewBody => None,
        }
    }
}

/// One solid in the part. A part with several is a multibody part.
#[derive(Debug, Clone)]
pub struct Body {
    pub name: String,
    pub shape: Shape,
    /// The id of the feature that made this body (0 when unknown). It does not change when the
    /// body is renamed, so it is what a setting kept per body (such as the material of a stress
    /// check) can follow.
    pub origin: i64,
}

impl Body {
    pub fn valid(&self) -> bool {
        !self.shape.is_null()
    }
}

/// A reference that was found again and now says where its thing is: the change to write
/// into the feature that holds it, at `pointer` (a JSON pointer inside the feature).
#[derive(Debug, Clone, PartialEq)]
pub struct RefUpdate {
    pub feature: i64,
    pub pointer: String,
    pub value: serde_json::Value,
}

/// Which feature made each face of the part and which last changed it: kept, when asked for,
/// while the part is rebuilt (see [`BuildContext::track_lineage`]). The lists follow the faces of
/// `shape` (the part as one shape) in their order.
#[derive(Debug, Clone)]
pub struct Lineage {
    pub shape: Shape,
    /// The bodies `shape` was made of, to see cheaply whether a feature changed anything.
    bodies: Vec<Shape>,
    pub made: Vec<i64>,
    pub changed: Vec<i64>,
}

impl Lineage {
    /// The feature that made `face` and the one that last changed it, if it is a face of the part.
    pub fn of(&self, face: &Shape) -> Option<(i64, i64)> {
        let faces = self.shape.faces().ok()?;
        let i = faces.iter().position(|f| f.same_as(face))?;
        Some((self.made[i], self.changed[i]))
    }
}

pub struct BuildContext {
    pub ref_updates: Vec<RefUpdate>,
    /// Kept face by face when `track_lineage` is on: which feature made each face.
    pub lineage: Option<Lineage>,
    pub track_lineage: bool,
    /// The names and types of the features built so far, by id, for messages.
    pub names: HashMap<i64, (String, String)>,
    pub scope: HashMap<String, f64>,
    pub bodies: Vec<Body>,
    pub sketches: IndexMap<i64, Sketch>,
    /// Sketches in space (3D sketches), solved, by feature id.
    pub space_sketches: IndexMap<i64, sf_sketch::SpaceSketch>,
    pub planes: IndexMap<String, Plane>,
    /// Work axes, work points and coordinate systems.
    pub work: crate::workgeo::WorkGeo,
    /// feature id -> the solid it made and how it was applied, for the
    /// features that replay earlier ones (pattern, mirror)
    pub tools: HashMap<i64, (Shape, Operation)>,
    pub log: Vec<String>,
    /// What features worked out while they built (weld volumes, a frame's cut list ...), by
    /// feature id: read back by the report commands.
    pub reports: Vec<(i64, serde_json::Value)>,
    /// The reference meshes brought in so far. They are not solids: nothing is built on them.
    pub meshes: Vec<crate::meshref::MeshBody>,
    /// The sheet-metal part being built: its base and the flanges so far.
    pub sheet: Option<sf_sheet::Tree>,
    /// What the ordinary features did to its body, for the flat pattern.
    pub(crate) sheet_log: crate::features::sheet_flat::SheetLog,
    /// The folder the document is saved in, which a relative path in it is
    /// relative to.
    pub base_dir: String,
    /// Whose code a code feature would be, for the question whether it may run.
    pub who: crate::CodeWho,
}

impl BuildContext {
    pub fn new(scope: HashMap<String, f64>) -> Self {
        BuildContext {
            ref_updates: Vec::new(),
            lineage: None,
            track_lineage: false,
            names: HashMap::new(),
            scope,
            bodies: Vec::new(),
            sketches: IndexMap::new(),
            space_sketches: IndexMap::new(),
            planes: standard_planes(),
            work: crate::workgeo::WorkGeo::default(),
            tools: HashMap::new(),
            log: Vec::new(),
            reports: Vec::new(),
            meshes: Vec::new(),
            sheet: None,
            sheet_log: Default::default(),
            base_dir: String::new(),
            who: crate::CodeWho::default(),
        }
    }

    /// The path a sweep or a pattern follows, from the feature `id`: a sketch in space (its
    /// longest chain of curves), or a 2D sketch (its longest chain).
    pub fn path_wire(&self, id: i64, name: &str) -> Built<Shape> {
        let wrap = |e: sf_kernel::KernelError| crate::FeatureError(format!("{name}: {e}"));
        if let Some(space) = self.space_sketches.get(&id) {
            return sf_profile::space_path_wire(space).map_err(wrap);
        }
        let Some(sketch) = self.sketches.get(&id) else {
            return Err(crate::FeatureError(format!(
                "{name}: its path sketch is missing"
            )));
        };
        sf_profile::sketch_path_wire(sketch).map_err(wrap)
    }

    /// Evaluate an expression; a failure says what it was for.
    pub fn evaluate(&self, expression: &str, what: &str) -> Built<f64> {
        expr::evaluate_lists(expression, &self.scope)
            .map_err(|e| FeatureError(format!("{what}: {e}")))
    }

    /// After feature `id` was built: note which faces it made and which it changed. Nothing is
    /// done unless `track_lineage` is on, or when the feature left every body as it was.
    pub fn note_lineage(&mut self, id: i64) -> Built {
        if !self.track_lineage {
            return Ok(());
        }
        let bodies: Vec<Shape> = self.live().iter().map(|b| b.shape.clone()).collect();
        if let Some(l) = &self.lineage
            && l.bodies.len() == bodies.len()
            && l.bodies.iter().zip(&bodies).all(|(a, b)| a.same_as(b))
        {
            return Ok(());
        }
        let after = self.shape().unwrap_or_else(Shape::null);
        let (made, changed) = match &self.lineage {
            Some(l) => sf_kernel::surface::face_lineage(&l.shape, &l.made, &l.changed, &after, id)?,
            None => sf_kernel::surface::face_lineage(&Shape::null(), &[], &[], &after, id)?,
        };
        self.lineage = Some(Lineage {
            shape: after,
            bodies,
            made,
            changed,
        });
        Ok(())
    }

    /// The feature that made `face` (a face of the part as it is now), and the one that last
    /// changed it. `None` when lineage is not kept or the face is not found.
    pub fn made_by(&self, face: &Shape) -> Option<(i64, i64)> {
        self.lineage.as_ref()?.of(face)
    }

    // -- the bodies -------------------------------------------------------

    /// Positions in `bodies` of those that hold a shape.
    fn live_indices(&self) -> Vec<usize> {
        (0..self.bodies.len())
            .filter(|&i| self.bodies[i].valid())
            .collect()
    }

    pub fn live(&self) -> Vec<&Body> {
        self.bodies.iter().filter(|b| b.valid()).collect()
    }

    /// Everything in the part as one shape. A single body is returned as itself
    /// rather than wrapped, so the common case never pays for a compound.
    pub fn shape(&self) -> Option<Shape> {
        let live = self.live();
        match live.len() {
            0 => None,
            1 => Some(live[0].shape.clone()),
            _ => Some(sf_kernel::compound(
                &live.iter().map(|b| &b.shape).collect::<Vec<_>>(),
            )),
        }
    }

    /// Replace the part's geometry wholesale, keeping one body: the first one's
    /// name, so moving a part of several bodies leaves one body.
    pub fn set_shape(&mut self, shape: Option<Shape>) {
        match shape {
            None => self.bodies.clear(),
            Some(shape) => {
                let name = match self.bodies.first() {
                    Some(first) => first.name.clone(),
                    None => self.next_name(),
                };
                let origin = self.bodies.first().map_or(0, |b| b.origin);
                self.bodies = vec![Body {
                    name,
                    shape,
                    origin,
                }];
            }
        }
    }

    pub fn next_name(&self) -> String {
        let taken: Vec<&str> = self.bodies.iter().map(|b| b.name.as_str()).collect();
        let mut i = 1;
        while taken.contains(&format!("Solid{i}").as_str()) {
            i += 1;
        }
        format!("Solid{i}")
    }

    pub fn body_named(&self, name: &str) -> Option<usize> {
        self.bodies.iter().position(|b| b.name == name)
    }

    pub fn require_shape(&self, what: &str) -> Built<Shape> {
        self.shape().map_or_else(
            || {
                let meshes = crate::meshref::only_meshes(&self.meshes);
                fail(format!("{what} needs an existing body{meshes}"))
            },
            Ok,
        )
    }

    /// Combine a tool solid into the part according to `op`.
    ///
    /// The very first solid in an empty part becomes a body whatever the
    /// operation says: there is nothing to join to, cut from or intersect with.
    pub fn apply(
        &mut self,
        tool: Shape,
        op: Operation,
        feature_id: i64,
        target: &str,
        name: &str,
    ) -> Built {
        self.tools.insert(feature_id, (tool.clone(), op));
        let fresh_name = |ctx: &BuildContext| {
            if name.is_empty() {
                ctx.next_name()
            } else {
                name.to_owned()
            }
        };

        if self.live_indices().is_empty() {
            let name = fresh_name(self);
            self.bodies = vec![Body {
                name,
                shape: tool,
                origin: feature_id,
            }];
            return Ok(());
        }
        let Some(bool_op) = op.bool_op() else {
            let name = fresh_name(self);
            self.bodies.push(Body {
                name,
                shape: tool,
                origin: feature_id,
            });
            return Ok(());
        };

        let live = self.live_indices();
        let index = if target.is_empty() {
            None
        } else {
            self.body_named(target)
        }
        .or_else(|| self.touching(&tool))
        .unwrap_or(live[0]);
        let combined = sf_kernel::combine(&self.bodies[index].shape, &tool, bool_op)?;
        self.bodies[index].shape = combined;
        Ok(())
    }

    /// Which body a picked face or edge belongs to.
    pub fn owner_of(&self, sub: &Shape) -> Option<usize> {
        self.live_indices().into_iter().find(|&i| {
            let shape = &self.bodies[i].shape;
            [shape.faces(), shape.edges()]
                .into_iter()
                .any(|list| list.is_ok_and(|l| l.iter().any(|c| c.same_as(sub))))
        })
    }

    /// The body a feature that changes one should work on: with a single body there
    /// is no question, and with several it is the one that holds `near`.
    pub fn require_body(&self, what: &str, near: Option<&Shape>) -> Built<usize> {
        let live = self.live_indices();
        let Some(&first) = live.first() else {
            let meshes = crate::meshref::only_meshes(&self.meshes);
            return fail(format!("{what} needs an existing body{meshes}"));
        };
        if live.len() == 1 {
            return Ok(first);
        }
        Ok(near.and_then(|n| self.owner_of(n)).unwrap_or(first))
    }

    /// The body a tool actually meets, when there is more than one. Without it a
    /// cut aimed at the second solid would silently be taken out of the first.
    pub fn touching(&self, tool: &Shape) -> Option<usize> {
        let live = self.live_indices();
        if live.len() == 1 {
            return Some(live[0]);
        }
        live.into_iter()
            .find(|&i| overlaps(&self.bodies[i].shape, tool))
    }
}

/// Whether two solids share any volume, bounding boxes checked first. When the
/// check itself fails they are taken to overlap.
fn overlaps(a: &Shape, b: &Shape) -> bool {
    let (Ok(Some(ab)), Ok(Some(bb))) = (a.bounding_box(), b.bounding_box()) else {
        return true;
    };
    if (0..3).any(|i| ab.max[i] < bb.min[i] || bb.max[i] < ab.min[i]) {
        return false;
    }
    match sf_kernel::boolean(a, b, BoolOp::Intersect) {
        Ok(common) => common.properties().map_or(true, |p| p.volume > 1e-9),
        Err(_) => true,
    }
}

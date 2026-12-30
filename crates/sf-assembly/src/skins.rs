//! The sculpts of the parts an assembly places.
//!
//! A sculpt lives inside its part document (`extra/sculpt.json`), so an assembly that places the
//! part file has to evaluate it itself: the skin of every sculpt (the frame and the visible
//! layers) in the part's own coordinates, kept per file and time stamp ([`SkinCache`]), and then
//! the skin of every component where it sits: flipped along the axes the component is mirrored
//! in, turned and shifted by its placement, with the triangles wound outwards also for a mirror
//! image. What is shown, drawn, exported and picked is that placed skin.
//!
//! Mass properties, interference checks and constraints keep using the solids; only pictures and
//! mesh exports use the skins.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use sf_core::model::{DocKind, Document};
use sf_kernel::Shape;
use sf_sculpt::commands::store::{Entry, Store};
use sf_sculpt::eval::evaluated;
use sf_sculpt::{Frame, Rig};

use crate::model::Occurrence;
use crate::placement::V3;

/// The angle (degrees) above which two triangles that meet at a point are drawn with a hard
/// edge between them: a box edge stays sharp, a smooth bump stays smooth.
pub const CREASE_DEGREES: f64 = 40.0;

/// One sculpt of a part, evaluated, in the part's own coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PartSkin {
    pub sculpt: String,
    /// The body of the part it hangs on (the skin takes the place of that body), if any. A
    /// sculpt on a box, cylinder or sphere frame hangs on no body and is drawn in addition.
    pub body: Option<String>,
    pub points: Vec<V3>,
    /// Wound outwards.
    pub triangles: Vec<[u32; 3]>,
}

/// What the sculpts of a part file come to.
#[derive(Clone)]
pub struct PartSkins {
    pub skins: Vec<PartSkin>,
    /// The bodies a skin takes the place of.
    pub covered: Vec<String>,
    /// The bodies of the part that no skin covers, as one shape (the part's own coordinates).
    pub rest: Option<Shape>,
    /// The look the part says it has (its appearance, else the colour of its material).
    pub colour: Option<[u8; 3]>,
    /// Sculpts that could not be evaluated (their body is gone, say): the solid is drawn.
    pub errors: Vec<String>,
}

/// A triangle mesh ready to draw with a crease angle: every corner of every triangle is its own
/// node, and its normal is the area-weighted average of the normals of the triangles that meet
/// at that point and lean less than `crease_degrees` away from this triangle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrawMesh {
    pub positions: Vec<f64>,
    pub normals: Vec<f64>,
    pub indices: Vec<u32>,
}

/// A sculpt of a component where it sits.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSkin {
    pub sculpt: String,
    pub body: Option<String>,
    /// Shared vertices, in the assembly's coordinates.
    pub points: Vec<V3>,
    /// Wound outwards (a mirror image has its winding turned).
    pub triangles: Vec<[u32; 3]>,
    /// The same, with a node per corner and creased normals.
    pub mesh: DrawMesh,
}

/// What is drawn for a component that has sculpts: its skins, and the bodies of the part that
/// no skin covers, all where the component sits.
#[derive(Clone)]
pub struct ComponentDisplay {
    pub occurrence: i64,
    pub name: String,
    pub file: PathBuf,
    pub colour: Option<[u8; 3]>,
    pub skins: Vec<PlacedSkin>,
    pub rest: Option<Shape>,
}

/// How often the caches answered and how often they had to work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkinStats {
    /// Part files: a sculpt evaluated once for each state of the file.
    pub part_hits: u64,
    pub part_misses: u64,
    /// Components: a skin placed once for each state of the file and the placement.
    pub placed_hits: u64,
    pub placed_misses: u64,
}

/// What is kept for a part file: its time stamp and size, and its sculpts.
type PartEntry = (SystemTime, u64, Option<Rc<PartSkins>>);

/// What is kept for a component: the key it was made for and its display.
type PlacedEntry = (u64, Option<Rc<ComponentDisplay>>);

/// Makes the rig of one sculpt, given the bodies of the part by name.
pub type RigMaker<'a> = dyn FnMut(&Entry, &[(String, Shape)]) -> Result<Rig, String> + 'a;

/// The skins of the parts and of the components, kept until the file or the placement changes.
#[derive(Default)]
pub struct SkinCache {
    /// By file and variant.
    parts: HashMap<(PathBuf, Option<String>), PartEntry>,
    placed: HashMap<(String, i64), PlacedEntry>,
    pub stats: SkinStats,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-300 {
        a.map(|c| c / l)
    } else {
        [0.0; 3]
    }
}

/// Draw a mesh with creased normals (see [`DrawMesh`]).
pub fn creased(points: &[V3], triangles: &[[u32; 3]], crease_degrees: f64) -> DrawMesh {
    // the face normal of each triangle, not unit (its length is twice the area)
    let face: Vec<V3> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    let mut at_vertex: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (k, t) in triangles.iter().enumerate() {
        for &i in t {
            at_vertex[i as usize].push(k);
        }
    }
    let limit = crease_degrees.to_radians().cos();
    let mut out = DrawMesh {
        positions: Vec::with_capacity(triangles.len() * 9),
        normals: Vec::with_capacity(triangles.len() * 9),
        indices: Vec::with_capacity(triangles.len() * 3),
    };
    for (k, t) in triangles.iter().enumerate() {
        let own = unit(face[k]);
        for &i in t {
            let mut sum = [0.0; 3];
            for &j in &at_vertex[i as usize] {
                // a triangle with no area has no direction to share
                if dot(unit(face[j]), own) >= limit {
                    for c in 0..3 {
                        sum[c] += face[j][c];
                    }
                }
            }
            out.positions.extend(points[i as usize]);
            out.normals.extend(unit(sum));
            out.indices.push(out.indices.len() as u32);
        }
    }
    out
}

fn base_of(path: Option<&Path>) -> String {
    path.and_then(Path::parent)
        .map_or_else(String::new, |p| p.display().to_string())
}

/// Evaluate every sculpt of a document in its own coordinates. `rig_of` makes the rig of one
/// sculpt (the frame and the skin it hangs on), given the bodies of the part by name; it is only
/// asked for sculpts that are on a body, so a part with only box sculpts is not rebuilt for
/// them (it is rebuilt for the bodies the skins leave alone).
///
/// `None` when the document has no sculpts at all.
pub fn evaluate_document(
    doc: &Document,
    path: Option<&Path>,
    rig_of: &mut RigMaker,
) -> Option<PartSkins> {
    if doc.kind != DocKind::Part {
        return None;
    }
    let store = Store::read(doc).ok()?;
    if store.sculpts.is_empty() {
        return None;
    }
    // the part as it builds now, for its bodies
    let who = sf_part::CodeWho {
        doc: None,
        path: path.map(Path::to_path_buf),
        from_disk: true,
    };
    let built = sf_part::rebuild_as(&doc.model, &base_of(path), &who);
    let bodies: Vec<(String, Shape)> = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| (b.name.clone(), b.shape.clone()))
        .collect();
    // the shapes the skins are made on: bodies that touch share one skin over their union
    let skinned = sf_sculpt_brep::skin_bodies(bodies.clone());
    let skin_shapes: Vec<(String, Shape)> = skinned
        .iter()
        .map(|b| (b.name.clone(), b.shape.clone()))
        .collect();
    let mut out = PartSkins {
        skins: Vec::new(),
        covered: Vec::new(),
        rest: None,
        colour: {
            let text = |k: &str| doc.model[k].as_str().unwrap_or("").to_owned();
            sf_core::materials::colour_of(&text("material"), &text("appearance"))
        },
        errors: Vec::new(),
    };
    for e in &store.sculpts {
        match rig_of(e, &skin_shapes) {
            Err(m) => out.errors.push(format!("{}: {m}", e.name)),
            Ok(rig) => {
                let ev = evaluated(&e.sculpt, &rig);
                let body = e.sculpt.brep.as_ref().map(|b| b.body.clone());
                if ev.points.is_empty() || ev.triangles.is_empty() {
                    out.errors.push(format!("{}: the skin is empty", e.name));
                    continue;
                }
                // the skin takes the place of its body and of every body it covers with it
                let under = skinned
                    .iter()
                    .find(|x| Some(&x.name) == body.as_ref())
                    .map(|x| x.covers.clone())
                    .unwrap_or_default();
                for b in body.iter().chain(&under) {
                    if !out.covered.contains(b) {
                        out.covered.push(b.clone());
                    }
                }
                out.skins.push(PartSkin {
                    sculpt: e.name.clone(),
                    body,
                    points: ev.points,
                    triangles: ev.triangles,
                });
            }
        }
    }
    let loose: Vec<&Shape> = bodies
        .iter()
        .filter(|(n, _)| !out.covered.contains(n))
        .map(|(_, s)| s)
        .collect();
    out.rest = match loose.len() {
        0 => None,
        1 => Some(loose[0].clone()),
        _ => Some(sf_kernel::compound(&loose)),
    };
    Some(out)
}

/// The rig of a sculpt that is read from a file: a box, cylinder or sphere from the document,
/// a body from the body of the part as it builds now.
pub fn file_rig(e: &Entry, bodies: &[(String, Shape)]) -> Result<Rig, String> {
    if let Some(r) = Rig::analytic(&e.sculpt) {
        return Ok(r);
    }
    let Some(binding) = &e.sculpt.brep else {
        return Err("it is on a body but has no binding to it".to_owned());
    };
    let Some((_, shape)) = bodies.iter().find(|(n, _)| *n == binding.body) else {
        return Err(format!(
            "the body `{}` it hangs on is not in the part",
            binding.body
        ));
    };
    let (frame, _lost) =
        sf_sculpt_brep::BrepFrame::restore(binding, shape.clone()).map_err(|e| e.to_string())?;
    let frame: Rc<dyn Frame> = Rc::new(frame);
    Ok(Rig {
        frame,
        skin: Rc::new(binding.skin(e.sculpt.n)),
    })
}

/// A flip along the axes `mask` says, in the part's own coordinates.
fn flip(mask: [bool; 3], v: V3) -> V3 {
    [0, 1, 2].map(|k| if mask[k] { -v[k] } else { v[k] })
}

/// Where a component puts a point of its part: flipped along the axes it is mirrored in,
/// turned about its own origin, then shifted. The same steps, in the same order, as the
/// component's solid goes through.
pub fn place_point(o: &Occurrence, p: V3) -> V3 {
    o.placement.apply_point(flip(o.reflect(), p))
}

/// A skin of a part where a component sits. A mirror image (an odd number of flips) has its
/// triangles turned round so they still face outwards.
pub fn place_skin(o: &Occurrence, s: &PartSkin) -> PlacedSkin {
    let points: Vec<V3> = s.points.iter().map(|p| place_point(o, *p)).collect();
    let turn = o.reflect().iter().filter(|f| **f).count() % 2 == 1;
    let triangles: Vec<[u32; 3]> = s
        .triangles
        .iter()
        .map(|&[a, b, c]| if turn { [a, c, b] } else { [a, b, c] })
        .collect();
    let mesh = creased(&points, &triangles, CREASE_DEGREES);
    PlacedSkin {
        sculpt: s.sculpt.clone(),
        body: s.body.clone(),
        points,
        triangles,
        mesh,
    }
}

fn stamp_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl SkinCache {
    /// The sculpts of a part file (as one of its variants), evaluated: once for each state of the
    /// file. `None` when the file has none (or is not a part).
    pub fn part(&mut self, path: &Path, variant: Option<&str>) -> Option<Rc<PartSkins>> {
        let key = (crate::library::normalise(path), variant.map(str::to_owned));
        let stamp = stamp_of(path)?;
        let epoch = sf_part::code_epoch();
        if let Some((t, e, v)) = self.parts.get(&key)
            && *t == stamp
            && *e == epoch
        {
            self.stats.part_hits += 1;
            return v.clone();
        }
        self.stats.part_misses += 1;
        let value = crate::variants::read_variant(path, variant)
            .ok()
            .and_then(|doc| evaluate_document(&doc, Some(path), &mut file_rig))
            .map(Rc::new);
        self.parts.insert(key, (stamp, epoch, value.clone()));
        value
    }

    /// The display of one component, or `None` when its part has no sculpt that can be shown.
    /// Kept until the part file or the component's placement changes.
    pub fn component(
        &mut self,
        doc: &str,
        o: &Occurrence,
        path: &Path,
    ) -> Option<Rc<ComponentDisplay>> {
        let stamp = stamp_of(path)?;
        let mut h = DefaultHasher::new();
        stamp.hash(&mut h);
        sf_part::code_epoch().hash(&mut h);
        crate::library::key_for(path).hash(&mut h);
        let variant = crate::variants::variant_of(o);
        variant.hash(&mut h);
        o.name.hash(&mut h);
        for c in o.placement.position.iter().chain(&o.placement.rotation) {
            c.to_bits().hash(&mut h);
        }
        o.reflect().hash(&mut h);
        let key = h.finish();
        let slot = (doc.to_owned(), o.id);
        if let Some((k, v)) = self.placed.get(&slot)
            && *k == key
        {
            self.stats.placed_hits += 1;
            return v.clone();
        }
        self.stats.placed_misses += 1;
        let value = self.part(path, variant.as_deref()).and_then(|part| {
            if part.skins.is_empty() {
                return None;
            }
            Some(Rc::new(ComponentDisplay {
                occurrence: o.id,
                name: o.name.clone(),
                file: path.to_path_buf(),
                colour: part.colour,
                skins: part.skins.iter().map(|s| place_skin(o, s)).collect(),
                rest: part
                    .rest
                    .as_ref()
                    .and_then(|r| crate::rebuild::placed_occurrence(r, o).ok()),
            }))
        });
        self.placed.insert(slot, (key, value.clone()));
        value
    }
}

/// The sculpts of a part that is open in the session (evaluated against the document as it is
/// now, saved or not), as meshes to trace.
pub fn session_part_meshes(
    session: &mut sf_core::session::Session,
    doc: Option<&str>,
) -> Result<Vec<sf_part::commands::render_real::PartSkinMesh>, sf_core::command::CommandError> {
    let id = session.resolve(doc)?;
    let store = {
        let (_, entry) = session.entry(Some(&id))?;
        if entry.doc.kind != DocKind::Part {
            return Ok(Vec::new());
        }
        Store::read(&entry.doc)?
    };
    let mut out = Vec::new();
    for e in &store.sculpts {
        // a sculpt that cannot be evaluated (its body is gone) leaves the solid as it is
        let Ok(rig) = sf_sculpt::commands::store::rig_of_entry(session, &id, e) else {
            continue;
        };
        let ev = evaluated(&e.sculpt, &rig);
        if ev.triangles.is_empty() {
            continue;
        }
        let m = creased(&ev.points, &ev.triangles, CREASE_DEGREES);
        out.push(sf_part::commands::render_real::PartSkinMesh {
            name: e.name.clone(),
            body: e.sculpt.brep.as_ref().map(|b| b.body.clone()),
            covers: rig.frame.covers(),
            mesh: sf_kernel::mesh::FaceMesh {
                deflection: 0.0,
                positions: m.positions,
                normals: m.normals,
                indices: m.indices,
            },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_fold_keeps_a_hard_edge_and_a_gentle_one_is_smoothed() {
        // two triangles meeting at 90 degrees along the x axis share the edge's two points
        let pts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let tris = [[0, 1, 2], [0, 3, 1]];
        let hard = creased(&pts, &tris, 40.0);
        // the first triangle faces +z: all three of its corners keep that normal
        for k in 0..3 {
            assert!((hard.normals[3 * k + 2] - 1.0).abs() < 1e-12, "{k}");
        }
        // with a wide crease angle the two share the edge's points
        let soft = creased(&pts, &tris, 120.0);
        assert!(soft.normals[2] < 0.99, "{:?}", &soft.normals[..3]);
    }
}

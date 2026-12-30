//! Reference meshes: triangles from an STL, 3MF or OBJ that a part shows, measures, cuts in the
//! section view and writes out again. They are not solids, so no other feature can be built on
//! them, and they are kept apart from the bodies of the part everywhere.
//!
//! The feature (`feature.add_mesh`) keeps how the mesh is placed: unit, scale, turn, shift. The
//! triangles are kept once, in the member `extra/meshes.json` of the document, by a key made
//! from their content: the file they came from is not needed again, two features that read the
//! same file share them, and a copy of the document for the undo list shares them too.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use sf_core::model::Document;
use sf_io::meshfile::{
    MAX_COORDINATE, MAX_POINTS, MAX_TRIANGLES, MeshCheck, MeshFile, MeshGroup, check,
};
use sf_kernel::mesh::FaceMesh;

type V3 = [f64; 3];

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "meshes.json";
/// The newest layout of the member this build reads and writes.
pub const STORE_VERSION: u32 = 1;
/// The furthest from the origin a placed mesh may reach, in millimetres (ten kilometres).
pub const MAX_REACH: f64 = 1e7;
/// What a reference mesh is drawn in: a grey no body of the part has by itself.
pub const COLOUR: [u8; 3] = [158, 166, 174];
/// Triangles that meet at less than this angle are drawn as one smooth surface.
const CREASE_DEG: f64 = 30.0;
/// A point with more triangles than this is drawn flat: every pair of them would be compared.
const SMOOTH_VALENCE: usize = 64;

// ------------------------------------------------------------------ the triangles

/// The triangles of a mesh file, in the file's own numbers.
#[derive(Debug)]
pub struct MeshData {
    points: Vec<V3>,
    triangles: Vec<[u32; 3]>,
    groups: Vec<MeshGroup>,
    check: OnceLock<MeshCheck>,
    shading: OnceLock<Shading>,
}

impl PartialEq for MeshData {
    fn eq(&self, o: &MeshData) -> bool {
        self.points == o.points && self.triangles == o.triangles && self.groups == o.groups
    }
}

impl MeshData {
    pub fn of(file: MeshFile) -> MeshData {
        MeshData {
            points: file.points,
            triangles: file.triangles,
            groups: file.groups,
            check: OnceLock::new(),
            shading: OnceLock::new(),
        }
    }

    pub fn points(&self) -> &[V3] {
        &self.points
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    pub fn groups(&self) -> &[MeshGroup] {
        &self.groups
    }

    /// Its measures, in the file's own unit.
    pub fn check(&self) -> &MeshCheck {
        self.check
            .get_or_init(|| check(&self.points, &self.triangles))
    }

    fn shading(&self) -> &Shading {
        self.shading.get_or_init(|| Shading::of(self))
    }

    fn key(&self) -> String {
        let mut h = DefaultHasher::new();
        for p in &self.points {
            p.map(f64::to_bits).hash(&mut h);
        }
        self.triangles.hash(&mut h);
        for g in &self.groups {
            (&g.name, g.first, g.count).hash(&mut h);
        }
        format!("{:016x}", h.finish())
    }
}

/// How the member writes a mesh: the numbers as little-endian bytes in base64.
#[derive(Serialize, Deserialize)]
struct Packed {
    /// Three 64-bit floating point numbers for each point.
    points: String,
    /// Three 32-bit numbers for each triangle.
    triangles: String,
    /// Name, first triangle, how many.
    groups: Vec<(String, u32, u32)>,
}

impl Serialize for MeshData {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = self
            .points
            .iter()
            .flatten()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        let points = STANDARD.encode(bytes);
        let bytes: Vec<u8> = self
            .triangles
            .iter()
            .flatten()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        Packed {
            points,
            triangles: STANDARD.encode(bytes),
            groups: self
                .groups
                .iter()
                .map(|g| (g.name.clone(), g.first, g.count))
                .collect(),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for MeshData {
    /// The document may come from anywhere: nothing in it is taken on trust.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<MeshData, D::Error> {
        let p = Packed::deserialize(d)?;
        let bad = |what: &str| D::Error::custom(format!("a stored mesh is damaged: {what}"));
        let raw = STANDARD
            .decode(p.points)
            .map_err(|_| bad("its points cannot be read"))?;
        let (chunks, rest) = raw.as_chunks::<24>();
        if !rest.is_empty() || chunks.len() > MAX_POINTS {
            return Err(bad("the number of points is wrong"));
        }
        let points: Vec<V3> = chunks
            .iter()
            .map(|c| {
                let (n, _) = c.as_chunks::<8>();
                [n[0], n[1], n[2]].map(f64::from_le_bytes)
            })
            .collect();
        if points
            .iter()
            .flatten()
            .any(|c| !c.is_finite() || c.abs() > MAX_COORDINATE)
        {
            return Err(bad("a point is not a place"));
        }
        let raw = STANDARD
            .decode(p.triangles)
            .map_err(|_| bad("its triangles cannot be read"))?;
        let (chunks, rest) = raw.as_chunks::<12>();
        if !rest.is_empty() || chunks.is_empty() || chunks.len() > MAX_TRIANGLES {
            return Err(bad("the number of triangles is wrong"));
        }
        let triangles: Vec<[u32; 3]> = chunks
            .iter()
            .map(|c| {
                let (n, _) = c.as_chunks::<4>();
                [n[0], n[1], n[2]].map(u32::from_le_bytes)
            })
            .collect();
        if triangles
            .iter()
            .flatten()
            .any(|i| *i as usize >= points.len())
        {
            return Err(bad("a triangle uses a point that is not there"));
        }
        // the groups follow each other and cover every triangle
        let mut at = 0u64;
        let mut groups = Vec::with_capacity(p.groups.len());
        for (name, first, count) in p.groups {
            if u64::from(first) != at || count == 0 {
                return Err(bad("its objects do not fit its triangles"));
            }
            at += u64::from(count);
            groups.push(MeshGroup { name, first, count });
        }
        if at != triangles.len() as u64 {
            return Err(bad("its objects do not fit its triangles"));
        }
        Ok(MeshData {
            points,
            triangles,
            groups,
            check: OnceLock::new(),
            shading: OnceLock::new(),
        })
    }
}

/// A mesh the store and the features share.
#[derive(Debug, Clone, PartialEq)]
struct Shared(Arc<MeshData>);

impl Serialize for Shared {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Shared {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Shared, D::Error> {
        MeshData::deserialize(d).map(|m| Shared(Arc::new(m)))
    }
}

/// The member: every mesh of the document by its key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Store {
    version: u32,
    meshes: BTreeMap<String, Shared>,
}

fn store_of(doc: &Document) -> Result<Arc<Store>, String> {
    match doc.extra.typed::<Store>(MEMBER) {
        None => Ok(Arc::new(Store {
            version: STORE_VERSION,
            meshes: BTreeMap::new(),
        })),
        Some(Err(e)) => Err(format!(
            "the meshes kept in this document cannot be read ({e})"
        )),
        Some(Ok(s)) if s.version > STORE_VERSION => Err(
            "the meshes kept in this document were written by a newer version of the program"
                .to_owned(),
        ),
        Some(Ok(s)) => Ok(s),
    }
}

/// Keep a mesh in the document and give the key it is found by.
pub fn keep(doc: &mut Document, data: MeshData) -> Result<String, String> {
    let mut store = Arc::unwrap_or_clone(store_of(doc)?);
    let base = data.key();
    let mut key = base.clone();
    let mut n = 1;
    // the same content is kept once; other content that happens to get the same key is told apart
    while let Some(have) = store.meshes.get(&key) {
        if *have.0 == data {
            return Ok(key);
        }
        n += 1;
        key = format!("{base}-{n}");
    }
    store.meshes.insert(key.clone(), Shared(Arc::new(data)));
    doc.extra.insert_typed(MEMBER.to_owned(), store);
    Ok(key)
}

/// Let go of the meshes no feature of the document uses. (A step back in the undo list has its
/// own copy of the member, so an undone removal has its triangles.)
pub fn prune(doc: &mut Document) {
    let Ok(store) = store_of(doc) else { return };
    let used: Vec<&str> = crate::commands::features(&doc.model)
        .iter()
        .filter(|f| f["type"] == "mesh")
        .filter_map(|f| f["mesh"].as_str())
        .collect();
    let mut left = store.meshes.clone();
    left.retain(|k, _| used.contains(&k.as_str()));
    if left.len() == store.meshes.len() {
        return;
    }
    if left.is_empty() {
        doc.extra.shift_remove(MEMBER);
    } else {
        doc.extra.insert_typed(
            MEMBER.to_owned(),
            Store {
                version: STORE_VERSION,
                meshes: left,
            },
        );
    }
}

// ------------------------------------------------------------------ a mesh in the part

/// Where a mesh is put, before it is shifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rest {
    /// Where the file has it.
    #[default]
    AsIs,
    /// The middle of its box on the origin.
    Centre,
    /// The middle of its box over the origin, its lowest point at Z = 0.
    Ground,
}

/// How a mesh stands in the part: made larger, turned about X, Y and Z, put to rest, shifted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    /// Millimetres in one of the file's numbers, the scale included.
    pub factor: f64,
    pub turn_deg: V3,
    pub rest: Rest,
    pub shift: V3,
}

impl Placing {
    /// The turns about X, then Y, then Z, as rows of a matrix.
    fn turned(&self, p: V3) -> V3 {
        let [x, y, z] = self.turn_deg.map(turn);
        let p = [p[0], p[1] * x.1 - p[2] * x.0, p[1] * x.0 + p[2] * x.1];
        let p = [p[0] * y.1 + p[2] * y.0, p[1], p[2] * y.1 - p[0] * y.0];
        [p[0] * z.1 - p[1] * z.0, p[0] * z.0 + p[1] * z.1, p[2]]
    }
}

/// The sine and cosine of an angle in degrees, exact at quarter turns.
fn turn(deg: f64) -> (f64, f64) {
    let d = deg.rem_euclid(360.0);
    if d == 0.0 {
        (0.0, 1.0)
    } else if d == 90.0 {
        (1.0, 0.0)
    } else if d == 180.0 {
        (0.0, -1.0)
    } else if d == 270.0 {
        (-1.0, 0.0)
    } else {
        d.to_radians().sin_cos()
    }
}

/// A reference mesh as the part has it after a rebuild.
#[derive(Debug, Clone)]
pub struct MeshBody {
    /// The feature that brought it in, and its name (a mesh is called what its feature is).
    pub feature: i64,
    pub name: String,
    /// The key of its triangles in the document.
    pub key: String,
    pub placing: Placing,
    placed: Option<Arc<Placed>>,
}

/// The triangles where they stand, in millimetres.
#[derive(Debug)]
pub struct Placed {
    pub data: Arc<MeshData>,
    pub points: Vec<V3>,
    pub min: V3,
    pub max: V3,
    placing: Placing,
}

impl MeshBody {
    pub(crate) fn new(feature: i64, name: &str, key: String, placing: Placing) -> MeshBody {
        MeshBody {
            feature,
            name: name.to_owned(),
            key,
            placing,
            placed: None,
        }
    }

    /// The triangles in place. `None` for a part rebuilt without its document (inside another
    /// one): only the feature is known then.
    pub fn placed(&self) -> Option<&Arc<Placed>> {
        self.placed.as_ref()
    }

    /// What `part.meshes`, `part.measure` and `part.rebuild` say about it.
    pub fn summary(&self) -> Value {
        let Some(p) = &self.placed else {
            return json!({"name": self.name, "feature": self.feature});
        };
        let c = p.data.check();
        json!({
            "name": self.name, "feature": self.feature, "kind": "reference_mesh",
            "triangles": p.data.triangles.len(), "points": p.data.points.len(),
            "objects": p.data.groups.iter()
                .map(|g| json!({"name": g.name, "triangles": g.count})).collect::<Vec<_>>(),
            "closed": c.closed(), "open_edges": c.open_edges, "bad_edges": c.bad_edges,
            "inside_out": c.inside_out(),
            "volume": p.volume(), "area": p.area(),
            "bbox": {"min": p.min, "max": p.max},
        })
    }
}

/// Why a mesh cannot be used for what was asked.
pub fn not_a_solid(name: &str) -> String {
    format!(
        "`{name}` is a reference mesh, not a solid: it can be shown, measured, cut in the section view and exported, but it cannot be rounded, joined, cut or built on"
    )
}

/// The same for several, for a feature that found no solid to work on. Empty without meshes.
pub(crate) fn only_meshes(meshes: &[MeshBody]) -> String {
    match meshes {
        [] => String::new(),
        [m, ..] => format!("; {}", not_a_solid(&m.name)),
    }
}

/// Give the meshes of a rebuild their triangles from the document they belong to. A mesh whose
/// triangles are missing, or that would stand out of reach, is an error on its feature.
pub(crate) fn attach(built: &mut crate::Rebuilt, doc: &Document) {
    if built.meshes.is_empty() {
        return;
    }
    let store = store_of(doc);
    let errors = &mut built.errors;
    built.meshes.retain_mut(|m| {
        let placed = store.as_ref().map_err(String::clone).and_then(|s| {
            let data = s.meshes.get(&m.key).ok_or_else(|| {
                "its triangles are not kept in this document; bring the file in again".to_owned()
            })?;
            Placed::of(Arc::clone(&data.0), m.placing)
        });
        match placed {
            Ok(p) => {
                m.placed = Some(Arc::new(p));
                true
            }
            Err(e) => {
                errors.push((m.feature, format!("{}: {e}", m.name)));
                false
            }
        }
    });
}

impl Placed {
    fn of(data: Arc<MeshData>, placing: Placing) -> Result<Placed, String> {
        let mut points: Vec<V3> = data
            .points
            .iter()
            .map(|p| placing.turned(p.map(|c| c * placing.factor)))
            .collect();
        let bounds = |points: &[V3]| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in points {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (lo, hi)
        };
        let (lo, hi) = bounds(&points);
        let middle = [0, 1, 2].map(|k| 0.5 * (lo[k] + hi[k]));
        let from = match placing.rest {
            Rest::AsIs => [0.0; 3],
            Rest::Centre => middle,
            Rest::Ground => [middle[0], middle[1], lo[2]],
        };
        for p in &mut points {
            for k in 0..3 {
                p[k] = p[k] - from[k] + placing.shift[k];
            }
        }
        let (min, max) = bounds(&points);
        if min
            .iter()
            .chain(&max)
            .any(|c| !c.is_finite() || c.abs() > MAX_REACH)
        {
            return Err(format!(
                "it would reach further than {} km from the origin; check the unit, the scale and where the file has it (place centre moves it to the origin)",
                MAX_REACH / 1e6
            ));
        }
        Ok(Placed {
            data,
            points,
            min,
            max,
            placing,
        })
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.data.triangles
    }

    /// In square millimetres.
    pub fn area(&self) -> f64 {
        self.data.check().area * self.placing.factor.powi(2)
    }

    /// In cubic millimetres. `None` when the mesh is not closed.
    pub fn volume(&self) -> Option<f64> {
        Some(self.data.check().volume()? * self.placing.factor.powi(3))
    }

    /// The mesh as a view draws it: one face for each object of the file.
    pub fn faces(&self) -> Vec<FaceMesh> {
        let s = self.data.shading();
        s.groups
            .iter()
            .map(|g| FaceMesh {
                deflection: 0.0,
                positions: g
                    .nodes
                    .iter()
                    .flat_map(|(p, _)| self.points[*p as usize])
                    .collect(),
                normals: g
                    .nodes
                    .iter()
                    .flat_map(|(_, n)| self.placing.turned(n.map(f64::from)))
                    .collect(),
                indices: g.indices.clone(),
            })
            .collect()
    }

    /// What is left on one side of a plane square to an axis, with the cut filled in where the
    /// mesh is closed.
    pub fn cut_open(&self, axis: usize, position: f64, keep_below: bool) -> Cut {
        let mut out = Cut {
            triangles: Vec::new(),
            filled: true,
        };
        let sign = if keep_below { 1.0 } else { -1.0 };
        // above zero: taken away
        let side = |p: V3| sign * (p[axis] - position);
        for face in self.faces() {
            let node = |i: u32, from: &[f64]| {
                let k = i as usize * 3;
                [from[k], from[k + 1], from[k + 2]]
            };
            let mut rim: Vec<[[f64; 2]; 2]> = Vec::new();
            for t in face.indices.as_chunks::<3>().0 {
                let p = t.map(|i| node(i, &face.positions));
                let n = t.map(|i| node(i, &face.normals));
                let s = p.map(side);
                if s.iter().all(|s| *s > 0.0) {
                    continue;
                }
                if s.iter().all(|s| *s <= 0.0) {
                    out.triangles.push((p, n));
                    continue;
                }
                let mut kept: Vec<(V3, V3)> = Vec::with_capacity(4);
                let mut crossed: Vec<V3> = Vec::with_capacity(2);
                for a in 0..3 {
                    let b = (a + 1) % 3;
                    if s[a] <= 0.0 {
                        kept.push((p[a], n[a]));
                    }
                    if (s[a] > 0.0) != (s[b] > 0.0) {
                        // from the lower end, so both triangles of an edge get the same point
                        let (i, j) = if p[a] <= p[b] { (a, b) } else { (b, a) };
                        let f = s[i] / (s[i] - s[j]);
                        let mix = |u: V3, v: V3| [0, 1, 2].map(|k| u[k] + (v[k] - u[k]) * f);
                        let mut at = mix(p[i], p[j]);
                        at[axis] = position;
                        kept.push((at, mix(n[i], n[j])));
                        crossed.push(at);
                    }
                }
                for k in 1..kept.len().saturating_sub(1) {
                    out.triangles.push((
                        [kept[0].0, kept[k].0, kept[k + 1].0],
                        [kept[0].1, kept[k].1, kept[k + 1].1],
                    ));
                }
                if let [a, b] = crossed[..] {
                    rim.push([a, b].map(|q| [q[(axis + 1) % 3], q[(axis + 2) % 3]]));
                }
            }
            match filled(&rim) {
                Some(cap) => {
                    let mut normal = [0.0; 3];
                    normal[axis] = sign;
                    out.triangles.extend(cap.into_iter().map(|t| {
                        let t = if keep_below { t } else { [t[0], t[2], t[1]] };
                        let at = t.map(|q| {
                            let mut p = [0.0; 3];
                            p[axis] = position;
                            p[(axis + 1) % 3] = q[0];
                            p[(axis + 2) % 3] = q[1];
                            p
                        });
                        (at, [normal; 3])
                    }));
                }
                None => out.filled = false,
            }
        }
        out
    }
}

/// A mesh cut open.
pub struct Cut {
    /// Corners and their normals.
    pub triangles: Vec<([V3; 3], [V3; 3])>,
    /// The cut is filled in. A mesh with holes has no inside to fill.
    pub filled: bool,
}

/// The inside of closed outlines given as loose segments, as triangles running counter-clockwise:
/// cut in strips at every corner's height, and filled between the first and second line, the
/// third and fourth, and so on. `None` when the outlines are not closed, or far too many.
fn filled(rim: &[[[f64; 2]; 2]]) -> Option<Vec<[[f64; 2]; 3]>> {
    const MOST: usize = 4_000_000;
    let mut lines: Vec<[[f64; 2]; 2]> = rim
        .iter()
        .filter(|[a, b]| a[1] != b[1])
        .map(|[a, b]| if a[1] < b[1] { [*a, *b] } else { [*b, *a] })
        .collect();
    lines.sort_by(|a, b| a[0][1].total_cmp(&b[0][1]));
    let mut heights: Vec<f64> = lines.iter().flat_map(|[a, b]| [a[1], b[1]]).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    let at = |[a, b]: &[[f64; 2]; 2], y: f64| {
        if y == a[1] {
            a[0]
        } else if y == b[1] {
            b[0]
        } else {
            a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
        }
    };
    let mut out = Vec::new();
    let mut active: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut work = 0;
    for w in heights.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        active.retain(|i| lines[*i][1][1] > lo);
        while next < lines.len() && lines[next][0][1] <= lo {
            active.push(next);
            next += 1;
        }
        work += active.len();
        if !active.len().is_multiple_of(2) || work > MOST {
            return None;
        }
        let middle = 0.5 * (lo + hi);
        active.sort_by(|a, b| at(&lines[*a], middle).total_cmp(&at(&lines[*b], middle)));
        for pair in active.as_chunks::<2>().0 {
            let [l, r] = pair.map(|i| &lines[i]);
            let (a, b) = ([at(l, lo), lo], [at(r, lo), lo]);
            let (c, d) = ([at(r, hi), hi], [at(l, hi), hi]);
            if b[0] > a[0] {
                out.push([a, b, c]);
            }
            if c[0] > d[0] {
                out.push([a, c, d]);
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ how it is drawn

/// The points as they are drawn: one for each different normal at a place, so a sharp edge stays
/// sharp and a round surface looks round. In the directions of the file.
#[derive(Debug)]
struct Shading {
    groups: Vec<GroupShading>,
}

#[derive(Debug)]
struct GroupShading {
    /// The number of the point, and the normal.
    nodes: Vec<(u32, [f32; 3])>,
    indices: Vec<u32>,
}

impl Shading {
    fn of(m: &MeshData) -> Shading {
        let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let unit = |v: V3| {
            let l = dot(v, v).sqrt();
            if l > 0.0 { v.map(|c| c / l) } else { [0.0; 3] }
        };
        // as long as twice the area, so a large triangle counts for more
        let normals: Vec<V3> = m
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.points[i as usize]);
                let (u, v) = (sub(b, a), sub(c, a));
                [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ]
            })
            .collect();
        // the triangles round every point, one list after the other
        let mut start = vec![0u32; m.points.len() + 1];
        for i in m.triangles.iter().flatten() {
            start[*i as usize + 1] += 1;
        }
        for i in 1..start.len() {
            start[i] += start[i - 1];
        }
        let mut fill = start.clone();
        let mut round = vec![0u32; m.triangles.len() * 3];
        for (k, t) in m.triangles.iter().enumerate() {
            for i in t {
                round[fill[*i as usize] as usize] = k as u32;
                fill[*i as usize] += 1;
            }
        }
        let smooth = CREASE_DEG.to_radians().cos();
        let normal_at = |point: u32, k: usize| -> [f32; 3] {
            let own = unit(normals[k]);
            let near = &round[start[point as usize] as usize..start[point as usize + 1] as usize];
            let mut sum = normals[k];
            if near.len() <= SMOOTH_VALENCE {
                sum = [0.0; 3];
                for j in near {
                    let n = normals[*j as usize];
                    if dot(own, unit(n)) >= smooth {
                        sum = [0, 1, 2].map(|c| sum[c] + n[c]);
                    }
                }
            }
            let n = unit(sum);
            if n == [0.0; 3] {
                [0.0, 0.0, 1.0]
            } else {
                n.map(|c| c as f32)
            }
        };
        // for every point the last node made for it, and the object that node is in
        let mut last = vec![(u32::MAX, u32::MAX); m.points.len()];
        let groups = m
            .groups
            .iter()
            .enumerate()
            .map(|(object, g)| {
                let mut nodes: Vec<(u32, [f32; 3])> = Vec::new();
                let mut indices = Vec::with_capacity(g.count as usize * 3);
                // the node made for the same point before this one
                let mut before: Vec<u32> = Vec::new();
                let from = g.first as usize;
                for (k, t) in m.triangles[from..from + g.count as usize]
                    .iter()
                    .enumerate()
                {
                    let k = from + k;
                    for &point in t {
                        let n = normal_at(point, k);
                        let newest = &mut last[point as usize];
                        if newest.0 != object as u32 {
                            *newest = (object as u32, u32::MAX);
                        }
                        let mut at = newest.1;
                        let mut steps = 0;
                        while at != u32::MAX && nodes[at as usize].1 != n {
                            steps += 1;
                            at = if steps < SMOOTH_VALENCE {
                                before[at as usize]
                            } else {
                                u32::MAX
                            };
                        }
                        if at == u32::MAX {
                            at = nodes.len() as u32;
                            nodes.push((point, n));
                            before.push(newest.1);
                            newest.1 = at;
                        }
                        indices.push(at);
                    }
                }
                GroupShading { nodes, indices }
            })
            .collect();
        Shading { groups }
    }
}

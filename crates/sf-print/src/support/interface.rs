//! The zero-gap interface on the supports the engine makes (F16.10h, 2.3): the top
//! contact layers of every piece that holds the model up (a fin's tine, a thumbtack's or a
//! pillar's tip) become a separate closed mesh, printed in the interface's own filament slot,
//! and the support is made with the interface's gap (0.0: it meets the model).
//!
//! The band of a contact is the part of the support within `thickness` under the contact's top
//! that hangs together with it: the support is cut by the level plane `top - thickness`, and the
//! pieces above the plane whose highest point is that contact's top (and that reach over it) are
//! the band; the rest stays with the support. Both sides of the cut are closed with flat faces,
//! so the band and what is left are closed meshes whose volumes add up to the support's. Pieces
//! with a level top (tines, tips) are cut exactly; a top that is not level gets a band only
//! where it is within `thickness` of its highest point.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use sf_sculpt::export::Mesh;

use super::commands::ExportPiece;
use super::geom::{self, V2};
use super::model::{Kind, Support};
use crate::model::{Recipe, V3};
use crate::regions::{Interface, Target};

/// A support made with a zero gap is made this far from the model (a hundred-thousandth of a
/// millimetre), so it never reaches into a sloping face; to a slicer it is 0.
pub const ZERO_GAP: f64 = 1e-5;

/// Whether this support gets the zero-gap interface: its own flag (`print.support_set`
/// `interface`), or, when it has none (an older recipe, or never set), whether the body's
/// supports have the interface switched on. A flat kind (mouse ear, brim, sprue ear) has no
/// contact layers and never gets it.
pub fn zero_gap(recipe: &Recipe, sp: &Support) -> bool {
    interface_of(recipe, sp).is_some()
}

/// The interface of a support, when it has one: the body's settings (slot, layers, gap) for
/// this support, when its own flag says so (or, without a flag, the body's switch is on).
pub fn interface_of<'a>(recipe: &'a Recipe, sp: &Support) -> Option<&'a Interface> {
    if sp.kind.flat() {
        return None;
    }
    let rec = recipe
        .interfaces
        .iter()
        .find(|i| i.body == sp.body && i.target == Target::Supports)?;
    sp.interface.unwrap_or(rec.enabled).then_some(rec)
}

/// The support as it is made: with an interface on its body's supports, at the interface's
/// gap (a zero gap as [`ZERO_GAP`]); a mouse ear with chamfer as a plain ear where the model
/// is not chamfered (see [`crate::bottom::ear_chamfer_applies`]).
pub fn as_made<'a>(recipe: &Recipe, sp: &'a Support) -> Cow<'a, Support> {
    let mut out = Cow::Borrowed(sp);
    if let Some(i) = interface_of(recipe, sp) {
        let mut c = sp.clone();
        c.gap = i.gap_mm.max(ZERO_GAP);
        out = Cow::Owned(c);
    }
    if let Kind::MouseEar(e) = &sp.kind
        && e.chamfer
        && !crate::bottom::ear_chamfer_applies(recipe, &sp.body)
    {
        let mut c = out.into_owned();
        if let Kind::MouseEar(e) = &mut c.kind {
            e.chamfer = false;
        }
        out = Cow::Owned(c);
    }
    out
}

/// The interface of a made support, as `print.support_list` gives it: slot, gap, layers, and
/// the volumes of the contact layers and of what is left (or why it is not split).
pub fn interface_json(i: &Interface, b: &super::build::Built) -> serde_json::Value {
    let r4 = |x: f64| (x * 10_000.0).round() / 10_000.0;
    let mut v = serde_json::json!({
        "slot": i.slot,
        "gap_mm": i.gap_mm,
        "layers": i.layers,
        "thickness_mm": r4(i.thickness()),
    });
    if let Some(m) = &b.mesh {
        match split_band(m, &b.contacts, i.thickness()) {
            Ok((rest, band)) => {
                v["band_mm3"] = serde_json::json!(r4(band.signed_volume()));
                v["rest_mm3"] = serde_json::json!(r4(rest.signed_volume()));
            }
            Err(e) => v["problem"] = serde_json::json!(e),
        }
    }
    v
}

/// A support split into what is left and its contact layers, or why it could not be.
pub type Banded = Result<(Mesh, Mesh), String>;

/// A made support split into what is left and its contact layers, when its body's supports
/// have an interface: the split (or why not) and the interface.
pub fn band_of<'a>(recipe: &'a Recipe, p: &ExportPiece) -> Option<(Banded, &'a Interface)> {
    let sp = recipe.supports.iter().find(|s| s.id == p.id)?;
    let i = interface_of(recipe, sp)?;
    Some((split_band(&p.mesh, &p.contacts, i.thickness()), i))
}

/// Points this near the cutting plane are on it, mm.
const ON: f64 = 1e-9;

/// The support split into what is left and its contact band, for contacts (top points) at
/// `contacts`, the band `thickness` deep. An error when no contact has a band or a cut cannot
/// be closed.
pub fn split_band(mesh: &Mesh, contacts: &[V3], thickness: f64) -> Result<(Mesh, Mesh), String> {
    if thickness.is_nan() || thickness <= 0.0 || contacts.is_empty() {
        return Err("nothing to cut".to_owned());
    }
    // the contacts' levels, from the highest down
    let mut levels: Vec<f64> = Vec::new();
    for c in contacts {
        if !levels.iter().any(|l| (l - c[2]).abs() <= 1e-6) {
            levels.push(c[2]);
        }
    }
    levels.sort_by(|a, b| b.total_cmp(a));
    let mut rest = Soup::of(mesh);
    let mut band = Soup::default();
    for level in levels {
        let at: Vec<V3> = contacts
            .iter()
            .copied()
            .filter(|c| (c[2] - level).abs() <= 1e-6)
            .collect();
        let (next, got) = cut_level(&rest, level - thickness, level, &at)?;
        rest = next;
        band.add(&got);
    }
    if band.triangles.is_empty() {
        return Err("no contact has a level top to cut".to_owned());
    }
    Ok((rest.finish(), band.finish()))
}

/// Triangles with their own points (compacted at the end).
#[derive(Debug, Clone, Default)]
struct Soup {
    points: Vec<V3>,
    triangles: Vec<[u32; 3]>,
}

impl Soup {
    fn of(m: &Mesh) -> Soup {
        Soup {
            points: m.points.clone(),
            triangles: m.triangles.clone(),
        }
    }

    fn add(&mut self, o: &Soup) {
        let base = self.points.len() as u32;
        self.points.extend_from_slice(&o.points);
        self.triangles
            .extend(o.triangles.iter().map(|t| t.map(|i| i + base)));
    }

    /// Only the points the triangles use, in the order they are first used.
    fn finish(self) -> Mesh {
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut points = Vec::new();
        let mut triangles = Vec::with_capacity(self.triangles.len());
        for t in &self.triangles {
            triangles.push(t.map(|i| {
                *map.entry(i).or_insert_with(|| {
                    points.push(self.points[i as usize]);
                    (points.len() - 1) as u32
                })
            }));
        }
        Mesh::new(points, triangles)
    }
}

/// Cut `m` at the level `c` and take out, closed, the pieces above it whose top is `level`
/// and that reach over one of `at`: (what is left, closed; the pieces taken, closed).
fn cut_level(m: &Soup, c: f64, level: f64, at: &[V3]) -> Result<(Soup, Soup), String> {
    let mut points = m.points.clone();
    let above = |p: &V3| p[2] > c + ON;
    // the point where an edge crosses the plane, one per edge
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut cut = |points: &mut Vec<V3>, a: u32, b: u32| -> u32 {
        let (pa, pb) = (points[a as usize], points[b as usize]);
        if (pa[2] - c).abs() <= ON {
            return a;
        }
        if (pb[2] - c).abs() <= ON {
            return b;
        }
        *cuts.entry((a.min(b), a.max(b))).or_insert_with(|| {
            let s = (c - pa[2]) / (pb[2] - pa[2]);
            points.push([pa[0] + s * (pb[0] - pa[0]), pa[1] + s * (pb[1] - pa[1]), c]);
            (points.len() - 1) as u32
        })
    };
    // every triangle on one side
    let mut tris: Vec<([u32; 3], bool)> = Vec::new();
    for &t in &m.triangles {
        let up: [bool; 3] = t.map(|i| above(&points[i as usize]));
        let n_up = up.iter().filter(|x| **x).count();
        if n_up == 0 || n_up == 3 {
            tris.push((t, n_up == 3));
            continue;
        }
        // the corner alone on its side first, the order kept
        let lone = (0..3)
            .find(|&k| up[k] != up[(k + 1) % 3] && up[k] != up[(k + 2) % 3])
            .unwrap_or(0);
        let (a, b, d) = (t[lone], t[(lone + 1) % 3], t[(lone + 2) % 3]);
        let side = up[lone];
        let pab = cut(&mut points, a, b);
        let pad = cut(&mut points, a, d);
        for (tri, s) in [
            ([a, pab, pad], side),
            ([pab, b, d], !side),
            ([pab, d, pad], !side),
        ] {
            if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                tris.push((tri, s));
            }
        }
    }
    // the pieces above the plane: triangles joined by edges
    let up: Vec<usize> = (0..tris.len()).filter(|&i| tris[i].1).collect();
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_edge: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for &i in &up {
        let t = tris[i].0;
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if let Some(&j) = by_edge.get(&(a.min(b), a.max(b))) {
                let (ra, rb) = (root(&mut parent, i), root(&mut parent, j));
                parent[ra] = rb;
            } else {
                by_edge.insert((a.min(b), a.max(b)), i);
            }
        }
    }
    let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &i in &up {
        let r = root(&mut parent, i);
        pieces.entry(r).or_default().push(i);
    }
    let mut taken = vec![false; tris.len()];
    let mut caps_rest: Vec<[u32; 3]> = Vec::new();
    let mut band = Soup::default();
    let mut band_tris: Vec<[u32; 3]> = Vec::new();
    for list in pieces.values() {
        let mut top = f64::NEG_INFINITY;
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for &i in list {
            for v in tris[i].0 {
                let p = points[v as usize];
                top = top.max(p[2]);
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let ours = (top - level).abs() <= 1e-6
            && at.iter().any(|q| {
                q[0] >= lo[0] - 1e-6
                    && q[0] <= hi[0] + 1e-6
                    && q[1] >= lo[1] - 1e-6
                    && q[1] <= hi[1] + 1e-6
            });
        if !ours {
            continue;
        }
        // its open edges lie on the plane: chain them into loops
        let mut edges: HashSet<(u32, u32)> = HashSet::new();
        for &i in list {
            let t = tris[i].0;
            for k in 0..3 {
                edges.insert((t[k], t[(k + 1) % 3]));
            }
        }
        let mut next: HashMap<u32, u32> = HashMap::new();
        for &(a, b) in &edges {
            if edges.contains(&(b, a)) {
                continue;
            }
            if (points[a as usize][2] - c).abs() > 1e-7 || (points[b as usize][2] - c).abs() > 1e-7
            {
                return Err("a piece above the cut is open elsewhere".to_owned());
            }
            if next.insert(a, b).is_some() {
                return Err("the cut is not a simple outline".to_owned());
            }
        }
        let mut loops: Vec<Vec<u32>> = Vec::new();
        let mut starts: Vec<u32> = next.keys().copied().collect();
        starts.sort_unstable();
        let mut seen: Vec<u32> = Vec::new();
        for s in starts {
            if seen.contains(&s) {
                continue;
            }
            let mut ring = vec![s];
            seen.push(s);
            let mut v = next[&s];
            while v != s {
                if seen.contains(&v) || ring.len() > next.len() {
                    return Err("the cut's outline does not close".to_owned());
                }
                ring.push(v);
                seen.push(v);
                v = *next.get(&v).ok_or("the cut's outline does not close")?;
            }
            loops.push(ring);
        }
        let xy = |i: u32| -> V2 { [points[i as usize][0], points[i as usize][1]] };
        // the loops are the piece's outline seen from above, counter-clockwise: one each
        for (a, ring) in loops.iter().enumerate() {
            let poly: Vec<V2> = ring.iter().map(|&i| xy(i)).collect();
            if geom::area(&poly) <= 0.0 {
                return Err("the cut has a hole in it".to_owned());
            }
            for (b, other) in loops.iter().enumerate() {
                if a != b && geom::in_polygon(xy(other[0]), &poly) {
                    return Err("the cut has a piece inside another".to_owned());
                }
            }
            for t in geom::triangulate(&poly, &[]) {
                let (p, q, r) = (ring[t[0]], ring[t[1]], ring[t[2]]);
                band_tris.push([r, q, p]);
                caps_rest.push([p, q, r]);
            }
        }
        for &i in list {
            taken[i] = true;
            band_tris.push(tris[i].0);
        }
    }
    let mut rest = Soup {
        points: points.clone(),
        triangles: Vec::new(),
    };
    for (i, (t, _)) in tris.iter().enumerate() {
        if !taken[i] {
            rest.triangles.push(*t);
        }
    }
    rest.triangles.extend(caps_rest);
    band.points = points;
    band.triangles = band_tris;
    Ok((rest, band))
}

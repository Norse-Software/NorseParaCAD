//! Choosing several faces and edges at once: the filter that says what a click may pick, adding
//! to and taking from the set, and the helpers of the 3D view's menu (the chain of edges that run
//! on smoothly into each other, the edges round a face, the faces of a body). Everything here
//! works on the meshes the view draws, so it needs no session.

use sf_viewport::{Body, Element};

use crate::docs::Sel;

type V3 = [f64; 3];

/// What a click in the 3D view may pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// A face, an edge, or a whole component, as the view finds it.
    #[default]
    Anything,
    /// Only faces: a click on an edge takes the face under the pointer.
    Faces,
    /// Only edges: a click on the middle of a face picks nothing.
    Edges,
    /// Only whole bodies.
    Bodies,
    /// Only whole components: in an assembly the part placed, in a part a whole body (each
    /// component is drawn as one body).
    Components,
}

impl Filter {
    pub const ALL: [Filter; 5] = [
        Filter::Anything,
        Filter::Faces,
        Filter::Edges,
        Filter::Bodies,
        Filter::Components,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Filter::Anything => "Anything",
            Filter::Faces => "Faces",
            Filter::Edges => "Edges",
            Filter::Bodies => "Bodies",
            Filter::Components => "Components",
        }
    }

    /// What a selection box takes under this filter: anything is faces in a part and whole
    /// components in an assembly.
    pub fn grain(self, assembly: bool) -> sf_viewport::select::Grain {
        use sf_viewport::select::Grain;
        match self {
            Filter::Faces => Grain::Faces,
            Filter::Edges => Grain::Edges,
            Filter::Bodies | Filter::Components => Grain::Bodies,
            Filter::Anything if assembly => Grain::Bodies,
            Filter::Anything => Grain::Faces,
        }
    }
}

/// How many pixels from the pointer an edge may be and still win over the face behind it.
pub const EDGE_REACH: u32 = 6;

/// The same while a dialog asks for an edge and for nothing else: a thin line is hard to aim at.
pub const EDGE_REACH_WANTED: u32 = 9;

/// The reach of a click, given the fields of the dialog that is open (if any): it asks for edges
/// when it has a field for them and none for faces.
pub fn edge_reach(fields: impl IntoIterator<Item = crate::featuredlg::FieldKind>) -> u32 {
    use crate::featuredlg::FieldKind as K;
    let (mut edges, mut others) = (false, false);
    for f in fields {
        match f {
            K::Edges | K::Edge => edges = true,
            K::Faces | K::Face | K::Side => others = true,
            _ => {}
        }
    }
    if edges && !others {
        EDGE_REACH_WANTED
    } else {
        EDGE_REACH
    }
}

/// What a pick becomes under a filter. `face_under` finds the face right under the pointer, for a
/// pick that landed on an edge while only faces may be picked. A pick of a whole body (as in an
/// assembly, where a click names the component) is left as it is.
pub fn filtered(
    filter: Filter,
    pick: Option<Sel>,
    face_under: impl FnOnce() -> Option<Sel>,
) -> Option<Sel> {
    let (body, el) = pick?;
    let Some(el) = el else {
        return pick;
    };
    match (filter, el) {
        (Filter::Anything, _) => pick,
        (Filter::Bodies | Filter::Components, _) => Some((body, None)),
        (Filter::Faces, Element::Face(_)) | (Filter::Edges, Element::Edge(_)) => pick,
        (Filter::Faces, Element::Edge(_)) => face_under(),
        (Filter::Edges, Element::Face(_)) => None,
    }
}

/// A pick of the view as the document takes it: in an assembly (`components`: no window open that
/// asks for a face or an edge) Anything names the whole component; Faces, Edges and the others
/// are as `filtered` makes them, so a face or an edge of a component can be picked by choosing
/// Faces or Edges.
pub fn for_document(
    filter: Filter,
    components: bool,
    pick: Option<Sel>,
    face_under: impl FnOnce() -> Option<Sel>,
) -> Option<Sel> {
    if components && filter == Filter::Anything {
        return pick.map(|(b, _)| (b, None));
    }
    filtered(filter, pick, face_under)
}

/// What is under the pointer, front to back, as the filter lets it be picked, each once: the list
/// "Select other" offers. Under Faces an edge is left out (the faces it bounds are in the list
/// already); whole bodies come once each, where they are first met.
pub fn others(filter: Filter, components: bool, under: &[Sel]) -> Vec<Sel> {
    let mut out: Vec<Sel> = Vec::new();
    for s in under {
        let Some(t) = for_document(filter, components, Some(*s), || None) else {
            continue;
        };
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The set with `s` taken out when it is in it, or put at the end when it is not.
pub fn toggle(set: &mut Vec<Sel>, s: Sel) {
    match set.iter().position(|x| *x == s) {
        Some(k) => {
            set.remove(k);
        }
        None => set.push(s),
    }
}

/// The set in words: "nothing", "1 face", "3 edges", "2 faces, 1 edge".
pub fn describe(set: &[Sel]) -> String {
    let count = |f: fn(&Option<Element>) -> bool| set.iter().filter(|(_, e)| f(e)).count();
    let faces = count(|e| matches!(e, Some(Element::Face(_))));
    let edges = count(|e| matches!(e, Some(Element::Edge(_))));
    let bodies = count(Option::is_none);
    let mut parts = Vec::new();
    for (n, one, many) in [
        (faces, "face", "faces"),
        (edges, "edge", "edges"),
        (bodies, "body", "bodies"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {}", if n == 1 { one } else { many }));
        }
    }
    if parts.is_empty() {
        "nothing".to_owned()
    } else {
        parts.join(", ")
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> Option<V3> {
    let l = len(a);
    (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// How big the lines are all together: the diagonal of the box round them.
fn extent<'a>(points: impl Iterator<Item = &'a V3>) -> f64 {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut any = false;
    for p in points {
        any = true;
        lo = [0, 1, 2].map(|k| lo[k].min(p[k]));
        hi = [0, 1, 2].map(|k| hi[k].max(p[k]));
    }
    if any { len(sub(hi, lo)) } else { 0.0 }
}

/// The direction a line leaves its first point in. The first piece of a line drawn round a curve
/// is a chord, which leans half its angle off the curve; the next piece leans three halves, so
/// one and a half of the first less half of the second is the curve's own direction (exact for
/// a circle cut into equal pieces, and for a straight line).
fn leaving(points: &[V3]) -> Option<V3> {
    let u01 = unit(sub(*points.get(1)?, points[0]))?;
    match points.get(2).and_then(|p2| unit(sub(*p2, points[1]))) {
        Some(u12) => unit([0, 1, 2].map(|k| 1.5 * u01[k] - 0.5 * u12[k])),
        None => Some(u01),
    }
}

/// The two ends of an edge, each with the direction the edge leaves it in.
fn ends(points: &[V3]) -> Vec<(V3, V3)> {
    let mut out = Vec::new();
    if points.len() < 2 {
        return out;
    }
    if let Some(d) = leaving(points) {
        out.push((points[0], d));
    }
    let back: Vec<V3> = points.iter().rev().copied().collect();
    if let Some(d) = leaving(&back) {
        out.push((back[0], d));
    }
    out
}

/// The edges that run on smoothly from edge `start`: those that share an end with it (or with one
/// already found) and go on in the same direction there, within `max_angle_deg`. A box's edges
/// meet at right angles, so each is a chain of one; the straight edges of a plate with a rounded
/// corner run on into the arc. `start` comes first; the others in the order they were reached.
pub fn tangent_chain(edges: &[Vec<V3>], start: usize, max_angle_deg: f64) -> Vec<usize> {
    if start >= edges.len() {
        return Vec::new();
    }
    let tol = 1e-5 * extent(edges.iter().flatten()) + 1e-9;
    let limit = -max_angle_deg.to_radians().cos();
    let ends: Vec<Vec<(V3, V3)>> = edges.iter().map(|l| ends(l)).collect();
    let mut chain = vec![start];
    let mut k = 0;
    while k < chain.len() {
        let e = chain[k];
        k += 1;
        for &(at, dir) in &ends[e] {
            for (other, theirs) in ends.iter().enumerate() {
                if chain.contains(&other) {
                    continue;
                }
                // two edges that run on into each other leave the shared point in opposite directions
                if theirs
                    .iter()
                    .any(|&(p, d)| len(sub(p, at)) <= tol && dot(d, dir) <= limit)
                {
                    chain.push(other);
                }
            }
        }
    }
    chain
}

/// How far a point is from a triangle.
fn triangle_distance(p: V3, a: V3, b: V3, c: V3) -> f64 {
    // the nearest point of the triangle, by the region of the plane the point falls in
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let at = |q: V3| len(sub(p, q));
    let along = |o: V3, d: V3, t: f64| [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    if d1 <= 0.0 && d2 <= 0.0 {
        return at(a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return at(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return at(along(a, ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return at(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return at(along(a, ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return at(along(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    at([0, 1, 2].map(|k| a[k] + ab[k] * v + ac[k] * w))
}

/// The edges round face `face` of a body: those that lie on the face all along.
pub fn face_edges(body: &Body, face: u32) -> Vec<u32> {
    let Some(Some(m)) = body.faces.get(face as usize) else {
        return Vec::new();
    };
    let node = |i: u32| {
        let o = i as usize * 3;
        [m.positions[o], m.positions[o + 1], m.positions[o + 2]]
    };
    let tris: Vec<[V3; 3]> = m
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| [node(t[0]), node(t[1]), node(t[2])])
        .collect();
    let size = extent(body.edges.iter().flatten());
    let tol = 2.0 * m.deflection.max(0.0) + 1e-5 * size + 1e-9;
    let on_face = |p: V3| {
        tris.iter()
            .any(|[a, b, c]| triangle_distance(p, *a, *b, *c) <= tol)
    };
    body.edges
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.is_empty() && l.iter().all(|p| on_face(*p)))
        .map(|(k, _)| k as u32)
        .collect()
}

/// Every face of a body, as selections.
pub fn body_faces(body: &Body) -> Vec<Sel> {
    body.faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_some())
        .map(|(k, _)| (body.id, Some(Element::Face(k as u32))))
        .collect()
}

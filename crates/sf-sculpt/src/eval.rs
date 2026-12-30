//! The evaluated sculpt for a front end: the live points of the shape (the frame plus the
//! visible layers), their normals, the triangles over them, the stretch ratio of every point
//! (the heat map) and the loose offsets. The window draws this; `sculpt.heat` and `sculpt.mesh`
//! read it.

use crate::V3;
use crate::document::Document;
use crate::frame::FrameSpec;
use crate::layer::evaluate;
use crate::rig::Rig;
use crate::skin::Anchor;

/// A loose offset: the layer and anchor, and where the offset would show (the old place of the
/// anchor plus the offset).
#[derive(Clone, Debug, PartialEq)]
pub struct LoosePoint {
    pub layer: String,
    pub anchor: Anchor,
    pub position: V3,
}

/// The shape of a sculpt, vertex by vertex. Only points whose place exists are listed; the
/// triangles index this list.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    /// The anchor of each vertex.
    pub anchors: Vec<Anchor>,
    /// The parameter of each vertex on the frame (box: unit cube; body: `[face, u, v]`).
    pub params: Vec<[f64; 3]>,
    pub points: Vec<V3>,
    /// Unit normals of the shape (area weighted).
    pub normals: Vec<V3>,
    /// The stretch ratio at each vertex, 1 or more: the largest ratio an edge at the vertex was
    /// stretched by against the frame the layers were made on (the heat map).
    pub heat: Vec<f64>,
    pub triangles: Vec<[u32; 3]>,
    pub loose: Vec<LoosePoint>,
}

/// The stretch ratio of every skin point (by anchor number), 1 for a point whose place has gone.
pub fn heat_of(doc: &Document, rig: &Rig) -> Vec<f64> {
    let skin = &rig.skin;
    let frame = &*rig.frame;
    let (rest, now): (Vec<V3>, Vec<V3>) = match (&doc.frame, &doc.brep) {
        (FrameSpec::Brep(_), Some(b)) => (b.rest.clone(), skin.bare(frame)),
        _ => {
            let rest_frame = doc.rest.unwrap_or(doc.frame);
            (
                evaluate(skin, &rest_frame, &doc.layers),
                evaluate(skin, frame, &doc.layers),
            )
        }
    };
    let live: Vec<bool> = skin
        .anchors
        .iter()
        .map(|&a| skin.exists(frame, a))
        .collect();
    if rest.len() != now.len() {
        return vec![1.0; skin.len()];
    }
    crate::layer::stretch_live(skin, &rest, &now, Some(&live))
}

/// Evaluate a sculpt on its rig.
pub fn evaluated(doc: &Document, rig: &Rig) -> Evaluated {
    let skin = &rig.skin;
    let frame = &*rig.frame;
    let all = doc.evaluate_on(rig);
    let heat_all = heat_of(doc, rig);
    let live_tris = skin.live_triangles(frame);
    // the normals of the shape over its live triangles
    let normals_all = {
        let live_skin_tris = &live_tris;
        let mut sum = vec![[0.0f64; 3]; all.len()];
        for t in live_skin_tris {
            let [a, b, c] = t.map(|i| i as usize);
            let n = crate::frame::cross(
                crate::frame::sub(all[b], all[a]),
                crate::frame::sub(all[c], all[a]),
            );
            for i in [a, b, c] {
                sum[i] = crate::frame::add(sum[i], n);
            }
        }
        sum.iter()
            .enumerate()
            .map(|(i, s)| {
                let l = crate::frame::norm(*s);
                if l > 1e-300 {
                    crate::frame::scale(*s, 1.0 / l)
                } else {
                    frame.normal_at(skin.param(skin.anchors[i]))
                }
            })
            .collect::<Vec<V3>>()
    };
    let mut map = vec![u32::MAX; all.len()];
    let mut out = Evaluated {
        anchors: Vec::new(),
        params: Vec::new(),
        points: Vec::new(),
        normals: Vec::new(),
        heat: Vec::new(),
        triangles: Vec::with_capacity(live_tris.len()),
        loose: Vec::new(),
    };
    for t in &live_tris {
        let mut n = [0u32; 3];
        for (k, &i) in t.iter().enumerate() {
            let i = i as usize;
            if map[i] == u32::MAX {
                map[i] = out.points.len() as u32;
                out.anchors.push(skin.anchors[i]);
                out.params.push(skin.param(skin.anchors[i]));
                out.points.push(all[i]);
                out.normals.push(normals_all[i]);
                out.heat.push(heat_all[i]);
            }
            n[k] = map[i];
        }
        out.triangles.push(n);
    }
    for l in &doc.layers {
        for a in l.loose_on(skin, frame) {
            let p = skin.point(frame, a);
            let off = l.world_now(a, skin, frame);
            out.loose.push(LoosePoint {
                layer: l.name.clone(),
                anchor: a,
                position: crate::frame::add(p, off),
            });
        }
    }
    out
}

/// The loose offsets of a sculpt as `evaluated` lists them.
fn loose_points(doc: &Document, rig: &Rig) -> Vec<LoosePoint> {
    let skin = &rig.skin;
    let frame = &*rig.frame;
    let mut out = Vec::new();
    for l in &doc.layers {
        for a in l.loose_on(skin, frame) {
            let p = skin.point(frame, a);
            let off = l.world_now(a, skin, frame);
            out.push(LoosePoint {
                layer: l.name.clone(),
                anchor: a,
                position: crate::frame::add(p, off),
            });
        }
    }
    out
}

/// The point of skin point `i` with the visible layers, as `evaluate` works it out.
fn point_of(
    skin: &crate::Skin,
    frame: &(impl crate::Frame + ?Sized),
    layers: &[crate::Layer],
    i: usize,
) -> V3 {
    let a = skin.anchors[i];
    let mut p = skin.point(frame, a);
    for layer in layers.iter().filter(|l| l.visible) {
        let o = layer.offset_at(a, skin, frame);
        for k in 0..3 {
            p[k] += o[k];
        }
    }
    p
}

/// A triangle's term of the volume, as `skin::volume` adds it up (the volume is the sum of the
/// terms in the order of the triangles, over six).
fn volume_term(points: &[V3], t: [u32; 3]) -> f64 {
    let (a, b, c) = (
        points[t[0] as usize],
        points[t[1] as usize],
        points[t[2] as usize],
    );
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

/// What [`evaluated`] works out, kept for every point of the skin, so that a change of the
/// offsets or masks of a few anchors (a brush stroke, and its undo) is followed by working out
/// only the points, normals, heat and volume terms around them ([`Kept::follow`]). The numbers
/// it gives are the numbers `evaluated` gives, to the bit: every point, normal and stretch is
/// worked out by the same steps in the same order, only fewer of them.
#[derive(Clone)]
pub struct Kept {
    /// Whether the place of each skin point still exists.
    live: Vec<bool>,
    /// The shape at each skin point (`Document::evaluate_on`).
    all: Vec<V3>,
    /// The shape on the rest frame at each skin point (for the heat of a sculpt on a box,
    /// cylinder or sphere); None for a sculpt on a body, whose heat does not follow the layers.
    rest: Option<Vec<V3>>,
    heat: Vec<f64>,
    normals: Vec<V3>,
    /// The vertex of `Evaluated` of each skin point (`u32::MAX`: none), the skin point of each
    /// vertex, and the triangle of `Evaluated` of each skin triangle (`u32::MAX`: not live).
    map: Vec<u32>,
    point_of_vertex: Vec<u32>,
    tri_of: Vec<u32>,
    /// The volume term of each triangle of `Evaluated`.
    terms: Vec<f64>,
}

/// What [`Kept::follow`] changed, as vertex and triangle numbers of `Evaluated` (sorted, each
/// once): the vertices whose point, normal or heat may have changed and the triangles with a
/// corner whose point did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Followed {
    pub points: Vec<u32>,
    pub normals: Vec<u32>,
    pub heat: Vec<u32>,
    pub triangles: Vec<u32>,
}

fn sorted(mut v: Vec<u32>) -> Vec<u32> {
    v.sort_unstable();
    v.dedup();
    v
}

impl Kept {
    /// Evaluate a sculpt on its rig ([`evaluated`]) and keep what the next change needs.
    pub fn new(doc: &Document, rig: &Rig) -> (Evaluated, Kept) {
        let skin = &rig.skin;
        let frame = &*rig.frame;
        let all = doc.evaluate_on(rig);
        let live: Vec<bool> = skin
            .anchors
            .iter()
            .map(|&a| skin.exists(frame, a))
            .collect();
        // the heat, as `heat_of` works it out
        let (rest, heat) = match (&doc.frame, &doc.brep) {
            (FrameSpec::Brep(_), Some(b)) => {
                let now = skin.bare(frame);
                let heat = if b.rest.len() != now.len() {
                    vec![1.0; skin.len()]
                } else {
                    crate::layer::stretch_live(skin, &b.rest, &now, Some(&live))
                };
                (None, heat)
            }
            _ => {
                let rest_frame = doc.rest.unwrap_or(doc.frame);
                let rest = evaluate(skin, &rest_frame, &doc.layers);
                let heat = if rest.len() != all.len() {
                    vec![1.0; skin.len()]
                } else {
                    crate::layer::stretch_live(skin, &rest, &all, Some(&live))
                };
                (Some(rest), heat)
            }
        };
        let live_tri = |t: &[u32; 3]| t.iter().all(|&i| live[i as usize]);
        let mut sum = vec![[0.0f64; 3]; all.len()];
        for t in skin.triangles.iter().filter(|t| live_tri(t)) {
            let n = face_normal(&all, *t);
            for i in t.map(|i| i as usize) {
                sum[i] = crate::frame::add(sum[i], n);
            }
        }
        let normals: Vec<V3> = sum
            .iter()
            .enumerate()
            .map(|(i, s)| normal_from(*s, rig, i))
            .collect();
        let mut map = vec![u32::MAX; all.len()];
        let mut point_of_vertex = Vec::new();
        let mut tri_of = vec![u32::MAX; skin.triangles.len()];
        let mut out = Evaluated {
            anchors: Vec::new(),
            params: Vec::new(),
            points: Vec::new(),
            normals: Vec::new(),
            heat: Vec::new(),
            triangles: Vec::new(),
            loose: loose_points(doc, rig),
        };
        for (k, t) in skin.triangles.iter().enumerate() {
            if !live_tri(t) {
                continue;
            }
            let mut n = [0u32; 3];
            for (c, &i) in t.iter().enumerate() {
                let i = i as usize;
                if map[i] == u32::MAX {
                    map[i] = out.points.len() as u32;
                    point_of_vertex.push(i as u32);
                    out.anchors.push(skin.anchors[i]);
                    out.params.push(skin.param(skin.anchors[i]));
                    out.points.push(all[i]);
                    out.normals.push(normals[i]);
                    out.heat.push(heat[i]);
                }
                n[c] = map[i];
            }
            tri_of[k] = out.triangles.len() as u32;
            out.triangles.push(n);
        }
        let terms = out
            .triangles
            .iter()
            .map(|&t| volume_term(&out.points, t))
            .collect();
        let kept = Kept {
            live,
            all,
            rest,
            heat,
            normals,
            map,
            point_of_vertex,
            tri_of,
            terms,
        };
        (out, kept)
    }

    /// Follow a change of the offsets or masks of the skin points `touched` (and of nothing
    /// else: the same skin, frame, rest and layers otherwise) of `doc`, which this was kept for
    /// before the change. Gives what changed and the loose offsets now (worked out in full).
    pub fn follow(
        &mut self,
        doc: &Document,
        rig: &Rig,
        touched: &[u32],
    ) -> (Followed, Vec<LoosePoint>) {
        let skin = &*rig.skin;
        let frame = &*rig.frame;
        let links = skin.links();
        let rest_frame = doc.rest.unwrap_or(doc.frame);
        for &i in touched {
            let i = i as usize;
            self.all[i] = point_of(skin, frame, &doc.layers, i);
            if let Some(rest) = &mut self.rest {
                rest[i] = point_of(skin, &rest_frame, &doc.layers, i);
            }
        }
        // the triangles around the touched points, and their corners
        let tris = sorted(
            touched
                .iter()
                .flat_map(|&i| links.triangles(i as usize).iter().copied())
                .collect(),
        );
        let corners = sorted(
            tris.iter()
                .flat_map(|&k| skin.triangles[k as usize])
                .collect(),
        );
        let mut heat = Vec::new();
        if let Some(rest) = &self.rest {
            for &h in &corners {
                let mut worst = 1.0f64;
                for &k in links.triangles(h as usize) {
                    let ids = skin.triangles[k as usize].map(|i| i as usize);
                    if ids.iter().any(|&i| !self.live[i]) {
                        continue;
                    }
                    if let Some(r) = crate::layer::triangle_stretch(
                        [rest[ids[0]], rest[ids[1]], rest[ids[2]]],
                        [self.all[ids[0]], self.all[ids[1]], self.all[ids[2]]],
                    ) {
                        worst = worst.max(r);
                    }
                }
                self.heat[h as usize] = worst;
                heat.push(h);
            }
        }
        // the normals: at the corners of the triangles around the touched points
        let mut normals = Vec::new();
        for &q in &corners {
            let mut sum = [0.0f64; 3];
            for &k in links.triangles(q as usize) {
                if self.tri_of[k as usize] != u32::MAX {
                    sum =
                        crate::frame::add(sum, face_normal(&self.all, skin.triangles[k as usize]));
                }
            }
            self.normals[q as usize] = normal_from(sum, rig, q as usize);
            normals.push(q);
        }
        // the volume terms of the live triangles that moved
        let mut triangles = Vec::new();
        for &k in &tris {
            let t = self.tri_of[k as usize];
            if t == u32::MAX {
                continue;
            }
            self.terms[t as usize] = volume_term(&self.all, skin.triangles[k as usize]);
            triangles.push(t);
        }
        let vertices = |points: &[u32]| {
            sorted(
                points
                    .iter()
                    .map(|&i| self.map[i as usize])
                    .filter(|&v| v != u32::MAX)
                    .collect(),
            )
        };
        let followed = Followed {
            points: vertices(touched),
            normals: vertices(&normals),
            heat: vertices(&heat),
            triangles,
        };
        (followed, loose_points(doc, rig))
    }

    /// The point, normal and heat of vertex `v` of `Evaluated`.
    pub fn vertex(&self, v: u32) -> (V3, V3, f64) {
        let i = self.point_of_vertex[v as usize] as usize;
        (self.all[i], self.normals[i], self.heat[i])
    }

    /// The enclosed volume of the shape (`skin::volume` of `Evaluated`).
    pub fn volume(&self) -> f64 {
        let mut v = 0.0;
        for t in &self.terms {
            v += t;
        }
        v / 6.0
    }

    /// The number of skin points.
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// The unit normal of a point from the sum of the normals of its triangles, as `evaluated` takes
/// it (the frame's normal where the sum has no length).
fn normal_from(sum: V3, rig: &Rig, i: usize) -> V3 {
    let l = crate::frame::norm(sum);
    if l > 1e-300 {
        crate::frame::scale(sum, 1.0 / l)
    } else {
        rig.frame.normal_at(rig.skin.param(rig.skin.anchors[i]))
    }
}

/// The normal of a triangle at the points, not unit (twice its area long).
fn face_normal(points: &[V3], t: [u32; 3]) -> V3 {
    let [a, b, c] = t.map(|i| i as usize);
    crate::frame::cross(
        crate::frame::sub(points[b], points[a]),
        crate::frame::sub(points[c], points[a]),
    )
}

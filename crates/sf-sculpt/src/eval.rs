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

//! Where a brush touches the shape as it is seen.
//!
//! A brush is centred on a place of the frame, and it reaches the anchors whose places on the
//! bare frame lie within its radius. A pick in the viewport gives a point on the shape as it is
//! seen (the bare frame plus the visible layers). Where nothing has been sculpted the two are
//! the same, and the nearest place of the frame is the place under the point. Where the skin has
//! been pulled away from the frame (a fin or a spike made with `grab`), the nearest place of the
//! frame can lie far from the anchors that were pulled there: the brush then misses the very
//! points under the pointer, so a thin or sharp part that was pulled out could not be taken hold
//! of again.
//!
//! [`frame_place`] goes back from the point seen to where it came from: it finds the triangle of
//! the moved skin nearest the point, takes the displacement there (the corners' displacements,
//! weighted by where the point lies in the triangle) and centres the brush on the place of the
//! frame nearest the point minus that displacement. Untouched areas are unchanged: when the bare
//! frame is at least as near the point as any moved triangle, the place is the nearest place of
//! the frame, as before.

use crate::V3;
use crate::frame::{Frame, Param, add, dist, dot, norm, scale, sub};
use crate::layer::Layer;
use crate::skin::Skin;
use std::collections::HashMap;

/// The place of the frame a brush at the world point `p` (a point on the shape as it is seen)
/// is centred on. See the module text.
pub fn frame_place(skin: &Skin, frame: &(impl Frame + ?Sized), layers: &[Layer], p: V3) -> Param {
    let bare = frame.param_of(p);
    let off = dist(frame.at(bare), p);
    let extent = frame.scales().iter().fold(1.0f64, |m, s| m.max(s.abs()));
    // on the bare frame (up to the rounding of a pick in the view, single precision): the
    // place under the point, without looking at the layers (the common case, kept cheap)
    if off <= 1e-5 * extent {
        return bare;
    }
    match moved_triangle_near(skin, frame, layers, p) {
        Some((d_moved, disp)) if d_moved < off => frame.param_of(sub(p, disp)),
        _ => bare,
    }
}

/// The displacement (bare frame to the shape seen) of every anchor some visible layer moves, by
/// anchor number.
pub fn displaced(skin: &Skin, frame: &(impl Frame + ?Sized), layers: &[Layer]) -> HashMap<u32, V3> {
    let mut out: HashMap<u32, V3> = HashMap::new();
    for layer in layers.iter().filter(|l| l.visible) {
        for a in layer.offsets.keys() {
            let Some(i) = skin.number_of(*a) else {
                continue;
            };
            if out.contains_key(&i) {
                continue;
            }
            let mut d = [0.0; 3];
            for l in layers.iter().filter(|l| l.visible) {
                d = add(d, l.offset_at(*a, skin, frame));
            }
            if norm(d) > 0.0 {
                out.insert(i, d);
            }
        }
    }
    out
}

/// The triangle of the skin with a moved corner that lies nearest `p` on the shape seen: the
/// distance to it and the displacement at the nearest point of it (the corners' displacements
/// weighted by the barycentric weights of that point). None when nothing is moved.
fn moved_triangle_near(
    skin: &Skin,
    frame: &(impl Frame + ?Sized),
    layers: &[Layer],
    p: V3,
) -> Option<(f64, V3)> {
    let moved = displaced(skin, frame, layers);
    if moved.is_empty() {
        return None;
    }
    let links = skin.links();
    let disp = |k: u32| moved.get(&k).copied().unwrap_or([0.0; 3]);
    let mut list: Vec<u32> = moved.keys().copied().collect();
    list.sort_unstable();
    let mut best: Option<(f64, V3)> = None;
    for &i in &list {
        for &t in links.triangles(i as usize) {
            let tri = skin.triangles[t as usize];
            // each triangle once: from its lowest moved corner
            if tri.iter().any(|&k| k < i && moved.contains_key(&k)) {
                continue;
            }
            if tri
                .iter()
                .any(|&k| !frame.exists_at(skin.param_at(k as usize)))
            {
                continue;
            }
            let corner = tri.map(|k| add(frame.at(skin.param_at(k as usize)), disp(k)));
            let (q, w) = closest_on_triangle(p, corner);
            let d = dist(p, q);
            if best.is_none_or(|(bd, _)| d < bd) {
                let mut at = [0.0; 3];
                for (k, wk) in tri.iter().zip(w) {
                    at = add(at, scale(disp(*k), wk));
                }
                best = Some((d, at));
            }
        }
    }
    best
}

/// The point of the triangle `t` nearest `p`, and its barycentric weights (they add up to 1).
pub fn closest_on_triangle(p: V3, t: [V3; 3]) -> (V3, [f64; 3]) {
    let [a, b, c] = t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, scale(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, scale(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-300 {
        // a triangle with no area: its first corner
        return (a, [1.0, 0.0, 0.0]);
    }
    let (v, w) = (vb / sum, vc / sum);
    (add(a, add(scale(ab, v), scale(ac, w))), [1.0 - v - w, v, w])
}

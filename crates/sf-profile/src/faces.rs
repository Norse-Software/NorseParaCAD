//! Faces from the closed loops of a sketch, with nested loops as holes.

use sf_kernel::Shape;
use sf_sketch::{Sketch, point_in_polygon};

use crate::wires::sketch_edge;

fn loop_wire(sketch: &Sketch, chain: &[u64]) -> Option<Shape> {
    let edges: Vec<Shape> = chain
        .iter()
        .map(|&id| sketch_edge(sketch, id))
        .collect::<Option<_>>()?;
    let refs: Vec<&Shape> = edges.iter().collect();
    sf_kernel::wire_of(&refs).ok()
}

/// Planar faces from a sketch, with nested loops turned into holes.
///
/// Nesting is settled in the sketch itself by parity of containment, which is
/// far more reliable than inferring it from the wires that were built: a loop
/// inside one other is a hole in it, inside two it is an island again. (Loops
/// that merely overlap each other count as inside one another here; for those,
/// use [`crate::sketch_regions_faces`], which cuts the curves against each
/// other properly.)
pub fn sketch_faces(sketch: &Sketch) -> Vec<Shape> {
    let mut faces = curve_faces(sketch);
    faces.extend(text_faces(sketch));
    faces
}

/// The faces of the letters of the texts of a sketch: each letter an outline with its holes. (The
/// letters are not cut against other curves: a text over a rectangle is not split by it.)
pub fn text_faces(sketch: &Sketch) -> Vec<Shape> {
    let plane = &sketch.plane;
    let space =
        |l: &[[f64; 2]]| -> Vec<[f64; 3]> { l.iter().map(|p| plane.to_3d(p[0], p[1])).collect() };
    let mut out = Vec::new();
    for id in sketch.text_ids() {
        for letter in sketch.text_shapes(id) {
            let outer = space(&letter.outer);
            let holes: Vec<Vec<[f64; 3]>> = letter.holes.iter().map(|h| space(h)).collect();
            let hole_refs: Vec<&[[f64; 3]]> = holes.iter().map(Vec::as_slice).collect();
            if let Ok(face) = sf_kernel::polygon_face_with_holes(&outer, &hole_refs) {
                out.push(face);
            }
        }
    }
    out
}

fn curve_faces(sketch: &Sketch) -> Vec<Shape> {
    let (loops, _) = sketch.chains();
    if loops.is_empty() {
        return vec![];
    }
    let polys: Vec<Vec<[f64; 2]>> = loops
        .iter()
        .map(|l| {
            l.iter()
                .flat_map(|&id| sketch.entity_polyline(id, 24))
                .collect()
        })
        .collect();
    let wires: Vec<Option<Shape>> = loops.iter().map(|l| loop_wire(sketch, l)).collect();

    // how many other loops contain this one, judged by a point on it
    let probe = |i: usize| polys[i][polys[i].len() / 3];
    let depth: Vec<usize> = (0..loops.len())
        .map(|i| {
            if polys[i].is_empty() {
                return 0;
            }
            (0..loops.len())
                .filter(|&j| j != i && polys[j].len() >= 3 && point_in_polygon(probe(i), &polys[j]))
                .count()
        })
        .collect();

    let mut result = Vec::new();
    for (i, wire) in wires.iter().enumerate() {
        // a wire that could not be built, or an odd depth (a hole in another loop), makes no face
        let Some(wire) = wire else { continue };
        if depth[i] % 2 == 1 {
            continue;
        }
        let holes: Vec<&Shape> = wires
            .iter()
            .enumerate()
            .filter(|&(j, inner)| {
                inner.is_some()
                    && j != i
                    && depth[j] == depth[i] + 1
                    && !polys[j].is_empty()
                    && point_in_polygon(probe(j), &polys[i])
            })
            .filter_map(|(_, inner)| inner.as_ref())
            .collect();
        let origin = sketch.plane.origin;
        if let Ok(face) = sf_kernel::planar_face(origin, sketch.plane.normal, wire, &holes) {
            result.push(face);
        }
    }
    result
}

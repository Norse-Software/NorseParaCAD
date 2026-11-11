//! Recognising a part as cut from flat stock, and flattening it.
//!
//! A part that came off a sheet has a signature: two big planar faces looking opposite ways,
//! exactly the material thickness apart, joined by narrow perimeter faces. That is what this
//! looks for. It is deliberately a *detector* rather than an assumption: a part with a boss
//! standing proud of the sheet is not flat cuttable, and saying so is worth more than
//! exporting a toolpath that quietly ignores the boss.
//!
//! Once the face is known, the profile comes from its wires: the outer wire is the part's
//! outline, every inner wire is a hole or a slot. They are brought into the world XY plane so
//! everything after (layout, offsetting, DXF) works in honest 2D millimetres.

use sf_kernel::{KernelError, Kind, Shape, SurfaceGeometry};

/// How nearly antiparallel two normals must be to count as a facing pair.
pub const ANGLE_TOLERANCE: f64 = 1e-3;
/// How far a part may stand proud of its own sheet faces before it stops being flat cuttable.
pub const PROUD_TOLERANCE: f64 = 0.05;
pub const MIN_THICKNESS: f64 = 1e-4;

pub const OUTER_KEY: &str = "outer";

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What the sheet-part test made of a body.
#[derive(Debug, Clone)]
pub struct Detection {
    pub ok: bool,
    /// The face that lies on the sheet.
    pub face: Option<Shape>,
    /// The other side of the sheet.
    pub opposite: Option<Shape>,
    pub thickness: f64,
    pub normal: V3,
    /// Why not, when not.
    pub reason: String,
}

impl Default for Detection {
    fn default() -> Self {
        Detection {
            ok: false,
            face: None,
            opposite: None,
            thickness: 0.0,
            normal: [0.0, 0.0, 1.0],
            reason: String::new(),
        }
    }
}

/// A point on a face and its outward normal, or `None` when it is not flat.
pub fn plane_of(face: &Shape) -> Option<(V3, V3)> {
    let SurfaceGeometry::Plane { normal, .. } = face.surface_geometry().ok()? else {
        return None;
    };
    let n = if face.is_reversed() {
        normal.map(|c| -c)
    } else {
        normal
    };
    Some((face.centre().ok()?, n))
}

fn face_area(face: &Shape) -> f64 {
    face.properties().map_or(0.0, |p| p.area)
}

/// How thick the whole body is when measured along `direction`.
fn extent_along(shape: &Shape, direction: V3) -> Result<f64, KernelError> {
    let turned = sf_kernel::to_xy(shape, [0.0; 3], direction)?;
    Ok(turned.bounding_box()?.map_or(0.0, |b| b.max[2] - b.min[2]))
}

/// Find the face a flat part would be cut from, or say why there is none.
///
/// The largest pair of opposed planar faces wins. Scoring on the *smaller* of the two areas is
/// deliberate: a plate with a big chamfer has a huge face opposed by a sliver, and that pair is
/// not the sheet.
pub fn detect_cut_face(shape: &Shape) -> Detection {
    if shape.is_null() {
        return Detection {
            reason: "there is no body to read".to_owned(),
            ..Detection::default()
        };
    }
    let mut planar: Vec<(Shape, V3, V3, f64)> = Vec::new();
    for face in shape.faces().unwrap_or_default() {
        if let Some((origin, normal)) = plane_of(&face) {
            let area = face_area(&face);
            planar.push((face, origin, normal, area));
        }
    }
    if planar.is_empty() {
        return Detection {
            reason: "this part has no flat faces at all, so it was not cut from sheet".to_owned(),
            ..Detection::default()
        };
    }

    // (score, face, other, separation, upness, normal)
    type Best = (f64, Shape, Shape, f64, V3, V3);
    let mut best: Option<Best> = None;
    for i in 0..planar.len() {
        for j in i + 1..planar.len() {
            let (face_a, origin_a, normal_a, area_a) = &planar[i];
            let (face_b, origin_b, normal_b, area_b) = &planar[j];
            let facing = dot(*normal_a, *normal_b);
            if facing > -(1.0 - ANGLE_TOLERANCE) {
                continue; // not looking opposite ways
            }
            // both normals point out of the material, so they point away from each other: the
            // far face lies *behind* this one's normal
            let separation = dot([0, 1, 2].map(|k| origin_a[k] - origin_b[k]), *normal_a);
            if separation <= MIN_THICKNESS {
                continue; // coincident, or the two face inward instead
            }
            let score = area_a.min(*area_b);
            // The two faces of a sheet have the same area, so the score alone would leave the
            // choice to face order and the part would come out mirrored on a whim. Preferring
            // the normal that points most nearly up means a part reads the way it was modelled,
            // and the Flip control takes it from there.
            for (face, other, normal) in [(face_a, face_b, *normal_a), (face_b, face_a, *normal_b)]
            {
                let upness = [normal[2], normal[1], normal[0]];
                let better = match &best {
                    None => true,
                    Some((s, _, _, _, u, _)) => {
                        score > *s
                            || (score == *s
                                && upness.partial_cmp(u) == Some(std::cmp::Ordering::Greater))
                    }
                };
                if better {
                    best = Some((
                        score,
                        face.clone(),
                        other.clone(),
                        separation,
                        upness,
                        normal,
                    ));
                }
            }
        }
    }

    let Some((_score, face, opposite, thickness, _up, normal)) = best else {
        return Detection {
            reason: "no two flat faces on this part look opposite ways, so there is no sheet to cut it from"
                .to_owned(),
            ..Detection::default()
        };
    };
    let extent = extent_along(shape, normal).unwrap_or(0.0);
    if extent - thickness > PROUD_TOLERANCE.max(thickness * 0.01) {
        return Detection {
            ok: false,
            face: Some(face),
            opposite: Some(opposite),
            thickness,
            normal,
            reason: format!(
                "this part is {extent:.2} mm thick overall but its sheet faces are only {thickness:.2} mm apart, so something stands proud of the sheet - it cannot be cut flat"
            ),
        };
    }
    Detection {
        ok: true,
        face: Some(face),
        opposite: Some(opposite),
        thickness,
        normal,
        reason: String::new(),
    }
}

/// The other side of the sheet from `face`, when there is one. Used by the Flip control:
/// reading the part off its back face is what mirrors it, and doing it with real geometry
/// rather than negating X keeps hole positions honest.
pub fn opposite_face(shape: &Shape, face: &Shape) -> Option<Shape> {
    let (origin, normal) = plane_of(face)?;
    let mut best: Option<(f64, Shape)> = None;
    for candidate in shape.faces().ok()? {
        let Some((other_origin, other_normal)) = plane_of(&candidate) else {
            continue;
        };
        if dot(normal, other_normal) > -(1.0 - ANGLE_TOLERANCE) {
            continue;
        }
        let separation = dot([0, 1, 2].map(|k| origin[k] - other_origin[k]), normal);
        if separation <= MIN_THICKNESS {
            continue;
        }
        let area = face_area(&candidate);
        if best.as_ref().is_none_or(|(a, _)| area > *a) {
            best = Some((area, candidate));
        }
    }
    best.map(|(_, f)| f)
}

pub fn thickness_between(face: &Shape, other: Option<&Shape>) -> f64 {
    let Some(other) = other else { return 0.0 };
    match (plane_of(face), plane_of(other)) {
        (Some(a), Some(b)) => dot([0, 1, 2].map(|k| b.0[k] - a.0[k]), a.1).abs(),
        _ => 0.0,
    }
}

// ------------------------------------------------------------------ flattening

/// One closed curve of a flat profile: the outline, or a hole in it.
#[derive(Debug, Clone)]
pub struct Loop {
    pub key: String,
    pub wire: Shape,
    pub outer: bool,
    pub area: f64,
    /// The narrower side of its bounding box.
    pub width: f64,
    /// `(x0, y0, x1, y1)`.
    pub bbox: (f64, f64, f64, f64),
}

impl Loop {
    pub fn label(&self) -> String {
        if self.outer {
            return "Outline".to_owned();
        }
        let (w, h) = (self.bbox.2 - self.bbox.0, self.bbox.3 - self.bbox.1);
        if self.width > 0.0 && (w - h).abs() < 1e-6 {
            format!("Hole {:.1} mm", self.width)
        } else {
            format!("Opening {w:.1} x {h:.1} mm")
        }
    }

    pub fn default_side(&self) -> &'static str {
        if self.outer { "outside" } else { "inside" }
    }
}

/// A part flattened onto the XY plane, centred on its bounding box.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub loops: Vec<Loop>,
    pub thickness: f64,
    pub width: f64,
    pub height: f64,
}

impl Profile {
    pub fn outer(&self) -> Option<&Loop> {
        self.loops.iter().find(|l| l.outer)
    }

    pub fn holes(&self) -> Vec<&Loop> {
        self.loops.iter().filter(|l| !l.outer).collect()
    }

    pub fn loop_named(&self, key: &str) -> Option<&Loop> {
        self.loops.iter().find(|l| l.key == key)
    }
}

pub fn wire_bbox(wire: &Shape) -> (f64, f64, f64, f64) {
    wire.bounding_box()
        .ok()
        .flatten()
        .map_or((0.0, 0.0, 0.0, 0.0), |b| {
            (b.min[0], b.min[1], b.max[0], b.max[1])
        })
}

/// Area enclosed by a planar wire, or its bounding box if it will not face.
pub fn wire_area(wire: &Shape) -> f64 {
    if let Ok(face) = sf_kernel::face_of_wire(wire) {
        return face_area(&face).abs();
    }
    let (x0, y0, x1, y1) = wire_bbox(wire);
    (x1 - x0).abs() * (y1 - y0).abs()
}

/// A key that survives a rebuild, because it is where the hole *is*: keying on position rather
/// than index is what lets a cut side the user chose stay attached to the right hole after the
/// part is edited.
fn hole_key(b: (f64, f64, f64, f64)) -> String {
    let cx = (b.0 + b.2) * 0.5;
    let cy = (b.1 + b.3) * 0.5;
    format!("hole@{cx:.2},{cy:.2}")
}

/// Bring one planar face into the XY plane and read off its loops. The result is centred on its
/// own bounding box, so a placement is simply "where does the middle of this part go", and
/// rotating it does not make it wander.
pub fn flatten(face: &Shape, thickness: f64) -> Result<Profile, KernelError> {
    let Some((origin, normal)) = plane_of(face) else {
        return Err(KernelError(
            "that face is not flat, so it cannot be a cut face".to_owned(),
        ));
    };
    let flat = sf_kernel::to_xy(face, origin, normal)?;
    let outer_wire = sf_kernel::outer_wire(&flat).ok();
    let wires = flat.subs(Kind::Wire)?;
    let outer_wire = match outer_wire {
        Some(w) => w,
        None => wires
            .iter()
            .max_by(|a, b| wire_area(a).total_cmp(&wire_area(b)))
            .cloned()
            .ok_or_else(|| KernelError("that face has no closed curves to cut".to_owned()))?,
    };
    let (x0, y0, x1, y1) = wire_bbox(&outer_wire);
    let (dx, dy) = (-(x0 + x1) * 0.5, -(y0 + y1) * 0.5);

    let mut loops: Vec<Loop> = Vec::new();
    for wire in &wires {
        let moved = sf_kernel::translate(wire, [dx, dy, 0.0])?;
        let bbox = wire_bbox(&moved);
        let outer = wire.same_as(&outer_wire);
        loops.push(Loop {
            key: if outer {
                OUTER_KEY.to_owned()
            } else {
                hole_key(bbox)
            },
            area: wire_area(&moved),
            width: (bbox.2 - bbox.0).min(bbox.3 - bbox.1),
            outer,
            wire: moved,
            bbox,
        });
    }
    // holes in a stable order, biggest first, so the browser reads the same way every time
    // and duplicate keys cannot shuffle
    loops.sort_by(|a, b| {
        (!a.outer)
            .cmp(&(!b.outer))
            .then_with(|| same_size_first(a.area, b.area))
            .then(a.key.cmp(&b.key))
    });
    deduplicate(&mut loops);
    Ok(Profile {
        loops,
        thickness,
        width: x1 - x0,
        height: y1 - y0,
    })
}

/// Biggest first, but areas that differ only by rounding noise count as equal, so two identical
/// holes keep the order their keys give instead of the order the last digit gives.
pub(crate) fn same_size_first(a: f64, b: f64) -> std::cmp::Ordering {
    if (a - b).abs() <= 1e-9 * a.abs().max(b.abs()) {
        std::cmp::Ordering::Equal
    } else {
        b.total_cmp(&a)
    }
}

/// Two holes at the same place would share a key; number them apart.
fn deduplicate(loops: &mut [Loop]) {
    let mut seen: Vec<(String, usize)> = Vec::new();
    for l in loops {
        match seen.iter_mut().find(|(k, _)| *k == l.key) {
            Some((_, n)) => {
                *n += 1;
                l.key = format!("{}#{n}", l.key);
            }
            None => seen.push((l.key.clone(), 1)),
        }
    }
}

/// Put a profile loop where it sits on the sheet: mirrored first (across the Y axis, so left
/// and right change places), then rotated, then moved, so a mirrored part still turns the way
/// the handle is dragged rather than backwards.
pub fn place(
    wire: &Shape,
    position: [f64; 2],
    rotation: f64,
    mirror: bool,
) -> Result<Shape, KernelError> {
    let mut shape = wire.clone();
    if mirror {
        shape = sf_kernel::mirror(&shape, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])?;
    }
    if rotation.abs() > 1e-12 {
        shape = sf_kernel::rotate(&shape, [0.0; 3], [0.0, 0.0, 1.0], rotation)?;
    }
    sf_kernel::translate(&shape, [position[0], position[1], 0.0])
}

/// Where the part's outline lands on the sheet.
pub fn placed_bbox(
    profile: &Profile,
    position: [f64; 2],
    rotation: f64,
    mirror: bool,
) -> (f64, f64, f64, f64) {
    let Some(outer) = profile.outer() else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    place(&outer.wire, position, rotation, mirror).map_or((0.0, 0.0, 0.0, 0.0), |w| wire_bbox(&w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loop_with(key: &str) -> Loop {
        sf_kernel::init();
        let wire =
            sf_kernel::polyline_wire(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], true).unwrap();
        Loop {
            key: key.to_owned(),
            wire,
            outer: false,
            area: 0.5,
            width: 1.0,
            bbox: (0.0, 0.0, 1.0, 1.0),
        }
    }

    #[test]
    fn two_holes_at_one_place_are_numbered_apart() {
        let mut loops = vec![
            loop_with("outer"),
            loop_with("hole@1.00,1.00"),
            loop_with("hole@1.00,1.00"),
            loop_with("hole@1.00,1.00"),
            loop_with("hole@2.00,2.00"),
        ];
        deduplicate(&mut loops);
        let keys: Vec<&str> = loops.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "outer",
                "hole@1.00,1.00",
                "hole@1.00,1.00#2",
                "hole@1.00,1.00#3",
                "hole@2.00,2.00"
            ]
        );
    }

    #[test]
    fn a_hole_is_keyed_by_where_it_is() {
        assert_eq!(hole_key((0.0, 0.0, 10.0, 4.0)), "hole@5.00,2.00");
        assert_eq!(hole_key((-3.0, -3.0, -1.0, -1.0)), "hole@-2.00,-2.00");
        assert_eq!(hole_key((0.0, 0.0, 0.001, 0.001)), "hole@0.00,0.00");
    }
}

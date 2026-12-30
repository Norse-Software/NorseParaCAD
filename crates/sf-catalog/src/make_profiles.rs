//! `catalog.make` for the structural profiles whose corners are rounded: I and H beams (IPE, HEA,
//! HEB: the root radius), rolled equal angles (root and toe radius), square and rectangular hollow
//! sections (outer and inner corner radius), and the plain bars. The section is drawn as a sketch
//! of lines and arcs on the XY plane and extruded along Z, so the sketch is in the document and
//! can be reused (a sweep along a path, a frame member, a drawing of the section).
//!
//! The radii come from the tables (`r` of a beam, `r1` and `r2` of an angle). A hollow section has
//! no radius column: its outer corner radius follows the rule of EN 10219-2 (2 t up to a wall of
//! 6 mm, 2.5 t up to 10 mm, 3 t beyond) and its inner radius is that minus the wall.
//!
//! What is left out: the taper of the flanges of a UPN channel (that kind keeps its sharp
//! corners), the toe radii of the flanges of a beam, and the rolled corner radius of a square bar.
//! The section is numbers in a sketch: changing the `length` parameter follows, changing a
//! parameter of the section does not move the sketch (make the part again from another size).

use serde_json::json;
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_standards::parts::{PartKind, Row};

use crate::make::{Builder, finish};
use crate::make_parts::{block, primitive, value};

/// One piece of the outline of a section: a straight line, or an arc round a centre from one angle
/// to another (degrees, counter-clockwise).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    Line([f64; 2], [f64; 2]),
    Arc {
        centre: [f64; 2],
        radius: f64,
        from: f64,
        to: f64,
        /// Whether the outline runs round it clockwise (the root of a beam).
        cw: bool,
    },
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn unit(a: [f64; 2]) -> [f64; 2] {
    let l = a[0].hypot(a[1]);
    [a[0] / l, a[1] / l]
}

/// The outline of a closed polygon given counter-clockwise, each corner with its radius (0 for a
/// sharp one), as lines and tangent arcs. A corner turning left is a convex one and its arc runs
/// counter-clockwise; one turning right (the root of a beam) runs clockwise.
pub fn rounded_outline(corners: &[([f64; 2], f64)]) -> Vec<Piece> {
    let n = corners.len();
    // the points where each corner's line enters and leaves it, and its arc if it has one
    let mut ends: Vec<([f64; 2], [f64; 2], Option<Piece>)> = Vec::new();
    for i in 0..n {
        let (p, r) = corners[i];
        let prev = corners[(i + n - 1) % n].0;
        let next = corners[(i + 1) % n].0;
        if r <= 0.0 {
            ends.push((p, p, None));
            continue;
        }
        let u1 = unit(sub(p, prev));
        let u2 = unit(sub(next, p));
        // the angle between the two edges at the corner, inside the turn
        let cos = -(u1[0] * u2[0] + u1[1] * u2[1]);
        let theta = cos.clamp(-1.0, 1.0).acos();
        let d = r / (theta / 2.0).tan();
        let a = [p[0] - u1[0] * d, p[1] - u1[1] * d];
        let c = [p[0] + u2[0] * d, p[1] + u2[1] * d];
        let bis = unit([-u1[0] + u2[0], -u1[1] + u2[1]]);
        let h = r / (theta / 2.0).sin();
        let centre = [p[0] + bis[0] * h, p[1] + bis[1] * h];
        let ang = |q: [f64; 2]| (q[1] - centre[1]).atan2(q[0] - centre[0]).to_degrees();
        let left = u1[0] * u2[1] - u1[1] * u2[0] > 0.0;
        let (from, to) = if left {
            (ang(a), ang(c))
        } else {
            (ang(c), ang(a))
        };
        ends.push((
            a,
            c,
            Some(Piece::Arc {
                centre,
                radius: r,
                from,
                to,
                cw: !left,
            }),
        ));
    }
    let mut out = Vec::new();
    for i in 0..n {
        if let Some(arc) = ends[i].2 {
            out.push(arc);
        }
        let (from, to) = (ends[i].1, ends[(i + 1) % n].0);
        if (to[0] - from[0]).hypot(to[1] - from[1]) > 1e-9 {
            out.push(Piece::Line(from, to));
        }
    }
    out
}

/// The outer corner radius of a square or rectangular hollow section of this wall.
pub fn hollow_outer_radius(t: f64) -> f64 {
    if t <= 6.0 {
        2.0 * t
    } else if t <= 10.0 {
        2.5 * t
    } else {
        3.0 * t
    }
}

/// The corners of a rectangle centred on the origin, counter-clockwise, all with one radius.
fn rounded_rect(w: f64, h: f64, r: f64) -> Vec<([f64; 2], f64)> {
    let (x, y) = (w / 2.0, h / 2.0);
    vec![([x, -y], r), ([x, y], r), ([-x, y], r), ([-x, -y], r)]
}

/// The corners of an I or H section centred on the origin: height `h`, flange width `b`, web
/// `tw`, flange `tf`, root radius `r`.
pub fn beam_corners(h: f64, b: f64, tw: f64, tf: f64, r: f64) -> Vec<([f64; 2], f64)> {
    let (x, w, y) = (b / 2.0, tw / 2.0, h / 2.0);
    vec![
        ([-x, -y], 0.0),
        ([x, -y], 0.0),
        ([x, -y + tf], 0.0),
        ([w, -y + tf], r),
        ([w, y - tf], r),
        ([x, y - tf], 0.0),
        ([x, y], 0.0),
        ([-x, y], 0.0),
        ([-x, y - tf], 0.0),
        ([-w, y - tf], r),
        ([-w, -y + tf], r),
        ([-x, -y + tf], 0.0),
    ]
}

/// The corners of an equal angle with its outside corner at the origin and legs along +X and +Y.
pub fn angle_corners(a: f64, t: f64, r1: f64, r2: f64) -> Vec<([f64; 2], f64)> {
    vec![
        ([0.0, 0.0], 0.0),
        ([a, 0.0], 0.0),
        ([a, t], r2),
        ([t, t], r1),
        ([t, a], r2),
        ([0.0, a], 0.0),
    ]
}

/// Draw the outlines (the first the outside, any further one a hole) in a new sketch on the XY
/// plane and extrude them `length` up as the body `name`.
fn extrude_outlines(
    b: &Builder,
    s: &mut Session,
    name: &str,
    outlines: &[Vec<Piece>],
) -> Result<(), CommandError> {
    let made = b.call(
        s,
        "sketch.new",
        json!({"plane": "XY", "name": format!("{name} sketch")}),
    )?;
    let sk = made["sketch"].as_i64().unwrap_or(0);
    for pieces in outlines {
        for p in pieces {
            match *p {
                Piece::Line(a, c) => {
                    b.call(
                        s,
                        "sketch.add_line",
                        json!({"sketch": sk, "from": a, "to": c}),
                    )?;
                }
                Piece::Arc {
                    centre,
                    radius,
                    from,
                    to,
                    ..
                } => {
                    b.call(
                        s,
                        "sketch.add_arc",
                        json!({"sketch": sk, "center": centre, "radius": radius,
                               "start_deg": from, "end_deg": to}),
                    )?;
                }
            }
        }
    }
    b.call(
        s,
        "feature.add_extrude",
        json!({"name": name, "sketch_id": sk, "distance": "length",
               "operation": "new", "body_name": name}),
    )
    .map(|_| ())
}

/// Make a profile of a kind this file handles, or `None` for any other kind.
pub(crate) fn build(
    b: &Builder,
    s: &mut Session,
    k: &PartKind,
    row: &Row,
    length: Option<f64>,
) -> Option<Result<(), CommandError>> {
    if !matches!(
        k.id,
        "ipe" | "hea" | "heb" | "angle_rolled" | "rhs" | "en10060" | "en10059"
    ) {
        return None;
    }
    Some(make(b, s, k, row, length.unwrap_or(0.0)))
}

fn make(b: &Builder, s: &mut Session, k: &PartKind, row: &Row, l: f64) -> Result<(), CommandError> {
    let std = k.standard;
    let v = |name: &str| value(row, name, k);
    match k.id {
        "ipe" | "hea" | "heb" => {
            let (h, w, tw, tf, r) = (v("h")?, v("b")?, v("tw")?, v("tf")?, v("r")?);
            b.param(s, "height", h, &format!("h, {std}"))?;
            b.param(s, "flange_width", w, &format!("b, {std}"))?;
            b.param(s, "web_thickness", tw, &format!("tw, {std}"))?;
            b.param(s, "flange_thickness", tf, &format!("tf, {std}"))?;
            b.param(s, "root_radius", r, &format!("r, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            let o = rounded_outline(&beam_corners(h, w, tw, tf, r));
            extrude_outlines(b, s, "Section", &[o])?;
        }
        "angle_rolled" => {
            let (a, t, r1, r2) = (v("a")?, v("t")?, v("r1")?, v("r2")?);
            b.param(s, "leg", a, &format!("a, {std}"))?;
            b.param(s, "thickness", t, &format!("t, {std}"))?;
            b.param(s, "root_radius", r1, &format!("r1, {std}"))?;
            b.param(s, "toe_radius", r2, &format!("r2, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            let o = rounded_outline(&angle_corners(a, t, r1, r2));
            extrude_outlines(b, s, "Section", &[o])?;
        }
        "rhs" => {
            let (h, w, t) = (v("h")?, v("b")?, v("t")?);
            let ro = hollow_outer_radius(t);
            b.param(s, "height", h, &format!("h, {std}"))?;
            b.param(s, "width", w, &format!("b, {std}"))?;
            b.param(s, "wall", t, &format!("t, {std}"))?;
            b.param(s, "outer_radius", ro, &format!("ro, rule of {std}"))?;
            b.param(s, "length", l, "cut length")?;
            let outer = rounded_outline(&rounded_rect(w, h, ro));
            let inner = rounded_outline(&rounded_rect(w - 2.0 * t, h - 2.0 * t, ro - t));
            extrude_outlines(b, s, "Section", &[outer, inner])?;
        }
        "en10060" => {
            b.param(s, "diameter", v("d")?, &format!("d, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            primitive(
                b,
                s,
                "Bar",
                "cylinder",
                ["diameter / 2", "length", "0"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
        }
        _ => {
            b.param(s, "side", v("a")?, &format!("a, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            block(
                b,
                s,
                "Bar",
                ["side", "side", "length"],
                ["-side / 2", "-side / 2", "0"],
                "join",
            )?;
        }
    }
    finish(b, s, "Steel, Mild")
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    /// The area a rounded outline encloses, from its pieces (the shoelace sum over the lines and the
    /// arcs' own sector terms): what a test compares the extruded section with.
    pub fn outline_area(pieces: &[Piece]) -> f64 {
        let mut sum = 0.0;
        for p in pieces {
            match *p {
                Piece::Line(a, b) => sum += a[0] * b[1] - b[0] * a[1],
                Piece::Arc {
                    centre,
                    radius,
                    from,
                    to,
                    cw,
                } => {
                    // Green's theorem along the arc, counter-clockwise from `from` to `to`
                    let (a0, a1) = (from.to_radians(), to_radians_after(from, to));
                    let part = radius * radius * (a1 - a0)
                        + radius
                            * (centre[0] * (a1.sin() - a0.sin())
                                - centre[1] * (a1.cos() - a0.cos()));
                    sum += if cw { -part } else { part };
                }
            }
        }
        sum / 2.0
    }

    fn to_radians_after(from: f64, to: f64) -> f64 {
        let mut t = to;
        while t < from {
            t += 360.0;
        }
        t.to_radians()
    }

    #[test]
    fn a_beam_outline_has_the_textbook_area_with_its_root_radii() {
        // A = 2 b tf + (h - 2 tf) tw + (4 - pi) r^2 (HEA 100 and IPE 200)
        for (h, b, tw, tf, r) in [
            (96.0, 100.0, 5.0, 8.0, 12.0),
            (200.0, 100.0, 5.6, 8.5, 12.0),
        ] {
            let o = rounded_outline(&beam_corners(h, b, tw, tf, r));
            let want = 2.0 * b * tf + (h - 2.0 * tf) * tw + (4.0 - PI) * r * r;
            assert!(
                (outline_area(&o) - want).abs() < 1e-6,
                "{h}: {} {want}",
                outline_area(&o)
            );
        }
    }

    #[test]
    fn an_angle_and_a_hollow_outline_have_the_textbook_areas() {
        // angle: t (2 a - t) + (1 - pi/4) (r1^2 - 2 r2^2)
        let (a, t, r1, r2) = (50.0, 5.0, 7.0, 3.5);
        let o = rounded_outline(&angle_corners(a, t, r1, r2));
        let want = t * (2.0 * a - t) + (1.0 - PI / 4.0) * (r1 * r1 - 2.0 * r2 * r2);
        assert!((outline_area(&o) - want).abs() < 1e-6);
        // hollow: b h - (4 - pi) ro^2 minus the hole, which is rounded by ro - t
        let (w, h, t) = (60.0, 40.0, 4.0);
        let ro = hollow_outer_radius(t);
        let outer = outline_area(&rounded_outline(&rounded_rect(w, h, ro)));
        let hole = outline_area(&rounded_outline(&rounded_rect(
            w - 2.0 * t,
            h - 2.0 * t,
            ro - t,
        )));
        let want = w * h
            - (4.0 - PI) * ro * ro
            - ((w - 2.0 * t) * (h - 2.0 * t) - (4.0 - PI) * (ro - t).powi(2));
        assert!((outer - hole - want).abs() < 1e-6);
    }
}

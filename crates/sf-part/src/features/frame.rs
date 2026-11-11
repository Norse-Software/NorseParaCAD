//! Frames: structural members along the straight lines of a sketch (2D or 3D) and the straight
//! edges of the model. Each line gets the section of a standard profile (hollow sections, angles,
//! flat bars, beams, channels, round tubes; sizes from the tables in `sf-standards`), set
//! upright and turned by a roll. Where members meet, the ends are mitred (two members at a
//! corner), coped against the member that runs through (a T or a joint of several) or left
//! square. Every member is a body of its own; the cut list (`frame.cut_list`) lists them with
//! their cut lengths, counted and weighed.
//!
//! The cut length of a member is long point to long point: the centre line plus, at each mitred
//! end, the half height of the section across the corner divided by tan(corner angle / 2).

use serde_json::{Value, json};
use sf_kernel::{BoolOp, Shape};

use super::Header;
use super::modify::{find, refs_of};
use super::v3::{V3, add, cross, dot, keep_side, len, mul, sub, unit, volume};
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

/// Steel, in kilograms per cubic millimetre.
const STEEL: f64 = 7.85e-6;

/// The section of a profile: its outline and holes in the plane of the cross-section, centred on
/// its box, with x across (the width b) and y up (the height h).
#[derive(Debug, Clone)]
pub struct Section {
    pub outline: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
    /// A round tube: outer and inner radius (the outline is empty).
    pub round: Option<(f64, f64)>,
    pub area: f64,
}

impl Section {
    /// How far the section reaches from its centre along the unit direction `l` (in its plane).
    /// The same outline without its holes: what a coped end is cut against.
    fn filled(&self) -> Section {
        Section {
            outline: self.outline.clone(),
            holes: Vec::new(),
            round: self.round.map(|(r, _)| (r, 0.0)),
            area: self.area,
        }
    }

    pub fn reach(&self, l: [f64; 2]) -> f64 {
        match self.round {
            Some((r, _)) => r,
            None => self
                .outline
                .iter()
                .map(|q| q[0] * l[0] + q[1] * l[1])
                .fold(f64::NEG_INFINITY, f64::max),
        }
    }
}

/// The profile kinds a frame takes: id, what it is called here, and the names it also answers to.
pub const PROFILES: &[(&str, &str, &[&str])] = &[
    (
        "rhs",
        "Square or rectangular hollow section",
        &[
            "shs",
            "square_tube",
            "rect_tube",
            "rectangular_tube",
            "square_hollow",
            "rectangular_hollow",
        ],
    ),
    (
        "chs",
        "Round tube (circular hollow section)",
        &["round_tube", "tube", "pipe", "round_hollow"],
    ),
    ("en10056", "Equal angle", &["angle", "l_profile"]),
    ("en10058", "Flat bar", &["flat", "flat_bar"]),
    ("ipe", "I-beam (IPE)", &["i_beam", "ibeam", "beam"]),
    ("upn", "Channel (UPN)", &["channel", "c_profile"]),
];

/// The profile id for a name or an alias.
pub fn profile_id(name: &str) -> Option<&'static str> {
    let n = name.trim().to_lowercase().replace([' ', '-'], "_");
    PROFILES
        .iter()
        .find(|(id, _, aliases)| *id == n || aliases.contains(&n.as_str()))
        .map(|(id, _, _)| *id)
}

fn rect(w: f64, h: f64) -> Vec<[f64; 2]> {
    vec![
        [-w / 2.0, -h / 2.0],
        [w / 2.0, -h / 2.0],
        [w / 2.0, h / 2.0],
        [-w / 2.0, h / 2.0],
    ]
}

fn centred(mut pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    for p in &mut pts {
        *p = [p[0] - c[0], p[1] - c[1]];
    }
    pts
}

/// The section of a size of a profile kind from the tables, or a sentence saying what is wrong.
pub fn section(kind: &str, size: &str) -> Result<Section, String> {
    let id = profile_id(kind).ok_or_else(|| {
        let names: Vec<String> = PROFILES
            .iter()
            .map(|(id, label, _)| format!("{id} ({label})"))
            .collect();
        format!(
            "there is no profile called `{kind}`; use {}",
            names.join(", ")
        )
    })?;
    let row = sf_standards::parts::dimensions(id, size).ok_or_else(|| {
        format!(
            "{id} has no size `{size}`; the sizes are {}",
            sf_standards::parts::sizes(id).join(", ")
        )
    })?;
    let v = |k: &str| row.get(k).unwrap_or(0.0);
    Ok(match id {
        "rhs" => {
            let (h, b, t) = (v("h"), v("b"), v("t"));
            Section {
                outline: rect(b, h),
                holes: vec![rect(b - 2.0 * t, h - 2.0 * t)],
                round: None,
                area: b * h - (b - 2.0 * t) * (h - 2.0 * t),
            }
        }
        "chs" => {
            let (d, t) = (v("D"), v("t"));
            Section {
                outline: Vec::new(),
                holes: Vec::new(),
                round: Some((d / 2.0, d / 2.0 - t)),
                area: std::f64::consts::FRAC_PI_4 * (d * d - (d - 2.0 * t).powi(2)),
            }
        }
        "en10056" => {
            let (a, t) = (v("a"), v("t"));
            Section {
                outline: centred(vec![[0.0, 0.0], [a, 0.0], [a, t], [t, t], [t, a], [0.0, a]]),
                holes: Vec::new(),
                round: None,
                area: t * (2.0 * a - t),
            }
        }
        "en10058" => {
            let (b, t) = (v("b"), v("t"));
            Section {
                outline: rect(b, t),
                holes: Vec::new(),
                round: None,
                area: b * t,
            }
        }
        "ipe" => {
            let (h, b, tw, tf) = (v("h"), v("b"), v("tw"), v("tf"));
            let (x, w) = (b / 2.0, tw / 2.0);
            let y = h / 2.0;
            Section {
                outline: vec![
                    [-x, -y],
                    [x, -y],
                    [x, -y + tf],
                    [w, -y + tf],
                    [w, y - tf],
                    [x, y - tf],
                    [x, y],
                    [-x, y],
                    [-x, y - tf],
                    [-w, y - tf],
                    [-w, -y + tf],
                    [-x, -y + tf],
                ],
                holes: Vec::new(),
                round: None,
                area: 2.0 * b * tf + (h - 2.0 * tf) * tw,
            }
        }
        _ => {
            // upn: the back of the web on x = 0 before centring
            let (h, b, tw, tf) = (v("h"), v("b"), v("tw"), v("tf"));
            Section {
                outline: centred(vec![
                    [0.0, 0.0],
                    [b, 0.0],
                    [b, tf],
                    [tw, tf],
                    [tw, h - tf],
                    [b, h - tf],
                    [b, h],
                    [0.0, h],
                ]),
                holes: Vec::new(),
                round: None,
                area: h * tw + 2.0 * (b - tw) * tf,
            }
        }
    })
}

/// How far a mitred end reaches past the corner on its long side, for a section whose reach
/// across the corner is `half` and a corner of `phi` radians between the two members.
pub fn mitre_reach(half: f64, phi: f64) -> f64 {
    half / (phi / 2.0).tan()
}

/// A member's frame: its start, axis (z), up (y) and across (x).
#[derive(Clone, Copy)]
struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

impl Frame {
    fn local_pt(&self, p: V3) -> V3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }
    fn local_dir(&self, v: V3) -> V3 {
        [dot(v, self.x), dot(v, self.y), dot(v, self.z)]
    }
}

struct Member {
    a: V3,
    b: V3,
    length: f64,
    frame: Frame,
}

/// The section as a solid along local Z from `s0` to `s1`.
fn raw(sec: &Section, s0: f64, s1: f64) -> Built<Shape> {
    let n = s1 - s0;
    let solid = match sec.round {
        Some((r, ri)) => {
            let outer = sf_kernel::cylinder(r, n, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0])?;
            if ri <= 0.0 {
                outer
            } else {
                let bore = sf_kernel::cylinder(ri, n + 2.0, [0.0, 0.0, -1.0], [0.0, 0.0, 1.0])?;
                sf_kernel::combine(&outer, &bore, BoolOp::Cut)?
            }
        }
        None => {
            let p3 = |q: &[[f64; 2]]| -> Vec<V3> { q.iter().map(|p| [p[0], p[1], 0.0]).collect() };
            let outline = p3(&sec.outline);
            let holes: Vec<Vec<V3>> = sec.holes.iter().map(|h| p3(h)).collect();
            let refs: Vec<&[V3]> = holes.iter().map(Vec::as_slice).collect();
            let face = sf_kernel::polygon_face_with_holes(&outline, &refs)?;
            sf_kernel::extrude(&face, [0.0, 0.0, 1.0], n)?
        }
    };
    Ok(sf_kernel::translate(&solid, [0.0, 0.0, s0])?)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Square,
    Mitre,
    Cope,
}

impl End {
    fn word(self) -> &'static str {
        match self {
            End::Square => "square",
            End::Mitre => "mitre",
            End::Cope => "cope",
        }
    }
}

struct Plan {
    treatment: End,
    /// For a mitre: the other member's direction away from the joint, and the corner angle.
    other_dir: Option<V3>,
    phi: f64,
    /// For a cope: the members cut against.
    against: Vec<usize>,
}

fn segments_of_sketch(ctx: &BuildContext, id: i64) -> Vec<(V3, V3)> {
    let mut out = Vec::new();
    if let Some(sk) = ctx.sketches.get(&id) {
        for e in sk.entities.values() {
            if e.kind != "line" || e.construction {
                continue;
            }
            let (Some(a), Some(b)) = (
                e.points.first().and_then(|p| sk.points.get(p)),
                e.points.get(1).and_then(|p| sk.points.get(p)),
            ) else {
                continue;
            };
            out.push((sk.plane.to_3d(a.x, a.y), sk.plane.to_3d(b.x, b.y)));
        }
    } else if let Some(sp) = ctx.space_sketches.get(&id) {
        for e in sp.entities.values() {
            if e.kind != "line" || e.construction {
                continue;
            }
            if let (Some(a), Some(b)) = (
                e.points.first().and_then(|p| sp.at(*p)),
                e.points.get(1).and_then(|p| sp.at(*p)),
            ) {
                out.push((a, b));
            }
        }
    }
    out
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let kind = text(f, "profile", "rhs");
    let size = text(f, "size", "40x40x4");
    let sec = section(&kind, &size).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let id = profile_id(&kind).unwrap_or("rhs");
    let roll = ctx.evaluate(&text(f, "roll", "0"), &format!("{name} roll"))?;
    let mode = text(f, "ends", "auto");
    if !["auto", "square", "mitre", "cope"].contains(&mode.as_str()) {
        return fail(format!(
            "{name}: unknown end treatment `{mode}`; use auto, square, mitre or cope"
        ));
    }
    let prefix = {
        let p = text(f, "member_name", "Member");
        if p.trim().is_empty() {
            "Member".to_owned()
        } else {
            p
        }
    };
    let up_ref =
        match f.get("up").and_then(Value::as_array) {
            Some(a) if a.len() == 3 => {
                let mut v = [0.0; 3];
                for (k, item) in a.iter().enumerate() {
                    v[k] = ctx.evaluate(&sf_core::params::py_str(item), &format!("{name} up"))?;
                }
                Some(unit(v).ok_or_else(|| {
                    FeatureError(format!("{name}: the up direction has no length"))
                })?)
            }
            _ => None,
        };

    // the lines: from the sketch, and from picked straight edges
    let mut lines: Vec<(V3, V3)> = Vec::new();
    let sketch_id = crate::fields::int(f, "sketch_id", 0);
    if sketch_id != 0 {
        if !ctx.sketches.contains_key(&sketch_id) && !ctx.space_sketches.contains_key(&sketch_id) {
            return fail(format!("{name}: its sketch is missing or suppressed"));
        }
        lines.extend(segments_of_sketch(ctx, sketch_id));
    }
    if f.get("refs")
        .and_then(Value::as_array)
        .is_some_and(|l| !l.is_empty())
    {
        let body = ctx.require_shape(name)?;
        let mut refs = refs_of(f);
        let (edges, lost) = find(ctx, head.id, name, &mut refs, &body, "edge")?;
        if lost > 0 && edges.is_empty() {
            return fail(format!(
                "{name}: its edges no longer exist - pick them again"
            ));
        }
        for e in &edges {
            let g = e.edge_geometry()?;
            if g.kind != sf_kernel::EdgeKind::Line {
                return fail(format!(
                    "{name}: a frame follows straight edges only - a curved edge was picked"
                ));
            }
            lines.push((g.first, g.last));
        }
    }
    if lines.is_empty() {
        return fail(format!(
            "{name}: there are no straight lines to put members on - draw lines in a sketch (2D or 3D) or pick straight edges"
        ));
    }
    let scale = lines
        .iter()
        .map(|(a, b)| len(sub(*b, *a)))
        .fold(1.0, f64::max);
    let tol = 1e-5 * scale + 1e-6;
    // the same line twice makes one member
    let mut unique: Vec<(V3, V3)> = Vec::new();
    for (a, b) in lines {
        if len(sub(b, a)) < 1e-6 {
            continue;
        }
        let dup = unique.iter().any(|(c, d)| {
            (len(sub(a, *c)) < tol && len(sub(b, *d)) < tol)
                || (len(sub(a, *d)) < tol && len(sub(b, *c)) < tol)
        });
        if !dup {
            unique.push((a, b));
        }
    }

    // the members and their frames
    let mut members: Vec<Member> = Vec::new();
    for (a, b) in &unique {
        let z = unit(sub(*b, *a))
            .ok_or_else(|| FeatureError(format!("{name}: a line has no length")))?;
        let reference = up_ref.filter(|u| cross(*u, z).iter().map(|c| c * c).sum::<f64>() > 1e-6);
        let reference = reference.unwrap_or(if z[2].abs() > 0.99 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        });
        let y0 = unit(sub(reference, mul(z, dot(reference, z))))
            .ok_or_else(|| FeatureError(format!("{name}: a member has no up direction")))?;
        let r = roll.to_radians();
        let y = unit(add(mul(y0, r.cos()), mul(cross(z, y0), r.sin()))).unwrap_or(y0);
        let x = cross(y, z);
        members.push(Member {
            a: *a,
            b: *b,
            length: len(sub(*b, *a)),
            frame: Frame { o: *a, x, y, z },
        });
    }

    // how each end is treated
    let mut plans: Vec<[Plan; 2]> = Vec::new();
    for (i, m) in members.iter().enumerate() {
        let mut two = Vec::new();
        for e in 0..2 {
            let p = if e == 0 { m.a } else { m.b };
            let away = if e == 0 {
                m.frame.z
            } else {
                mul(m.frame.z, -1.0)
            };
            let mut meets: Vec<(usize, V3)> = Vec::new(); // members ending here, and their direction
            let mut through: Vec<usize> = Vec::new();
            for (j, o) in members.iter().enumerate() {
                if j == i {
                    continue;
                }
                if len(sub(o.a, p)) < tol {
                    meets.push((j, o.frame.z));
                } else if len(sub(o.b, p)) < tol {
                    meets.push((j, mul(o.frame.z, -1.0)));
                } else {
                    // the end lies on the other member's line, between its ends
                    let t = dot(sub(p, o.a), o.frame.z);
                    let off = len(sub(sub(p, o.a), mul(o.frame.z, t)));
                    if t > tol && t < o.length - tol && off < tol {
                        through.push(j);
                    }
                }
            }
            let mut plan = Plan {
                treatment: End::Square,
                other_dir: None,
                phi: 0.0,
                against: Vec::new(),
            };
            if mode != "square" {
                if meets.len() == 1 && through.is_empty() && mode != "cope" {
                    let phi = dot(away, meets[0].1).clamp(-1.0, 1.0).acos();
                    if phi > 5.0_f64.to_radians() && phi < std::f64::consts::PI - 1e-3 {
                        plan.treatment = End::Mitre;
                        plan.other_dir = Some(meets[0].1);
                        plan.phi = phi;
                    } else if phi <= 5.0_f64.to_radians() {
                        ctx.log.push(format!(
                            "{name}: two members meet at a very sharp corner and are left square"
                        ));
                    }
                } else if mode != "mitre" {
                    let mut against = through.clone();
                    against.extend(meets.iter().map(|(j, _)| *j).filter(|j| *j < i));
                    if !against.is_empty() {
                        plan.treatment = End::Cope;
                        plan.against = against;
                    }
                }
            }
            two.push(plan);
        }
        let [s, e] = <[Plan; 2]>::try_from(two)
            .ok()
            .ok_or_else(|| FeatureError("plan".into()))?;
        plans.push([s, e]);
    }

    let filled = sec.filled();
    let mut cut_rows: Vec<Value> = Vec::new();
    let mut pieces: Vec<(String, Shape)> = Vec::new();
    for (i, m) in members.iter().enumerate() {
        let fr = m.frame;
        let reach_of = |plan: &Plan| -> f64 {
            // the section's extent across the corner, on the long side
            let Some(od) = plan.other_dir else { return 0.0 };
            let d = fr.local_dir(od);
            let lat = [d[0], d[1]];
            let n = (lat[0] * lat[0] + lat[1] * lat[1]).sqrt();
            if n < 1e-9 {
                return 0.0;
            }
            let l = [lat[0] / n, lat[1] / n];
            // the long side is the one away from the other member
            mitre_reach(sec.reach([-l[0], -l[1]]), plan.phi)
        };
        let ext = [reach_of(&plans[i][0]), reach_of(&plans[i][1])];
        // a little more, so the cut plane is inside the solid on the long side
        let pad = [
            if plans[i][0].treatment == End::Mitre {
                1.0
            } else {
                0.0
            },
            if plans[i][1].treatment == End::Mitre {
                1.0
            } else {
                0.0
            },
        ];
        let s0 = -(ext[0] + pad[0]);
        let s1 = m.length + ext[1] + pad[1];
        let mut solid = raw(&sec, s0, s1)?;
        let big = 4.0 * (m.length + 4.0 * (sec.reach([1.0, 0.0]) + sec.reach([0.0, 1.0]))) + 100.0;
        for (e, plan) in plans[i].iter().enumerate() {
            let p = if e == 0 { m.a } else { m.b };
            match plan.treatment {
                End::Square => {}
                End::Mitre => {
                    let away = if e == 0 { fr.z } else { mul(fr.z, -1.0) };
                    let other = plan.other_dir.unwrap_or(away);
                    let n = sub(away, other);
                    solid = keep_side(&solid, fr.local_pt(p), fr.local_dir(n), big)?;
                }
                End::Cope => {
                    for &j in &plan.against {
                        let o = &members[j];
                        let cutter = raw(&filled, 0.0, o.length)?;
                        let cutter = sf_kernel::place_frame(
                            &cutter,
                            fr.local_pt(o.frame.o),
                            fr.local_dir(o.frame.z),
                            fr.local_dir(o.frame.x),
                        )?;
                        solid = sf_kernel::combine(&solid, &cutter, BoolOp::Cut)?;
                    }
                }
            }
        }
        if solid.is_null() || volume(&solid) < 1e-9 {
            return fail(format!("{name}: member {} came out empty", i + 1));
        }
        // the cut length, from the box of the member in its own frame (z along the member)
        let bb = solid
            .bounding_box()?
            .ok_or_else(|| FeatureError(format!("{name}: member {} is empty", i + 1)))?;
        let stock = bb.max[2] - bb.min[2];
        let vol = volume(&solid);
        let placed = sf_kernel::place_frame(&solid, fr.o, fr.z, fr.x)?;
        let member_name = format!("{prefix} {}", i + 1);
        cut_rows.push(json!({
            "member": member_name,
            "from": m.a,
            "to": m.b,
            "centre_length": m.length,
            "length": stock,
            "start": plans[i][0].treatment.word(),
            "end": plans[i][1].treatment.word(),
            "volume": vol,
            "mass": vol * STEEL,
        }));
        pieces.push((member_name, placed));
    }

    let designation =
        sf_standards::parts::designation(id, &size).unwrap_or_else(|| format!("{id} {size}"));
    ctx.reports.push((
        head.id,
        json!({
            "profile": id,
            "size": size,
            "designation": designation,
            "area": sec.area,
            "members": cut_rows,
        }),
    ));
    for (n, shape) in pieces {
        ctx.apply(shape, Operation::NewBody, head.id, "", &n)?;
    }
    Ok(())
}

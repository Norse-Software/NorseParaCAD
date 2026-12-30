//! A cut through a sheet-metal part from a drawn outline (`sheet_cut`): every closed loop of a
//! sketch is a hole cut square to the sheet, as if in the flat blank, so it follows the bends (see
//! `sf_sheet::SheetCut`). The sketch is drawn either on a plane parallel to the base (then it is
//! read as the flat pattern, which on the plate is the plate itself) or on the face of a flange's
//! leg (then its points are carried into that flange's flat blank). `points` gives one loop in the
//! flat pattern directly.

use indexmap::IndexMap;
use serde_json::Value;
use sf_kernel::Shape;
use sf_sheet::{CUT_ARC_SEGMENTS, CutRegion, Direction, P2, Placed, SheetCut, Tree};
use sf_sketch::Sketch;

use super::Header;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int};

type P3 = [f64; 3];

fn kernel(name: &str, e: sf_kernel::KernelError) -> FeatureError {
    FeatureError(format!("{name}: {e}"))
}

fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The closed loops of a sketch, in 3D: circles and ellipses on their own, lines and arcs (and any
/// other open curve) joined end to end. Construction geometry is left out.
fn sketch_loops(sk: &Sketch) -> Result<Vec<Vec<P3>>, String> {
    let mut open: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut closed: Vec<Vec<[f64; 2]>> = Vec::new();
    for (id, e) in sk.entities.iter().filter(|(_, e)| !e.construction) {
        let segments = match e.kind.as_str() {
            "line" => 1,
            "point" => continue,
            "arc" => sk.arc_angles(*id).map_or(CUT_ARC_SEGMENTS, |(a0, a1)| {
                ((a1 - a0).abs() / std::f64::consts::TAU * CUT_ARC_SEGMENTS as f64).ceil() as usize
            }),
            "text" => {
                return Err(
                    "the sketch has text: a sheet cut is drawn with lines, arcs, circles and curves"
                        .to_owned(),
                );
            }
            _ => CUT_ARC_SEGMENTS,
        }
        .max(1);
        let pl = sk.entity_polyline(*id, segments);
        if pl.len() < 2 {
            continue;
        }
        let ends_meet =
            (pl[0][0] - pl[pl.len() - 1][0]).hypot(pl[0][1] - pl[pl.len() - 1][1]) < 1e-9;
        if ends_meet && pl.len() > 3 {
            let mut l = pl;
            l.pop();
            closed.push(l);
        } else {
            open.push(pl);
        }
    }
    // join the open pieces end to end
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
    let mut used = vec![false; open.len()];
    for start in 0..open.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut chain = open[start].clone();
        while let (Some(&first), Some(&end)) = (chain.first(), chain.last()) {
            if chain.len() > 2 && same(first, end) {
                chain.pop();
                closed.push(chain);
                break;
            }
            let next = (0..open.len()).find(|&i| {
                !used[i] && (same(open[i][0], end) || same(open[i][open[i].len() - 1], end))
            });
            let Some(i) = next else {
                return Err(
                    "the lines and arcs of the sketch do not close: every outline of a sheet cut must be closed"
                        .to_owned(),
                );
            };
            used[i] = true;
            let mut piece = open[i].clone();
            if !same(piece[0], end) {
                piece.reverse();
            }
            chain.extend(piece.into_iter().skip(1));
        }
    }
    if closed.is_empty() {
        return Err("the sketch has no closed outline to cut".to_owned());
    }
    Ok(closed
        .into_iter()
        .map(|l| l.into_iter().map(|p| sk.plane.to_3d(p[0], p[1])).collect())
        .collect())
}

/// Where the points of a sketch drawn on the face of a leg go in the flat pattern, if they all lie
/// in the plane of the top or the bottom face of the leg of `p`.
fn leg_to_flat(p: &Placed, t: f64, pts: &[P3]) -> Option<Vec<P2>> {
    let f = p.bend_end;
    let mut on_top = true;
    let mut on_bottom = true;
    let mut out = Vec::with_capacity(pts.len());
    for q in pts {
        let r = sub3(*q, f.origin);
        let z = dot3(r, f.w);
        on_top &= z.abs() < 1e-6;
        on_bottom &= (z + t).abs() < 1e-6;
        let x = dot3(r, f.u);
        let y = dot3(r, f.v);
        out.push(p.flat_point(p.sigma * x, p.allowance + y));
    }
    (on_top || on_bottom).then_some(out)
}

/// The cut a `sheet_cut` feature asks for, in the flat pattern of `tree`.
pub(crate) fn cut_of(
    f: &Fields,
    id: i64,
    name: &str,
    sketches: &IndexMap<i64, Sketch>,
    tree: &Tree,
) -> Result<SheetCut, String> {
    if let Some(list) = f
        .get("points")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        let mut pts: Vec<P2> = Vec::new();
        for v in list {
            let Some(p) = v
                .as_array()
                .filter(|a| a.len() >= 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
            else {
                return Err(format!(
                    "{name}: the points are [x, y] pairs in the flat pattern, found {v}"
                ));
            };
            pts.push(p);
        }
        return Ok(SheetCut {
            id,
            loops: vec![pts],
        });
    }
    let sketch = int(f, "sketch_id", 0);
    if sketch == 0 {
        return Err(format!(
            "{name}: give the outline as `sketch_id` (a sketch of closed outlines) or as `points`"
        ));
    }
    let Some(sk) = sketches.get(&sketch) else {
        return Err(format!(
            "{name}: feature {sketch} is not a sketch that builds"
        ));
    };
    let loops = sketch_loops(sk).map_err(|e| format!("{name}: {e}"))?;
    let all: Vec<P3> = loops.iter().flatten().copied().collect();
    // a plane parallel to the base: the flat pattern itself
    let z = all.first().map_or(0.0, |p| p[2]);
    if all.iter().all(|p| (p[2] - z).abs() < 1e-6) {
        return Ok(SheetCut {
            id,
            loops: loops
                .iter()
                .map(|l| l.iter().map(|p| [p[0], p[1]]).collect())
                .collect(),
        });
    }
    // otherwise the face of a leg
    let layout = tree.layout().map_err(|e| format!("{name}: {e}"))?;
    for p in &layout.placed {
        if leg_to_flat(p, tree.def.thickness, &all).is_some() {
            let mut out = Vec::new();
            for l in &loops {
                if let Some(flat) = leg_to_flat(p, tree.def.thickness, l) {
                    out.push(flat);
                }
            }
            return Ok(SheetCut { id, loops: out });
        }
    }
    Err(format!(
        "{name}: draw the sketch on a plane parallel to the base (it is read as the flat pattern) or on the face of a flange's leg"
    ))
}

/// The tool that cuts one piece out of the folded part.
pub(super) fn piece_tool(
    tree: &Tree,
    placed: &[Placed],
    region: CutRegion,
    polygon: &[P2],
    name: &str,
) -> Built<Shape> {
    let t = tree.def.thickness;
    // how far the tool reaches past the faces of the sheet, short of a hem lying on it
    let ext = (0.25 * t).min(0.5);
    let flange = |id: i64| {
        placed
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| FeatureError(format!("{name}: flange {id} is not in the part")))
    };
    match region {
        CutRegion::Plate => {
            let z = tree.base.z0 - ext;
            let ring: Vec<P3> = polygon.iter().map(|q| [q[0], q[1], z]).collect();
            let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
            sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0 * ext).map_err(|e| kernel(name, e))
        }
        CutRegion::Leg(id) => {
            let p = flange(id)?;
            let (axis_at, sign) = axis(p, t);
            let ring: Vec<P3> = polygon
                .iter()
                .map(|q| [p.sigma * q[0], q[1] - p.allowance, -t - ext])
                .collect();
            let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
            let prism = sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0 * ext)
                .map_err(|e| kernel(name, e))?;
            let prism = sf_kernel::rotate(&prism, axis_at, [1.0, 0.0, 0.0], sign * p.angle)
                .map_err(|e| kernel(name, e))?;
            sf_kernel::place_frame(&prism, p.start.origin, p.start.w, p.start.u)
                .map_err(|e| kernel(name, e))
        }
        CutRegion::Bend(id) => {
            let p = flange(id)?;
            bend_tool(p, t, ext, polygon, name)
        }
    }
}

/// The bend axis in a flange's start frame (along local x) and the sense of the turn.
fn axis(p: &Placed, t: f64) -> (P3, f64) {
    match p.direction {
        Direction::Up => ([0.0, 0.0, p.radius], 1.0),
        Direction::Down => ([0.0, 0.0, -t - p.radius], -1.0),
    }
}

/// The largest turn between two sections of a cut across a bend, in degrees.
pub const BEND_SECTION_STEP: f64 = 2.0;

/// A piece of a cut in a bend zone: sections square to the bend (a rectangle through the sheet
/// at the angle `angle * y / BA`, as wide as the piece is at `y`) at every corner of the piece and
/// at most [`BEND_SECTION_STEP`] degrees apart, joined by a ruled loft.
fn bend_tool(p: &Placed, t: f64, ext: f64, polygon: &[P2], name: &str) -> Built<Shape> {
    let ba = p.allowance;
    if ba <= 1e-12 || p.angle <= 0.0 {
        return fail(format!(
            "{name}: the bend of flange {} has no zone to cut",
            p.id
        ));
    }
    let (axis_at, sign) = axis(p, t);
    let (lo_y, hi_y) = polygon
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
            (a.min(q[1]), b.max(q[1]))
        });
    let mut ys: Vec<f64> = polygon.iter().map(|q| q[1]).collect();
    let steps = ((hi_y - lo_y) / ba * p.angle / BEND_SECTION_STEP)
        .ceil()
        .max(1.0) as usize;
    ys.extend((0..=steps).map(|k| lo_y + (hi_y - lo_y) * k as f64 / steps as f64));
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    // the inner and outer faces of the bend, with room to spare
    let inner = (p.radius * 0.5).min(ext);
    let (z_low, z_high) = match p.direction {
        Direction::Up => (-t - ext, inner),
        Direction::Down => (-t - inner, ext),
    };
    let mut wires: Vec<Shape> = Vec::with_capacity(ys.len());
    for &y in &ys {
        let Some([s0, s1]) = sf_sheet::span_at(polygon, y) else {
            continue;
        };
        // a section of no width (a corner of the piece) is given a hair of width for the loft
        let (s0, s1) = if s1 - s0 < 1e-3 {
            let m = (s0 + s1) / 2.0;
            (m - 5e-4, m + 5e-4)
        } else {
            (s0, s1)
        };
        let (x0, x1) = if p.sigma > 0.0 { (s0, s1) } else { (-s1, -s0) };
        let phi = (sign * p.angle * y / ba).to_radians();
        let (sn, cs) = phi.sin_cos();
        let turn = |x: f64, z: f64| -> P3 {
            // about the axis along x through (0, 0, axis z), right-handed
            let (dy, dz) = (0.0, z - axis_at[2]);
            [x, dy * cs - dz * sn, axis_at[2] + dy * sn + dz * cs]
        };
        let ring = [
            turn(x0, z_low),
            turn(x1, z_low),
            turn(x1, z_high),
            turn(x0, z_high),
        ];
        wires.push(sf_kernel::polyline_wire(&ring, true).map_err(|e| kernel(name, e))?);
    }
    if wires.len() < 2 {
        return fail(format!("{name}: the cut has no length across the bend"));
    }
    let refs: Vec<&Shape> = wires.iter().collect();
    let solid = sf_kernel::loft(&refs, true, true).map_err(|e| kernel(name, e))?;
    sf_kernel::place_frame(&solid, p.start.origin, p.start.w, p.start.u)
        .map_err(|e| kernel(name, e))
}

/// A cut through the sheet: each loop, piece by piece, is cut out of the folded part.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let Some(tree) = ctx.sheet.as_ref() else {
        return fail(format!(
            "{name}: a sheet cut needs a sheet-metal base before it (feature.add_sheet_base)"
        ));
    };
    let cut = cut_of(f, head.id, name, &ctx.sketches, tree).map_err(FeatureError)?;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(format!(
            "{name}: a sheet cut needs a sheet-metal base before it"
        ));
    };
    tree.add_sheet_cut(cut)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let tree = tree.clone();
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let loops = tree
        .sheet_cut_loops(&layout, head.id)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let mut tools: Vec<Shape> = Vec::new();
    for l in &loops {
        for piece in &l.pieces {
            tools.push(piece_tool(
                &tree,
                &layout.placed,
                piece.region,
                &piece.polygon,
                name,
            )?);
        }
    }
    let refs: Vec<&Shape> = tools.iter().collect();
    let tool = sf_kernel::fuse_all(&refs)
        .ok_or_else(|| FeatureError(format!("{name}: the cut has no size")))?;
    ctx.apply(tool, Operation::Cut, head.id, "", "")
}

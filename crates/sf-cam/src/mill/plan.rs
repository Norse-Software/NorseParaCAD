//! From operations to a program: where the tool goes for facing, pockets, contours, drilling,
//! tracing a sketch and a parallel finishing pass, in the work coordinates.
//!
//! The rules every operation keeps (see docs/CAM.md):
//! * depths come in levels of at most `stepdown`: z_k = top - min(k stepdown, depth);
//! * between passes the tool rises to the retract height (the top of the cut plus the setup's
//!   retract) and crosses there; a rapid that changes height and place goes up first, or across
//!   first when it goes down, never on a slant;
//! * the tool comes down to cut at the plunging feed: straight down, or for a pocket, a contour or
//!   a trace round a helix or along a ramp at `entry_angle` from just above the material, and at
//!   depth from one ring of a pocket to the next when the straight line between them keeps clear
//!   of the walls;
//! * a loop is travelled with the material on its right (climb milling with the spindle turning
//!   clockwise, M3); `conventional` turns every loop round.

use serde_json::{Map, Value, json};

use std::f64::consts::{PI, TAU};

use super::adaptive;
use super::geom::{self, Loop, P2, Seg};
use super::model::{Operation, Setup};
use super::program::{Block, Cycle, Motion, Move, OpProgram, P3};
use super::sim::HeightMap;
use super::tools::{Speeds, Tool};
use super::waterline::{self as wl, ClGrid};

/// The geometry of a sketch, in the work coordinates.
#[derive(Debug, Clone, Default)]
pub struct SketchGeom {
    pub name: String,
    /// Height of the sketch's plane.
    pub z: f64,
    pub loops: Vec<Loop>,
    pub open: Vec<Vec<Seg>>,
    /// Centres of circles and the sketch's points: where holes go.
    pub points: Vec<P2>,
    /// Picked faces at several heights: the geometry of each height, highest first (empty for a
    /// sketch, or faces at one height).
    pub heights: Vec<SketchGeom>,
    /// Which height of the operation's faces this is (0 for the first), so what is worked out once
    /// per operation is kept per height.
    pub group: usize,
}

/// The block of stock round the part, in the work coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stock {
    pub min: P3,
    pub max: P3,
}

/// The clearings of the adaptive operations, by operation id and height of its picked faces.
pub type AdaptiveCache =
    std::collections::HashMap<(i64, usize), std::rc::Rc<Vec<adaptive::Clearing>>>;

/// What an operation is planned against.
pub struct Context<'a> {
    pub setup: &'a Setup,
    pub stock: Option<Stock>,
    /// The highest point of the part.
    pub part_top: Option<f64>,
    pub part: Option<&'a HeightMap>,
    /// The part's height map made never to lie below its surface (waterline).
    pub part_safe: Option<&'a HeightMap>,
    /// Grids of the tip's height worked out once per operation (each is planned twice).
    pub cl_cache: std::cell::RefCell<std::collections::HashMap<i64, std::rc::Rc<ClGrid>>>,
    /// The clearing of each adaptive operation worked out once (each is planned twice).
    /// Kept per operation and height of its picked faces.
    pub adaptive_cache: std::cell::RefCell<AdaptiveCache>,
    /// Where the material starts when it is lower than the top of the stock: set while one height
    /// of picked faces is planned whose ground an earlier height of the same operation cleared.
    pub material: std::cell::Cell<Option<f64>>,
}

impl Context<'_> {
    fn clearance(&self, top: f64) -> f64 {
        self.stock.map_or(top, |s| s.max[2].max(top)) + self.setup.clearance
    }

    /// The top of the material a cut from `top` goes into: the top of the stock (or where an
    /// earlier height of the operation left it), never below the start of the cut.
    fn material_top(&self, top: f64) -> f64 {
        match self.material.get() {
            Some(m) => m.max(top),
            None => self.stock.map_or(top, |s| s.max[2].max(top)),
        }
    }
}

pub fn invalid(m: impl Into<String>) -> String {
    m.into()
}

/// The levels a cut goes down in.
pub fn levels(top: f64, depth: f64, stepdown: f64) -> Vec<f64> {
    if depth <= 0.0 {
        return vec![];
    }
    if stepdown <= 0.0 || stepdown >= depth {
        return vec![top - depth];
    }
    let n = (depth / stepdown - 1e-9).ceil() as usize;
    (1..=n)
        .map(|k| top - (k as f64 * stepdown).min(depth))
        .collect()
}

/// Writes moves, keeping where the tool is.
pub struct Emit {
    pub blocks: Vec<Block>,
    pub at: Option<P3>,
    pub rapid: f64,
}

impl Emit {
    pub fn new(at: Option<P3>, rapid: f64) -> Emit {
        Emit {
            blocks: Vec::new(),
            at,
            rapid,
        }
    }

    fn push(&mut self, motion: Motion, to: P3, arc: Option<(P2, bool)>, feed: f64) {
        if arc.is_none()
            && let Some(a) = self.at
            && (a[0] - to[0]).abs() + (a[1] - to[1]).abs() + (a[2] - to[2]).abs() < 1e-9
        {
            return;
        }
        self.blocks.push(Block::Move(Move {
            motion,
            to,
            arc,
            feed,
        }));
        self.at = Some(to);
    }

    /// A rapid move: up first, or across first when it goes down.
    pub fn rapid(&mut self, to: P3) {
        if let Some(a) = self.at {
            let across = (a[0] - to[0]).abs() + (a[1] - to[1]).abs() > 1e-9;
            let height = (a[2] - to[2]).abs() > 1e-9;
            if across && height {
                if to[2] > a[2] {
                    self.push(Motion::Rapid, [a[0], a[1], to[2]], None, self.rapid);
                } else {
                    self.push(Motion::Rapid, [to[0], to[1], a[2]], None, self.rapid);
                }
            }
        }
        self.push(Motion::Rapid, to, None, self.rapid);
    }

    pub fn feed(&mut self, to: P3, f: f64) {
        self.push(Motion::Feed, to, None, f);
    }

    /// Cut along a line or an arc at a height (arcs over half a turn in two moves).
    pub fn run(&mut self, s: &Seg, z: f64, f: f64) {
        match *s {
            Seg::Line { b, .. } => self.feed([b[0], b[1], z], f),
            Seg::Arc { c, sweep, .. } => {
                let parts = if sweep.abs() > std::f64::consts::PI + 1e-9 {
                    2
                } else {
                    1
                };
                for k in 0..parts {
                    let t = (k + 1) as f64 / parts as f64;
                    let e = s.at(t);
                    self.push(Motion::Feed, [e[0], e[1], z], Some((c, sweep > 0.0)), f);
                }
            }
        }
    }

    /// Along a piece while the height runs evenly from `z0` to `z1` (arcs in parts of at most
    /// half a turn, each its own helical move).
    pub fn slope(&mut self, s: &Seg, z0: f64, z1: f64, f: f64) {
        match *s {
            Seg::Line { b, .. } => self.feed([b[0], b[1], z1], f),
            Seg::Arc { c, sweep, .. } => {
                let parts = (sweep.abs() / PI - 1e-9).ceil().max(1.0) as usize;
                for k in 0..parts {
                    let t = (k + 1) as f64 / parts as f64;
                    let e = s.at(t);
                    self.push(
                        Motion::Feed,
                        [e[0], e[1], z0 + (z1 - z0) * t],
                        Some((c, sweep > 0.0)),
                        f,
                    );
                }
            }
        }
    }

    /// Along pieces, the height going down evenly with the length walked, from `z0` to `z1`.
    pub fn slope_run(&mut self, segs: &[Seg], z0: f64, z1: f64, f: f64) {
        let total = geom::length(segs).max(1e-12);
        let mut walked = 0.0;
        for s in segs {
            let a = z0 + (z1 - z0) * walked / total;
            walked += s.length();
            let b = z0 + (z1 - z0) * walked / total;
            self.slope(s, a, b, f);
        }
    }

    /// Up to a height where the tool is.
    pub fn up(&mut self, z: f64) {
        if let Some(a) = self.at
            && a[2] < z
        {
            self.push(Motion::Rapid, [a[0], a[1], z], None, self.rapid);
        }
    }

    /// Come to a place at the retract height and feed down to a level.
    pub fn enter(&mut self, p: P2, safe: f64, z: f64, plunge: f64) {
        self.rapid([p[0], p[1], safe]);
        self.feed([p[0], p[1], z], plunge);
    }
}

/// The quarter arcs a pass comes in and goes out on, on the side the tool already is (left of a
/// loop travelled with the region on its left; `side` -1 for one turned round). `None` when even
/// a small one would cut into a wall.
fn leads(
    lp: &Loop,
    radius: f64,
    side: f64,
    boundary: &[Loop],
    d: f64,
    bounded: bool,
) -> Option<(Seg, Seg)> {
    if radius <= 1e-9 || lp.is_empty() {
        return None;
    }
    let p = lp[0].start();
    let t = lp[0].tangent(0.0);
    let n = [-t[1] * side, t[0] * side];
    let mut l = radius;
    for _ in 0..5 {
        let c = [p[0] + n[0] * l, p[1] + n[1] * l];
        let a = (p[1] - c[1]).atan2(p[0] - c[0]);
        let q = side * std::f64::consts::FRAC_PI_2;
        let lead_in = Seg::Arc {
            c,
            r: l,
            start: a - q,
            sweep: q,
        };
        let pe = lp[lp.len() - 1].end();
        let te = lp[lp.len() - 1].tangent(1.0);
        let ne = [-te[1] * side, te[0] * side];
        let ce = [pe[0] + ne[0] * l, pe[1] + ne[1] * l];
        let ae = (pe[1] - ce[1]).atan2(pe[0] - ce[0]);
        let lead_out = Seg::Arc {
            c: ce,
            r: l,
            start: ae,
            sweep: q,
        };
        let clear = |s: &Seg| {
            s.sample(0.1).iter().all(|x| {
                geom::distance_to(boundary, *x) >= d - 1e-6
                    && geom::in_region(boundary, *x, bounded)
            })
        };
        if clear(&lead_in) && clear(&lead_out) {
            return Some((lead_in, lead_out));
        }
        l *= 0.5;
    }
    None
}

/// The tool, the speeds and the checks every operation makes first.
fn tool_of<'a>(
    op: &Operation,
    tools: &'a [Tool],
    setup: &Setup,
) -> Result<(&'a Tool, Speeds), String> {
    let t = tools.iter().find(|t| t.number == op.tool).ok_or_else(|| {
        format!(
            "there is no tool T{} in the part's tool table: add one with cam.add_tool",
            op.tool
        )
    })?;
    Ok((t, t.speeds(&setup.material, setup.max_rpm)))
}

fn top_of(op: &Operation, g: Option<&SketchGeom>, ctx: &Context) -> f64 {
    op.top
        .or(g.map(|g| g.z))
        .or(ctx.stock.map(|s| s.max[2]))
        .unwrap_or(0.0)
}

/// What to say when an operation that starts at its sketch's plane does not start at the top of
/// the part (or of the stock): the depth is measured from there, so a sketch on the base plane of a
/// tall part cuts below the part. A start height given on purpose is the person's own choice.
fn start_plane_warning(
    op: &Operation,
    has_sketch: bool,
    top: f64,
    ctx: &Context,
) -> Option<String> {
    if op.top.is_some()
        || !has_sketch
        || !matches!(
            op.kind.as_str(),
            "pocket" | "contour" | "drill" | "trace" | "adaptive"
        )
    {
        return None;
    }
    let part_top = ctx.part_top?;
    let stock_top = ctx.stock.map_or(part_top, |s| s.max[2]);
    if (top - part_top).abs() < 1e-4 || (top - stock_top).abs() < 1e-4 {
        return None;
    }
    let (noun, depth) = match op.kind.as_str() {
        "pocket" => ("pocket", op.depth),
        "adaptive" => ("adaptive clearing", op.depth),
        "contour" => ("contour", op.depth),
        "drill" => ("drilling", op.depth),
        _ => ("trace", op.depth),
    };
    let (d, side) = if top < part_top {
        (part_top - top, "below")
    } else {
        (top - part_top, "above")
    };
    let cut = depth.map_or(format!("from z={}", nice(top)), |dp| {
        format!("from z={} to z={}", nice(top), nice(top - dp))
    });
    if !op.faces.is_empty() {
        let advice = if top < part_top {
            format!(
                "To cut down to the face instead, set the start height to {} and the depth to {}.",
                nice(part_top),
                nice(part_top - top)
            )
        } else {
            "Set the start height if it should start lower.".to_owned()
        };
        return Some(format!(
            "The picked face is {} mm {side} the top of the part; the {noun} will cut {cut}. {advice}",
            nice(d)
        ));
    }
    Some(format!(
        "The sketch plane is {} mm {side} the top of the part; the {noun} will cut {cut}. \
         Sketch on the top face, or set the start height.",
        nice(d)
    ))
}

fn depth_of(op: &Operation) -> Result<f64, String> {
    let d = op.depth.unwrap_or(0.0);
    if !(d.is_finite() && d > 0.0) {
        return Err("give a depth of more than 0 mm".into());
    }
    Ok(d)
}

fn direction(lp: Loop, op: &Operation) -> Loop {
    if op.direction == "conventional" {
        geom::reverse(&lp)
    } else {
        lp
    }
}

struct Pass {
    lp: Loop,
    /// The distance from the boundary the loop keeps, and the boundary.
    d: f64,
    lead: bool,
}

/// Cut one loop at a level: down, in, round, out, up. Tabs lift the tool over bridges.
#[allow(clippy::too_many_arguments)]
fn cut_loop(
    e: &mut Emit,
    pass: &Pass,
    boundary: &[Loop],
    bounded: bool,
    op: &Operation,
    z: f64,
    safe: f64,
    sp: &Speeds,
    tabs: Option<(&[(f64, f64)], f64)>,
    descent: Option<&mut Descent>,
    warnings: &mut Vec<String>,
    facts: &mut Facts,
) {
    let side = if op.direction == "conventional" {
        -1.0
    } else {
        1.0
    };
    // A helix is tangent to the path at its start. Where it does not fit beside the wall there
    // (the corner of an inside contour), the pass starts further round, at the first place it
    // does; with tabs the start stays, because the tabs are placed from it.
    let tabbed = tabs.is_some_and(|(_, top)| z < top - 1e-9);
    let rotated = descent
        .as_ref()
        .filter(|d| d.ent.helix && !tabbed && !d.trace)
        .and_then(|d| {
            let ent = Entry {
                first: pass.d,
                ..d.ent
            };
            let fits = |lp: &Loop| {
                let lead = if pass.lead {
                    leads(lp, op.lead_in, side, boundary, pass.d, bounded)
                } else {
                    None
                };
                let start = lead.map_or(lp[0].start(), |(i, _)| i.start());
                let t = lead.map_or(lp[0].tangent(0.0), |(i, _)| i.tangent(0.0));
                helix_centre(&ent, pass.d, start, t, boundary, bounded, false).is_some()
            };
            if fits(&pass.lp) {
                return None;
            }
            (1..48)
                .map(|k| geom::start_at(&pass.lp, f64::from(k) / 48.0))
                .find(|lp| fits(lp))
                .map(|lp| Pass {
                    lp,
                    d: pass.d,
                    lead: pass.lead,
                })
        });
    let pass = rotated.as_ref().unwrap_or(pass);
    let lead = if pass.lead {
        let l = leads(&pass.lp, op.lead_in, side, boundary, pass.d, bounded);
        if l.is_none() && op.lead_in > 0.0 {
            let w = "a lead-in does not fit beside the wall here, so the tool comes straight down on the path".to_owned();
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        l
    } else {
        None
    };
    let first = lead.map_or(pass.lp[0].start(), |(i, _)| i.start());
    let way = match descent {
        Some(d) => {
            // free path beside the start, where tabs would not be in the way of a ramp
            let gap = tabs.filter(|(_, top)| z < top - 1e-9).map(|(ranges, _)| {
                let len = geom::length(&pass.lp);
                let before = ranges.first().map_or(len, |r| r.0);
                let after = ranges.last().map_or(len, |r| len - r.1);
                before.min(after)
            });
            descend_path(
                e,
                d,
                &pass.lp,
                pass.d,
                lead.as_ref(),
                boundary,
                bounded,
                z,
                safe,
                sp,
                gap,
                warnings,
            )
        }
        None => {
            e.enter(first, safe, z, sp.plunge);
            Way::Plunge
        }
    };
    if way != Way::Ramp
        && let Some((i, _)) = &lead
    {
        e.run(i, z, sp.feed);
    }
    match tabs {
        Some((ranges, tab_top)) if z < tab_top - 1e-9 => {
            let cuts: Vec<f64> = ranges.iter().flat_map(|(a, b)| [*a, *b]).collect();
            let runs = geom::split_at_lengths(&pass.lp, &cuts);
            for (k, run) in runs.iter().enumerate() {
                let lifted = k % 2 == 1;
                let h = if lifted { tab_top } else { z };
                if let Some(s) = run.first() {
                    let p = s.start();
                    e.feed([p[0], p[1], h], sp.plunge);
                }
                for s in run {
                    e.run(s, h, sp.feed);
                    if lifted {
                        facts.tab_length += s.length();
                    }
                }
                if lifted && let Some(s) = run.last() {
                    let p = s.end();
                    e.feed([p[0], p[1], z], sp.plunge);
                }
            }
        }
        _ => {
            for s in &pass.lp {
                e.run(s, z, sp.feed);
            }
        }
    }
    facts.loop_length += geom::length(&pass.lp);
    if let Some((_, o)) = &lead {
        e.run(o, z, sp.feed);
    }
    e.up(safe);
}

/// How far above the material a helix or a ramp starts (mm).
pub const ENTRY_CLEAR: f64 = 0.5;

/// How a pocket's tool gets down to a level when it does not plunge.
#[derive(Clone, Copy)]
struct Entry {
    helix: bool,
    /// The slope going down: height lost per length along.
    tan: f64,
    /// The radius of the circle the centre follows on a helix.
    rh: f64,
    /// The tool's radius and the distance the rough passes keep from the walls.
    r: f64,
    first: f64,
    /// Counter-clockwise (climb milling with the material outside the circle).
    ccw: bool,
}

impl Entry {
    fn new(op: &Operation, tool: &Tool, first: f64) -> Result<Entry, String> {
        if !super::model::ENTRIES.contains(&op.entry.as_str()) {
            return Err(format!(
                "`{}` is not a way in: use plunge, helix or ramp",
                op.entry
            ));
        }
        let a = op.entry_angle;
        if !(a.is_finite() && a > 0.0 && a <= 45.0) {
            return Err(format!(
                "an entry angle of {} degrees cannot be used: give more than 0 and at most 45",
                nice(a)
            ));
        }
        let hd = if op.helix_diameter > 0.0 {
            op.helix_diameter
        } else {
            0.5 * tool.diameter
        };
        if hd > tool.diameter + 1e-9 {
            return Err(format!(
                "a helix of {} mm is wider than the {} mm tool and would leave a core standing in its middle: use at most {} mm",
                nice(hd),
                nice(tool.diameter),
                nice(tool.diameter)
            ));
        }
        Ok(Entry {
            helix: op.entry == "helix",
            tan: a.to_radians().tan(),
            rh: 0.5 * hd,
            r: tool.radius(),
            first,
            ccw: op.direction != "conventional",
        })
    }
}

/// One level of one region of a pocket, cut with a helix or a ramp into the material and links at
/// depth between rings.
struct Level<'a, 'b> {
    e: &'a mut Emit,
    ent: &'a Entry,
    region: &'a [Loop],
    op: &'a Operation,
    z: f64,
    /// The top of the material where the tool comes down at this level.
    material: f64,
    safe: f64,
    sp: &'a Speeds,
    warnings: &'b mut Vec<String>,
    facts: &'b mut Facts,
    entries: &'b mut Vec<Value>,
}

impl Level<'_, '_> {
    fn warn(&mut self, w: String) {
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    /// How near the walls a move between rings may come: as near as the rough passes (or the
    /// finishing ring, which goes nearer).
    fn keep(&self, p: &Pass) -> f64 {
        p.d.min(self.ent.first)
    }

    fn side(&self) -> f64 {
        if self.ent.ccw { 1.0 } else { -1.0 }
    }

    fn leads_of(&mut self, ring: &Loop, p: &Pass) -> Option<(Seg, Seg)> {
        if !p.lead {
            return None;
        }
        let l = leads(ring, self.op.lead_in, self.side(), self.region, p.d, true);
        if l.is_none() && self.op.lead_in > 0.0 {
            self.warn("a lead-in does not fit beside the wall here, so the tool comes straight onto the path".to_owned());
        }
        l
    }

    /// Round a ring at the level from where the tool is on its start (or its lead-in's start).
    fn ring(&mut self, ring: &Loop, lead: Option<(Seg, Seg)>, lead_in: bool) {
        let (z, f) = (self.z, self.sp.feed);
        if lead_in && let Some((i, _)) = &lead {
            self.e.run(i, z, f);
        }
        for s in ring {
            self.e.run(s, z, f);
        }
        self.facts.loop_length += geom::length(ring);
        if let Some((_, o)) = &lead {
            self.e.run(o, z, f);
        }
    }

    fn cut(&mut self, passes: &[Pass]) {
        let mut down = false;
        for p in passes {
            let mut ring = p.lp.clone();
            if down && let Some(a) = self.e.at {
                ring = geom::start_at(&ring, geom::nearest_fraction(&ring, [a[0], a[1]]));
            }
            let lead = self.leads_of(&ring, p);
            let start = lead.map_or(ring[0].start(), |(i, _)| i.start());
            let linked = down
                && self.e.at.is_some_and(|a| {
                    geom::line_clear(self.region, [a[0], a[1]], start, self.keep(p), true)
                });
            if linked {
                self.e.feed([start[0], start[1], self.z], self.sp.feed);
                self.ring(&ring, lead, true);
            } else {
                if down {
                    self.e.up(self.safe);
                }
                self.descend(&ring, p);
            }
            down = true;
        }
        self.e.up(self.safe);
    }

    /// Come down to the level for a ring: round a helix where one fits, else along the ring, else
    /// (a ring too short to ramp along) straight down; then cut the ring.
    fn descend(&mut self, ring: &Loop, p: &Pass) {
        let h0 = self.material + ENTRY_CLEAR;
        let over = self.safe.max(h0);
        let (z, ent) = (self.z, self.ent);
        if ent.helix {
            let need = ent.first + ent.rh + 1e-6;
            // on the ring itself where it is far enough from the walls (the shortest way on),
            // else on the loop that is just far enough
            let mut centres: Vec<P2> = (0..48)
                .map(|k| {
                    let (i, t) = geom::point_along(ring, k as f64 / 48.0);
                    ring[i].at(t)
                })
                .filter(|c| {
                    geom::distance_to(self.region, *c) >= need
                        && geom::in_region(self.region, *c, true)
                })
                .collect();
            for l in geom::offset(self.region, need, true) {
                for k in 0..48 {
                    let (i, t) = geom::point_along(&l, k as f64 / 48.0);
                    centres.push(l[i].at(t));
                }
            }
            let ring_d = |c: &P2| geom::distance_to(std::slice::from_ref(ring), *c);
            centres.sort_by(|a, b| {
                ring_d(a)
                    .partial_cmp(&ring_d(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for c in centres {
                let rr = geom::start_at(ring, geom::nearest_fraction(ring, c));
                let lead = self.leads_of(&rr, p);
                let target = lead.map_or(rr[0].start(), |(i, _)| i.start());
                let to = geom::sub(target, c);
                let end = if to[0].hypot(to[1]) < 1e-9 {
                    0.0
                } else {
                    to[1].atan2(to[0])
                };
                let q = [c[0] + ent.rh * end.cos(), c[1] + ent.rh * end.sin()];
                if geom::dist(q, target) > 1e-9
                    && !geom::line_clear(self.region, q, target, self.keep(p), true)
                {
                    continue;
                }
                let sign = if ent.ccw { 1.0 } else { -1.0 };
                let sweep = (h0 - z) / ent.tan / ent.rh;
                let start = end - sign * sweep;
                let s0 = [c[0] + ent.rh * start.cos(), c[1] + ent.rh * start.sin()];
                self.e.rapid([s0[0], s0[1], over]);
                self.e.feed([s0[0], s0[1], h0], self.sp.plunge);
                let down = Seg::Arc {
                    c,
                    r: ent.rh,
                    start,
                    sweep: sign * sweep,
                };
                self.e.slope(&down, h0, z, self.sp.plunge);
                // once more round at the level, so the floor under the helix is flat
                let round = Seg::Arc {
                    c,
                    r: ent.rh,
                    start: end,
                    sweep: sign * TAU,
                };
                self.e.slope(&round, z, z, self.sp.feed);
                self.e.feed([target[0], target[1], z], self.sp.feed);
                self.ring(&rr, lead, true);
                self.entries
                    .push(json!({"kind": "helix", "level": z, "from": h0,
                    "centre": c, "radius": ent.rh, "turns": sweep / TAU,
                    "length": down.length()}));
                return;
            }
            self.warn(format!(
                "a helix of {} mm does not fit in the pocket here (its centre must keep {} mm from the walls), so the tool ramps down along the first pass instead",
                nice(2.0 * ent.rh),
                nice(ent.first + ent.rh)
            ));
        }
        let len = geom::length(ring);
        if len >= 2.0 * ent.r - 1e-9 {
            let l = (h0 - z) / ent.tan;
            let path = geom::walk(ring, l);
            let s0 = ring[0].start();
            self.e.rapid([s0[0], s0[1], over]);
            self.e.feed([s0[0], s0[1], h0], self.sp.plunge);
            self.e.slope_run(&path, h0, z, self.sp.plunge);
            let rr = geom::start_at(ring, (l / len).fract());
            let lead = self.leads_of(&rr, p);
            self.ring(&rr, lead, false);
            self.entries
                .push(json!({"kind": "ramp", "level": z, "from": h0,
                "length": l, "rounds": l / len}));
            return;
        }
        self.warn(format!(
            "the pocket is too small to ramp into here (the first pass is only {} mm round, less than the tool's diameter), so the tool plunges straight down: it must be able to cut at its centre",
            nice(len)
        ));
        let lead = self.leads_of(ring, p);
        let start = lead.map_or(ring[0].start(), |(i, _)| i.start());
        self.e.enter(start, self.safe, z, self.sp.plunge);
        self.ring(ring, lead, true);
        self.entries
            .push(json!({"kind": "plunge", "level": z, "from": self.safe}));
    }
}

/// Where the centre of a helix goes so that it is tangent to the path at `start` (travelled along
/// `t`) on the side the waste is, and the whole circle keeps `wall + radius` from the wall. `None`
/// when it does not fit there.
fn helix_centre(
    ent: &Entry,
    wall: f64,
    start: P2,
    t: P2,
    boundary: &[Loop],
    bounded: bool,
    trace: bool,
) -> Option<P2> {
    let n = if ent.ccw {
        [-t[1], t[0]]
    } else {
        [t[1], -t[0]]
    };
    let c = [start[0] + ent.rh * n[0], start[1] + ent.rh * n[1]];
    (trace
        || (geom::distance_to(boundary, c) >= wall + ent.rh - 1e-6
            && geom::in_region(boundary, c, bounded)))
    .then_some(c)
}

/// How a contour or trace pass came down to its level.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// Round a helix that ends on the path's start (or its lead-in's start).
    Helix,
    /// Along the end of the path, arriving on its start at depth.
    Ramp,
    /// Straight down.
    Plunge,
}

/// What a contour or trace pass needs to come down by a helix or a ramp.
struct Descent<'a> {
    ent: Entry,
    /// The top of the material where the tool comes down at this level.
    material: f64,
    /// An open run (a trace): the ramp goes there and back along its start.
    open: bool,
    /// A trace: the tool's centre is on the line, so there is no wall to keep from.
    trace: bool,
    entries: &'a mut Vec<Value>,
}

fn warn_once(warnings: &mut Vec<String>, w: String) {
    if !warnings.contains(&w) {
        warnings.push(w);
    }
}

/// Come down to the level for a contour or trace pass, and stop where the pass begins (on its
/// lead-in's start, or its own; a ramp stops on the start of the path itself, having run along its
/// last stretch, so there is no lead-in after it).
///
/// * Helix: a circle of the helix radius, tangent to the path at its start on the side the waste
///   is (to the left of the way the tool travels when it climbs, to the right when it does not), so
///   the tool runs on into the path without a turn. Its centre keeps `wall + radius` from the
///   wall, so even the outer edge of the tool never comes nearer than the path does. Down at
///   `entry_angle` from `ENTRY_CLEAR` above the material, then once round at the level.
/// * Ramp: along the path at `entry_angle`, ending on its start at the level: for a loop its last
///   stretch (round and round when the loop is short), for an open run back and forth along its
///   start with an even number of legs.
///
/// `gap` is how far the path runs free of tabs on either side of its start (none: no tabs at this
/// level): a ramp longer than that would cut into a tab, so the tool plunges and says so.
#[allow(clippy::too_many_arguments)]
fn descend_path(
    e: &mut Emit,
    d: &mut Descent,
    lp: &[Seg],
    wall: f64,
    lead: Option<&(Seg, Seg)>,
    boundary: &[Loop],
    bounded: bool,
    z: f64,
    safe: f64,
    sp: &Speeds,
    gap: Option<f64>,
    warnings: &mut Vec<String>,
) -> Way {
    let ent = Entry {
        first: wall,
        ..d.ent
    };
    let h0 = d.material + ENTRY_CLEAR;
    let over = safe.max(h0);
    let start = lead.map_or(lp[0].start(), |(i, _)| i.start());
    if ent.helix {
        let t = lead.map_or(lp[0].tangent(0.0), |(i, _)| i.tangent(0.0));
        let at = helix_centre(&ent, wall, start, t, boundary, bounded, d.trace);
        let fits = at.is_some();
        let c = at.unwrap_or(start);
        if fits {
            let sign = if ent.ccw { 1.0 } else { -1.0 };
            let end = (start[1] - c[1]).atan2(start[0] - c[0]);
            let sweep = (h0 - z) / ent.tan / ent.rh;
            let begin = end - sign * sweep;
            let s0 = [c[0] + ent.rh * begin.cos(), c[1] + ent.rh * begin.sin()];
            e.rapid([s0[0], s0[1], over]);
            e.feed([s0[0], s0[1], h0], sp.plunge);
            let down = Seg::Arc {
                c,
                r: ent.rh,
                start: begin,
                sweep: sign * sweep,
            };
            e.slope(&down, h0, z, sp.plunge);
            let round = Seg::Arc {
                c,
                r: ent.rh,
                start: end,
                sweep: sign * TAU,
            };
            e.slope(&round, z, z, sp.feed);
            d.entries
                .push(json!({"kind": "helix", "level": z, "from": h0,
                "centre": c, "radius": ent.rh, "turns": sweep / TAU,
                "length": down.length()}));
            return Way::Helix;
        }
        warn_once(
            warnings,
            format!(
                "a helix of {} mm does not fit beside the wall here (its centre must keep {} mm from it), so the tool ramps down along the path instead",
                nice(2.0 * ent.rh),
                nice(wall + ent.rh)
            ),
        );
    }
    let len = geom::length(lp);
    let l = (h0 - z) / ent.tan;
    if let Some(g) = gap
        && l > g - 1e-9
    {
        warn_once(
            warnings,
            format!(
                "a ramp at this angle needs {} mm of path but only {} mm run free of tabs beside the start, so the tool plunges straight down: use a steeper angle, fewer or narrower tabs, or a helix",
                nice(l),
                nice(g.max(0.0))
            ),
        );
    } else if len >= 2.0 * ent.r - 1e-9 && len > 1e-6 {
        let path: Vec<Seg> = if d.open {
            // forth and back along the start: an even number of legs of the same length, none longer than
            // the run
            let k = 2 * ((l / (2.0 * len) - 1e-9).ceil().max(1.0) as usize);
            let leg = l / k as f64;
            let fwd = geom::walk(lp, leg);
            let back = geom::reverse(&fwd);
            (0..k)
                .flat_map(|i| {
                    if i % 2 == 0 {
                        fwd.clone()
                    } else {
                        back.clone()
                    }
                })
                .collect()
        } else {
            // so that after l it is on the start again
            let turned = geom::start_at(lp, (1.0 - (l / len).fract()).rem_euclid(1.0));
            geom::walk(&turned, l)
        };
        let s0 = path[0].start();
        e.rapid([s0[0], s0[1], over]);
        e.feed([s0[0], s0[1], h0], sp.plunge);
        e.slope_run(&path, h0, z, sp.plunge);
        d.entries
            .push(json!({"kind": "ramp", "level": z, "from": h0,
            "length": l, "rounds": l / len}));
        return Way::Ramp;
    } else {
        warn_once(
            warnings,
            format!(
                "the path is too short to ramp along (only {} mm, less than the tool's diameter), so the tool plunges straight down",
                nice(len)
            ),
        );
    }
    e.enter(start, safe, z, sp.plunge);
    d.entries
        .push(json!({"kind": "plunge", "level": z, "from": safe}));
    Way::Plunge
}

#[derive(Default)]
struct Facts {
    loop_length: f64,
    tab_length: f64,
}

/// Plan one operation; the moves start from `at` (where the tool is).
pub fn plan(
    op: &Operation,
    tools: &[Tool],
    geometry: Option<&SketchGeom>,
    ctx: &Context,
    at: Option<P3>,
) -> Result<OpProgram, String> {
    let (tool, sp) = tool_of(op, tools, ctx.setup)?;
    let mut out = OpProgram {
        id: op.id,
        name: op.name.clone(),
        kind: op.kind.clone(),
        tool: op.tool,
        blocks: Vec::new(),
        facts: Map::new(),
        warnings: Vec::new(),
    };
    let mut e = Emit::new(at, ctx.setup.rapid_rate);
    let needs_sketch = |g: Option<&SketchGeom>| {
        g.ok_or_else(|| {
            format!(
                "a {} needs a sketch or picked faces: give `sketch` or `faces`",
                op.kind
            )
        })
        .cloned()
    };
    let top = top_of(op, geometry, ctx);
    if let Some(w) = start_plane_warning(op, geometry.is_some(), top, ctx) {
        out.warnings.push(w);
    }
    let safe = top + ctx.setup.retract;
    let clearance = ctx.clearance(top);
    let r = tool.radius();
    let mut facts = Facts::default();
    match op.kind.as_str() {
        "pocket" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            let regions = geom::regions(&g.loops);
            if regions.is_empty() {
                return Err(format!(
                    "the sketch `{}` has no closed loop to pocket: draw an outline that closes",
                    g.name
                ));
            }
            let s = if op.stepover > 0.0 {
                op.stepover
            } else {
                0.4 * tool.diameter
            };
            if s > tool.diameter + 1e-9 {
                return Err(format!(
                    "a stepover of {} mm is wider than the {} mm tool: it would leave ridges standing",
                    nice(s),
                    nice(tool.diameter)
                ));
            }
            if s > 0.7 * tool.diameter + 1e-9 {
                out.warnings.push(
                    "a stepover over 70 % of the tool may leave material in sharp corners".into(),
                );
            }
            let first = r + op.leave.max(0.0);
            // every region's passes, innermost first, at their distances from the walls
            let mut plans: Vec<(Vec<Loop>, Vec<Pass>)> = Vec::new();
            let mut pass_counts = Vec::new();
            for region in &regions {
                let mut ds = Vec::new();
                let mut d = first;
                let mut last = None;
                for _ in 0..20000 {
                    let o = geom::offset(region, d, true);
                    if o.is_empty() {
                        break;
                    }
                    ds.push((d, o));
                    last = Some(d);
                    d += s;
                }
                let Some(last) = last else {
                    return Err(format!(
                        "the {} mm tool does not fit in the pocket: nothing is left once its radius is taken off the walls",
                        nice(tool.diameter)
                    ));
                };
                // what the last pass cannot reach, in the middle of a wide stepover
                if s > r + 1e-9 {
                    let o = geom::offset(region, last + r, true);
                    if !o.is_empty() {
                        ds.push((last + r, o));
                    }
                }
                let finishing = op.finish && op.leave > 1e-9;
                if finishing {
                    ds.insert(0, (r, geom::offset(region, r, true)));
                }
                pass_counts.push(ds.len());
                ds.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let n = ds.len();
                let passes = ds
                    .into_iter()
                    .enumerate()
                    .flat_map(|(k, (d, loops))| {
                        loops.into_iter().map(move |lp| Pass {
                            lp,
                            d,
                            lead: k == n - 1,
                        })
                    })
                    .map(|p| Pass {
                        lp: direction(p.lp, op),
                        ..p
                    })
                    .collect();
                plans.push((region.clone(), passes));
            }
            let zs = levels(top, depth, op.stepdown);
            if op.entry == "plunge" {
                for z in &zs {
                    for (region, passes) in &plans {
                        for p in passes {
                            cut_loop(
                                &mut e,
                                p,
                                region,
                                true,
                                op,
                                *z,
                                safe,
                                &sp,
                                None,
                                None,
                                &mut out.warnings,
                                &mut facts,
                            );
                        }
                    }
                }
            } else {
                let ent = Entry::new(op, tool, first)?;
                // the material starts at the top of the stock (when it is above the cut), then at
                // each level the one before cleared
                let mut material = ctx.material_top(top);
                let mut entries = Vec::new();
                for z in &zs {
                    for (region, passes) in &plans {
                        let mut level = Level {
                            e: &mut e,
                            ent: &ent,
                            region,
                            op,
                            z: *z,
                            material,
                            safe,
                            sp: &sp,
                            warnings: &mut out.warnings,
                            facts: &mut facts,
                            entries: &mut entries,
                        };
                        level.cut(passes);
                    }
                    material = *z;
                }
                out.facts.insert("entries".into(), Value::Array(entries));
            }
            out.facts.insert("entry".into(), json!(op.entry));
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("passes".into(), json!(pass_counts));
            out.facts.insert("first_offset".into(), json!(first));
            out.facts.insert("stepover".into(), json!(s));
            out.facts.insert(
                "islands".into(),
                json!(regions.iter().map(|r| r.len() - 1).sum::<usize>()),
            );
        }
        "contour" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            if g.loops.is_empty() {
                return Err(format!(
                    "the sketch `{}` has no closed loop to cut round: draw an outline that closes",
                    g.name
                ));
            }
            let outside = op.side != "inside";
            let bottom = top - depth;
            let tab_top = bottom + op.tab_height;
            let mut rough_d = vec![r + op.leave.max(0.0)];
            if op.finish && op.leave > 1e-9 {
                rough_d.push(r);
            }
            let zs = levels(top, depth, op.stepdown);
            let mut cuts: Vec<(Vec<Loop>, Pass)> = Vec::new();
            for d in &rough_d {
                for l in &g.loops {
                    let boundary = vec![geom::oriented(l, !outside)];
                    let o = geom::offset(&boundary, *d, !outside);
                    if o.is_empty() {
                        return Err(format!(
                            "the {} mm tool does not fit inside this loop of `{}`",
                            nice(tool.diameter),
                            g.name
                        ));
                    }
                    for lp in o {
                        cuts.push((
                            boundary.clone(),
                            Pass {
                                lp: direction(lp, op),
                                d: *d,
                                lead: true,
                            },
                        ));
                    }
                }
            }
            // the bridges: evenly round each loop, as wide as asked plus the tool
            let mut tab_ranges: Vec<Vec<(f64, f64)>> = Vec::new();
            for (_, p) in &cuts {
                let len = geom::length(&p.lp);
                let mut ranges = Vec::new();
                if op.tabs > 0 && op.tab_height > 0.0 {
                    let w = op.tab_width.max(0.0) + tool.diameter;
                    let n = f64::from(op.tabs);
                    if w * n >= len - 1e-9 {
                        return Err(format!(
                            "{} tabs of {} mm do not fit round a loop {} mm long once the tool is added",
                            op.tabs,
                            nice(op.tab_width),
                            nice(len)
                        ));
                    }
                    for k in 0..op.tabs {
                        let c = (f64::from(k) + 0.5) * len / n;
                        ranges.push((c - w / 2.0, c + w / 2.0));
                    }
                }
                tab_ranges.push(ranges);
            }
            let ent = (op.entry != "plunge")
                .then(|| Entry::new(op, tool, r))
                .transpose()?;
            let mut material = ctx.material_top(top);
            let mut entries = Vec::new();
            for z in &zs {
                for ((boundary, p), ranges) in cuts.iter().zip(&tab_ranges) {
                    let mut descent = ent.map(|ent| Descent {
                        ent,
                        material,
                        open: false,
                        trace: false,
                        entries: &mut entries,
                    });
                    cut_loop(
                        &mut e,
                        p,
                        boundary,
                        !outside,
                        op,
                        *z,
                        safe,
                        &sp,
                        (!ranges.is_empty()).then_some((ranges.as_slice(), tab_top)),
                        descent.as_mut(),
                        &mut out.warnings,
                        &mut facts,
                    );
                }
                material = *z;
            }
            out.facts.insert("entry".into(), json!(op.entry));
            if ent.is_some() {
                out.facts.insert("entries".into(), Value::Array(entries));
            }
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("offsets".into(), json!(rough_d));
            out.facts.insert("loops".into(), json!(cuts.len()));
            out.facts
                .insert("tab_length".into(), json!(facts.tab_length));
            out.facts.insert("tab_top".into(), json!(tab_top));
        }
        "drill" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            if g.points.is_empty() {
                return Err(format!(
                    "the sketch `{}` has no circles or points to drill: a hole goes at the centre of each circle",
                    g.name
                ));
            }
            if tool.kind != "drill" {
                out.warnings.push(format!(
                    "T{} is a {}, not a drill: it plunges straight down like one",
                    tool.number,
                    tool.label()
                ));
            }
            let peck = if op.cycle == "peck" {
                if op.peck > 0.0 {
                    op.peck
                } else {
                    tool.diameter
                }
            } else {
                0.0
            };
            let rp = top + ctx.setup.retract;
            let bottom = top - depth;
            // nearest first, from the work zero
            let mut left = g.points.clone();
            let mut order = Vec::new();
            let mut here = [0.0, 0.0];
            while !left.is_empty() {
                let k = (0..left.len())
                    .min_by(|a, b| {
                        geom::dist(left[*a], here)
                            .partial_cmp(&geom::dist(left[*b], here))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap_or(0);
                here = left.swap_remove(k);
                order.push(here);
            }
            e.rapid([order[0][0], order[0][1], clearance.max(rp)]);
            // (the cycle itself crosses to each hole at the height the tool is at, then to R)
            for p in &order {
                e.blocks.push(Block::Cycle(Cycle {
                    at: *p,
                    r: rp,
                    bottom,
                    peck,
                    feed: sp.plunge.max(1e-6),
                    back: rp,
                }));
                e.at = Some([p[0], p[1], rp]);
            }
            let pecks = if peck > 0.0 {
                ((rp - bottom) / peck - 1e-9).ceil() as usize
            } else {
                1
            };
            out.facts.insert("holes".into(), json!(order.len()));
            out.facts.insert("order".into(), json!(order));
            out.facts.insert("pecks".into(), json!(pecks));
            out.facts.insert("r_plane".into(), json!(rp));
            out.facts.insert("bottom".into(), json!(bottom));
        }
        "face" => {
            let st = ctx.stock.ok_or_else(|| {
                "facing needs the stock, and the part has no solid to work it out from".to_owned()
            })?;
            let top = op.top.unwrap_or(st.max[2]);
            let bottom = match op.depth {
                Some(d) if d > 0.0 => top - d,
                Some(_) => return Err("give a depth of more than 0 mm".into()),
                None => ctx.part_top.unwrap_or(top),
            };
            if bottom >= top - 1e-9 {
                return Err(
                    "there is nothing to face: the top of the part is at the top of the stock; give a depth"
                        .into(),
                );
            }
            let safe = top + ctx.setup.retract;
            let s = if op.stepover > 0.0 {
                op.stepover
            } else {
                0.7 * tool.diameter
            };
            if s > tool.diameter + 1e-9 {
                return Err(format!(
                    "a stepover of {} mm is wider than the {} mm tool",
                    nice(s),
                    nice(tool.diameter)
                ));
            }
            let (y0, y1) = (st.min[1], st.max[1]);
            let n = ((y1 - y0) / s - 1e-9).ceil().max(0.0) as usize;
            let rows: Vec<f64> = (0..=n).map(|k| (y0 + k as f64 * s).min(y1)).collect();
            let (xa, xb) = (st.min[0] - r - 1.0, st.max[0] + r + 1.0);
            let zs = levels(top, top - bottom, op.stepdown);
            for z in &zs {
                for (k, y) in rows.iter().enumerate() {
                    let (from, to) = if k % 2 == 0 { (xa, xb) } else { (xb, xa) };
                    if k == 0 {
                        e.enter([from, *y], safe, *z, sp.plunge);
                    } else {
                        e.feed([from, *y, *z], sp.feed);
                    }
                    e.feed([to, *y, *z], sp.feed);
                }
                e.up(safe);
            }
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("rows".into(), json!(rows.len()));
            out.facts.insert("stepover".into(), json!(s));
        }
        "trace" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            let mut paths: Vec<Vec<Seg>> = g.open.clone();
            paths.extend(g.loops.iter().cloned());
            if paths.is_empty() {
                return Err(format!(
                    "the sketch `{}` has nothing drawn to follow",
                    g.name
                ));
            }
            let zs = levels(top, depth, op.stepdown);
            let ent = (op.entry != "plunge")
                .then(|| Entry::new(op, tool, r))
                .transpose()?;
            if ent.is_some_and(|x| x.helix) {
                out.warnings.push(
                    "a helix on a trace cuts a circle wider than the line where it comes down: it widens the groove at its start by the helix radius. A ramp keeps the groove as wide as the tool".into(),
                );
            }
            let mut material = ctx.material_top(top);
            let mut entries = Vec::new();
            for z in &zs {
                for (k, p) in paths.iter().enumerate() {
                    match ent {
                        Some(ent) => {
                            let mut d = Descent {
                                ent,
                                material,
                                open: k < g.open.len(),
                                trace: true,
                                entries: &mut entries,
                            };
                            descend_path(
                                &mut e,
                                &mut d,
                                p,
                                0.0,
                                None,
                                &[],
                                true,
                                *z,
                                safe,
                                &sp,
                                None,
                                &mut out.warnings,
                            );
                        }
                        None => e.enter(p[0].start(), safe, *z, sp.plunge),
                    }
                    for s in p {
                        e.run(s, *z, sp.feed);
                    }
                    facts.loop_length += geom::length(p);
                    e.up(safe);
                }
                material = *z;
            }
            out.facts.insert("entry".into(), json!(op.entry));
            if ent.is_some() {
                out.facts.insert("entries".into(), Value::Array(entries));
            }
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("paths".into(), json!(paths.len()));
        }
        "parallel" => {
            let hm = ctx.part.ok_or_else(|| {
                "a parallel finishing pass needs the part's shape, and the part has no solid"
                    .to_owned()
            })?;
            if !matches!(tool.kind.as_str(), "ball" | "flat") {
                return Err(format!(
                    "a parallel pass is made with a ball or flat end mill, not a {}",
                    tool.label()
                ));
            }
            let st = ctx
                .stock
                .ok_or_else(|| "a parallel pass needs the stock".to_owned())?;
            let (x0, y0, x1, y1) = match geometry.and_then(|g| g.loops.first()) {
                Some(l) => {
                    let b = geom::bbox(l);
                    (b[0], b[1], b[2], b[3])
                }
                None => (st.min[0], st.min[1], st.max[0], st.max[1]),
            };
            let s = if op.stepover > 0.0 {
                op.stepover
            } else {
                0.1 * tool.diameter
            };
            let step = op.resolution.max(0.02);
            let floor = op.depth.map_or(f64::MIN, |d| top_of(op, None, ctx) - d);
            let safe = st.max[2] + ctx.setup.retract;
            let n = ((y1 - y0) / s - 1e-9).ceil().max(0.0) as usize;
            let nx = ((x1 - x0) / step).ceil().max(1.0) as usize;
            let drop = |x: f64, y: f64| -> f64 { hm.drop_cutter(tool, x, y).max(floor) };
            let mut lowest = f64::MAX;
            for k in 0..=n {
                let y = (y0 + k as f64 * s).min(y1);
                let xs: Vec<f64> = (0..=nx)
                    .map(|i| x0 + (x1 - x0) * i as f64 / nx as f64)
                    .collect();
                let xs: Vec<f64> = if k % 2 == 0 {
                    xs
                } else {
                    xs.into_iter().rev().collect()
                };
                let mut row: Vec<P3> = xs.iter().map(|x| [*x, y, drop(*x, y)]).collect();
                row = simplify(&row);
                for p in &row {
                    lowest = lowest.min(p[2]);
                }
                if k == 0 {
                    e.enter([row[0][0], row[0][1]], safe, row[0][2], sp.plunge);
                } else if let Some(a) = e.at {
                    // to the next row along the edge, following the surface
                    let m = ((y - a[1]).abs() / step).ceil().max(1.0) as usize;
                    for j in 1..=m {
                        let yy = a[1] + (y - a[1]) * j as f64 / m as f64;
                        e.feed([a[0], yy, drop(a[0], yy)], sp.feed);
                    }
                }
                for p in &row {
                    e.feed(*p, sp.feed);
                }
            }
            e.up(safe);
            out.facts.insert("rows".into(), json!(n + 1));
            out.facts.insert("lowest".into(), json!(lowest));
            out.facts.insert("stepover".into(), json!(s));
        }
        "trochoidal" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            let d = tool.diameter;
            let w = op.slot_width;
            if !(w >= 1.05 * d - 1e-9 && w <= 2.0 * d + 1e-9) {
                return Err(format!(
                    "a trochoidal slot must be at least 5 % wider than the {} mm tool and at most twice as wide: give a slot width from {} to {} mm",
                    nice(d),
                    nice(1.05 * d),
                    nice(2.0 * d)
                ));
            }
            let phi = op.engagement;
            if !(phi > 0.0 && phi < 180.0) {
                return Err("give an engagement of more than 0 and less than 180 degrees (180 is a full-width cut)".into());
            }
            let a = op.entry_angle;
            if !(a.is_finite() && a > 0.0 && a <= 45.0) {
                return Err(format!(
                    "an entry angle of {} degrees cannot be used: give more than 0 and at most 45",
                    nice(a)
                ));
            }
            let tan = a.to_radians().tan();
            let mut paths: Vec<Vec<Seg>> = g.open.clone();
            paths.extend(g.loops.iter().cloned());
            if paths.is_empty() {
                return Err(format!(
                    "the sketch `{}` has no line for the slot to follow",
                    g.name
                ));
            }
            let rho = 0.5 * w - r;
            let step = super::trochoid::step_for(r, rho, phi);
            let ccw = op.direction != "conventional";
            let sign = if ccw { 1.0 } else { -1.0 };
            let zs = levels(top, depth, op.stepdown);
            let mut material = ctx.material_top(top);
            let mut loops = 0usize;
            for z in &zs {
                for path in &paths {
                    let cs = super::trochoid::centres(path, step);
                    if cs.len() > 200_000 {
                        return Err(
                            "the slot needs more than 200 000 loops: give a larger engagement"
                                .into(),
                        );
                    }
                    // the way from one loop's centre to the next
                    let dir = |k: usize| -> P2 {
                        let v = if cs.len() < 2 {
                            path[0].tangent(0.0)
                        } else if k == 0 {
                            geom::sub(cs[1], cs[0])
                        } else {
                            geom::sub(cs[k], cs[k - 1])
                        };
                        let l = v[0].hypot(v[1]).max(1e-12);
                        [v[0] / l, v[1] / l]
                    };
                    // down round a helix of the loop's radius at the start of the slot, ending at
                    // the back of the first loop, and once round at the level
                    let h0 = material + ENTRY_CLEAR;
                    let u = dir(0);
                    let end = (-u[1]).atan2(-u[0]);
                    let sweep = (h0 - z) / tan / rho;
                    let start = end - sign * sweep;
                    let c0 = cs[0];
                    let s0 = [c0[0] + rho * start.cos(), c0[1] + rho * start.sin()];
                    e.rapid([s0[0], s0[1], safe.max(h0)]);
                    e.feed([s0[0], s0[1], h0], sp.plunge);
                    e.slope(
                        &Seg::Arc {
                            c: c0,
                            r: rho,
                            start,
                            sweep: sign * sweep,
                        },
                        h0,
                        *z,
                        sp.plunge,
                    );
                    e.slope(
                        &Seg::Arc {
                            c: c0,
                            r: rho,
                            start: end,
                            sweep: sign * TAU,
                        },
                        *z,
                        *z,
                        sp.feed,
                    );
                    loops += 1;
                    for (k, c) in cs.iter().copied().enumerate().skip(1) {
                        let u = dir(k);
                        let back = [c[0] - rho * u[0], c[1] - rho * u[1]];
                        e.feed([back[0], back[1], *z], sp.feed);
                        let a0 = (-u[1]).atan2(-u[0]);
                        e.slope(
                            &Seg::Arc {
                                c,
                                r: rho,
                                start: a0,
                                sweep: sign * TAU,
                            },
                            *z,
                            *z,
                            sp.feed,
                        );
                        loops += 1;
                    }
                    facts.loop_length += geom::length(path);
                    e.up(safe);
                }
                material = *z;
            }
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("step".into(), json!(step));
            out.facts.insert("loop_radius".into(), json!(rho));
            out.facts.insert("loops".into(), json!(loops));
            out.facts.insert(
                "engagement".into(),
                json!(super::trochoid::engagement(r, rho, step)),
            );
        }
        "adaptive" => {
            let g = needs_sketch(geometry)?;
            let depth = depth_of(op)?;
            let regions = geom::regions(&g.loops);
            if regions.is_empty() {
                return Err(format!(
                    "the sketch `{}` has no closed loop to clear: draw an outline that closes",
                    g.name
                ));
            }
            let s = if op.stepover > 0.0 {
                op.stepover
            } else {
                0.15 * tool.diameter
            };
            if s > tool.diameter + 1e-9 || s < 0.01 * tool.diameter - 1e-9 {
                return Err(format!(
                    "an adaptive stepover of {} mm cannot be used with the {} mm tool: give from {} to {} mm",
                    nice(s),
                    nice(tool.diameter),
                    nice(0.01 * tool.diameter),
                    nice(tool.diameter)
                ));
            }
            if s > 0.5 * tool.diameter + 1e-9 {
                out.warnings.push(
                    "an engagement of more than half the tool's diameter is not what adaptive clearing is for: the tool will be loaded like in an ordinary pocket".into(),
                );
            }
            let first = r + op.leave.max(0.0);
            let ent = Entry::new(op, tool, first)?;
            let turn = if op.turn_radius > 0.0 {
                op.turn_radius
            } else {
                0.5 * r
            };
            let cfg = adaptive::Config {
                r,
                leave: op.leave.max(0.0),
                stepover: s,
                climb: op.direction != "conventional",
                turn_radius: turn,
                opening: if op.entry == "ramp" {
                    adaptive::Want::Slot(6.0 * r)
                } else {
                    adaptive::Want::Circle(ent.rh)
                },
                corners: op.finish && op.leave <= 1e-9,
                cell: None,
            };
            let key = (op.id, geometry.map_or(0, |g| g.group));
            let cached = ctx.adaptive_cache.borrow().get(&key).cloned();
            let clearings = match cached {
                Some(c) => c,
                None => {
                    let mut all = Vec::new();
                    for region in &regions {
                        all.push(adaptive::clear(region, &cfg)?);
                    }
                    let all = std::rc::Rc::new(all);
                    ctx.adaptive_cache
                        .borrow_mut()
                        .insert(key, std::rc::Rc::clone(&all));
                    all
                }
            };
            for c in clearings.iter() {
                for w in &c.warnings {
                    warn_once(&mut out.warnings, w.clone());
                }
            }
            let zs = levels(top, depth, op.stepdown);
            let mut material = ctx.material_top(top);
            let mut entries = Vec::new();
            let finishing = op.finish && op.leave > 1e-9;
            let fent = (op.entry != "plunge")
                .then(|| Entry::new(op, tool, r))
                .transpose()?;
            // a single region and no finishing ring: the levels below the first may go from the
            // end of one level to the opening of the next just above the floor of the level
            // that was cut, through ground it cleared, instead of lifting out to the safe height
            let low_travel = regions.len() == 1 && !finishing;
            for (level, z) in zs.iter().enumerate() {
                let above = (level > 0 && low_travel).then_some(material);
                for (region, clearing) in regions.iter().zip(clearings.iter()) {
                    let mut ctx = AdaptiveDown {
                        ent: &ent,
                        region,
                        material,
                        entries: &mut entries,
                        warnings: &mut out.warnings,
                    };
                    open_adaptive(
                        &mut e,
                        &clearing.opening,
                        &mut ctx,
                        *z,
                        safe,
                        &sp,
                        above.is_some() && clearing.wrap_low,
                    );
                    cut_adaptive(&mut e, clearing, *z, safe, &sp, &mut ctx, above);
                    if low_travel && level + 1 < zs.len() && clearing.wrap_low {
                        e.up(*z + ENTRY_CLEAR);
                    } else {
                        e.up(safe);
                    }
                    if finishing {
                        for lp in geom::offset(region, r, true) {
                            let pass = Pass {
                                lp: direction(lp, op),
                                d: r,
                                lead: true,
                            };
                            let mut descent = fent.map(|ent| Descent {
                                ent,
                                material,
                                open: false,
                                trace: false,
                                entries: &mut entries,
                            });
                            cut_loop(
                                &mut e,
                                &pass,
                                region,
                                true,
                                op,
                                *z,
                                safe,
                                &sp,
                                None,
                                descent.as_mut(),
                                &mut out.warnings,
                                &mut facts,
                            );
                        }
                    }
                }
                material = *z;
            }
            let sum = |f: fn(&adaptive::Stats) -> f64| -> f64 {
                clearings.iter().map(|c| f(&c.stats)).sum()
            };
            let most = |f: fn(&adaptive::Stats) -> f64| -> f64 {
                clearings.iter().map(|c| f(&c.stats)).fold(0.0, f64::max)
            };
            if finishing && op.leave > s + 1e-9 {
                out.warnings.push(format!(
                    "the finishing pass takes {} mm at the wall, more than the {} mm stepover",
                    nice(op.leave),
                    nice(s)
                ));
            }
            out.facts.insert("entry".into(), json!(op.entry));
            out.facts.insert("entries".into(), Value::Array(entries));
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("stepover".into(), json!(s));
            out.facts.insert("first_offset".into(), json!(first));
            out.facts.insert(
                "islands".into(),
                json!(regions.iter().map(|r| r.len() - 1).sum::<usize>()),
            );
            out.facts
                .insert("max_engagement".into(), json!(most(|t| t.max_engagement)));
            out.facts.insert(
                "corner_engagement".into(),
                json!(most(|t| t.corner_engagement)),
            );
            out.facts
                .insert("corner_runs".into(), json!(sum(|t| t.corner_runs as f64)));
            let cut = sum(|t| t.cut_length);
            facts.loop_length = cut;
            out.facts.insert(
                "mean_engagement".into(),
                json!(if cut > 0.0 {
                    clearings
                        .iter()
                        .map(|c| c.stats.mean_engagement * c.stats.cut_length)
                        .sum::<f64>()
                        / cut
                } else {
                    0.0
                }),
            );
            out.facts
                .insert("runs".into(), json!(sum(|t| t.runs as f64)));
            out.facts
                .insert("openings".into(), json!(sum(|t| t.openings as f64)));
            out.facts
                .insert("direct_links".into(), json!(sum(|t| t.direct_links as f64)));
            out.facts
                .insert("lifted_links".into(), json!(sum(|t| t.lifted_links as f64)));
            out.facts
                .insert("uncut_area".into(), json!(sum(|t| t.uncut_area)));
            out.facts.insert("cell".into(), json!(most(|t| t.cell)));
            out.facts.insert("step".into(), json!(most(|t| t.step)));
            out.facts
                .insert("turn_radius".into(), json!(most(|t| t.turn_radius)));
            out.facts.insert(
                "passes".into(),
                json!(clearings.iter().map(|c| c.runs.len()).collect::<Vec<_>>()),
            );
        }
        "waterline" => {
            let hm = ctx.part_safe.ok_or_else(|| {
                "a waterline pass needs the part's shape, and the part has no solid".to_owned()
            })?;
            if !matches!(tool.kind.as_str(), "ball" | "flat") {
                return Err(format!(
                    "a waterline pass is made with a ball or flat end mill, not a {}",
                    tool.label()
                ));
            }
            if geometry.is_some() {
                return Err(
                    "a waterline pass goes round the whole part: leave the sketch out".into(),
                );
            }
            let st = ctx
                .stock
                .ok_or_else(|| "a waterline pass needs the stock".to_owned())?;
            let ball = tool.kind == "ball";
            let dz = if op.stepdown > 0.0 {
                op.stepdown
            } else if op.scallop > 0.0 && ball {
                wl::spacing_for_scallop(r, op.scallop)
            } else if op.scallop > 0.0 {
                return Err("with a flat end mill give a stepdown: it leaves no scallop on an upright wall, so a scallop height cannot set it".into());
            } else {
                return Err("give a stepdown or a scallop height".into());
            };
            let step = op.resolution.max(0.02);
            let grid = {
                let cached = ctx.cl_cache.borrow().get(&op.id).cloned();
                match cached {
                    Some(g) => g,
                    None => {
                        let m = r + 2.0 * step;
                        let g = std::rc::Rc::new(ClGrid::new(
                            hm,
                            tool,
                            st.min[0] - m,
                            st.min[1] - m,
                            st.max[0] + m,
                            st.max[1] + m,
                            step,
                        ));
                        ctx.cl_cache
                            .borrow_mut()
                            .insert(op.id, std::rc::Rc::clone(&g));
                        g
                    }
                }
            };
            let (_, high) = grid
                .range()
                .ok_or_else(|| "there is no surface of the part under the tool".to_owned())?;
            // (below the lowest surface seen the rings go round the part's outline, where the
            // side of the tool touches its outer walls: down to the stock's bottom unless a
            // depth is given)
            let floor = match op.depth {
                Some(d) if d > 0.0 => top_of(op, None, ctx) - d,
                _ => st.min[2],
            };
            let mut zs = Vec::new();
            for k in 1..=5000 {
                let z = high - k as f64 * dz;
                if z < floor - 1e-9 {
                    break;
                }
                zs.push(z);
            }
            if zs.last().is_none_or(|z| *z > floor + 1e-6) && floor < high - 1e-6 {
                zs.push(floor);
            }
            if zs.is_empty() {
                return Err("the part has no wall to go round: it is flat under the tool".into());
            }
            let safe = st.max[2] + ctx.setup.retract;
            let mut counts = Vec::new();
            let mut dropped = 0;
            for z in &zs {
                let (rings, open) = wl::contours(&grid, hm, tool, *z);
                dropped += open;
                counts.push(rings.len());
                for ring in &rings {
                    e.enter(ring[0], safe, *z, sp.plunge);
                    for p in ring.iter().skip(1).chain(std::iter::once(&ring[0])) {
                        e.feed([p[0], p[1], *z], sp.feed);
                    }
                    facts.loop_length += ring
                        .iter()
                        .zip(ring.iter().cycle().skip(1))
                        .map(|(a, b)| geom::dist(*a, *b))
                        .sum::<f64>();
                    e.up(safe);
                }
            }
            if dropped > 0 {
                out.warnings.push(format!(
                    "{dropped} ring(s) ran off the edge of the area and were left out"
                ));
            }
            let vertical = if ball { wl::scallop_ball(r, dz) } else { 0.0 };
            if op.scallop > 0.0 {
                let h = op.scallop;
                let steepest = if ball {
                    (dz / wl::spacing_for_scallop(r, h)).min(1.0).asin()
                } else {
                    (h / dz).min(1.0).acos()
                }
                .to_degrees();
                out.facts.insert("flattest_within".into(), json!(steepest));
                if vertical > h + 1e-9 {
                    out.warnings.push(format!(
                        "a stepdown of {} mm leaves scallops of {} mm on upright walls, more than the {} mm asked",
                        nice(dz),
                        nice(vertical),
                        nice(h)
                    ));
                } else if steepest > 0.5 {
                    out.warnings.push(format!(
                        "on faces flatter than {} degrees the scallops are taller than {} mm: finish those with Parallel Finish",
                        nice(steepest),
                        nice(h)
                    ));
                }
            }
            let chord = step * step / (4.0 * r);
            if chord > 0.01 {
                out.warnings.push(format!(
                    "with a resolution of {} mm the rings may cut corners of curved walls by up to {} mm: use a smaller resolution",
                    nice(step),
                    nice(chord)
                ));
            }
            out.facts.insert("levels".into(), json!(zs));
            out.facts.insert("rings".into(), json!(counts));
            out.facts.insert("stepdown".into(), json!(dz));
            out.facts.insert("scallop_upright".into(), json!(vertical));
            out.facts.insert("chord_error".into(), json!(chord));
            out.facts
                .insert("loop_length".into(), json!(facts.loop_length));
        }
        other => {
            return Err(format!(
                "`{other}` is not an operation: use face, pocket, contour, drill, trace, parallel, waterline, trochoidal or adaptive"
            ));
        }
    }
    if op.kind != "drill" && op.kind != "face" && op.kind != "parallel" {
        out.facts
            .insert("loop_length".into(), json!(facts.loop_length));
    }
    let deepest = e
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Move(m) => Some(m.to[2]),
            Block::Cycle(c) => Some(c.bottom),
            _ => None,
        })
        .fold(f64::MAX, f64::min);
    if deepest < f64::MAX {
        let reach = ctx.stock.map_or(top, |s| s.max[2]) - deepest;
        if reach > tool.flute_length + 1e-9 && tool.flute_length > 0.0 {
            out.warnings.push(format!(
                "the cut goes {} mm below the top of the stock but T{} has {} mm of flutes",
                nice(reach),
                tool.number,
                nice(tool.flute_length)
            ));
        }
    }
    out.facts.insert("rpm".into(), json!(sp.rpm));
    out.facts.insert("feed".into(), json!(sp.feed));
    out.facts.insert("plunge_feed".into(), json!(sp.plunge));
    out.facts.insert("top".into(), json!(top));
    out.facts.insert("safe".into(), json!(safe));
    out.blocks = e.blocks;
    Ok(out)
}

/// What the way in of an adaptive clearing needs at one level of one region.
struct AdaptiveDown<'a> {
    ent: &'a Entry,
    region: &'a [Loop],
    /// The top of the material where the tool comes down at this level.
    material: f64,
    entries: &'a mut Vec<Value>,
    warnings: &'a mut Vec<String>,
}

/// Open the pocket at one level for an adaptive clearing: down by a helix, a plunge or a ramp, and
/// once round (or along) at the level so the floor is flat. Leaves the tool where the first run
/// starts and says where. The tool comes to the way in by a rapid move all the way to the
/// clearance above the material (`low`: it is already there, just above the floor of the level
/// above, in ground that level cleared), and only the way in itself is fed.
fn open_adaptive(
    e: &mut Emit,
    opening: &adaptive::Opening,
    d: &mut AdaptiveDown,
    z: f64,
    safe: f64,
    sp: &Speeds,
    low: bool,
) {
    let (ent, region, material) = (d.ent, d.region, d.material);
    let h0 = material + ENTRY_CLEAR;
    let over = safe.max(h0);
    // to the way in's start in the air above the material
    let come = |e: &mut Emit, p: P2| {
        if !low {
            e.up(over);
            e.rapid([p[0], p[1], over]);
        }
        e.rapid([p[0], p[1], h0]);
    };
    match *opening {
        adaptive::Opening::Circle { c, rh } => {
            let sign = if ent.ccw { 1.0 } else { -1.0 };
            let end = 0.0_f64;
            let p0 = [c[0] + rh, c[1]];
            if rh < 1e-6 {
                come(e, p0);
                e.feed([p0[0], p0[1], z], sp.plunge);
                d.entries
                    .push(json!({"kind": "plunge", "level": z, "from": h0}));
                return;
            }
            if ent.helix {
                let sweep = (h0 - z) / ent.tan / rh;
                let start = end - sign * sweep;
                let s0 = [c[0] + rh * start.cos(), c[1] + rh * start.sin()];
                come(e, s0);
                let down = Seg::Arc {
                    c,
                    r: rh,
                    start,
                    sweep: sign * sweep,
                };
                e.slope(&down, h0, z, sp.plunge);
                d.entries
                    .push(json!({"kind": "helix", "level": z, "from": h0,
                    "centre": c, "radius": rh, "turns": sweep / TAU, "length": down.length()}));
            } else {
                come(e, p0);
                e.feed([p0[0], p0[1], z], sp.plunge);
                d.entries
                    .push(json!({"kind": "plunge", "level": z, "from": h0}));
            }
            // once round at the level, so the floor under the opening is flat
            let round = Seg::Arc {
                c,
                r: rh,
                start: end,
                sweep: sign * TAU,
            };
            e.slope(&round, z, z, sp.feed);
        }
        adaptive::Opening::Slot { a, b } => {
            let mut dd = Descent {
                ent: *ent,
                material,
                open: true,
                trace: false,
                entries: d.entries,
            };
            descend_path(
                e,
                &mut dd,
                &[Seg::line(a, b)],
                ent.first,
                None,
                region,
                true,
                z,
                safe,
                sp,
                None,
                d.warnings,
            );
            e.feed([b[0], b[1], z], sp.feed);
        }
    }
}

/// One region's adaptive clearing at one level: the first run from the opening, then each of the
/// others reached by a straight move at depth through cleared ground, by lifting out and coming
/// down in it (`above`: the top of the material at this level, on the levels below the first, and
/// then a run that is reached through ground cleared above travels just over it instead of lifting
/// out to the safe height), or by a way in of its own into stock the spiral did not reach.
#[allow(clippy::too_many_arguments)]
fn cut_adaptive(
    e: &mut Emit,
    clearing: &adaptive::Clearing,
    z: f64,
    safe: f64,
    sp: &Speeds,
    d: &mut AdaptiveDown,
    above: Option<f64>,
) {
    for (k, run) in clearing.runs.iter().enumerate() {
        let Some(first) = run.pts.first() else {
            continue;
        };
        if k > 0 {
            let low = above.filter(|_| run.low);
            if let Some(opening) = &run.open {
                match low {
                    Some(top) => e.up(top + ENTRY_CLEAR),
                    None => e.up(safe),
                }
                open_adaptive(e, opening, d, z, safe, sp, low.is_some());
            } else if run.lift {
                match low {
                    Some(top) => {
                        e.up(top + ENTRY_CLEAR);
                        e.rapid([first[0], first[1], top + ENTRY_CLEAR]);
                    }
                    None => {
                        e.up(safe);
                        e.rapid([first[0], first[1], safe]);
                    }
                }
                // down through the air of ground that is cleared to the floor, and only the last
                // of it fed
                e.rapid([first[0], first[1], z + ENTRY_CLEAR]);
                e.feed([first[0], first[1], z], sp.plunge);
            } else if let Some((p, q)) = run.fast {
                // the middle of the link is through ground cleared well beyond the tool's edge: a
                // rapid move at depth; the ends, at the edge of stock, are fed
                e.feed([p[0], p[1], z], sp.feed);
                e.rapid([q[0], q[1], z]);
                e.feed([first[0], first[1], z], sp.feed);
            } else {
                e.feed([first[0], first[1], z], sp.feed);
            }
        }
        for p in run.pts.iter().skip(1) {
            e.feed([p[0], p[1], z], sp.feed);
        }
    }
}

/// Points of a row that lie on a straight line between their neighbours go.
fn simplify(row: &[P3]) -> Vec<P3> {
    if row.len() < 3 {
        return row.to_vec();
    }
    let mut out = vec![row[0]];
    for k in 1..row.len() - 1 {
        let (a, b, c) = (out[out.len() - 1], row[k], row[k + 1]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let l = (ac[0] * ac[0] + ac[1] * ac[1] + ac[2] * ac[2])
            .sqrt()
            .max(1e-12);
        let t = (ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2]) / (l * l);
        let off = [ab[0] - ac[0] * t, ab[1] - ac[1] * t, ab[2] - ac[2] * t];
        if (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() > 1e-4 {
            out.push(b);
        }
    }
    out.push(row[row.len() - 1]);
    out
}

pub fn nice(x: f64) -> String {
    let s = format!("{x:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

/// Points spread over the inside of a region (outline with its islands), not nearer its edges
/// than a hair, on a grid of about 60 across.
fn inside_points(region: &[Loop]) -> Vec<P2> {
    let Some(outer) = region.first() else {
        return vec![];
    };
    let b = geom::bbox(outer);
    let step = ((b[2] - b[0]).max(b[3] - b[1]) / 60.0).max(0.05);
    let mut out = Vec::new();
    // started off the grid of round numbers, so no point falls on an edge drawn on one
    let mut y = b[1] + 0.37 * step;
    while y < b[3] {
        let mut x = b[0] + 0.41 * step;
        while x < b[2] {
            let p = [x, y];
            if geom::in_region(region, p, true) && geom::distance_to(region, p) > 1e-3 {
                out.push(p);
            }
            x += step;
        }
        y += step;
    }
    out
}

/// Whether every point of `region` lies in one of the `others`.
fn covered(region: &[Loop], others: &[Vec<Loop>]) -> bool {
    let pts = inside_points(region);
    !pts.is_empty()
        && pts
            .iter()
            .all(|p| others.iter().any(|o| geom::in_region(o, *p, true)))
}

/// One height of an operation's picked faces, ready to plan: the geometry, where the cut starts
/// and where the material starts.
struct Height {
    g: SketchGeom,
    start: f64,
    material: Option<f64>,
}

/// The heights an operation on picked faces is cut at, highest first. Down to the face: each
/// starts at the top of the stock, or for a pocket or an adaptive clearing at the floor of a
/// higher face of the same operation whose region holds it all (the ground above was cleared
/// there); and a hole in a higher face that lower faces fill is no island (it is cut away going
/// down to them). Otherwise each starts at its own height.
fn heights_of(op: &Operation, g: &SketchGeom, ctx: &Context) -> Vec<Height> {
    let mut gs: Vec<SketchGeom> = if g.heights.is_empty() {
        vec![g.clone()]
    } else {
        g.heights.clone()
    };
    gs.sort_by(|a, b| b.z.total_cmp(&a.z));
    for (k, x) in gs.iter_mut().enumerate() {
        x.group = k;
    }
    if !op.down_to_face {
        return gs
            .into_iter()
            .map(|g| Height {
                start: g.z,
                g,
                material: None,
            })
            .collect();
    }
    let stock_top = ctx.stock.map_or(ctx.part_top.unwrap_or(g.z), |s| s.max[2]);
    let areal = matches!(op.kind.as_str(), "pocket" | "adaptive");
    let mut regions: Vec<Vec<Vec<Loop>>> = gs.iter().map(|g| geom::regions(&g.loops)).collect();
    if areal {
        for k in 0..regions.len() {
            let lower: Vec<Vec<Loop>> = regions[k + 1..].iter().flatten().cloned().collect();
            for region in regions[k].iter_mut() {
                let outline = region[0].clone();
                let mut keep = vec![outline];
                for hole in region.iter().skip(1) {
                    if !covered(&[geom::oriented(hole, true)], &lower) {
                        keep.push(hole.clone());
                    }
                }
                *region = keep;
            }
            gs[k].loops = regions[k].iter().flatten().cloned().collect();
        }
    }
    let mut out: Vec<Height> = Vec::new();
    for (k, g) in gs.into_iter().enumerate() {
        // the lowest floor above whose cleared region this height's regions lie
        let cleared = if areal {
            (0..k)
                .filter(|&j| {
                    regions[k]
                        .iter()
                        .all(|r| covered(&[r[0].clone()], &regions[j]))
                })
                .map(|j| out[j].g.z)
                .reduce(f64::min)
        } else {
            None
        };
        out.push(Height {
            start: cleared.unwrap_or(stock_top),
            material: cleared,
            g,
        });
    }
    out
}

/// Facts that add up over the heights of an operation, and facts that are lists to put end to end.
const SUMMED: [&str; 6] = [
    "loop_length",
    "islands",
    "loops",
    "paths",
    "tab_length",
    "length",
];
const JOINED: [&str; 4] = ["levels", "passes", "entries", "offsets"];

/// Plan one operation: an operation on picked faces at several heights (or cut down to its faces)
/// one height after the other, highest first, each from its own start and with its own depth; the
/// tool rises above the stock between heights. Anything else as `plan`.
pub fn plan_geometry(
    op: &Operation,
    tools: &[Tool],
    geometry: Option<&SketchGeom>,
    ctx: &Context,
    at: Option<P3>,
) -> Result<OpProgram, String> {
    let Some(g) = geometry else {
        return plan(op, tools, None, ctx, at);
    };
    let floor = op.down_to_face && !op.faces.is_empty();
    if g.heights.is_empty() && !floor {
        let mut p = plan(op, tools, Some(g), ctx, at)?;
        if op.down_to_face {
            warn_once(
                &mut p.warnings,
                "cutting down to the face works on picked faces; with a sketch the start height and the depth are used".into(),
            );
        }
        return Ok(p);
    }
    let heights = heights_of(op, g, ctx);
    let stock_top = ctx.stock.map_or(f64::MIN, |s| s.max[2]);
    let mut out: Option<OpProgram> = None;
    let mut notes: Vec<String> = Vec::new();
    let mut each: Vec<Value> = Vec::new();
    let mut at = at;
    let mut last_top = f64::MIN;
    for h in &heights {
        let mut sub = op.clone();
        sub.top = Some(h.start);
        if floor {
            let d = h.start - h.g.z;
            if d <= 1e-6 {
                warn_once(
                    &mut notes,
                    format!(
                        "{} is at the top of the stock: there is nothing above it to cut down",
                        h.g.name
                    ),
                );
                continue;
            }
            sub.depth = Some(d);
        }
        // up above the stock (and the height before) and across to the next height
        let mut link = Emit::new(at, ctx.setup.rapid_rate);
        if out.is_some() {
            link.up(stock_top.max(last_top) + ctx.setup.retract);
        }
        ctx.material.set(h.material);
        let planned = plan(&sub, tools, Some(&h.g), ctx, link.at);
        ctx.material.set(None);
        let p = planned.map_err(|e| {
            if heights.len() > 1 {
                format!("{}: {e}", h.g.name)
            } else {
                e
            }
        })?;
        for b in &p.blocks {
            match b {
                Block::Move(m) => at = Some(m.to),
                Block::Cycle(c) => at = Some([c.at[0], c.at[1], c.back]),
                _ => {}
            }
        }
        last_top = h.start;
        let mut one = Map::new();
        one.insert("z".into(), json!(h.g.z));
        one.insert("top".into(), json!(h.start));
        one.insert("depth".into(), json!(sub.depth));
        for k in ["levels", "loop_length", "passes", "islands", "loops"] {
            if let Some(v) = p.facts.get(k) {
                one.insert(k.into(), v.clone());
            }
        }
        each.push(Value::Object(one));
        match &mut out {
            None => {
                let mut first = p;
                first.blocks = link.blocks.into_iter().chain(first.blocks).collect();
                out = Some(first);
            }
            Some(o) => {
                o.blocks.extend(link.blocks);
                o.blocks.extend(p.blocks);
                for w in p.warnings {
                    warn_once(&mut o.warnings, w);
                }
                for (k, v) in p.facts {
                    let had = o.facts.get(&k).cloned();
                    let merged = match had {
                        Some(Value::Number(a)) if SUMMED.contains(&k.as_str()) => {
                            match (a.as_u64(), v.as_u64()) {
                                (Some(x), Some(y)) => json!(x + y),
                                _ => json!(a.as_f64().unwrap_or(0.0) + v.as_f64().unwrap_or(0.0)),
                            }
                        }
                        Some(Value::Array(mut a)) if JOINED.contains(&k.as_str()) => {
                            a.extend(v.as_array().cloned().unwrap_or_default());
                            Value::Array(a)
                        }
                        Some(Value::Number(a)) if k == "safe" => {
                            json!(
                                a.as_f64()
                                    .unwrap_or(f64::MIN)
                                    .max(v.as_f64().unwrap_or(f64::MIN))
                            )
                        }
                        None => v,
                        Some(old) => old,
                    };
                    o.facts.insert(k, merged);
                }
            }
        }
    }
    let Some(mut o) = out else {
        return Err(notes.first().cloned().unwrap_or_else(|| {
            "there is nothing to cut down to: every picked face is at the top of the stock".into()
        }));
    };
    // a start height at one of the faces (the top of the part, as the dialog fills it) is what
    // the faces say anyway; another one is not used, and that is said
    if !floor
        && heights.len() > 1
        && op
            .top
            .is_some_and(|t| heights.iter().all(|h| (h.g.z - t).abs() > 1e-6))
    {
        warn_once(
            &mut o.warnings,
            format!(
                "the picked faces lie at {} heights, so each is cut from its own height (z={}) and the start height of {} is not used",
                heights.len(),
                heights
                    .iter()
                    .map(|h| nice(h.g.z))
                    .collect::<Vec<_>>()
                    .join(", z="),
                nice(op.top.unwrap_or(0.0))
            ),
        );
    }
    for n in notes {
        warn_once(&mut o.warnings, n);
    }
    o.facts.insert("heights".into(), Value::Array(each));
    o.facts.insert("down_to_face".into(), json!(floor));
    Ok(o)
}

/// The program of every operation that is not left out, with tool changes between them.
pub struct Planned {
    pub ops: Vec<Result<OpProgram, (i64, String, String)>>,
    pub blocks: Vec<Block>,
    pub start: P3,
}

/// Plan all the operations in order. `geometry` gives the sketch of an operation.
pub fn plan_all(
    ops: &[Operation],
    tools: &[Tool],
    ctx: &Context,
    geometry: &dyn Fn(&Operation) -> Result<Option<SketchGeom>, String>,
) -> Planned {
    let mut blocks = Vec::new();
    let mut results = Vec::new();
    let mut at: Option<P3> = None;
    let mut current_tool: Option<u32> = None;
    let mut start = None;
    let top_stock = ctx.stock.map_or(0.0, |s| s.max[2]);
    let clearance = top_stock + ctx.setup.clearance;
    for op in ops.iter().filter(|o| !o.suppressed) {
        let g = match geometry(op) {
            Ok(g) => g,
            Err(m) => {
                results.push(Err((op.id, op.name.clone(), m)));
                continue;
            }
        };
        let planned = plan_geometry(op, tools, g.as_ref(), ctx, at);
        let mut p = match planned {
            Ok(p) => p,
            Err(m) => {
                results.push(Err((op.id, op.name.clone(), m)));
                continue;
            }
        };
        let mut head = Emit::new(at, ctx.setup.rapid_rate);
        head.blocks.push(Block::Comment(op.name.clone()));
        let first_xy = p.blocks.iter().find_map(|b| match b {
            Block::Move(m) => Some([m.to[0], m.to[1]]),
            Block::Cycle(c) => Some(c.at),
            _ => None,
        });
        let clear = clearance.max(p.facts.get("safe").and_then(Value::as_f64).unwrap_or(0.0));
        if current_tool != Some(op.tool) {
            head.up(clear);
            let (t, sp) = tool_of(op, tools, ctx.setup).expect("planned with it");
            head.blocks.push(Block::Tool {
                number: t.number,
                label: t.label(),
                rpm: sp.rpm,
            });
            current_tool = Some(op.tool);
        }
        if let Some(xy) = first_xy {
            if head.at.is_none() {
                start.get_or_insert([xy[0], xy[1], clear]);
                head.at = Some([xy[0], xy[1], clear]);
                head.blocks.push(Block::Move(Move {
                    motion: Motion::Rapid,
                    to: [xy[0], xy[1], clear],
                    arc: None,
                    feed: ctx.setup.rapid_rate,
                }));
            } else {
                head.up(clear);
                head.rapid([xy[0], xy[1], clear]);
            }
        }
        // the operation was planned from where the tool was; plan it again from where the
        // head left it, so its first rapid starts at the right place
        let again = plan_geometry(op, tools, g.as_ref(), ctx, head.at).unwrap_or(p.clone());
        p.blocks = again.blocks;
        let mut all = head.blocks;
        all.extend(p.blocks.iter().cloned());
        // where the tool is at the end
        let mut last = head.at;
        for b in &p.blocks {
            match b {
                Block::Move(m) => last = Some(m.to),
                Block::Cycle(c) => last = Some([c.at[0], c.at[1], c.back]),
                _ => {}
            }
        }
        at = last;
        p.blocks = all;
        blocks.extend(p.blocks.iter().cloned());
        results.push(Ok(p));
    }
    if let Some(a) = at {
        let mut tail = Emit::new(Some(a), ctx.setup.rapid_rate);
        tail.up(clearance.max(a[2]));
        blocks.extend(tail.blocks);
    }
    Planned {
        ops: results,
        blocks,
        start: start.unwrap_or([0.0, 0.0, clearance]),
    }
}

/// The facts as JSON (for the answers).
pub fn facts_json(p: &OpProgram) -> Value {
    Value::Object(p.facts.clone())
}

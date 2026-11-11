//! G-code from a cutting sheet: the same cuts the DXF holds (holes before the outline that frees
//! the part, the tool's radius already taken off, the straight runs in and out), cut down through
//! the sheet in levels and written by the machining post-processor in any of its dialects.
//!
//! * Work zero: the front left corner of the top of the sheet; X and Y as on the sheet, Z up.
//! * Every cut goes down to the bottom of the sheet and `breakthrough` below it.
//! * Climb milling with the spindle turning clockwise: round the outside of a part clockwise, round
//!   a hole anticlockwise (the part on the right of the tool).
//! * A tool that can plunge goes straight down at the start of the run in; one that cannot goes
//!   down along the cut itself at `entry_angle` from half a millimetre above the material.
//! * Lines stay lines and arcs stay arcs (G2/G3); other curves are written as short lines within
//!   the DXF's tolerance.
//! * Holding tabs (optional): on each outline, `tabs` webs of `tab_width` left at `tab_height`
//!   above the bottom of the sheet, so the part stays in the sheet when the outline is finished.
//!   The k-th of n tabs is centred (k + 1/2) / n of the way round the outline from where the
//!   cut starts; over its length the tool lifts to the tab height at the levels below it and
//!   goes down again after. Holes get no tabs. Without tabs (the default) the parts come loose
//!   when the outline is finished.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_kernel::{EdgeKind, Shape};

use crate::mill::commands::chain;
use crate::mill::geom::{self, Loop, P2, Seg};
use crate::mill::plan::{ENTRY_CLEAR, Emit, levels, nice};
use crate::mill::program::{Block, Totals, expand};
use crate::mill::tools::{Tool as MillTool, default_cutting};
use crate::model::{Sheet, Tool};
use crate::toolpath::{INSIDE, ToolpathReport, ordered_edges};

/// How the sheet is cut (beyond what the sheet itself says).
#[derive(Debug, Clone)]
pub struct SheetCut {
    /// aluminium, steel, plastic or wood: picks the speed and feeds.
    pub material: String,
    pub flutes: u32,
    /// Most taken in one level (mm); 0 cuts through in one.
    pub stepdown: f64,
    /// How far below the sheet every cut goes (mm).
    pub breakthrough: f64,
    /// The height above the sheet the tool crosses at (mm).
    pub clearance: f64,
    pub rapid_rate: f64,
    pub max_rpm: f64,
    /// Set by hand, these win over the cutting data.
    pub rpm: Option<f64>,
    pub feed: Option<f64>,
    pub plunge_feed: Option<f64>,
    /// The angle a tool that cannot plunge goes down at (degrees).
    pub entry_angle: f64,
    /// Holding tabs on each outline (0: none).
    pub tabs: u32,
    /// The length of a tab along the outline, mm (measured along the cutter's centre, which
    /// is the length of the web at the edge of the part).
    pub tab_width: f64,
    /// How much of the sheet's thickness a tab keeps, mm (measured up from the bottom).
    pub tab_height: f64,
}

/// The most tabs on an outline.
pub const MAX_TABS: u32 = 64;

/// Where the holding tabs sit on a closed outline of `length`: `count` tabs of `width`, the k-th
/// of n centred (k + 1/2) / n of the way round, as (from, to) distances along the outline from
/// the start of the cut. At most as many as leave as much free outline as tab (`length / (2
/// width)`), so the start and the end of the cut are never in a tab.
pub fn tab_spans(length: f64, count: u32, width: f64) -> Vec<(f64, f64)> {
    if count == 0 || width.is_nan() || length.is_nan() || width <= 0.0 || length <= 0.0 {
        return vec![];
    }
    let fit = (length / (2.0 * width)).floor();
    let n = if fit >= f64::from(count) {
        count
    } else {
        fit as u32
    };
    (0..n)
        .map(|k| {
            let mid = (f64::from(k) + 0.5) / f64::from(n) * length;
            (mid - 0.5 * width, mid + 0.5 * width)
        })
        .collect()
}

impl Default for SheetCut {
    fn default() -> SheetCut {
        SheetCut {
            material: "wood".into(),
            flutes: 2,
            stepdown: 0.0,
            breakthrough: 0.2,
            clearance: 5.0,
            rapid_rate: 3000.0,
            max_rpm: 24000.0,
            rpm: None,
            feed: None,
            plunge_feed: None,
            entry_angle: 3.0,
            tabs: 0,
            tab_width: 6.0,
            tab_height: 1.0,
        }
    }
}

/// The machining tool the sheet's cutter stands for.
pub fn mill_tool(tool: &Tool, cut: &SheetCut) -> MillTool {
    MillTool {
        number: 1,
        name: tool.label(),
        kind: "flat".into(),
        diameter: tool.diameter,
        flutes: cut.flutes.max(1),
        cutting: default_cutting("flat"),
        rpm: cut.rpm,
        feed: cut.feed,
        plunge_feed: cut.plunge_feed,
        ..MillTool::default()
    }
}

/// A kernel edge on the sheet as lines and arcs, in the direction the curve runs.
fn segs_of(edge: &Shape) -> Vec<Seg> {
    let Ok(g) = edge.edge_geometry_within(sf_dxf::DEFLECTION) else {
        return vec![];
    };
    let xy = |p: [f64; 3]| -> P2 { [p[0], p[1]] };
    match g.kind {
        EdgeKind::Line => return vec![Seg::line(xy(g.first), xy(g.last))],
        EdgeKind::Circle if (g.axis[2].abs() - 1.0).abs() < 1e-6 => {
            let c = xy(g.centre);
            let ccw = g.axis[2] > 0.0;
            let full = ((g.last_parameter - g.first_parameter) - 2.0 * PI).abs() < 1e-6;
            let a = xy(g.first);
            let s = Seg::arc_through(c, a, if full { a } else { xy(g.last) }, ccw);
            return vec![s];
        }
        _ => {}
    }
    if g.samples.len() >= 2 {
        return g
            .samples
            .windows(2)
            .filter(|w| geom::dist(xy(w[0]), xy(w[1])) > 1e-9)
            .map(|w| Seg::line(xy(w[0]), xy(w[1])))
            .collect();
    }
    vec![Seg::line(xy(g.first), xy(g.last))]
}

/// One cut as the tool makes it: the run in, the closed loop, the run out.
#[derive(Debug, Clone)]
pub struct Cut {
    pub label: String,
    /// The outline of a part (it frees the part); a hole is not.
    pub outer: bool,
    pub lead_in: Option<Seg>,
    pub lp: Loop,
    pub lead_out: Option<Seg>,
}

/// The cuts of a toolpath in the order they are made, each turned for climb milling.
pub fn cuts(report: &ToolpathReport) -> Result<Vec<Cut>, String> {
    let mut passes = report.cuts();
    passes.sort_by_key(|c| c.order);
    let mut out = Vec::new();
    for p in passes {
        let Some(wire) = &p.wire else { continue };
        let segs: Vec<Seg> = ordered_edges(wire).iter().flat_map(segs_of).collect();
        let (mut loops, _) = chain(segs);
        if loops.len() != 1 {
            return Err(format!(
                "the cut round {} does not close into one loop",
                p.summary()
            ));
        }
        let mut lp = loops.remove(0);
        let line = |s: &Option<Shape>| s.as_ref().and_then(|e| segs_of(e).first().copied());
        let (mut lead_in, mut lead_out) = (line(&p.lead_in), line(&p.lead_out));
        // start where the runs in and out meet the loop (the kernel's start of the wire)
        let start = lead_in
            .map(|s| s.end())
            .or(lead_out.map(|s| s.start()))
            .unwrap_or(lp[0].start());
        lp = geom::start_at(&lp, geom::nearest_fraction(&lp, start));
        // the part on the right: clockwise round an outline, anticlockwise round a hole
        let ccw = p.side == INSIDE;
        if (geom::area(&lp) > 0.0) != ccw {
            lp = geom::reverse(&lp);
            (lead_in, lead_out) = (
                lead_out.map(|s| s.reversed()),
                lead_in.map(|s| s.reversed()),
            );
        }
        out.push(Cut {
            outer: p.side != INSIDE,
            label: format!(
                "{}{}",
                if p.part_name.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", p.part_name)
                },
                p.summary()
            ),
            lead_in,
            lp,
            lead_out,
        });
    }
    if out.is_empty() {
        return Err(
            "there is no toolpath to cut - lay out at least one part that generates a cut".into(),
        );
    }
    Ok(out)
}

/// One round of a loop at the level `z`, the pieces of `segs` in turn (`first_at` is how far from
/// the start of the whole outline the first of them starts, `spans` where the tabs are along the
/// whole outline). Where a tab is and the level is below its top `z_tab`, the tool rises to
/// the tab's top, goes along it and goes down again.
fn round(
    e: &mut Emit,
    segs: &[Seg],
    first_at: f64,
    spans: &[(f64, f64)],
    z: f64,
    z_tab: f64,
    sp: &crate::mill::tools::Speeds,
) {
    if spans.is_empty() || z >= z_tab {
        for s in segs {
            e.run(s, z, sp.feed);
        }
        return;
    }
    let total = geom::length(segs);
    let mut walked = 0.0;
    for s in segs {
        let len = s.length();
        let mut a = (first_at + walked).rem_euclid(total);
        if a > total - 1e-9 {
            a = 0.0;
        }
        walked += len;
        // the places inside this piece where a tab starts or ends
        let mut cuts: Vec<f64> = spans
            .iter()
            .flat_map(|(from, to)| [*from, *to])
            .filter(|p| *p > a + 1e-9 && *p < a + len - 1e-9)
            .map(|p| (p - a) / len)
            .collect();
        cuts.sort_by(f64::total_cmp);
        let mut t0 = 0.0;
        for t1 in cuts.into_iter().chain([1.0]) {
            let mid = a + len * 0.5 * (t0 + t1);
            let in_tab = spans.iter().any(|(from, to)| mid > *from && mid < *to);
            let target = if in_tab { z_tab } else { z };
            if let Some(at) = e.at
                && (at[2] - target).abs() > 1e-9
            {
                e.feed([at[0], at[1], target], sp.plunge);
            }
            e.run(&s.piece(t0, t1), target, sp.feed);
            t0 = t1;
        }
    }
}

/// The program that cuts the sheet, and what was worked out for it.
pub fn program(
    report: &ToolpathReport,
    tool: &Tool,
    sheet: &Sheet,
    cut: &SheetCut,
) -> Result<(Vec<Block>, Value), String> {
    if !(cut.breakthrough.is_finite() && cut.breakthrough >= 0.0) {
        return Err("the breakthrough must be 0 mm or more".into());
    }
    if !(cut.stepdown.is_finite() && cut.stepdown >= 0.0) {
        return Err("the stepdown must be 0 mm or more".into());
    }
    if !(cut.clearance.is_finite() && cut.clearance > 0.0) {
        return Err("the clearance must be more than 0 mm".into());
    }
    if !(cut.entry_angle > 0.0 && cut.entry_angle <= 45.0) {
        return Err("the entry angle must be more than 0 and at most 45 degrees".into());
    }
    if cut.tabs > 0 {
        if cut.tabs > MAX_TABS {
            return Err(format!("at most {MAX_TABS} tabs on an outline"));
        }
        if !(cut.tab_width.is_finite() && cut.tab_width > 0.0) {
            return Err("the tab width must be more than 0 mm".into());
        }
        if !(cut.tab_height.is_finite() && cut.tab_height > 0.0 && cut.tab_height < sheet.thickness)
        {
            return Err(format!(
                "the tab height must be more than 0 and less than the sheet's thickness ({} mm), or nothing would be cut",
                nice(sheet.thickness)
            ));
        }
    }
    let mt = mill_tool(tool, cut);
    if let Some(p) = mt.problem() {
        return Err(format!("this tool cannot be used: {p}"));
    }
    let sp = mt.speeds(&cut.material, cut.max_rpm);
    let all = cuts(report)?;
    let depth = sheet.thickness + cut.breakthrough;
    if depth <= 0.0 {
        return Err("the sheet has no thickness to cut through".into());
    }
    let zs = levels(0.0, depth, cut.stepdown);
    let safe = cut.clearance;
    let tan = cut.entry_angle.to_radians().tan();
    let mut e = Emit::new(None, cut.rapid_rate);
    e.blocks.push(Block::Tool {
        number: 1,
        label: mt.label(),
        rpm: sp.rpm,
    });
    let mut ramps = 0;
    // the tabs keep the sheet from the bottom up to this height
    let z_tab = -(sheet.thickness - cut.tab_height);
    let mut tab_facts = Vec::new();
    for c in &all {
        e.blocks.push(Block::Comment(c.label.clone()));
        let len = geom::length(&c.lp);
        let spans = if c.outer {
            tab_spans(len, cut.tabs, cut.tab_width)
        } else {
            vec![]
        };
        if cut.tabs > 0 && c.outer {
            tab_facts.push(json!({"cut": c.label, "length": len, "requested": cut.tabs,
                "count": spans.len(), "spans": spans.iter().map(|s| json!([s.0, s.1])).collect::<Vec<_>>()}));
        }
        let mut material = 0.0;
        for z in &zs {
            if tool.plunge {
                let start = c.lead_in.map_or(c.lp[0].start(), |s| s.start());
                e.enter(start, safe, *z, sp.plunge);
                if let Some(s) = &c.lead_in {
                    e.run(s, *z, sp.feed);
                }
                round(&mut e, &c.lp, 0.0, &spans, *z, z_tab, &sp);
                if let Some(s) = &c.lead_out {
                    e.run(s, *z, sp.feed);
                }
            } else {
                // down along the loop from just above the material, then once round at the level
                let h0 = material + ENTRY_CLEAR;
                let l = (h0 - z) / tan;
                // the way down must be done before the first tab: it would cut into it
                if let Some(first) = spans.first()
                    && *z < z_tab
                    && l > first.0
                {
                    return Err(format!(
                        "{}: the cutter goes down along the cut for {:.1} mm, but the first tab starts {:.1} mm from the start; use a larger entry angle, a stepdown, or fewer or narrower tabs",
                        c.label, l, first.0
                    ));
                }
                let s0 = c.lp[0].start();
                e.rapid([s0[0], s0[1], safe]);
                e.feed([s0[0], s0[1], h0], sp.plunge);
                e.slope_run(&geom::walk(&c.lp, l), h0, *z, sp.plunge);
                let f = (l / len).fract();
                round(
                    &mut e,
                    &geom::start_at(&c.lp, f),
                    f * len,
                    &spans,
                    *z,
                    z_tab,
                    &sp,
                );
                ramps += 1;
            }
            e.up(safe);
            material = *z;
        }
    }
    let first = e
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Move(m) => Some(m.to),
            _ => None,
        })
        .unwrap_or([0.0, 0.0, safe]);
    let steps = expand(&e.blocks, [first[0], first[1], safe], cut.rapid_rate);
    let totals = Totals::of(&steps, cut.rapid_rate);
    let facts = json!({"cuts": all.len(), "levels": zs, "depth": depth, "rpm": sp.rpm,
        "feed": sp.feed, "plunge_feed": sp.plunge, "ramps": ramps, "totals": totals.json(),
        "tool": mt.label(), "clearance": safe,
        "tabs": {"requested": cut.tabs, "width": cut.tab_width, "height": cut.tab_height,
            "z": z_tab, "cuts": tab_facts},
        "order": all.iter().map(|c| c.label.clone()).collect::<Vec<_>>()});
    Ok((e.blocks, facts))
}

/// The lines of the program's heading.
pub fn header_lines(tool: &Tool, sheet: &Sheet, cut: &SheetCut, facts: &Value) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Cutting sheet {} x {} x {} mm, zero at the front left corner of its top",
            nice(sheet.width),
            nice(sheet.height),
            nice(sheet.thickness)
        ),
        format!(
            "Cuts through to z={}, {} mm below the sheet, material {}",
            nice(-(sheet.thickness + cut.breakthrough)),
            nice(cut.breakthrough),
            cut.material
        ),
        format!("T1: {}", tool.label()),
        format!(
            "Estimated time {:.1} min",
            facts["totals"]["minutes"].as_f64().unwrap_or(0.0)
        ),
    ];
    if cut.tabs > 0 {
        lines.push(format!(
            "Holding tabs: {} per outline, {} mm long, {} mm high from the bottom of the sheet",
            cut.tabs,
            nice(cut.tab_width),
            nice(cut.tab_height)
        ));
    }
    lines
}

//! Cutter compensation: profiles in, toolpath centrelines out.
//!
//! The geometry that is exported is already the path the tool centre follows: outer profiles
//! grow by the tool radius, holes and slots shrink by it.
//!
//! The offset itself is the kernel's, not a polygon offsetter's, so a 300 mm arc comes out the
//! other side as a 300 mm arc rather than two hundred chords. The direction is worked out by
//! *measuring* rather than by trusting a sign: a wire's orientation depends on how the face that
//! owns it was built, so the same signed offset grows one part and shrinks the next. Both
//! directions are computed and the one that actually changed the enclosed area the right way is
//! kept.

use sf_kernel::{Kind, Shape};

use crate::format::g3;
use crate::model::{Sheet, Tool};
use crate::sheet::{Loop, OUTER_KEY, Profile, place, same_size_first, wire_area, wire_bbox};

pub const OUTSIDE: &str = "outside";
pub const INSIDE: &str = "inside";

/// An offset result this small has collapsed; the tool does not fit.
pub const COLLAPSE_AREA: f64 = 1e-6;
/// How much two placed parts may overlap before it is called an overlap.
pub const OVERLAP_AREA: f64 = 1e-3;

/// One placed part, as the toolpath generator needs to see it.
#[derive(Debug, Clone)]
pub struct Job {
    pub part_id: i64,
    pub name: String,
    pub profile: Option<Profile>,
    pub position: [f64; 2],
    pub rotation: f64,
    pub mirror: bool,
    /// Which side of each loop is cut, by the loop's key.
    pub sides: Vec<(String, String)>,
}

impl Job {
    pub fn side_for(&self, l: &Loop) -> String {
        self.sides
            .iter()
            .find(|(k, _)| *k == l.key)
            .map_or_else(|| l.default_side().to_owned(), |(_, v)| v.clone())
    }
}

/// One closed cut, in the order it should be made.
#[derive(Debug, Clone)]
pub struct Pass {
    pub part_id: i64,
    pub part_name: String,
    pub key: String,
    pub label: String,
    pub side: String,
    pub outer: bool,
    pub wire: Option<Shape>,
    pub lead_in: Option<Shape>,
    pub lead_out: Option<Shape>,
    pub order: usize,
    pub error: String,
}

impl Pass {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && self.wire.is_some()
    }

    /// Everything this pass draws, leads included, in cutting order.
    pub fn edges(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        out.extend(self.lead_in.clone());
        if let Some(w) = &self.wire {
            out.extend(ordered_edges(w));
        }
        out.extend(self.lead_out.clone());
        out
    }

    pub fn summary(&self) -> String {
        if !self.error.is_empty() {
            return self.error.clone();
        }
        let label = if self.label.is_empty() {
            &self.key
        } else {
            &self.label
        };
        let side = if self.side == OUTSIDE {
            "outside"
        } else if self.side == INSIDE {
            "inside"
        } else {
            &self.side
        };
        format!("{label}, cut {side}")
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolpathReport {
    pub passes: Vec<Pass>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ToolpathReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && self.passes.iter().all(Pass::ok)
    }

    pub fn cuts(&self) -> Vec<&Pass> {
        self.passes.iter().filter(|p| p.ok()).collect()
    }

    pub fn message(&self) -> String {
        if let Some(first) = self.errors.first() {
            return format!("{} problem(s) - {first}", self.errors.len());
        }
        if let Some(first) = self.warnings.first() {
            return first.clone();
        }
        if self.passes.is_empty() {
            return "Nothing to cut yet - add a part to the sheet".to_owned();
        }
        format!("{} cut(s) ready", self.cuts().len())
    }
}

// ------------------------------------------------------------------ wire helpers

/// The wire's edges in the order it is traversed, not topology order.
pub fn ordered_edges(wire: &Shape) -> Vec<Shape> {
    let edges = sf_kernel::wire_edges(wire);
    if edges.is_empty() {
        return wire.edges().unwrap_or_default();
    }
    edges
}

fn wires_of(shape: &Shape) -> Vec<Shape> {
    if shape.is_null() {
        return vec![];
    }
    if shape.kind() == Some(Kind::Wire) {
        return vec![shape.clone()];
    }
    shape.subs(Kind::Wire).unwrap_or_default()
}

/// Where a pass begins, and which way it sets off.
fn start_of(wire: &Shape) -> Option<([f64; 2], [f64; 2])> {
    let edges = ordered_edges(wire);
    let (point, direction) = sf_kernel::edge_start(edges.first()?)?;
    let length = direction[0].hypot(direction[1]);
    if length < 1e-12 {
        return None;
    }
    Some((
        [point[0], point[1]],
        [direction[0] / length, direction[1] / length],
    ))
}

fn segment(a: [f64; 2], b: [f64; 2]) -> Option<Shape> {
    if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
        return None;
    }
    sf_kernel::line_edge([a[0], a[1], 0.0], [b[0], b[1], 0.0]).ok()
}

// ------------------------------------------------------------------ offsetting

/// Offset a closed planar wire by `distance`, outward or inward. The offset wire, or the reason
/// it could not be done.
pub fn offset_wire(wire: &Shape, distance: f64, outward: bool) -> Result<Shape, String> {
    if distance <= 1e-9 {
        return Ok(wire.clone());
    }
    let original = wire_area(wire);
    // (value, wire, area)
    let mut best: Option<(f64, Shape, f64)> = None;
    for value in [distance, -distance] {
        let Ok(result) = sf_kernel::offset_wire(wire, value) else {
            continue;
        };
        let candidates = wires_of(&result);
        // a concave inward offset can split into several loops; the biggest is the one that
        // still describes the opening
        let Some(candidate) = candidates.iter().map(|w| (w, wire_area(w))).fold(
            None,
            |best: Option<(&Shape, f64)>, (w, a)| match best {
                Some((_, ba)) if a <= ba => best,
                _ => Some((w, a)),
            },
        ) else {
            continue;
        };
        let (candidate, area) = candidate;
        let grew = area > original;
        if grew != outward {
            continue;
        }
        if best.as_ref().is_none_or(|(_, _, b)| (area > *b) == outward) {
            best = Some((value, candidate.clone(), area));
        }
    }
    let Some((_, wire, area)) = best else {
        return Err(format!(
            "the tool does not fit - offsetting {} by {} mm leaves nothing to cut",
            if outward { "outward" } else { "inward" },
            g3(distance)
        ));
    };
    if area < COLLAPSE_AREA {
        return Err(format!(
            "this opening closes up completely at {} mm offset",
            g3(distance)
        ));
    }
    Ok(wire)
}

/// Tangential lead in and lead out at the start of a closed pass.
pub fn lead_edges(wire: &Shape, length: f64) -> (Option<Shape>, Option<Shape>) {
    if length <= 1e-9 {
        return (None, None);
    }
    let Some(([px, py], [tx, ty])) = start_of(wire) else {
        return (None, None);
    };
    let before = [px - tx * length, py - ty * length];
    let after = [px + tx * length, py + ty * length];
    (segment(before, [px, py]), segment([px, py], after))
}

// ------------------------------------------------------------------ generation

/// Turn placed profiles into an ordered, checked list of cuts.
pub fn generate(jobs: &[Job], tool: &Tool, stock: &Sheet, lead_length: f64) -> ToolpathReport {
    let mut report = ToolpathReport::default();
    let mut order = 0;
    for job in jobs {
        let Some(profile) = &job.profile else {
            continue;
        };
        check_thickness(job, profile, stock, &mut report);

        // holes before the outline, or the part drops out of the sheet with its holes still uncut
        let mut loops: Vec<&Loop> = profile.loops.iter().collect();
        loops.sort_by(|a, b| {
            a.outer
                .cmp(&b.outer)
                .then_with(|| same_size_first(a.area, b.area))
        });
        for l in loops {
            order += 1;
            let side = job.side_for(l);
            let mut cut = Pass {
                part_id: job.part_id,
                part_name: job.name.clone(),
                key: l.key.clone(),
                label: l.label(),
                side: side.clone(),
                outer: l.outer,
                wire: None,
                lead_in: None,
                lead_out: None,
                order,
                error: String::new(),
            };
            let Ok(placed) = place(&l.wire, job.position, job.rotation, job.mirror) else {
                cut.error = "the part could not be put on the sheet".to_owned();
                report.passes.push(cut);
                continue;
            };
            // the epsilon is for the bounding box's own gap, not slop: a 6 mm hole measures
            // 6.0000002 and a 6 mm cutter still will not go in, and saying which tool is too big
            // beats a generic "offset failed" from the kernel
            if side == INSIDE && l.width <= tool.diameter + 1e-3 {
                cut.error = format!(
                    "{:.2} mm across is narrower than the {} mm tool",
                    l.width,
                    g3(tool.diameter)
                );
                report.passes.push(cut);
                continue;
            }
            match offset_wire(&placed, tool.radius(), side == OUTSIDE) {
                Err(problem) => cut.error = problem,
                Ok(offset) => {
                    let (lead_in, lead_out) = lead_edges(&offset, lead_length);
                    cut.lead_in = lead_in;
                    cut.lead_out = lead_out;
                    cut.wire = Some(offset);
                }
            }
            report.passes.push(cut);
        }
    }
    check_sheet(&mut report, stock);
    check_overlaps(&mut report);
    for cut in &report.passes {
        if !cut.error.is_empty() {
            let who = if cut.part_name.is_empty() {
                &cut.label
            } else {
                &cut.part_name
            };
            report.errors.push(format!("{who}: {}", cut.error));
        }
    }
    report
}

fn check_thickness(job: &Job, profile: &Profile, stock: &Sheet, report: &mut ToolpathReport) {
    let thickness = profile.thickness;
    if thickness <= 0.0 || stock.thickness <= 0.0 {
        return;
    }
    if (thickness - stock.thickness).abs() > 0.05_f64.max(stock.thickness * 0.02) {
        report.warnings.push(format!(
            "{} is {:.2} mm thick but the sheet is {:.2} mm - check the stock",
            job.name, thickness, stock.thickness
        ));
    }
}

/// Nothing may run outside the clamped area, or off the stock entirely.
fn check_sheet(report: &mut ToolpathReport, stock: &Sheet) {
    let (x0, y0, x1, y1) = stock.inner();
    for cut in &mut report.passes {
        if !cut.outer || !cut.error.is_empty() {
            continue;
        }
        let Some(wire) = &cut.wire else { continue };
        let (bx0, by0, bx1, by1) = wire_bbox(wire);
        if (bx1 - bx0) > (x1 - x0) || (by1 - by0) > (y1 - y0) {
            cut.error = format!(
                "{:.0} x {:.0} mm does not fit the {:.0} x {:.0} mm sheet",
                bx1 - bx0,
                by1 - by0,
                stock.width,
                stock.height
            );
            continue;
        }
        if bx0 < x0 - 1e-6 || by0 < y0 - 1e-6 || bx1 > x1 + 1e-6 || by1 > y1 + 1e-6 {
            cut.error = format!(
                "this part hangs over the sheet edge, or into the {:.0} mm clamp margin",
                stock.margin
            );
        }
    }
}

/// Two parts whose toolpaths touch would cut into each other.
fn check_overlaps(report: &mut ToolpathReport) {
    let outers: Vec<usize> = (0..report.passes.len())
        .filter(|&i| {
            let c = &report.passes[i];
            c.outer && c.wire.is_some() && c.error.is_empty()
        })
        .collect();
    let boxes: Vec<_> = outers
        .iter()
        .map(|&i| wire_bbox(report.passes[i].wire.as_ref().expect("filtered")))
        .collect();
    for i in 0..outers.len() {
        for j in i + 1..outers.len() {
            let (a, b) = (boxes[i], boxes[j]);
            if a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1 {
                continue; // bounding boxes miss entirely
            }
            let (ci, cj) = (outers[i], outers[j]);
            let really = really_overlaps(
                report.passes[ci].wire.as_ref().expect("filtered"),
                report.passes[cj].wire.as_ref().expect("filtered"),
            );
            if !really {
                continue;
            }
            let name = |k: usize, other: &str| {
                let n = &report.passes[k].part_name;
                if n.is_empty() {
                    other.to_owned()
                } else {
                    n.clone()
                }
            };
            let message = format!(
                "{} and {} overlap once the tool offset is applied",
                name(ci, "a part"),
                name(cj, "another part")
            );
            for k in [ci, cj] {
                if report.passes[k].error.is_empty() {
                    report.passes[k].error = message.clone();
                }
            }
        }
    }
}

/// Bounding boxes can touch when rotated parts do not; this is the truth.
fn really_overlaps(a: &Shape, b: &Shape) -> bool {
    let (Ok(fa), Ok(fb)) = (sf_kernel::face_of_wire(a), sf_kernel::face_of_wire(b)) else {
        return true; // cannot prove they are clear, so say they are not
    };
    sf_kernel::shared_area(&fa, &fb) > OVERLAP_AREA
}

#[allow(dead_code)]
const _: &str = OUTER_KEY;

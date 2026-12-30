//! How one view fills what a section cuts and draws its thin edges: the hatch pattern turned to
//! an angle and spread by a scale, a pattern of its own for each separate cut region (one part of
//! an assembly cut through, or one piece of a part), and whether tangent edges and cosmetic threads
//! are drawn and how.
//!
//! The settings live on the view (kept under `VIEW_STYLE` among the view's other keys), so an old
//! drawing reads as it always did: no angle, scale 1, no tangent edges and threads shown. The
//! lines are worked out here once, for the screen, the PDF and the DXF alike.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::cutparts::for_slot;
use crate::hatch::{Hatch, Point, Segment, hatch_lines, hatch_patterns};
use crate::model::View;
use crate::projection::{CUT, CutPart, Projection};

/// The key of the view's settings among its other keys.
pub const VIEW_STYLE: &str = "view_style";

/// How tangent (smooth) edges are drawn: not at all (the default, as drawings always were), with
/// the thin pen, with the pen of a seen edge, or thin and dashed.
pub const TANGENT_MODES: &[&str] = &["off", "thin", "shown", "dashed"];

/// How hidden edges are drawn: not at all, or dashed (`inherit` takes the sheet's choice).
pub const HIDDEN_MODES: &[&str] = &["off", "dashed", "inherit"];

/// The smallest and largest scale a pattern's spacing may be multiplied by.
pub const SCALE_RANGE: (f64, f64) = (0.1, 20.0);

/// The patterns beyond the material ones: the inch-drawing general pattern (lines at 45 degrees,
/// 1/8 inch apart), its crossed form, a plain cross-hatch, and dots laid on a 45 degree grid.
pub fn more_patterns() -> IndexMap<String, Hatch> {
    let mut m = IndexMap::new();
    m.insert(
        "ansi31".to_owned(),
        Hatch::new("ANSI31 (iron, general)", &[45.0], 3.175, false),
    );
    m.insert(
        "ansi37".to_owned(),
        Hatch::new("ANSI37 (lead, crossed)", &[45.0, 135.0], 3.175, false),
    );
    m.insert(
        "cross".to_owned(),
        Hatch::new("Cross-hatch", &[45.0, 135.0], 2.5, false),
    );
    let mut dots = Hatch::new("Dots", &[45.0], 2.0, false);
    dots.extra.insert("dots".into(), json!(true));
    m.insert("dots".to_owned(), dots);
    m
}

/// Every pattern a view may ask for, the material ones first.
pub fn all_patterns() -> IndexMap<String, Hatch> {
    let mut m = hatch_patterns();
    m.extend(more_patterns());
    m
}

/// The pattern called `key`, if there is one.
pub fn pattern(key: &str) -> Option<Hatch> {
    all_patterns().shift_remove(key)
}

/// Whether a pattern is laid as dots rather than lines.
pub fn is_dots(h: &Hatch) -> bool {
    h.extra
        .get("dots")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// A pattern turned so its first run of lines lies at `angle` (degrees anticlockwise from the
/// paper's horizontal; the other runs keep their angle to the first, so a cross-hatch stays
/// crossed) and with its spacing multiplied by `scale`.
pub fn adjusted(base: &Hatch, angle: Option<f64>, scale: f64) -> Hatch {
    let mut h = base.clone();
    if let (Some(a), Some(first)) = (angle, base.angles.first()) {
        let turn = a - first;
        h.angles = base.angles.iter().map(|x| x + turn).collect();
    }
    if scale.is_finite() && scale > 0.0 {
        h.spacing = base.spacing * scale;
    }
    h
}

/// One fill: which pattern ("" for the view's own), turned to which angle (none: the pattern's),
/// spread by which scale.
#[derive(Debug, Clone, PartialEq)]
pub struct FillStyle {
    pub pattern: String,
    pub angle: Option<f64>,
    pub scale: f64,
}

impl Default for FillStyle {
    fn default() -> FillStyle {
        FillStyle {
            pattern: String::new(),
            angle: None,
            scale: 1.0,
        }
    }
}

impl FillStyle {
    pub fn from_json(v: &Value) -> FillStyle {
        FillStyle {
            pattern: v
                .get("pattern")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            angle: v.get("angle").and_then(Value::as_f64),
            scale: v
                .get("scale")
                .and_then(Value::as_f64)
                .filter(|s| s.is_finite() && *s > 0.0)
                .unwrap_or(1.0),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"pattern": self.pattern, "angle": self.angle, "scale": self.scale})
    }
}

/// The settings of one view.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewStyle {
    /// The angle and scale of the view's fill (its pattern is the view's `hatch_pattern`).
    pub fill: FillStyle,
    /// A fill of its own for a cut region, by the region's number (see `regions`); a blank
    /// entry keeps the view's.
    pub regions: Vec<FillStyle>,
    /// Neighbouring regions hatched differently on their own: every second one turned a quarter,
    /// every third and fourth closer.
    pub alternate: bool,
    /// The parts of an assembly all hatched the same (else each its own way, see
    /// `crate::cutparts`).
    pub same: bool,
    /// A fill of its own for a part of an assembly (or a sub-assembly), by its key.
    pub parts: IndexMap<String, FillStyle>,
    /// One of `TANGENT_MODES`.
    pub tangent: String,
    /// Whether cosmetic threads are drawn.
    pub threads: bool,
}

impl Default for ViewStyle {
    fn default() -> ViewStyle {
        ViewStyle {
            fill: FillStyle::default(),
            regions: Vec::new(),
            alternate: false,
            same: false,
            parts: IndexMap::new(),
            tangent: "off".to_owned(),
            threads: true,
        }
    }
}

impl ViewStyle {
    /// The settings kept on a view (the defaults when it has none).
    pub fn of(view: &View) -> ViewStyle {
        let Some(v) = view.extra.get(VIEW_STYLE) else {
            return ViewStyle::default();
        };
        let d = ViewStyle::default();
        let tangent = v
            .get("tangent")
            .and_then(Value::as_str)
            .filter(|t| TANGENT_MODES.contains(t))
            .unwrap_or("off")
            .to_owned();
        ViewStyle {
            fill: v.get("fill").map(FillStyle::from_json).unwrap_or_default(),
            regions: v
                .get("regions")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(FillStyle::from_json).collect())
                .unwrap_or_default(),
            alternate: v
                .get("alternate")
                .and_then(Value::as_bool)
                .unwrap_or(d.alternate),
            same: v.get("same").and_then(Value::as_bool).unwrap_or(d.same),
            parts: v
                .get("parts")
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .map(|(k, f)| (k.clone(), FillStyle::from_json(f)))
                        .collect()
                })
                .unwrap_or_default(),
            tangent,
            threads: v
                .get("threads")
                .and_then(Value::as_bool)
                .unwrap_or(d.threads),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("fill".into(), self.fill.to_json());
        m.insert(
            "regions".into(),
            Value::Array(self.regions.iter().map(FillStyle::to_json).collect()),
        );
        m.insert("alternate".into(), json!(self.alternate));
        // (written only when chosen, so every other drawing is the file it always was)
        if self.same {
            m.insert("same".into(), json!(true));
        }
        if !self.parts.is_empty() {
            m.insert(
                "parts".into(),
                Value::Object(
                    self.parts
                        .iter()
                        .map(|(k, f)| (k.clone(), f.to_json()))
                        .collect(),
                ),
            );
        }
        m.insert("tangent".into(), json!(self.tangent));
        m.insert("threads".into(), json!(self.threads));
        Value::Object(m)
    }

    /// The style tangent edges are drawn with, and whether dashed. (With `off` a view's lines are
    /// made without them, see `wants_tangents`; any that a view has are drawn thin.)
    pub fn tangent_pen(&self) -> (&'static str, bool) {
        match self.tangent.as_str() {
            "shown" => ("visible", false),
            "dashed" => ("smooth", true),
            _ => ("smooth", false),
        }
    }

    /// Whether the view draws its cosmetic threads.
    pub fn draws_threads(&self) -> bool {
        self.threads
    }

    /// Keep these settings on the view (the defaults take the key off, so the file stays as it was).
    pub fn put_on(&self, view: &mut View) {
        if *self == ViewStyle::default() {
            view.extra.remove(VIEW_STYLE);
        } else {
            view.extra.insert(VIEW_STYLE.to_owned(), self.to_json());
        }
    }
}

/// Whether the view's lines must be made with its tangent edges (only when they are drawn).
pub fn wants_tangents(view: &View) -> bool {
    ViewStyle::of(view).tangent != "off"
}

fn signed_area(l: &[Point]) -> f64 {
    let n = l.len();
    (0..n)
        .map(|i| {
            let (a, b) = (l[i], l[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

fn inside(p: Point, l: &[Point]) -> bool {
    let n = l.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (l[i], l[(i + 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            c = !c;
        }
    }
    c
}

/// A point just inside a loop: off the middle of its longest side, towards its inside.
fn probe(l: &[Point]) -> Point {
    let n = l.len();
    let (mut best, mut len) = (0, -1.0);
    for i in 0..n {
        let (a, b) = (l[i], l[(i + 1) % n]);
        let d = (b.0 - a.0).hypot(b.1 - a.1);
        if d > len {
            (best, len) = (i, d);
        }
    }
    let (a, b) = (l[best], l[(best + 1) % n]);
    let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    if len <= 0.0 {
        return m;
    }
    // anticlockwise, the inside is on the left of a side
    let s = if signed_area(l) >= 0.0 { 1.0 } else { -1.0 };
    let (nx, ny) = (-(b.1 - a.1) / len * s, (b.0 - a.0) / len * s);
    let step = (len * 1e-3).min(1e-3);
    (m.0 + nx * step, m.1 + ny * step)
}

fn closed(l: &[Point]) -> Vec<Point> {
    let mut p = l.to_vec();
    if p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    p
}

/// The separate regions a set of cut loops makes: each an outer loop with the holes straight
/// inside it. A loop inside an odd number of others is a hole; it belongs to the smallest outer
/// loop round it. The regions are numbered from the left of the paper to the right (by the middle
/// of their box), and from the bottom up where two stand above each other.
pub fn regions(loops: &[Vec<Point>]) -> Vec<Vec<Vec<Point>>> {
    let mut found = placed_regions(loops);
    found.sort_by(|a, b| left_to_right(a.0, b.0));
    found.into_iter().map(|(_, r)| r).collect()
}

/// The order regions are numbered in, by the middles of their boxes.
fn left_to_right(a: Point, b: Point) -> std::cmp::Ordering {
    let dx = a.0 - b.0;
    if dx.abs() > 1e-6 {
        dx.total_cmp(&0.0)
    } else {
        a.1.total_cmp(&b.1)
    }
}

/// The regions as they come, each with the middle of its box.
fn placed_regions(loops: &[Vec<Point>]) -> Vec<(Point, Vec<Vec<Point>>)> {
    let loops: Vec<Vec<Point>> = loops
        .iter()
        .map(|l| closed(l))
        .filter(|l| l.len() >= 3)
        .collect();
    let probes: Vec<Point> = loops.iter().map(|l| probe(l)).collect();
    let around: Vec<Vec<usize>> = (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|&j| j != i && inside(probes[i], &loops[j]))
                .collect()
        })
        .collect();
    let area: Vec<f64> = loops.iter().map(|l| signed_area(l).abs()).collect();
    let outer: Vec<usize> = (0..loops.len())
        .filter(|&i| around[i].len().is_multiple_of(2))
        .collect();
    let mut out: Vec<(Point, Vec<Vec<Point>>)> = outer
        .iter()
        .map(|&i| {
            let l = &loops[i];
            let (x0, x1) = l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
                (a.0.min(p.0), a.1.max(p.0))
            });
            let (y0, y1) = l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
                (a.0.min(p.1), a.1.max(p.1))
            });
            (((x0 + x1) / 2.0, (y0 + y1) / 2.0), vec![l.clone()])
        })
        .collect();
    for h in (0..loops.len()).filter(|i| around[*i].len() % 2 == 1) {
        let parent = around[h]
            .iter()
            .copied()
            .filter(|j| around[*j].len() + 1 == around[h].len())
            .min_by(|a, b| area[*a].total_cmp(&area[*b]));
        if let Some(p) = parent
            && let Some(k) = outer.iter().position(|&o| o == p)
        {
            out[k].1.push(loops[h].clone());
        }
    }
    out
}

/// Points laid on the lines of a pattern, one every `spacing` along each line, anchored on the
/// view's origin like the lines themselves.
pub fn dot_points(loops: &[Vec<Point>], pattern: &Hatch) -> Vec<Point> {
    let spacing = pattern.spacing.max(0.3);
    let mut out = Vec::new();
    for (a, b) in hatch_lines(loops, pattern) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-9 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (s0, s1) = (a.0 * ux + a.1 * uy, b.0 * ux + b.1 * uy);
        let mut k = (s0 / spacing).ceil() as i64;
        while (k as f64) * spacing <= s1 + 1e-9 {
            let t = k as f64 * spacing - s0;
            out.push((a.0 + ux * t, a.1 + uy * t));
            k += 1;
        }
    }
    out
}

/// What fills one cut region.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegionFill {
    /// The pattern's key.
    pub key: String,
    /// The pattern as it is laid here (turned and spread).
    pub pattern: Option<Hatch>,
    pub lines: Vec<Segment>,
    pub dots: Vec<Point>,
    /// The loops to paint solid (a thin part).
    pub solid: Vec<Vec<Point>>,
    /// The part of an assembly the region is cut from ("" when parts are not told apart).
    pub part: String,
}

/// The pattern a region is filled with, and its key. What a person chose for the region or for the
/// part it is cut from is taken as it is; the rest are told apart.
fn region_pattern(
    view_key: &str,
    style: &ViewStyle,
    index: usize,
    part: Option<&CutPart>,
) -> (String, Option<Hatch>) {
    let own = style
        .regions
        .get(index)
        .filter(|r| **r != FillStyle::default())
        .or_else(|| part.and_then(|p| part_fill(&style.parts, &p.key)));
    let chosen = own.is_some();
    let own = own.cloned().unwrap_or_default();
    let key = if own.pattern.is_empty() {
        view_key.to_owned()
    } else {
        own.pattern.clone()
    };
    let Some(base) = pattern(&key) else {
        return (key, None);
    };
    let mut angle = own.angle.or(style.fill.angle);
    let mut scale = own.scale * style.fill.scale;
    if style.alternate && !chosen {
        let first = angle
            .or_else(|| base.angles.first().copied())
            .unwrap_or(45.0);
        if index % 2 == 1 {
            angle = Some(first + 90.0);
        }
        if (index / 2) % 2 == 1 {
            scale *= 0.6;
        }
    }
    let laid = adjusted(&base, angle, scale);
    let laid = match part {
        Some(p) if !chosen && !style.alternate && !style.same => for_slot(&laid, p.slot),
        _ => laid,
    };
    (key, Some(laid))
}

/// The fill a person gave a part, or else the nearest sub-assembly it is in.
fn part_fill<'a>(fills: &'a IndexMap<String, FillStyle>, key: &str) -> Option<&'a FillStyle> {
    let mut key = key;
    loop {
        if let Some(f) = fills.get(key) {
            return Some(f);
        }
        key = key.rsplit_once('/')?.0;
    }
}

/// The key of the pattern a view fills its cut faces with: its own choice, else what the model's
/// material asked for when it was drawn, else steel.
pub fn view_key(view: &View, projection: &Projection) -> String {
    if !view.hatch_pattern.is_empty() {
        view.hatch_pattern.clone()
    } else if projection.hatch.is_empty() {
        "steel".to_owned()
    } else {
        projection.hatch.clone()
    }
}

/// A region as it is found: where it is, its loops, and the part it is cut out of.
type Found<'a> = (Point, Vec<Vec<Point>>, Option<&'a CutPart>);

/// How each cut region of a view is filled, in the view's own millimetres.
pub fn fills(view: &View, projection: &Projection) -> Vec<RegionFill> {
    let loops: Vec<Vec<Point>> = projection
        .of_kind(CUT)
        .iter()
        .map(|l| l.points.clone())
        .collect();
    if loops.is_empty() {
        return Vec::new();
    }
    let style = ViewStyle::of(view);
    let key = view_key(view, projection);
    // the loops of each part make their own regions: a shaft in its bore is no hole in anything
    let told = !projection.parts.is_empty() && projection.cut_of.len() == loops.len();
    let mut found: Vec<Found> = Vec::new();
    if told {
        for (n, part) in projection.parts.iter().enumerate() {
            let own: Vec<Vec<Point>> = loops
                .iter()
                .zip(&projection.cut_of)
                .filter(|(_, owner)| **owner == n)
                .map(|(l, _)| l.clone())
                .collect();
            let own = placed_regions(&own);
            found.extend(own.into_iter().map(|(at, r)| (at, r, Some(part))));
        }
    } else {
        let all = placed_regions(&loops);
        found.extend(all.into_iter().map(|(at, r)| (at, r, None)));
    }
    found.sort_by(|a, b| left_to_right(a.0, b.0));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (_, region, part))| {
            let (key, pattern) = region_pattern(&key, &style, i, part);
            let mut f = RegionFill {
                key,
                pattern: pattern.clone(),
                part: part.map(|p| p.name.clone()).unwrap_or_default(),
                ..RegionFill::default()
            };
            if let Some(p) = pattern {
                if p.solid {
                    f.solid = region;
                } else if is_dots(&p) {
                    f.dots = dot_points(&region, &p);
                } else {
                    f.lines = hatch_lines(&region, &p);
                }
            }
            f
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64, c: Point) -> Vec<Point> {
        vec![
            (c.0 - s / 2.0, c.1 - s / 2.0),
            (c.0 + s / 2.0, c.1 - s / 2.0),
            (c.0 + s / 2.0, c.1 + s / 2.0),
            (c.0 - s / 2.0, c.1 + s / 2.0),
        ]
    }

    #[test]
    fn two_blocks_side_by_side_and_a_ring_make_three_regions_in_order() {
        let mut ring_hole = square(4.0, (30.0, 0.0));
        ring_hole.reverse();
        let r = regions(&[
            square(10.0, (30.0, 0.0)),
            square(10.0, (0.0, 0.0)),
            ring_hole,
            // touching the first block along a side
            square(10.0, (10.0, 0.0)),
        ]);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].len(), 1);
        assert_eq!(r[2].len(), 2, "the ring keeps its hole");
        assert!((r[1][0][0].0 - 5.0).abs() < 1e-9);
    }

    #[test]
    fn an_adjusted_cross_hatch_stays_crossed() {
        let h = adjusted(&pattern("cross").unwrap(), Some(30.0), 2.0);
        assert_eq!(h.angles, vec![30.0, 120.0]);
        assert!((h.spacing - 5.0).abs() < 1e-12);
    }
}

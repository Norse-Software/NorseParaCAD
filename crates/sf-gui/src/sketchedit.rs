//! Editing a sketch: what the window knows of it (read from `sketch.info`), where things are under
//! the pointer, what a tool draws from its clicks, and which constraint a selection allows. All
//! of it is plain data and arithmetic; the commands that change the sketch are the session's, so
//! a sketch drawn here is the same sketch as one drawn by an agent.

use serde_json::{Value, json};

pub type V2 = [f64; 2];

#[derive(Debug, Clone, PartialEq)]
pub struct SPoint {
    pub id: u64,
    pub at: V2,
    pub fixed: bool,
    pub origin: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SEntity {
    pub id: u64,
    /// `line`, `circle`, `arc` or `spline`.
    pub kind: String,
    pub points: Vec<u64>,
    pub construction: bool,
    pub radius: f64,
    /// Arcs, counter-clockwise from start to end, in degrees.
    pub start_deg: f64,
    pub end_deg: f64,
    /// Ellipses and elliptic arcs: the semi-axes, and the turn of the major axis, in degrees.
    /// (`start_deg` and `end_deg` are then the parametric angles.)
    pub major: f64,
    pub minor: f64,
    pub rotation_deg: f64,
    /// A text: how it is set, and the loops of its letters.
    pub text: Option<STextInfo>,
    /// A parabola or hyperbola: the curve cut fine, as `sketch.info` gives it.
    pub curve: Vec<V2>,
}

/// A text of the sketch as `sketch.info` tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct STextInfo {
    pub string: String,
    pub height: f64,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    /// The closed loops of the letters (outlines and holes), in sketch mm.
    pub loops: Vec<Vec<V2>>,
}

/// A picture under the sketch as `sketch.info` tells it (the pixels come with `sketch.underlay_data`).
#[derive(Debug, Clone, PartialEq)]
pub struct SUnderlay {
    pub id: u64,
    pub name: String,
    /// The lower left corner, in sketch mm.
    pub corner: V2,
    pub width: f64,
    pub height: f64,
    pub opacity: f64,
    pub visible: bool,
    /// A fingerprint of the picture's bytes.
    pub rev: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SCons {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub entities: Vec<u64>,
    pub driving: bool,
    pub conflicting: bool,
    /// Dimensions only.
    pub name: String,
    pub value: f64,
    pub expression: String,
    /// A short sentence about what the constraint is (`d2: distance 25 mm (point 4 and point 7)`).
    pub description: String,
    /// An angle dimension: which of the four corners of the two lines it measures (0 to 3).
    pub quadrant: Option<u8>,
    /// Where the number was put, from the middle of what it measures.
    pub label: Option<V2>,
}

impl SCons {
    pub fn is_dimension(&self) -> bool {
        !self.name.is_empty()
    }
}

/// How far geometry (or the whole sketch, in the badge) is held by its constraints. The canvas
/// draws each in its own colour (`sketchui::held_colour`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Free to move or change size: under-constrained.
    Free,
    /// Held: fully constrained.
    Held,
    /// Held by constraints that conflict or repeat each other: over-constrained.
    Over,
    /// Nothing drawn yet (the badge only).
    Empty,
}

/// A sketch as `sketch.info` tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchView {
    pub feature: i64,
    pub name: String,
    pub plane_name: String,
    pub origin: [f64; 3],
    pub normal: [f64; 3],
    pub xdir: [f64; 3],
    pub points: Vec<SPoint>,
    pub entities: Vec<SEntity>,
    pub constraints: Vec<SCons>,
    pub dof: usize,
    pub fully: bool,
    pub solved: bool,
    pub message: String,
    pub conflicting: Vec<u64>,
    /// The constraints that cannot all hold, each with a sentence about it.
    pub conflicts: Vec<Conflict>,
    /// The points the constraints still leave loose (the session's `free_points`).
    pub free_points: std::collections::BTreeSet<u64>,
    /// The circles, arcs and ellipses whose radius is still loose (`free_radii`).
    pub free_radii: std::collections::BTreeSet<u64>,
    pub regions: Option<usize>,
    /// Pictures under the sketch.
    pub underlays: Vec<SUnderlay>,
    /// The driving constraints that repeat what the others hold (the sketch solves; any one of
    /// them could go). Only `sketch.info` says it.
    pub redundant: Vec<Conflict>,
    /// The loose ends of the outline, with the gap to the nearest other one.
    pub open_ends: Vec<SOpenEnd>,
}

/// One of the constraints that conflict, as the solver names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub constraint: u64,
    pub name: String,
    pub description: String,
}

/// A loose end of the outline, as `sketch.info` tells it (`open_ends`).
#[derive(Debug, Clone, PartialEq)]
pub struct SOpenEnd {
    pub point: u64,
    pub curve: u64,
    pub at: V2,
    /// How far the nearest other loose end is, and which point that is.
    pub gap: Option<f64>,
    pub nearest: Option<u64>,
}

fn v2(v: &Value) -> Option<V2> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

fn v3(v: &Value) -> [f64; 3] {
    let at = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    [at(0), at(1), at(2)]
}

/// The constraints of a list the solver gives (`conflicts`, `redundant`).
fn conflicts(v: &Value) -> Vec<Conflict> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    Some(Conflict {
                        constraint: c["constraint"].as_u64()?,
                        name: c["name"].as_str().unwrap_or("").to_owned(),
                        description: c["description"].as_str().unwrap_or("").to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn ids(v: &Value) -> Vec<u64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

impl SketchView {
    /// From the `result` of `sketch.info`.
    pub fn from_info(r: &Value) -> Option<SketchView> {
        let feature = r.get("sketch")?.as_i64()?;
        let plane = r.get("plane")?;
        let points = r
            .get("points")?
            .as_array()?
            .iter()
            .filter_map(|p| {
                Some(SPoint {
                    id: p.get("id")?.as_u64()?,
                    at: v2(p.get("at")?)?,
                    fixed: p["fixed"].as_bool().unwrap_or(false),
                    origin: p["origin"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        let entities = r
            .get("entities")?
            .as_array()?
            .iter()
            .filter_map(|e| {
                Some(SEntity {
                    id: e.get("id")?.as_u64()?,
                    kind: e.get("kind")?.as_str()?.to_owned(),
                    points: ids(&e["points"]),
                    construction: e["construction"].as_bool().unwrap_or(false),
                    radius: e["radius"].as_f64().unwrap_or(0.0),
                    start_deg: e["start_deg"].as_f64().unwrap_or(0.0),
                    end_deg: e["end_deg"].as_f64().unwrap_or(0.0),
                    major: e["major_radius"].as_f64().unwrap_or(0.0),
                    minor: e["minor_radius"].as_f64().unwrap_or(0.0),
                    rotation_deg: e["rotation_deg"].as_f64().unwrap_or(0.0),
                    text: e["text"].as_str().map(|t| STextInfo {
                        string: t.to_owned(),
                        height: e["height"].as_f64().unwrap_or(0.0),
                        font: e["font"].as_str().unwrap_or("").to_owned(),
                        bold: e["bold"].as_bool().unwrap_or(false),
                        italic: e["italic"].as_bool().unwrap_or(false),
                        loops: e["loops"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|l| {
                                        l.as_array()
                                            .map(|l| l.iter().filter_map(v2).collect())
                                            .unwrap_or_default()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }),
                    curve: e["samples"]
                        .as_array()
                        .map(|a| a.iter().filter_map(v2).collect())
                        .unwrap_or_default(),
                })
            })
            .collect();
        let constraints = r
            .get("constraints")?
            .as_array()?
            .iter()
            .filter_map(|c| {
                Some(SCons {
                    id: c.get("id")?.as_u64()?,
                    kind: c.get("kind")?.as_str()?.to_owned(),
                    points: ids(&c["points"]),
                    entities: ids(&c["entities"]),
                    driving: c["driving"].as_bool().unwrap_or(true),
                    conflicting: c["conflicting"].as_bool().unwrap_or(false),
                    name: c["name"].as_str().unwrap_or("").to_owned(),
                    value: c["value"].as_f64().unwrap_or(0.0),
                    expression: c["expression"].as_str().unwrap_or("").to_owned(),
                    description: c["description"].as_str().unwrap_or("").to_owned(),
                    label: c["label"]
                        .as_array()
                        .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])),
                    quadrant: c["quadrant"].as_u64().and_then(|q| u8::try_from(q).ok()),
                })
            })
            .collect();
        let st = r.get("status")?;
        Some(SketchView {
            feature,
            name: r["name"].as_str().unwrap_or("").to_owned(),
            plane_name: plane["name"].as_str().unwrap_or("").to_owned(),
            origin: v3(&plane["origin"]),
            normal: v3(&plane["normal"]),
            xdir: v3(&plane["x_direction"]),
            points,
            entities,
            constraints,
            dof: st["degrees_of_freedom"].as_u64().unwrap_or(0) as usize,
            fully: st["fully_constrained"].as_bool().unwrap_or(false),
            solved: st["solved"].as_bool().unwrap_or(true),
            message: st["message"].as_str().unwrap_or("").to_owned(),
            conflicting: ids(&st["conflicting_constraints"]),
            conflicts: conflicts(&st["conflicts"]),
            redundant: conflicts(&st["redundant"]),
            open_ends: r["open_ends"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|e| {
                            Some(SOpenEnd {
                                point: e.get("point")?.as_u64()?,
                                curve: e["curve"].as_u64().unwrap_or(0),
                                at: v2(e.get("at")?)?,
                                gap: e["gap"].as_f64(),
                                nearest: e["nearest"].as_u64(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            free_points: ids(&st["free_points"]).into_iter().collect(),
            free_radii: ids(&st["free_radii"]).into_iter().collect(),
            regions: r["closed_regions"].as_u64().map(|n| n as usize),
            underlays: r["underlays"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|u| {
                            Some(SUnderlay {
                                id: u.get("id")?.as_u64()?,
                                name: u["name"].as_str().unwrap_or("").to_owned(),
                                corner: v2(&u["corner"])?,
                                width: u["width"].as_f64()?,
                                height: u["height"].as_f64()?,
                                opacity: u["opacity"].as_f64().unwrap_or(0.5),
                                visible: u["visible"].as_bool().unwrap_or(true),
                                rev: u["rev"].as_u64().unwrap_or(0),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub fn point(&self, id: u64) -> Option<&SPoint> {
        self.points.iter().find(|p| p.id == id)
    }

    /// Whether the constraints still leave this curve free to change: one of its points is loose,
    /// or its radius is (a line with both ends held is held; a circle needs its centre and its
    /// radius held). Only meaningful when the sketch was solved.
    pub fn entity_free(&self, e: &SEntity) -> bool {
        e.points.iter().any(|p| self.free_points.contains(p))
            || (sf_sketch::has_radius(&e.kind) && self.free_radii.contains(&e.id))
    }

    /// The constraints that over-constrain the sketch: those that conflict (it does not solve)
    /// and the driving ones that repeat what the others hold.
    pub fn over_constraints(&self) -> std::collections::BTreeSet<u64> {
        self.conflicting
            .iter()
            .copied()
            .chain(self.conflicts.iter().map(|c| c.constraint))
            .chain(self.redundant.iter().map(|c| c.constraint))
            .chain(
                self.constraints
                    .iter()
                    .filter(|c| c.conflicting)
                    .map(|c| c.id),
            )
            .collect()
    }

    /// The curves and the points that those constraints hold (a curve's own points count for
    /// it: a distance between the ends of a line over-constrains the line).
    pub fn over_held(
        &self,
    ) -> (
        std::collections::BTreeSet<u64>,
        std::collections::BTreeSet<u64>,
    ) {
        let over = self.over_constraints();
        let mut curves = std::collections::BTreeSet::new();
        let mut points = std::collections::BTreeSet::new();
        for c in self.constraints.iter().filter(|c| over.contains(&c.id)) {
            curves.extend(c.entities.iter().copied().filter(|e| !is_axis(*e)));
            points.extend(c.points.iter().copied());
        }
        for e in &self.entities {
            if e.points.iter().any(|p| points.contains(p)) {
                curves.insert(e.id);
            }
        }
        for e in self.entities.iter().filter(|e| curves.contains(&e.id)) {
            points.extend(e.points.iter().copied());
        }
        (curves, points)
    }

    /// How far a curve is held: over-constrained, still free to move, or held.
    pub fn entity_held(&self, e: &SEntity) -> Held {
        if self.over_held().0.contains(&e.id) {
            Held::Over
        } else if self.solved && self.entity_free(e) {
            Held::Free
        } else {
            Held::Held
        }
    }

    /// How far a point is held.
    pub fn point_held(&self, id: u64) -> Held {
        if self.over_held().1.contains(&id) {
            Held::Over
        } else if self.solved && self.free_points.contains(&id) {
            Held::Free
        } else {
            Held::Held
        }
    }

    /// The words and the state of the badge over the canvas: how far the whole sketch is held.
    pub fn badge(&self) -> (String, Held) {
        // nothing drawn yet (no curve, no point of its own): no unknowns, so the solver calls
        // it fully constrained, but a green "Fully constrained" on a new, empty sketch reads as
        // if something were done (run 4, finding 3)
        let empty = self.entities.is_empty() && self.points.iter().all(|p| p.origin);
        if empty && self.conflicting.is_empty() {
            ("Nothing drawn yet".to_owned(), Held::Empty)
        } else if !self.conflicting.is_empty() {
            let n = self.conflicting.len();
            (
                format!(
                    "Over-constrained: {n} conflicting constraint{}",
                    if n == 1 { "" } else { "s" }
                ),
                Held::Over,
            )
        } else if !self.solved {
            ("Cannot be solved".to_owned(), Held::Over)
        } else if self.fully {
            ("Fully constrained".to_owned(), Held::Held)
        } else {
            (format!("{} degrees of freedom", self.dof), Held::Free)
        }
    }

    /// What the status line says about how far the sketch is held: how many degrees of freedom
    /// are left and where the loose points are. `None` for a sketch with nothing drawn in it or
    /// one that cannot be solved (the badge above the canvas says that).
    pub fn freedom_text(&self) -> Option<String> {
        if !self.solved || !self.conflicting.is_empty() || self.entities.is_empty() {
            return None;
        }
        if self.fully {
            return Some("Sketch: fully constrained".to_owned());
        }
        let n = self.dof;
        let mut text = format!(
            "Sketch: {n} degree{} of freedom left",
            if n == 1 { "" } else { "s" }
        );
        let places: Vec<String> = self
            .free_points
            .iter()
            .filter_map(|id| self.point(*id))
            .map(|p| {
                format!(
                    "({}, {})",
                    crate::params::trim_number(round3(p.at[0])),
                    crate::params::trim_number(round3(p.at[1]))
                )
            })
            .collect();
        const SHOWN: usize = 4;
        if !places.is_empty() {
            let more = places.len().saturating_sub(SHOWN);
            text += &format!(
                "; free point{}: {}",
                if places.len() == 1 { "" } else { "s" },
                places[..places.len() - more].join(", ")
            );
            if more > 0 {
                text += &format!(" and {more} more");
            }
        }
        Some(text)
    }

    pub fn entity(&self, id: u64) -> Option<&SEntity> {
        self.entities.iter().find(|e| e.id == id)
    }

    pub(crate) fn at(&self, id: u64) -> Option<V2> {
        self.point(id).map(|p| p.at)
    }

    /// The ends of a line.
    pub fn line_ends(&self, e: &SEntity) -> Option<(V2, V2)> {
        Some((self.at(*e.points.first()?)?, self.at(*e.points.get(1)?)?))
    }

    pub fn centre(&self, e: &SEntity) -> Option<V2> {
        self.at(*e.points.first()?)
    }

    /// The points of a curve to draw, in order. A circle and an arc are cut into short lines.
    pub fn outline(&self, e: &SEntity, per_turn: usize) -> Vec<V2> {
        match e.kind.as_str() {
            // a text's own line is its baseline; the letters are `outlines`
            "line" | "text" => e.points.iter().filter_map(|p| self.at(*p)).collect(),
            "spline" => {
                let pts: Vec<V2> = e.points.iter().filter_map(|p| self.at(*p)).collect();
                smooth_spline(&pts)
            }
            "circle" => {
                let Some(c) = self.centre(e) else {
                    return vec![];
                };
                arc_points(c, e.radius, 0.0, 360.0, per_turn)
            }
            "arc" => {
                let Some(c) = self.centre(e) else {
                    return vec![];
                };
                arc_points(c, e.radius, e.start_deg, e.end_deg, per_turn)
            }
            "ellipse" => match self.centre(e) {
                Some(c) => {
                    ellipse_points(c, e.major, e.minor, e.rotation_deg, 0.0, 360.0, per_turn)
                }
                None => vec![],
            },
            "parabola" | "hyperbola" => e.curve.clone(),
            "elliptic_arc" => match self.centre(e) {
                Some(c) => ellipse_points(
                    c,
                    e.major,
                    e.minor,
                    e.rotation_deg,
                    e.start_deg,
                    e.end_deg,
                    per_turn,
                ),
                None => vec![],
            },
            _ => vec![],
        }
    }

    /// Everything to draw for an entity: its outline, and for a text the closed loops of its
    /// letters as well.
    pub fn outlines(&self, e: &SEntity, per_turn: usize) -> Vec<Vec<V2>> {
        let mut all = vec![self.outline(e, per_turn)];
        if let Some(t) = &e.text {
            all.extend(t.loops.iter().map(|l| {
                let mut closed = l.clone();
                closed.extend(l.first().copied());
                closed
            }));
        }
        all
    }

    /// How far a place is from a curve of the sketch, in millimetres.
    pub fn distance_to(&self, e: &SEntity, p: V2) -> f64 {
        match e.kind.as_str() {
            // the baseline, or the edge of a letter
            "text" => {
                let own = self
                    .line_ends(e)
                    .map_or(f64::INFINITY, |(a, b)| segment_distance(p, a, b));
                e.text.iter().flat_map(|t| &t.loops).fold(own, |best, l| {
                    (0..l.len())
                        .map(|i| segment_distance(p, l[i], l[(i + 1) % l.len()]))
                        .fold(best, f64::min)
                })
            }
            "line" => self
                .line_ends(e)
                .map_or(f64::INFINITY, |(a, b)| segment_distance(p, a, b)),
            "point" => self.centre(e).map_or(f64::INFINITY, |c| dist(p, c)),
            "circle" => self
                .centre(e)
                .map_or(f64::INFINITY, |c| (dist(p, c) - e.radius).abs()),
            "arc" => {
                let Some(c) = self.centre(e) else {
                    return f64::INFINITY;
                };
                let a = (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees();
                if within_sweep(a, e.start_deg, e.end_deg) {
                    (dist(p, c) - e.radius).abs()
                } else {
                    let end = |deg: f64| {
                        let r = deg.to_radians();
                        [c[0] + e.radius * r.cos(), c[1] + e.radius * r.sin()]
                    };
                    dist(p, end(e.start_deg)).min(dist(p, end(e.end_deg)))
                }
            }
            "ellipse" | "elliptic_arc" | "parabola" | "hyperbola" => {
                // the curve is cut fine enough that the error is far below a pixel
                let pts = self.outline(e, 240);
                pts.windows(2)
                    .map(|w| segment_distance(p, w[0], w[1]))
                    .fold(f64::INFINITY, f64::min)
            }
            "spline" => {
                let pts = self.outline(e, 0);
                pts.windows(2)
                    .map(|w| segment_distance(p, w[0], w[1]))
                    .fold(f64::INFINITY, f64::min)
            }
            _ => f64::INFINITY,
        }
    }

    /// What is under a place: a point first, else the nearest curve, within `tol` millimetres.
    pub fn pick(&self, p: V2, tol: f64) -> Option<Pick> {
        let near_point = self
            .points
            .iter()
            .map(|q| (dist(p, q.at), q.id))
            .filter(|(d, _)| *d <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = near_point {
            return Some(Pick::Point(id));
        }
        self.entities
            .iter()
            .map(|e| (self.distance_to(e, p), e.id))
            .filter(|(d, _)| *d <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| Pick::Entity(id))
    }

    /// What a box dragged from `from` to `to` selects. Dragged to the right it takes what is
    /// wholly inside; dragged to the left it takes everything it touches.
    pub fn pick_box(&self, from: V2, to: V2) -> Vec<Pick> {
        let lo = [from[0].min(to[0]), from[1].min(to[1])];
        let hi = [from[0].max(to[0]), from[1].max(to[1])];
        let crossing = to[0] < from[0];
        let inside = |p: V2| (0..2).all(|k| p[k] >= lo[k] && p[k] <= hi[k]);
        let mut out: Vec<Pick> = self
            .points
            .iter()
            .filter(|p| !p.origin && inside(p.at))
            .map(|p| Pick::Point(p.id))
            .collect();
        for e in &self.entities {
            // (a sketch point of its own is picked by its point)
            if e.kind == "point" {
                continue;
            }
            let lines = self.outlines(e, 64);
            let mut all = lines.iter().flatten().peekable();
            if all.peek().is_none() {
                continue;
            }
            let hit = if crossing {
                lines.iter().any(|l| {
                    l.iter().any(|p| inside(*p))
                        || l.windows(2).any(|s| segment_meets(s[0], s[1], lo, hi))
                })
            } else {
                all.all(|p| inside(*p))
            };
            if hit {
                out.push(Pick::Entity(e.id));
            }
        }
        out
    }

    /// The box round everything in the sketch, or a small one round the origin.
    pub fn bounds(&self) -> (V2, V2) {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut add = |p: V2| {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        };
        for e in &self.entities {
            for p in self.outline(e, 32) {
                add(p);
            }
        }
        for p in &self.points {
            add(p.at);
        }
        if lo[0] > hi[0] {
            return ([-50.0, -50.0], [50.0, 50.0]);
        }
        (lo, hi)
    }
}

/// The sketch's own X and Y axis, picked as lines (no entity of the sketch has these ids).
pub const AXIS_X: u64 = u64::MAX;
pub const AXIS_Y: u64 = u64::MAX - 1;

pub fn is_axis(id: u64) -> bool {
    id == AXIS_X || id == AXIS_Y
}

/// The axis within `tol` of a place, the nearer one.
pub fn axis_at(p: V2, tol: f64) -> Option<Pick> {
    let (to_x, to_y) = (p[1].abs(), p[0].abs());
    if to_x.min(to_y) > tol {
        None
    } else {
        Some(Pick::Entity(if to_x <= to_y { AXIS_X } else { AXIS_Y }))
    }
}

/// Whether the constraint of this button can be made with an axis as one of its lines.
pub fn takes_axis(kind: &str) -> bool {
    matches!(
        kind,
        "coincident"
            | "point_on"
            | "symmetric"
            | "collinear"
            | "parallel"
            | "perpendicular"
            | "tangent"
    )
}

/// Whether the straight piece from `a` to `b` passes through the box (clipping by its sides).
fn segment_meets(a: V2, b: V2, lo: V2, hi: V2) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for k in 0..2 {
        let d = b[k] - a[k];
        if d.abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (u, v) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
        t0 = t0.max(u.min(v));
        t1 = t1.min(u.max(v));
    }
    t0 <= t1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Point(u64),
    Entity(u64),
}

/// The smooth curve through the control points of a spline (the same Catmull-Rom curve the
/// engine uses), cut into short lines.
pub fn smooth_spline(pts: &[V2]) -> Vec<V2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    sf_sketch::spline_samples(pts, 24 * (pts.len() - 1))
}

pub fn dist(a: V2, b: V2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn segment_distance(p: V2, a: V2, b: V2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// Whether an angle (degrees) lies on the counter-clockwise run from `start` to `end`.
pub fn within_sweep(angle: f64, start: f64, end: f64) -> bool {
    let turn = |x: f64| x.rem_euclid(360.0);
    let sweep = turn(end - start);
    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
    turn(angle - start) <= sweep
}

pub fn arc_points(c: V2, r: f64, start: f64, end: f64, per_turn: usize) -> Vec<V2> {
    let sweep = (end - start).rem_euclid(360.0);
    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
    let n = ((per_turn as f64 * sweep / 360.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = (start + sweep * i as f64 / n as f64).to_radians();
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// Points of an ellipse (or of the run of it from parametric angle `start` to `end`): the point
/// at `t` is `(a cos t, b sin t)` along the ellipse's own axes, which are turned by `rot_deg`.
pub fn ellipse_points(
    c: V2,
    a: f64,
    b: f64,
    rot_deg: f64,
    start: f64,
    end: f64,
    per_turn: usize,
) -> Vec<V2> {
    let sweep = (end - start).rem_euclid(360.0);
    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
    let n = ((per_turn as f64 * sweep / 360.0).ceil() as usize).max(2);
    let (sr, cr) = rot_deg.to_radians().sin_cos();
    (0..=n)
        .map(|i| {
            let t = (start + sweep * i as f64 / n as f64).to_radians();
            let (x, y) = (a * t.cos(), b * t.sin());
            [c[0] + x * cr - y * sr, c[1] + x * sr + y * cr]
        })
        .collect()
}

/// The ellipse that three clicks make: its centre, the end of the major axis, and a place whose
/// distance from the major axis is the minor radius. Returns the radii and the turn in degrees.
pub fn ellipse_of(c: V2, major_end: V2, minor_at: V2) -> (f64, f64, f64) {
    (
        dist(c, major_end),
        segment_line_distance(minor_at, c, major_end),
        angle_deg(c, major_end),
    )
}

/// The parametric angle (degrees) of the point of an ellipse that lies in the direction of `p`.
pub fn ellipse_param(c: V2, a: f64, b: f64, rot_deg: f64, p: V2) -> f64 {
    let (sr, cr) = rot_deg.to_radians().sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    let (x, y) = (dx * cr + dy * sr, -dx * sr + dy * cr);
    (y / b).atan2(x / a).to_degrees()
}

// ------------------------------------------------------------------- the view of the sketch

/// Where the sketch is looked at: the middle of the window is `centre`, and a millimetre is
/// `scale` points wide. Y goes up on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cam2 {
    pub centre: V2,
    pub scale: f64,
}

impl Cam2 {
    pub fn to_screen(&self, p: V2, size: (f64, f64)) -> (f64, f64) {
        (
            size.0 / 2.0 + (p[0] - self.centre[0]) * self.scale,
            size.1 / 2.0 - (p[1] - self.centre[1]) * self.scale,
        )
    }

    pub fn to_world(&self, s: (f64, f64), size: (f64, f64)) -> V2 {
        [
            self.centre[0] + (s.0 - size.0 / 2.0) / self.scale,
            self.centre[1] - (s.1 - size.1 / 2.0) / self.scale,
        ]
    }

    /// Scale so that a box fits with a margin of a tenth.
    pub fn fit(lo: V2, hi: V2, size: (f64, f64)) -> Cam2 {
        let (w, h) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
        let scale = (size.0 / (w * 1.2))
            .min(size.1 / (h * 1.2))
            .clamp(1e-3, 1e4);
        Cam2 {
            centre: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
            scale,
        }
    }

    /// Zoom by a factor, keeping the place under the pointer where it is.
    pub fn zoom(&mut self, factor: f64, at: (f64, f64), size: (f64, f64)) {
        let before = self.to_world(at, size);
        self.scale = (self.scale * factor).clamp(1e-3, 1e4);
        let after = self.to_world(at, size);
        self.centre[0] += before[0] - after[0];
        self.centre[1] += before[1] - after[1];
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.centre[0] -= dx / self.scale;
        self.centre[1] += dy / self.scale;
    }
}

/// The step of the grid: 1, 2 or 5 times a power of ten, at least 14 points wide on screen.
pub fn grid_step(scale: f64) -> f64 {
    let want = 14.0 / scale;
    let mag = 10f64.powf(want.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= want)
        .unwrap_or(10.0 * mag)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnapKind {
    /// An end or centre already in the sketch: the new geometry joins it.
    Point(u64),
    /// The middle of a line (the Point tool).
    Middle(u64),
    /// A place on a curve (the Point tool).
    OnCurve(u64),
    Grid,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snap {
    pub at: V2,
    pub kind: SnapKind,
}

/// Where a click at `at` lands: on a point of the sketch within `tol` millimetres, else on the
/// grid (when it is on), else where it was.
pub fn snap(view: &SketchView, at: V2, tol: f64, grid: Option<f64>) -> Snap {
    let near = view
        .points
        .iter()
        .filter(|p| dist(p.at, at) <= tol)
        .min_by(|a, b| dist(a.at, at).total_cmp(&dist(b.at, at)));
    if let Some(p) = near {
        return Snap {
            at: p.at,
            kind: SnapKind::Point(p.id),
        };
    }
    match grid {
        Some(g) if g > 0.0 => Snap {
            at: [(at[0] / g).round() * g, (at[1] / g).round() * g],
            kind: SnapKind::Grid,
        },
        _ => Snap {
            at,
            kind: SnapKind::Free,
        },
    }
}

/// The place on a line, circle or arc nearest to `p`, or `None` for other curves (and for an arc
/// whose sweep `p` is not in).
pub fn nearest_on(view: &SketchView, e: &SEntity, p: V2) -> Option<V2> {
    match e.kind.as_str() {
        "line" => {
            let (a, b) = view.line_ends(e)?;
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            if len2 == 0.0 {
                return None;
            }
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
            Some([a[0] + t * dx, a[1] + t * dy])
        }
        "circle" | "arc" => {
            let c = view.centre(e)?;
            let d = dist(p, c);
            if d < 1e-9 {
                return None;
            }
            if e.kind == "arc" && !within_sweep(angle_deg(c, p), e.start_deg, e.end_deg) {
                return None;
            }
            Some([
                c[0] + (p[0] - c[0]) * e.radius / d,
                c[1] + (p[1] - c[1]) * e.radius / d,
            ])
        }
        _ => None,
    }
}

/// Where a click of the Point tool lands: on a point of the sketch, else on the middle of a line,
/// else on a line, circle or arc (the nearest place on it), else on the grid when it is on.
pub fn snap_for_point(view: &SketchView, at: V2, tol: f64, grid: Option<f64>) -> Snap {
    let first = snap(view, at, tol, None);
    if matches!(first.kind, SnapKind::Point(_)) {
        return first;
    }
    for e in view.entities.iter().filter(|e| e.kind == "line") {
        if let Some((a, b)) = view.line_ends(e) {
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            if dist(mid, at) <= tol {
                return Snap {
                    at: mid,
                    kind: SnapKind::Middle(e.id),
                };
            }
        }
    }
    let on = view
        .entities
        .iter()
        .filter_map(|e| {
            let q = nearest_on(view, e, at)?;
            let d = dist(q, at);
            (d <= tol).then_some((d, e.id, q))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, id, q)) = on {
        return Snap {
            at: q,
            kind: SnapKind::OnCurve(id),
        };
    }
    snap(view, at, tol, grid)
}

impl SketchView {
    /// What a point placed at `at` is tied to, as the extra arguments of `sketch.add_point`: the
    /// centre of a circle, arc or ellipse that is there, the middle of a line, a point that is
    /// there, or a curve that passes through it. Nothing for an open place.
    pub fn point_ties(&self, at: V2) -> Value {
        const NEAR: f64 = 1e-6;
        for e in self.entities.iter().filter(|e| {
            matches!(
                e.kind.as_str(),
                "circle" | "arc" | "ellipse" | "elliptic_arc"
            )
        }) {
            if self.centre(e).is_some_and(|c| dist(c, at) < NEAR) {
                return json!({"centre_of": e.id});
            }
        }
        for e in self.entities.iter().filter(|e| e.kind == "line") {
            if let Some((a, b)) = self.line_ends(e)
                && dist([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], at) < NEAR
            {
                return json!({"midpoint_of": e.id});
            }
        }
        if let Some(p) = self.points.iter().find(|p| dist(p.at, at) < NEAR) {
            return json!({"on_point": p.id});
        }
        for e in &self.entities {
            if nearest_on(self, e, at).is_some_and(|q| dist(q, at) < NEAR) {
                return json!({"on_entity": e.id});
            }
        }
        json!({})
    }

    /// The line or arc that has an end at `at`: its id, and whether it is the last point.
    pub fn curve_end_at(&self, at: V2) -> Option<(u64, bool)> {
        self.entities.iter().find_map(|e| {
            let (first, last) = match e.kind.as_str() {
                "line" => (*e.points.first()?, *e.points.get(1)?),
                "arc" => (*e.points.get(1)?, *e.points.get(2)?),
                _ => return None,
            };
            if self.at(last).is_some_and(|p| dist(p, at) < 1e-6) {
                Some((e.id, true))
            } else if self.at(first).is_some_and(|p| dist(p, at) < 1e-6) {
                Some((e.id, false))
            } else {
                None
            }
        })
    }

    /// The direction a line or arc continues in beyond one of its ends (a unit vector).
    pub fn continuation(&self, id: u64, at_end: bool) -> Option<V2> {
        let e = self.entity(id)?;
        match e.kind.as_str() {
            "line" => {
                let (a, b) = self.line_ends(e)?;
                let d = if at_end {
                    [b[0] - a[0], b[1] - a[1]]
                } else {
                    [a[0] - b[0], a[1] - b[1]]
                };
                let n = d[0].hypot(d[1]);
                (n > 1e-9).then(|| [d[0] / n, d[1] / n])
            }
            "arc" => {
                let c = self.centre(e)?;
                let place = self.at(*e.points.get(if at_end { 2 } else { 1 })?)?;
                let (rx, ry) = (place[0] - c[0], place[1] - c[1]);
                let n = rx.hypot(ry);
                let sign = if at_end { 1.0 } else { -1.0 };
                (n > 1e-9).then(|| [-ry / n * sign, rx / n * sign])
            }
            _ => None,
        }
    }
}

// ------------------------------------------------------------------------------- the tools

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Line,
    Polyline,
    Rectangle,
    RectangleCentre,
    Circle,
    Arc,
    /// Arc through three points: the start, the end, then a place on the arc.
    ArcThreePoints,
    /// Arc that leaves the end of a line or arc smoothly: click that end, then where the arc ends.
    ArcTangent,
    /// One click makes a sketch point (on a curve, at a midpoint or a centre when the click is there).
    Point,
    /// A straight slot: the centres of its two ends, then a click that sets the width.
    Slot,
    /// A straight slot given by its two outermost points, then the width.
    SlotOverall,
    /// A straight slot given by its middle and the centre of one end, then the width.
    SlotCentre,
    /// A slot bent round an arc: the start and the end of its middle line, a place on it, then
    /// the width.
    SlotArcThreePoints,
    /// A slot bent round an arc: the centre, the start and the end of its middle line, then the
    /// width.
    SlotArcCentre,
    Polygon,
    Spline,
    /// Centre, the end of the major axis, a place giving the minor radius.
    Ellipse,
    /// An ellipse as above, then where the arc starts and where it ends.
    EllipticArc,
    /// The vertex, the focus, then where the curve starts and where it ends.
    Parabola,
    /// The centre, the vertex, a place on the branch (it sets the width), then where it ends.
    Hyperbola,
    /// Not a drawing tool: a click on an edge of the part draws its shadow in the sketch.
    Project,
    /// One click puts a text there and opens its window.
    Text,
    /// Two clicks place a picture under the sketch: a corner, then the opposite corner.
    Image,
    // ---- edit tools: they act on what is there, not on new clicks alone
    Trim,
    Extend,
    Split,
    Offset,
    Fillet,
    Chamfer,
    Mirror,
    LinearPattern,
    CircularPattern,
    Move,
    Copy,
    Rotate,
    Scale,
}

impl Tool {
    pub const ALL: [Tool; 37] = [
        Tool::Select,
        Tool::Line,
        Tool::Polyline,
        Tool::Rectangle,
        Tool::RectangleCentre,
        Tool::Circle,
        Tool::Arc,
        Tool::ArcThreePoints,
        Tool::ArcTangent,
        Tool::Point,
        Tool::Slot,
        Tool::SlotOverall,
        Tool::SlotCentre,
        Tool::SlotArcThreePoints,
        Tool::SlotArcCentre,
        Tool::Polygon,
        Tool::Spline,
        Tool::Ellipse,
        Tool::EllipticArc,
        Tool::Parabola,
        Tool::Hyperbola,
        Tool::Project,
        Tool::Text,
        Tool::Image,
        Tool::Trim,
        Tool::Extend,
        Tool::Split,
        Tool::Offset,
        Tool::Fillet,
        Tool::Chamfer,
        Tool::Mirror,
        Tool::LinearPattern,
        Tool::CircularPattern,
        Tool::Move,
        Tool::Copy,
        Tool::Rotate,
        Tool::Scale,
    ];

    /// The group of the Sketch tab it stands in: Create, Edit (the Modify group, with the
    /// transforms Move, Copy, Rotate and Scale) or Pattern.
    pub fn group(self) -> &'static str {
        match self {
            Tool::Trim
            | Tool::Extend
            | Tool::Split
            | Tool::Offset
            | Tool::Fillet
            | Tool::Chamfer
            | Tool::Move
            | Tool::Copy
            | Tool::Rotate
            | Tool::Scale => "Edit",
            Tool::Mirror | Tool::LinearPattern | Tool::CircularPattern => "Pattern",
            _ => "Create",
        }
    }

    /// The name of its icon, for the tools that are small icon buttons.
    pub fn icon(self) -> Option<&'static str> {
        Some(match self {
            Tool::Ellipse => "ellipse",
            Tool::Text => "sk_text",
            Tool::Image => "sk_image",
            Tool::EllipticArc => "sk_elliptic_arc",
            Tool::Parabola => "sk_parabola",
            Tool::Hyperbola => "sk_hyperbola",
            Tool::Trim => "sk_trim",
            Tool::Extend => "sk_extend",
            Tool::Split => "sk_split",
            Tool::Offset => "sk_offset",
            Tool::Fillet => "fillet",
            Tool::Chamfer => "chamfer",
            Tool::Mirror => "mirror",
            Tool::LinearPattern => "pattern",
            Tool::CircularPattern => "pattern_circ",
            Tool::Move => "move",
            Tool::Copy => "copy",
            Tool::Rotate => "sk_rotate",
            Tool::Scale => "sk_scale",
            _ => return None,
        })
    }

    /// A tool of the edit and pattern groups: it works on curves that are there, with typed
    /// numbers, and sends its own command. (Trim, extend, split, fillet and chamfer take one click
    /// on what they act on; the rest take a selection first.)
    pub fn is_edit(self) -> bool {
        self.group() != "Create"
    }

    /// Whether the tool works on a selection of curves made before its own clicks.
    pub fn takes_selection(self) -> bool {
        matches!(
            self,
            Tool::Offset
                | Tool::Mirror
                | Tool::LinearPattern
                | Tool::CircularPattern
                | Tool::Move
                | Tool::Copy
                | Tool::Rotate
                | Tool::Scale
        )
    }

    /// Whether a click is drawn to a point or the grid. The tools that pick a curve or a corner
    /// take the click where it is.
    pub fn snaps(self) -> bool {
        !matches!(
            self,
            Tool::Select
                | Tool::Project
                | Tool::Trim
                | Tool::Extend
                | Tool::Split
                | Tool::Offset
                | Tool::Fillet
                | Tool::Chamfer
                | Tool::Mirror
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Line => "Line",
            Tool::Polyline => "Polyline",
            Tool::Rectangle => "Rectangle",
            Tool::RectangleCentre => "Centre rectangle",
            Tool::Circle => "Circle",
            Tool::Arc => "Arc",
            Tool::ArcThreePoints => "Arc through 3 points",
            Tool::ArcTangent => "Tangent arc",
            Tool::Point => "Point",
            Tool::Slot => "Slot",
            Tool::SlotOverall => "Overall slot",
            Tool::SlotCentre => "Centre-point slot",
            Tool::SlotArcThreePoints => "Three-point arc slot",
            Tool::SlotArcCentre => "Centre-point arc slot",
            Tool::Polygon => "Polygon",
            Tool::Spline => "Spline",
            Tool::Project => "Project edges",
            Tool::Text => "Text",
            Tool::Image => "Image",
            Tool::Ellipse => "Ellipse",
            Tool::EllipticArc => "Elliptic arc",
            Tool::Parabola => "Parabola",
            Tool::Hyperbola => "Hyperbola",
            Tool::Trim => "Trim curve",
            Tool::Extend => "Extend curve",
            Tool::Split => "Split curve",
            Tool::Offset => "Offset curves",
            Tool::Fillet => "Fillet corner",
            Tool::Chamfer => "Chamfer corner",
            Tool::Mirror => "Mirror curves",
            Tool::LinearPattern => "Repeat linear",
            Tool::CircularPattern => "Repeat circular",
            Tool::Move => "Move curves",
            Tool::Copy => "Copy curves",
            Tool::Rotate => "Rotate curves",
            Tool::Scale => "Scale curves",
        }
    }

    /// How many clicks make one shape; `None` when the person ends it (Enter or a double click).
    pub fn clicks(self) -> Option<usize> {
        match self {
            Tool::Select | Tool::Project => Some(0),
            Tool::Text => Some(1),
            Tool::Image => Some(2),
            Tool::Ellipse => Some(3),
            Tool::EllipticArc => Some(5),
            Tool::Parabola | Tool::Hyperbola => Some(4),
            // the edit tools have their own clicks, which are not a shape
            Tool::Trim
            | Tool::Extend
            | Tool::Split
            | Tool::Offset
            | Tool::Fillet
            | Tool::Chamfer
            | Tool::Mirror
            | Tool::LinearPattern
            | Tool::CircularPattern
            | Tool::Move
            | Tool::Copy
            | Tool::Rotate
            | Tool::Scale => Some(0),
            Tool::Line | Tool::Rectangle | Tool::RectangleCentre | Tool::Circle | Tool::Polygon => {
                Some(2)
            }
            Tool::Arc
            | Tool::Slot
            | Tool::SlotOverall
            | Tool::SlotCentre
            | Tool::ArcThreePoints => Some(3),
            Tool::SlotArcThreePoints | Tool::SlotArcCentre => Some(4),
            Tool::Point => Some(1),
            Tool::ArcTangent => Some(2),
            Tool::Polyline | Tool::Spline => None,
        }
    }

    /// What to tell the person about the next click.
    pub fn prompt(self, done: usize) -> &'static str {
        match (self, done) {
            (Tool::Select, _) => "Click a point or a curve; drag a point to move it",
            (Tool::Project, _) => "Project edges: click an edge of the part (shown faint)",
            (Tool::Text, _) => "Text: click where the text starts (its baseline), then type it",
            (Tool::Image, 0) => "Image: click one corner of the picture",
            (Tool::Image, _) => "Image: click the opposite corner",
            (Tool::Line, 0) => "Line: click the start",
            (Tool::Line, _) => "Line: click the end",
            (Tool::Polyline, 0) => "Polyline: click the start",
            (Tool::Polyline, _) => {
                "Polyline: click the next point (Enter to end, click the start to close)"
            }
            (Tool::Rectangle, 0) => "Rectangle: click one corner",
            (Tool::Rectangle, _) => "Rectangle: click the opposite corner",
            (Tool::RectangleCentre, 0) => "Centre rectangle: click the centre",
            (Tool::RectangleCentre, _) => "Centre rectangle: click a corner",
            (Tool::Circle, 0) => "Circle: click the centre",
            (Tool::Circle, _) => "Circle: click a point on it",
            (Tool::Arc, 0) => "Arc: click the centre",
            (Tool::Arc, 1) => "Arc: click the start",
            (Tool::Arc, _) => "Arc: click the end (counter-clockwise from the start)",
            (Tool::ArcThreePoints, 0) => "Arc through 3 points: click the start",
            (Tool::ArcThreePoints, 1) => "Arc through 3 points: click the end",
            (Tool::ArcThreePoints, _) => "Arc through 3 points: click a place on the arc",
            (Tool::ArcTangent, 0) => "Tangent arc: click the end of a line or arc",
            (Tool::ArcTangent, _) => "Tangent arc: click where the arc ends",
            (Tool::Point, _) => {
                "Point: click a place, a curve, the middle of a line or the centre of a circle"
            }
            (Tool::Slot, 0) => "Slot: click the centre of one end",
            (Tool::Slot, 1) => "Slot: click the centre of the other end",
            (Tool::Slot, _) => "Slot: click to set the width",
            (Tool::SlotOverall, 0) => "Overall slot: click one outer end of the slot",
            (Tool::SlotOverall, 1) => "Overall slot: click the other outer end",
            (Tool::SlotOverall, _) => "Overall slot: click to set the width",
            (Tool::SlotCentre, 0) => "Centre-point slot: click the middle of the slot",
            (Tool::SlotCentre, 1) => "Centre-point slot: click the centre of one end",
            (Tool::SlotCentre, _) => "Centre-point slot: click to set the width",
            (Tool::SlotArcThreePoints, 0) => "Three-point arc slot: click the start of its middle",
            (Tool::SlotArcThreePoints, 1) => "Three-point arc slot: click the end of its middle",
            (Tool::SlotArcThreePoints, 2) => {
                "Three-point arc slot: click a place on the middle between them"
            }
            (Tool::SlotArcThreePoints, _) => "Three-point arc slot: click to set the width",
            (Tool::SlotArcCentre, 0) => "Centre-point arc slot: click the centre of the arc",
            (Tool::SlotArcCentre, 1) => "Centre-point arc slot: click the start of its middle",
            (Tool::SlotArcCentre, 2) => {
                "Centre-point arc slot: click the end (counter-clockwise from the start)"
            }
            (Tool::SlotArcCentre, _) => "Centre-point arc slot: click to set the width",
            (Tool::Polygon, 0) => "Polygon: click the centre",
            (Tool::Polygon, _) => "Polygon: click a corner",
            (Tool::Spline, 0) => "Spline: click the first point",
            (Tool::Spline, _) => "Spline: click the next point (Enter to end)",
            (Tool::Ellipse, 0) => "Ellipse: click the centre",
            (Tool::Ellipse, 1) => "Ellipse: click the end of the major axis",
            (Tool::Ellipse, _) => "Ellipse: click a place the minor radius away from the axis",
            (Tool::EllipticArc, 0) => "Elliptic arc: click the centre",
            (Tool::EllipticArc, 1) => "Elliptic arc: click the end of the major axis",
            (Tool::EllipticArc, 2) => {
                "Elliptic arc: click a place the minor radius away from the axis"
            }
            (Tool::EllipticArc, 3) => "Elliptic arc: click where the arc starts",
            (Tool::EllipticArc, _) => "Elliptic arc: click where it ends (counter-clockwise)",
            (Tool::Parabola, 0) => "Parabola: click the vertex",
            (Tool::Parabola, 1) => "Parabola: click the focus",
            (Tool::Parabola, 2) => "Parabola: click where the curve starts",
            (Tool::Parabola, _) => "Parabola: click where it ends",
            (Tool::Hyperbola, 0) => "Hyperbola: click the centre",
            (Tool::Hyperbola, 1) => "Hyperbola: click the vertex (on the branch)",
            (Tool::Hyperbola, 2) => "Hyperbola: click where the branch starts (sets its width)",
            (Tool::Hyperbola, _) => "Hyperbola: click where it ends",
            (Tool::Trim, _) => "Trim: click the piece of a line, arc or circle to remove",
            (Tool::Extend, _) => "Extend: click a line or arc near the end to make longer",
            (Tool::Split, _) => "Split: click the place on a line or arc to cut it",
            (Tool::Fillet, _) => "Fillet corner: click the corner where two lines meet",
            (Tool::Chamfer, _) => "Chamfer corner: click the corner where two lines meet",
            (Tool::Offset, _) => "Offset: click the curves (Shift adds), then click the side",
            (Tool::Mirror, _) => "Mirror: click the curves (Shift adds), then click the axis line",
            (Tool::LinearPattern, 0) => {
                "Repeat linear: click the curves (Shift adds), then a base point"
            }
            (Tool::LinearPattern, _) => "Repeat linear: click where the next copy goes",
            (Tool::CircularPattern, _) => {
                "Repeat circular: click the curves (Shift adds), then the centre"
            }
            (Tool::Move, 0) => "Move: click the curves (Shift adds), then a base point",
            (Tool::Move, _) => "Move: click where the base point goes",
            (Tool::Copy, 0) => "Copy: click the curves (Shift adds), then a base point",
            (Tool::Copy, _) => "Copy: click where the base point goes",
            (Tool::Rotate, _) => {
                "Rotate: click the curves (Shift adds), then the centre to turn about"
            }
            (Tool::Scale, _) => {
                "Scale: click the curves (Shift adds), then the point to scale about"
            }
        }
    }
}

/// What a tool would draw, for showing before the last click is made.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Line(V2, V2),
    Circle(V2, f64),
    Arc(V2, f64, f64, f64),
    Poly(Vec<V2>),
}

fn round3(x: f64) -> f64 {
    let r = (x * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn angle_deg(c: V2, p: V2) -> f64 {
    (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees()
}

/// How wide a slot is when its width is set by a click: twice the distance of the click from the
/// line between the two ends.
pub fn slot_width(a: V2, b: V2, p: V2) -> f64 {
    2.0 * segment_line_distance(p, a, b)
}

fn segment_line_distance(p: V2, a: V2, b: V2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return dist(p, a);
    }
    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
}

/// The outline of the slot `sketch.add_slot` draws, for the preview.
fn slot_outline(a: V2, b: V2, width: f64) -> Vec<V2> {
    let r = width / 2.0;
    let t = angle_deg(a, b);
    let mut pts = arc_points(b, r, t - 90.0, t + 90.0, 24);
    pts.extend(arc_points(a, r, t + 90.0, t + 270.0, 24));
    pts.push(pts[0]);
    pts
}

/// The centres of the two round ends of a straight slot whose clicks are `a` and `b` and whose
/// width is `w`, by the tool that draws it: the clicks themselves, or (overall) a radius in from
/// the two outer ends, or (centre point) the second click and its mirror in the first. `None`
/// when the slot cannot be drawn (the ends are one point, or an overall slot is too short for
/// its two round ends).
pub fn slot_centres(tool: Tool, a: V2, b: V2, w: f64) -> Option<(V2, V2)> {
    let l = dist(a, b);
    if l < 1e-6 {
        return None;
    }
    let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    match tool {
        Tool::SlotOverall => {
            let r = w / 2.0;
            (l > w + 1e-6).then(|| {
                (
                    [a[0] + u[0] * r, a[1] + u[1] * r],
                    [b[0] - u[0] * r, b[1] - u[1] * r],
                )
            })
        }
        Tool::SlotCentre => Some(([2.0 * a[0] - b[0], 2.0 * a[1] - b[1]], b)),
        _ => Some((a, b)),
    }
}

/// How wide a bent slot is when its width is set by a click: twice the distance of the click from
/// the circle of the slot's middle line.
pub fn arc_slot_width(centre: V2, radius: f64, p: V2) -> f64 {
    2.0 * (dist(centre, p) - radius).abs()
}

/// The circle and the angles of the middle line of a bent slot from its clicks, by the tool: the
/// centre, the radius, and the start and end angle in degrees, counter-clockwise (the end past
/// the start). `None` when the clicks do not make an arc.
pub fn arc_slot_middle(tool: Tool, p: &[V2]) -> Option<(V2, f64, f64, f64)> {
    let (c, r, a0, a1) = if tool == Tool::SlotArcThreePoints {
        three_point_arc(*p.first()?, *p.get(2)?, *p.get(1)?)?
    } else {
        let (c, s, e) = (*p.first()?, *p.get(1)?, *p.get(2)?);
        (c, dist(c, s), angle_deg(c, s), angle_deg(c, e))
    };
    let mut end = a1;
    while end <= a0 {
        end += 360.0;
    }
    (r > 1e-6 && end - a0 < 360.0 - 1e-9).then_some((c, r, a0, end))
}

/// The outline of a bent slot for the preview: the outer arc, the round end at its end, the inner
/// arc back and the round end at its start.
fn bent_slot_outline(c: V2, r: f64, a0: f64, a1: f64, width: f64) -> Vec<V2> {
    let w = width / 2.0;
    let at = |rad: f64, a: f64| {
        [
            c[0] + rad * a.to_radians().cos(),
            c[1] + rad * a.to_radians().sin(),
        ]
    };
    let mut pts = arc_points(c, r + w, a0, a1, 48);
    pts.extend(arc_points(at(r, a1), w, a1, a1 + 180.0, 16));
    let mut back = arc_points(c, r - w, a0, a1, 48);
    back.reverse();
    pts.extend(back);
    pts.extend(arc_points(at(r, a0), w, a0 + 180.0, a0 + 360.0, 16));
    pts.push(pts[0]);
    pts
}

/// The arc that starts at `start`, passes through `through` and ends at `end`, as the centre,
/// the radius and the start and end angle (degrees, counter-clockwise from start to end), or
/// `None` when the three are in a line.
pub fn three_point_arc(start: V2, through: V2, end: V2) -> Option<(V2, f64, f64, f64)> {
    let (c, r) = sf_sketch::Sketch::circumcircle(start, through, end)?;
    let turn = (through[0] - start[0]) * (end[1] - through[1])
        - (through[1] - start[1]) * (end[0] - through[0]);
    Some(if turn > 0.0 {
        (c, r, angle_deg(c, start), angle_deg(c, end))
    } else {
        (c, r, angle_deg(c, end), angle_deg(c, start))
    })
}

/// The arc that leaves `from` along the direction `dir` (a unit vector) and ends at `to`: the
/// centre, the radius and the start and end angle in degrees, counter-clockwise. `None` when
/// `to` is on the line ahead.
pub fn tangent_arc(from: V2, dir: V2, to: V2) -> Option<(V2, f64, f64, f64)> {
    let n = [-dir[1], dir[0]];
    let w = [to[0] - from[0], to[1] - from[1]];
    let nw = n[0] * w[0] + n[1] * w[1];
    if nw.abs() < 1e-9 {
        return None;
    }
    let t = (w[0] * w[0] + w[1] * w[1]) / (2.0 * nw);
    let c = [from[0] + n[0] * t, from[1] + n[1] * t];
    Some(if t > 0.0 {
        (c, t.abs(), angle_deg(c, from), angle_deg(c, to))
    } else {
        (c, t.abs(), angle_deg(c, to), angle_deg(c, from))
    })
}

/// The parabola the clicks make (vertex, focus, start, end): its frame and where it starts and
/// ends across its axis. With three clicks it runs from the third to its mirror in the axis.
pub fn parabola_of(p: &[V2]) -> Option<(sf_sketch::ConicFrame, f64, f64)> {
    let f = sf_sketch::ConicFrame::new(false, *p.first()?, *p.get(1)?, 0.0)?;
    let v0 = f.local(*p.get(2)?).1;
    let v1 = p.get(3).map_or(-v0, |q| f.local(*q).1);
    Some((f, v0, v1))
}

/// The hyperbola the clicks make (centre, vertex, a place on the branch, end): the place sets the
/// conjugate semi-axis b from (u/a)^2 - (v/b)^2 = 1, so it must be beyond the vertex along the
/// axis and off it. With three clicks it runs from that place to its mirror in the axis.
pub fn hyperbola_of(p: &[V2]) -> Option<(sf_sketch::ConicFrame, f64, f64)> {
    let axis = sf_sketch::ConicFrame::new(false, *p.first()?, *p.get(1)?, 0.0)?;
    let a = axis.size;
    let (u, v) = axis.local(*p.get(2)?);
    let k = (u / a).powi(2) - 1.0;
    if u <= a || k <= 1e-9 || v.abs() < 1e-9 {
        return None;
    }
    let f = sf_sketch::ConicFrame::new(true, p[0], p[1], v.abs() / k.sqrt())?;
    let v1 = p.get(3).map_or(-v, |q| f.local(*q).1);
    Some((f, v, v1))
}

/// The shapes the clicks so far would make, `cursor` standing for the click to come.
pub fn shapes(tool: Tool, done: &[V2], cursor: V2, sides: usize) -> Vec<Shape> {
    let mut p: Vec<V2> = done.to_vec();
    p.push(cursor);
    match (tool, p.len()) {
        (Tool::Select | Tool::Project, _) | (_, 0 | 1) => vec![],
        (Tool::Ellipse, 2) | (Tool::EllipticArc, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::Ellipse | Tool::EllipticArc, 3) => {
            let (a, b, rot) = ellipse_of(p[0], p[1], p[2]);
            if b > 1e-9 && b <= a {
                vec![Shape::Poly(ellipse_points(p[0], a, b, rot, 0.0, 360.0, 96))]
            } else {
                vec![Shape::Line(p[0], p[1])]
            }
        }
        (Tool::EllipticArc, 4) => {
            // the whole ellipse faintly stands for the start still to be placed
            let (a, b, rot) = ellipse_of(p[0], p[1], p[2]);
            if b > 1e-9 && b <= a {
                vec![Shape::Poly(ellipse_points(p[0], a, b, rot, 0.0, 360.0, 96))]
            } else {
                vec![]
            }
        }
        (Tool::EllipticArc, _) => {
            let (a, b, rot) = ellipse_of(p[0], p[1], p[2]);
            if b > 1e-9 && b <= a {
                let t0 = ellipse_param(p[0], a, b, rot, p[3]);
                let t1 = ellipse_param(p[0], a, b, rot, p[4]);
                vec![Shape::Poly(ellipse_points(p[0], a, b, rot, t0, t1, 96))]
            } else {
                vec![]
            }
        }
        (Tool::Parabola | Tool::Hyperbola, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::Parabola | Tool::Hyperbola, _) => {
            let made = if tool == Tool::Parabola {
                parabola_of(&p)
            } else {
                hyperbola_of(&p)
            };
            match made {
                Some((f, v0, v1)) if (v1 - v0).abs() > 1e-9 => {
                    vec![Shape::Poly(f.samples(v0, v1, 64))]
                }
                _ => vec![Shape::Line(p[0], p[1])],
            }
        }
        (Tool::Move | Tool::Copy | Tool::LinearPattern, _) => vec![Shape::Line(p[0], p[1])],
        (Tool::Line, _) => vec![Shape::Line(p[0], p[1])],
        (Tool::Polyline, _) => vec![Shape::Poly(p)],
        (Tool::Spline, _) => vec![Shape::Poly(smooth_spline(&p))],
        (Tool::Rectangle, _) => vec![Shape::Poly(vec![
            p[0],
            [p[1][0], p[0][1]],
            p[1],
            [p[0][0], p[1][1]],
            p[0],
        ])],
        (Tool::RectangleCentre, _) => {
            let (c, k) = (p[0], p[1]);
            let (dx, dy) = ((k[0] - c[0]).abs(), (k[1] - c[1]).abs());
            vec![Shape::Poly(vec![
                [c[0] - dx, c[1] - dy],
                [c[0] + dx, c[1] - dy],
                [c[0] + dx, c[1] + dy],
                [c[0] - dx, c[1] + dy],
                [c[0] - dx, c[1] - dy],
            ])]
        }
        (Tool::Circle, _) => vec![Shape::Circle(p[0], dist(p[0], p[1]))],
        (Tool::Polygon, _) => {
            let (c, k) = (p[0], p[1]);
            let (r, rot) = (dist(c, k), angle_deg(c, k));
            let mut pts: Vec<V2> = (0..sides)
                .map(|i| {
                    let a = (rot + 360.0 * i as f64 / sides as f64).to_radians();
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect();
            pts.push(pts[0]);
            vec![Shape::Poly(pts)]
        }
        (Tool::Arc, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::Arc, _) => {
            let (c, s, e) = (p[0], p[1], p[2]);
            vec![Shape::Arc(c, dist(c, s), angle_deg(c, s), angle_deg(c, e))]
        }
        (Tool::ArcThreePoints, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::ArcThreePoints, _) => match three_point_arc(p[0], p[2], p[1]) {
            Some((c, r, a0, a1)) => vec![Shape::Arc(c, r, a0, a1)],
            None => vec![Shape::Line(p[0], p[1])],
        },
        (Tool::Slot, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::Slot, _) => {
            let w = slot_width(p[0], p[1], p[2]);
            if w > 0.0 {
                vec![Shape::Poly(slot_outline(p[0], p[1], w))]
            } else {
                vec![Shape::Line(p[0], p[1])]
            }
        }
        (Tool::SlotOverall | Tool::SlotCentre, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::SlotOverall | Tool::SlotCentre, _) => {
            let w = slot_width(p[0], p[1], p[2]);
            match slot_centres(tool, p[0], p[1], w) {
                Some((a, b)) if w > 0.0 => vec![Shape::Poly(slot_outline(a, b, w))],
                _ => vec![Shape::Line(p[0], p[1])],
            }
        }
        (Tool::SlotArcThreePoints | Tool::SlotArcCentre, 2) => vec![Shape::Line(p[0], p[1])],
        (Tool::SlotArcThreePoints | Tool::SlotArcCentre, 3) => {
            // the middle line so far
            match arc_slot_middle(tool, &p) {
                Some((c, r, a0, a1)) => vec![Shape::Arc(c, r, a0, a1)],
                None => vec![Shape::Line(p[0], p[1])],
            }
        }
        (Tool::SlotArcThreePoints | Tool::SlotArcCentre, _) => match arc_slot_middle(tool, &p) {
            Some((c, r, a0, a1)) => {
                let w = arc_slot_width(c, r, p[3]);
                if w > 1e-9 && w / 2.0 < r {
                    vec![Shape::Poly(bent_slot_outline(c, r, a0, a1, w))]
                } else {
                    vec![Shape::Arc(c, r, a0, a1)]
                }
            }
            None => vec![Shape::Line(p[0], p[1])],
        },
        // the edit tools show their own marks
        _ => vec![],
    }
}

/// The command (without `sketch` and `doc`) that draws what the clicks made, or why it cannot.
pub fn build(tool: Tool, pts: &[V2], sides: usize) -> Result<(&'static str, Value), &'static str> {
    let need = |n: usize| {
        if pts.len() >= n {
            Ok(())
        } else {
            Err("Not enough points.")
        }
    };
    match tool {
        Tool::Select | Tool::Project => Err("Nothing to draw."),
        Tool::Ellipse | Tool::EllipticArc => {
            let arc = tool == Tool::EllipticArc;
            need(if arc { 5 } else { 3 })?;
            let (a, b, rot) = ellipse_of(pts[0], pts[1], pts[2]);
            if a < 1e-6 {
                return Err("An ellipse needs a major axis.");
            }
            if b < 1e-6 {
                return Err("An ellipse needs a minor radius: click away from the axis.");
            }
            if b > a {
                return Err(
                    "The minor radius is longer than the major one: click the longer axis first.",
                );
            }
            if !arc {
                return Ok((
                    "sketch.add_ellipse",
                    json!({"center": pts[0], "major_radius": a, "minor_radius": b,
                           "rotation_deg": rot, "weld": true}),
                ));
            }
            let (t0, t1) = (
                ellipse_param(pts[0], a, b, rot, pts[3]),
                ellipse_param(pts[0], a, b, rot, pts[4]),
            );
            if (t1 - t0).rem_euclid(360.0) < 1e-9 {
                return Err("An elliptic arc needs two different angles.");
            }
            Ok((
                "sketch.add_elliptic_arc",
                json!({"center": pts[0], "major_radius": a, "minor_radius": b,
                       "rotation_deg": rot, "start_deg": t0, "end_deg": t1, "weld": true}),
            ))
        }
        Tool::Parabola => {
            need(4)?;
            let (f, v0, v1) =
                parabola_of(pts).ok_or("A parabola needs its focus away from the vertex.")?;
            if (v1 - v0).abs() < 1e-6 {
                return Err("A parabola needs two different ends: click on either side.");
            }
            Ok((
                "sketch.add_parabola",
                json!({"vertex": pts[0], "focus": f.focus(), "start": v0, "end": v1}),
            ))
        }
        Tool::Hyperbola => {
            need(4)?;
            if dist(pts[0], pts[1]) < 1e-6 {
                return Err("A hyperbola needs its vertex away from the centre.");
            }
            let (f, v0, v1) = hyperbola_of(pts).ok_or(
                "Click the start beyond the vertex and off the axis: it sets the width of the branch.",
            )?;
            if (v1 - v0).abs() < 1e-6 {
                return Err("A hyperbola needs two different ends.");
            }
            Ok((
                "sketch.add_hyperbola",
                json!({"center": pts[0], "vertex": pts[1], "minor_radius": f.b,
                       "start": v0, "end": v1}),
            ))
        }
        Tool::Line => {
            need(2)?;
            if dist(pts[0], pts[1]) < 1e-6 {
                return Err("A line needs two different ends.");
            }
            Ok(("sketch.add_line", json!({"from": pts[0], "to": pts[1]})))
        }
        Tool::Polyline => {
            need(2)?;
            let closed = pts.len() >= 4 && dist(pts[0], pts[pts.len() - 1]) < 1e-6;
            let list = if closed { &pts[..pts.len() - 1] } else { pts };
            Ok((
                "sketch.add_polyline",
                json!({"points": list, "closed": closed}),
            ))
        }
        Tool::Rectangle => {
            need(2)?;
            if (pts[0][0] - pts[1][0]).abs() < 1e-6 || (pts[0][1] - pts[1][1]).abs() < 1e-6 {
                return Err("The corners must differ in both x and y.");
            }
            Ok((
                "sketch.add_rectangle",
                json!({"corner1": pts[0], "corner2": pts[1], "weld": true}),
            ))
        }
        Tool::RectangleCentre => {
            need(2)?;
            if (pts[0][0] - pts[1][0]).abs() < 1e-6 || (pts[0][1] - pts[1][1]).abs() < 1e-6 {
                return Err("The corner must differ from the centre in both x and y.");
            }
            Ok((
                "sketch.add_rectangle_center",
                json!({"center": pts[0], "corner": pts[1], "weld": true}),
            ))
        }
        Tool::Circle => {
            need(2)?;
            let r = dist(pts[0], pts[1]);
            if r < 1e-6 {
                return Err("A circle needs a radius.");
            }
            Ok((
                "sketch.add_circle",
                json!({"center": pts[0], "radius": r, "weld": true}),
            ))
        }
        Tool::Arc => {
            need(3)?;
            let r = dist(pts[0], pts[1]);
            let (a0, a1) = (angle_deg(pts[0], pts[1]), angle_deg(pts[0], pts[2]));
            if r < 1e-6 || (a0 - a1).abs() < 1e-9 {
                return Err("An arc needs a radius and two different angles.");
            }
            Ok((
                "sketch.add_arc",
                json!({"center": pts[0], "radius": r, "start_deg": a0, "end_deg": a1,
                       "weld": true}),
            ))
        }
        Tool::Point => {
            need(1)?;
            Ok(("sketch.add_point", json!({"at": pts[0]})))
        }
        Tool::ArcThreePoints => {
            need(3)?;
            if three_point_arc(pts[0], pts[2], pts[1]).is_none() {
                return Err("The three points are on one line: an arc needs a bend.");
            }
            Ok((
                "sketch.add_arc_three_points",
                json!({"start": pts[0], "through": pts[2], "end": pts[1]}),
            ))
        }
        Tool::Slot => {
            need(3)?;
            let w = slot_width(pts[0], pts[1], pts[2]);
            if dist(pts[0], pts[1]) < 1e-6 || w < 1e-6 {
                return Err("A slot needs two ends and a width.");
            }
            Ok((
                "sketch.add_slot",
                json!({"from": pts[0], "to": pts[1], "width": w, "weld": true}),
            ))
        }
        Tool::SlotOverall | Tool::SlotCentre => {
            need(3)?;
            let w = slot_width(pts[0], pts[1], pts[2]);
            if dist(pts[0], pts[1]) < 1e-6 || w < 1e-6 {
                return Err("A slot needs two ends and a width.");
            }
            if slot_centres(tool, pts[0], pts[1], w).is_none() {
                return Err(
                    "An overall slot is longer than it is wide: move the click closer to the line.",
                );
            }
            let kind = if tool == Tool::SlotOverall {
                "overall"
            } else {
                "center_point"
            };
            Ok((
                "sketch.add_slot",
                json!({"from": pts[0], "to": pts[1], "width": w, "kind": kind, "weld": true}),
            ))
        }
        Tool::SlotArcThreePoints | Tool::SlotArcCentre => {
            need(4)?;
            let (c, r, a0, a1) = arc_slot_middle(tool, pts).ok_or(
                "A bent slot needs a bend: the clicks are on one line, or on the same place.",
            )?;
            let w = arc_slot_width(c, r, pts[3]);
            if w < 1e-6 {
                return Err("Click away from the middle line to set the width of the slot.");
            }
            if w / 2.0 >= r {
                return Err(
                    "The slot is wider than its bend allows: click closer to the middle line.",
                );
            }
            if tool == Tool::SlotArcThreePoints {
                return Ok((
                    "sketch.add_arc_slot_three_points",
                    json!({"start": pts[0], "through": pts[2], "end": pts[1], "width": w,
                           "weld": true}),
                ));
            }
            Ok((
                "sketch.add_arc_slot",
                json!({"center": c, "radius": r, "start_deg": a0, "end_deg": a1, "width": w,
                       "weld": true}),
            ))
        }
        Tool::Polygon => {
            need(2)?;
            let r = dist(pts[0], pts[1]);
            if r < 1e-6 {
                return Err("A polygon needs a radius.");
            }
            Ok((
                "sketch.add_polygon",
                json!({"center": pts[0], "radius": r, "sides": sides,
                       "rotation_deg": angle_deg(pts[0], pts[1]), "weld": true}),
            ))
        }
        Tool::Spline => {
            need(2)?;
            Ok(("sketch.add_spline", json!({"points": pts})))
        }
        // the edit tools send their own commands
        _ => Err("Nothing to draw."),
    }
}

// --------------------------------------------------------------------------- constraints

/// What a constraint button does with what is selected: the kind, the points and the entities it
/// takes, and for a dimension the number the geometry has now.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub kind: &'static str,
    pub points: Vec<u64>,
    pub entities: Vec<u64>,
    /// Set for dimensions: millimetres, or degrees for an angle.
    pub value: Option<f64>,
    /// An angle: which of the four corners of the lines it measures (0 to 3).
    pub quadrant: Option<u8>,
}

impl Proposal {
    pub fn args(&self, value: Option<f64>) -> Value {
        let entities: Vec<u64> = self
            .entities
            .iter()
            .copied()
            .filter(|e| !is_axis(*e))
            .collect();
        let mut a = json!({"kind": self.kind, "points": self.points, "entities": entities});
        // (an axis is sent by its name: the session makes the line along it)
        if let Some(axis) = self.entities.iter().copied().find(|e| is_axis(*e)) {
            a["axis"] = json!(if axis == AXIS_X { "x" } else { "y" });
        }
        if let Some(q) = self.quadrant {
            a["quadrant"] = json!(q);
        }
        if let Some(v) = value.or(self.value) {
            a["value"] = json!(v);
        }
        a
    }
}

/// The buttons for constraints, in the order they are shown.
pub const CONSTRAINTS: [&str; 19] = [
    "coincident",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "equal",
    "tangent",
    "concentric",
    "collinear",
    "point_on",
    "midpoint",
    "symmetric",
    "fix",
    "dimension",
    "diameter",
    "angle",
    "radius",
    "arc_length",
    "distance_sym",
];

pub fn constraint_label(kind: &str) -> &'static str {
    match kind {
        "coincident" => "Coincident",
        "horizontal" => "Horizontal",
        "vertical" => "Vertical",
        "parallel" => "Parallel",
        "perpendicular" => "Perpendicular",
        "equal" => "Equal",
        "tangent" => "Tangent",
        "concentric" => "Concentric",
        "collinear" => "Collinear",
        "point_on" => "Point on curve",
        "midpoint" => "Midpoint",
        "symmetric" => "Symmetric",
        "fix" => "Fix",
        "dimension" => "Dimension",
        "diameter" => "Diameter",
        "angle" => "Angle",
        "radius" => "Radius",
        "arc_length" => "Arc length",
        "distance_sym" => "Symmetric dimension",
        _ => "Constraint",
    }
}

/// What a constraint button pressed first (with nothing fitting selected) waits to be clicked:
/// so many points and so many curves of these kinds (`any`: one point or one curve, for Fix).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wants {
    pub points: usize,
    pub curves: usize,
    /// The kinds of curve it takes.
    pub curve: &'static [&'static str],
    /// What the curve is called in the words of the status line.
    pub curve_word: &'static str,
    /// One point or one curve, whichever is clicked (Fix).
    pub any: bool,
}

const LINE: &[&str] = &["line"];
const ROUND: &[&str] = &["circle", "arc"];
const CURVE: &[&str] = &["line", "circle", "arc"];

/// What the constraint button `kind` waits for when it is pressed first and the objects are
/// clicked after (`None`: it has no such mode, as the dimension tools that pick for themselves).
pub fn constraint_wants(kind: &str) -> Option<Wants> {
    let w = |points, curves, curve, curve_word| Wants {
        points,
        curves,
        curve,
        curve_word,
        any: false,
    };
    Some(match kind {
        "coincident" => w(2, 0, CURVE, "curve"),
        "horizontal" | "vertical" => w(0, 1, LINE, "line"),
        "parallel" | "perpendicular" | "collinear" => w(0, 2, LINE, "line"),
        "equal" => w(0, 2, CURVE, "line, circle or arc"),
        "tangent" => w(0, 2, CURVE, "line, circle or arc"),
        "concentric" => w(0, 2, ROUND, "circle or arc"),
        "point_on" => w(1, 1, CURVE, "curve"),
        "midpoint" => w(1, 1, LINE, "line"),
        "symmetric" => w(2, 1, LINE, "line"),
        "diameter" => w(0, 1, ROUND, "circle or arc"),
        "fix" => Wants {
            any: true,
            ..w(0, 0, CURVE, "point or curve")
        },
        _ => return None,
    })
}

/// How many of the points and curves `wants` takes are still to be clicked, `sel` picked.
pub fn still_wanted(wants: Wants, sel: &[Pick]) -> (usize, usize) {
    if wants.any {
        return (usize::from(sel.is_empty()), 0);
    }
    let (p, e) = split(sel);
    // Coincident with an axis takes one point, not two
    if wants.points == 2 && wants.curves == 0 && e.iter().any(|e| is_axis(*e)) {
        return (1usize.saturating_sub(p.len()), 0);
    }
    (
        wants.points.saturating_sub(p.len()),
        wants.curves.saturating_sub(e.len()),
    )
}

/// The status line while a constraint button pressed first waits for clicks: what to click next.
pub fn constraint_prompt(kind: &str, sel: &[Pick]) -> String {
    let label = constraint_label(kind);
    let Some(w) = constraint_wants(kind) else {
        return format!("{label}: select what it holds first.");
    };
    if w.any {
        return format!("{label}: click the point or curve to hold (Esc leaves the tool).");
    }
    let (p, c) = still_wanted(w, sel);
    let more = !sel.is_empty();
    let count = |n: usize, word: &str| -> String {
        match (n, more) {
            (1, false) => format!("a {word}"),
            (1, true) => format!("one more {word}"),
            (2, false) => format!("two {word}s"),
            (n, _) => format!("{n} more {word}s"),
        }
    };
    let mut parts = vec![];
    if p > 0 {
        parts.push(count(p, "point"));
    }
    if c > 0 {
        // "two line, circle or arcs" reads badly: the long words get "two of: ..."
        if c > 1 && w.curve_word.contains(' ') {
            parts.push(format!(
                "two of: {}",
                w.curve_word.replace(", ", "/").replace(" or ", "/")
            ));
        } else {
            parts.push(count(c, w.curve_word));
        }
    }
    format!(
        "{label}: click {} (Esc leaves the tool).",
        parts.join(" and ")
    )
}

impl SketchView {
    /// What a click at `p` picks for a constraint button pressed first that still wants
    /// `points` points and `curves` curves of the kinds `curve`: only what it can take, so a
    /// click on the end of a line picks the line when only lines are wanted.
    pub fn pick_for(&self, p: V2, tol: f64, points: bool, curves: Option<&[&str]>) -> Option<Pick> {
        if points
            && let Some((_, id)) = self
                .points
                .iter()
                .map(|q| (dist(p, q.at), q.id))
                .filter(|(d, _)| *d <= tol)
                .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            return Some(Pick::Point(id));
        }
        let kinds = curves?;
        self.entities
            .iter()
            .filter(|e| kinds.contains(&e.kind.as_str()))
            .map(|e| (self.distance_to(e, p), e.id))
            .filter(|(d, _)| *d <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| Pick::Entity(id))
    }
}

fn split(sel: &[Pick]) -> (Vec<u64>, Vec<u64>) {
    let mut p = vec![];
    let mut e = vec![];
    for s in sel {
        match s {
            Pick::Point(i) => p.push(*i),
            Pick::Entity(i) => e.push(*i),
        }
    }
    (p, e)
}

/// The constraint `button` makes of the selection, or why the selection does not fit it.
pub fn propose(view: &SketchView, button: &str, sel: &[Pick]) -> Result<Proposal, String> {
    let (pts, ents) = split(sel);
    let kind_of = |id: &u64| {
        if is_axis(*id) {
            "line"
        } else {
            view.entity(*id).map_or("", |e| e.kind.as_str())
        }
    };
    if ents.iter().any(|e| is_axis(*e)) && !takes_axis(button) {
        return Err("That cannot be made with an axis. Draw or project a line.".to_owned());
    }
    let all_lines = ents.iter().all(|e| kind_of(e) == "line");
    let all_round = ents.iter().all(|e| matches!(kind_of(e), "circle" | "arc"));
    let mk = |kind: &'static str, points: Vec<u64>, entities: Vec<u64>, value: Option<f64>| {
        Ok(Proposal {
            kind,
            points,
            entities,
            value,
            quadrant: None,
        })
    };
    let wrong = |what: &str| Err(what.to_owned());
    match button {
        "coincident" => {
            if pts.len() == 2 && ents.is_empty() {
                mk("coincident", pts, vec![], None)
            } else if pts.len() == 1 && ents.len() == 1 {
                // a point and a curve (or an axis): the point is put on it
                mk("point_on", pts, ents, None)
            } else {
                wrong("Select two points.")
            }
        }
        "horizontal" | "vertical" => {
            let kind = if button == "horizontal" {
                "horizontal"
            } else {
                "vertical"
            };
            if ents.len() == 1 && pts.is_empty() && all_lines {
                return mk(kind, vec![], ents, None);
            }
            if pts.len() == 2 && ents.is_empty() {
                let joined = view.entities.iter().find(|e| {
                    e.kind == "line"
                        && e.points.len() == 2
                        && pts.iter().all(|p| e.points.contains(p))
                });
                if let Some(l) = joined {
                    return mk(kind, vec![], vec![l.id], None);
                }
                // two points with no line between them are held level or upright with each other
                return mk(kind, pts, vec![], None);
            }
            wrong("Select a line, or two points.")
        }
        "parallel" | "perpendicular" | "collinear" => {
            if ents.len() == 2 && pts.is_empty() && all_lines {
                let kind = match button {
                    "parallel" => "parallel",
                    "perpendicular" => "perpendicular",
                    _ => "collinear",
                };
                mk(kind, vec![], ents, None)
            } else {
                wrong("Select two lines.")
            }
        }
        "equal" => {
            if ents.len() == 2 && pts.is_empty() && (all_lines || all_round) {
                mk("equal", vec![], ents, None)
            } else {
                wrong("Select two lines, or two circles or arcs.")
            }
        }
        "tangent" => {
            let lines = ents.iter().filter(|e| kind_of(e) == "line").count();
            if ents.len() == 2
                && pts.is_empty()
                && lines <= 1
                && ents
                    .iter()
                    .all(|e| matches!(kind_of(e), "line" | "circle" | "arc"))
            {
                mk("tangent", vec![], ents, None)
            } else {
                wrong("Select a line and a circle or arc, or two circles or arcs.")
            }
        }
        "concentric" => {
            if ents.len() == 2 && pts.is_empty() && all_round {
                mk("concentric", vec![], ents, None)
            } else {
                wrong("Select two circles or arcs.")
            }
        }
        "point_on" => {
            if pts.len() == 1
                && ents.len() == 1
                && matches!(kind_of(&ents[0]), "line" | "circle" | "arc")
            {
                mk("point_on", pts, ents, None)
            } else {
                wrong("Select a point and a curve.")
            }
        }
        "midpoint" => {
            if pts.len() == 1 && ents.len() == 1 && all_lines {
                mk("midpoint", pts, ents, None)
            } else {
                wrong("Select a point and a line.")
            }
        }
        "symmetric" => {
            if pts.len() == 2 && ents.len() == 1 && all_lines {
                mk("symmetric", pts, ents, None)
            } else {
                wrong("Select two points and the line they mirror in.")
            }
        }
        "fix" => {
            if sel.is_empty() {
                wrong("Select points or curves to hold.")
            } else {
                mk("fix", pts, ents, None)
            }
        }
        "dimension" => dimension_of(view, &pts, &ents),
        "diameter" => {
            if ents.len() == 1 && pts.is_empty() && all_round {
                let e = view.entity(ents[0]).ok_or("Select a circle or arc.")?;
                mk("diameter", vec![], ents.clone(), Some(2.0 * e.radius))
            } else {
                wrong("Select a circle or arc.")
            }
        }
        "angle" => {
            if ents.len() == 2 && pts.is_empty() && all_lines {
                dimension_of(view, &pts, &ents)
            } else {
                wrong("Select two lines.")
            }
        }
        "radius" => {
            if ents.len() == 1 && pts.is_empty() && all_round {
                let e = view.entity(ents[0]).ok_or("Select a circle or arc.")?;
                mk("radius", vec![], ents.clone(), Some(e.radius))
            } else {
                wrong("Select a circle or arc.")
            }
        }
        "arc_length" => {
            if ents.len() == 1 && pts.is_empty() && kind_of(&ents[0]) == "arc" {
                let e = view.entity(ents[0]).ok_or("Select an arc.")?;
                mk(
                    "arc_length",
                    vec![],
                    ents.clone(),
                    Some(e.radius * (e.end_deg - e.start_deg).rem_euclid(360.0).to_radians()),
                )
            } else {
                wrong("Select an arc.")
            }
        }
        "distance_sym" => {
            if pts.len() == 1 && ents.len() == 1 && all_lines {
                let e = view.entity(ents[0]).ok_or("Select a line.")?;
                let (a, b) = view.line_ends(e).ok_or("Select a line.")?;
                let q = view.at(pts[0]).ok_or("Select a point.")?;
                mk(
                    "distance_sym",
                    pts,
                    ents.clone(),
                    Some(2.0 * segment_line_distance(q, a, b)),
                )
            } else {
                wrong("Select a point and the line it is mirrored in.")
            }
        }
        _ => wrong("Unknown constraint."),
    }
}

/// The dimension that fits what is selected, with the number the geometry has.
fn dimension_of(view: &SketchView, pts: &[u64], ents: &[u64]) -> Result<Proposal, String> {
    let at = |id: u64| view.point(id).map(|p| p.at);
    let kind_of = |id: u64| view.entity(id).map_or("", |e| e.kind.as_str());
    let p = |kind, points: Vec<u64>, entities: Vec<u64>, value| {
        Ok(Proposal {
            kind,
            points,
            entities,
            value: Some(value),
            quadrant: None,
        })
    };
    match (pts, ents) {
        ([a, b], []) => match (at(*a), at(*b)) {
            (Some(x), Some(y)) => p("distance", vec![*a, *b], vec![], dist(x, y)),
            _ => Err("Select two points.".into()),
        },
        ([], [l]) if kind_of(*l) == "line" => {
            let e = view.entity(*l).ok_or("Select a line.")?;
            let (a, b) = view.line_ends(e).ok_or("Select a line.")?;
            p("distance", e.points.clone(), vec![], dist(a, b))
        }
        ([], [o]) if matches!(kind_of(*o), "ellipse" | "elliptic_arc") => {
            // which radius is asked in the window that takes the number
            let e = view.entity(*o).ok_or("Select an ellipse.")?;
            p("radius_major", vec![], vec![*o], e.major)
        }
        ([], [c]) if matches!(kind_of(*c), "circle" | "arc") => {
            let e = view.entity(*c).ok_or("Select a circle or arc.")?;
            p("radius", vec![], vec![*c], e.radius)
        }
        ([], [l1, l2]) if kind_of(*l1) == "line" && kind_of(*l2) == "line" => {
            let (e1, e2) = (
                view.entity(*l1).ok_or("Select two lines.")?,
                view.entity(*l2).ok_or("Select two lines.")?,
            );
            let (a, b) = view.line_ends(e1).ok_or("Select two lines.")?;
            let (c, d) = view.line_ends(e2).ok_or("Select two lines.")?;
            let (d1, d2) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
            let mut prop = p("angle", vec![], vec![*l1, *l2], 0.0)?;
            if crossing(a, b, c, d).is_some() {
                // the corner with the smaller angle, until the person puts the number somewhere else
                let q = sf_sketch::angle::acute_quadrant(d1, d2);
                prop.quadrant = Some(q);
                prop.value = Some(sf_sketch::angle::corner_degrees(d1, d2, q));
            } else {
                let a1 = angle_deg(a, b);
                let a2 = angle_deg(c, d);
                prop.value = Some((a2 - a1).rem_euclid(360.0));
            }
            Ok(prop)
        }
        ([pt], [l]) if kind_of(*l) == "line" => {
            let e = view.entity(*l).ok_or("Select a line.")?;
            let (a, b) = view.line_ends(e).ok_or("Select a line.")?;
            let q = at(*pt).ok_or("Select a point.")?;
            let mut ends = e.points.clone();
            // the session's number is signed by the order of the line's ends: they are given in
            // the order that keeps the point on the side it is on (else it jumps across)
            if (q[0] - a[0]) * (b[1] - a[1]) - (q[1] - a[1]) * (b[0] - a[0]) < 0.0 {
                ends.reverse();
            }
            let mut points = vec![*pt];
            points.extend(ends);
            p(
                "distance_pl",
                points,
                vec![],
                segment_line_distance(q, a, b),
            )
        }
        _ => Err("Select two points, a line, a circle, two lines, or a point and a line.".into()),
    }
}

// ----------------------------------------------------------------- the part behind the sketch

impl SketchView {
    /// Where a place in space falls on the sketch's plane.
    pub fn to_plane(&self, p: [f64; 3]) -> V2 {
        let (n, x) = (self.normal, self.xdir);
        let y = [
            n[1] * x[2] - n[2] * x[1],
            n[2] * x[0] - n[0] * x[2],
            n[0] * x[1] - n[1] * x[0],
        ];
        let d = [
            p[0] - self.origin[0],
            p[1] - self.origin[1],
            p[2] - self.origin[2],
        ];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        [dot(d, x), dot(d, y)]
    }
}

/// An edge of the part as it falls on the sketch's plane, looking straight down its normal.
#[derive(Debug, Clone, PartialEq)]
pub struct Ghost {
    pub body: u32,
    pub edge: usize,
    pub pts: Vec<V2>,
    /// A place on the edge itself, which names it to the session.
    pub mid: [f64; 3],
}

/// The shadows of the edges of the bodies on the sketch's plane. Edges that fall to a point
/// (they run along the normal) are left out.
pub fn ghosts<'a>(
    view: &SketchView,
    bodies: impl IntoIterator<Item = &'a sf_viewport::Body>,
) -> Vec<Ghost> {
    let mut out = vec![];
    for b in bodies {
        for (edge, line) in b.edges.iter().enumerate() {
            if line.len() < 2 {
                continue;
            }
            let pts: Vec<V2> = line.iter().map(|p| view.to_plane(*p)).collect();
            let len: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
            if len < 1e-6 {
                continue;
            }
            let mid = if line.len() == 2 {
                [
                    (line[0][0] + line[1][0]) / 2.0,
                    (line[0][1] + line[1][1]) / 2.0,
                    (line[0][2] + line[1][2]) / 2.0,
                ]
            } else {
                line[line.len() / 2]
            };
            out.push(Ghost {
                body: b.id,
                edge,
                pts,
                mid,
            });
        }
    }
    out
}

/// The shadow nearest a place, within `tol` millimetres.
pub fn pick_ghost(ghosts: &[Ghost], p: V2, tol: f64) -> Option<&Ghost> {
    ghosts
        .iter()
        .map(|g| {
            let d = g
                .pts
                .windows(2)
                .map(|w| segment_distance(p, w[0], w[1]))
                .fold(f64::INFINITY, f64::min);
            (d, g)
        })
        .filter(|(d, _)| *d <= tol)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, g)| g)
}

/// Where two lines (taken as endless) cross.
pub fn crossing(a: V2, b: V2, c: V2, d: V2) -> Option<V2> {
    let (d1, d2) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let w = [c[0] - a[0], c[1] - a[1]];
    let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
    Some([a[0] + d1[0] * t, a[1] + d1[1] * t])
}

//! Editing a 3D sketch (a sketch in space) in the model view. The person starts one from the
//! arrow under *Start 2D Sketch* (*Start 3D Sketch*); the model view stays as it is, and a
//! floating window, *3D Sketch*, holds the tools, the working plane and the constraints. A click
//! in the view lands on a point of the sketch that is near (within `SNAP_PX`), else on the model
//! (a corner when one is near, else the face under the pointer), else on the working plane (XY,
//! XZ or YZ at an offset). The curves are drawn over the view with grips at their points; a grip
//! is dragged to move its point (in the plane through it parallel to the working plane). Every
//! change is a `sketch.*_space*` command, so what the window draws is what an agent draws.

use std::collections::VecDeque;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2};
use serde_json::{Value, json};
use sf_viewport::OrbitCamera;

pub type P3 = [f64; 3];

/// How near (screen points) a click must be to a point of the sketch to land on it.
pub const SNAP_PX: f32 = 8.0;
/// How near a click must be to a curve to pick it.
pub const CURVE_PX: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceTool {
    Select,
    Line,
    Arc,
    Spline,
    Point,
}

impl SpaceTool {
    pub const ALL: [SpaceTool; 5] = [
        SpaceTool::Line,
        SpaceTool::Arc,
        SpaceTool::Spline,
        SpaceTool::Point,
        SpaceTool::Select,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SpaceTool::Select => "Select",
            SpaceTool::Line => "Line",
            SpaceTool::Arc => "Arc",
            SpaceTool::Spline => "Spline",
            SpaceTool::Point => "Point",
        }
    }

    pub fn prompt(self, done: usize) -> &'static str {
        match (self, done) {
            (SpaceTool::Select, _) => "3D sketch: click a point or a curve; drag a grip to move it",
            (SpaceTool::Line, 0) => "3D line: click the start (or press and drag to the end)",
            (SpaceTool::Line, _) => "3D line: click the next point (Escape to stop)",
            (SpaceTool::Arc, 0) => "3D arc: click the start",
            (SpaceTool::Arc, 1) => "3D arc: click the end",
            (SpaceTool::Arc, _) => "3D arc: click a place on the arc",
            (SpaceTool::Spline, 0) => "3D spline: click the first point",
            (SpaceTool::Spline, _) => {
                "3D spline: click the next point (Enter or End Spline to finish)"
            }
            (SpaceTool::Point, _) => "3D point: click where it goes",
        }
    }
}

/// The plane clicks in open space land on: one of the three of the part, moved along its normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPlane {
    XY,
    XZ,
    YZ,
}

impl WorkPlane {
    pub const ALL: [WorkPlane; 3] = [WorkPlane::XY, WorkPlane::XZ, WorkPlane::YZ];

    pub fn label(self) -> &'static str {
        match self {
            WorkPlane::XY => "XY",
            WorkPlane::XZ => "XZ",
            WorkPlane::YZ => "YZ",
        }
    }

    pub fn normal(self) -> P3 {
        match self {
            WorkPlane::XY => [0.0, 0.0, 1.0],
            WorkPlane::XZ => [0.0, 1.0, 0.0],
            WorkPlane::YZ => [1.0, 0.0, 0.0],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpacePointView {
    pub id: u64,
    pub at: P3,
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpaceCurveView {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub samples: Vec<P3>,
    pub length: f64,
}

/// A 3D sketch as `sketch.space_info` tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceView {
    pub feature: i64,
    pub name: String,
    pub points: Vec<SpacePointView>,
    pub curves: Vec<SpaceCurveView>,
    pub constraints: usize,
    pub dof: usize,
    pub solved: bool,
    pub message: String,
    pub path_length: f64,
}

fn p3(v: &Value) -> Option<P3> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

impl SpaceView {
    pub fn from_info(r: &Value) -> Option<SpaceView> {
        let st = &r["status"];
        Some(SpaceView {
            feature: r.get("sketch")?.as_i64()?,
            name: r["name"].as_str().unwrap_or("").to_owned(),
            points: r["points"]
                .as_array()?
                .iter()
                .filter_map(|p| {
                    Some(SpacePointView {
                        id: p["id"].as_u64()?,
                        at: p3(&p["at"])?,
                        fixed: p["fixed"].as_bool().unwrap_or(false),
                    })
                })
                .collect(),
            curves: r["entities"]
                .as_array()?
                .iter()
                .filter_map(|e| {
                    Some(SpaceCurveView {
                        id: e["id"].as_u64()?,
                        kind: e["kind"].as_str()?.to_owned(),
                        points: e["points"]
                            .as_array()
                            .map(|a| a.iter().filter_map(Value::as_u64).collect())
                            .unwrap_or_default(),
                        samples: e["samples"]
                            .as_array()
                            .map(|a| a.iter().filter_map(p3).collect())
                            .unwrap_or_default(),
                        length: e["length"].as_f64().unwrap_or(0.0),
                    })
                })
                .collect(),
            constraints: r["constraints"].as_array().map_or(0, Vec::len),
            dof: st["degrees_of_freedom"].as_u64().unwrap_or(0) as usize,
            solved: st["solved"].as_bool().unwrap_or(true),
            message: st["message"].as_str().unwrap_or("").to_owned(),
            path_length: r["path_length"].as_f64().unwrap_or(0.0),
        })
    }

    pub fn point(&self, id: u64) -> Option<&SpacePointView> {
        self.points.iter().find(|p| p.id == id)
    }

    pub fn curve(&self, id: u64) -> Option<&SpaceCurveView> {
        self.curves.iter().find(|c| c.id == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpacePick {
    Point(u64),
    Curve(u64),
}

/// The 3D sketch being edited.
#[derive(Debug, Clone)]
pub struct SpaceEdit {
    pub doc: usize,
    pub feature: i64,
    pub view: Option<SpaceView>,
    pub tool: SpaceTool,
    pub plane: WorkPlane,
    /// How far the working plane is moved along its normal, in mm.
    pub offset: f64,
    /// The clicks of the shape being drawn, in space.
    pub clicks: Vec<P3>,
    pub selection: Vec<SpacePick>,
    /// The number the Dimension button gives a distance; 0 takes what it measures now.
    pub distance: f64,
    pub busy: bool,
    pub dirty: bool,
    pub queue: VecDeque<(String, Value)>,
    /// Where the pointer lands now, for the preview.
    pub cursor: Option<P3>,
    /// A line drawn by pressing and dragging: where the press was.
    pub drag_draw: Option<Pos2>,
    /// A grip being dragged, and where it is now.
    pub grip: Option<(u64, P3)>,
    /// The grips of the last frame on the screen.
    pub grips: Vec<(u64, Pos2)>,
    /// The curves of the last frame on the screen.
    pub lines: Vec<(u64, Vec<Pos2>)>,
    /// The commands sent, for tests.
    pub sent: usize,
}

impl SpaceEdit {
    pub fn new(doc: usize, feature: i64) -> SpaceEdit {
        SpaceEdit {
            doc,
            feature,
            view: None,
            tool: SpaceTool::Line,
            plane: WorkPlane::XY,
            offset: 0.0,
            clicks: vec![],
            selection: vec![],
            distance: 0.0,
            busy: false,
            dirty: true,
            queue: VecDeque::new(),
            cursor: None,
            drag_draw: None,
            grip: None,
            grips: vec![],
            lines: vec![],
            sent: 0,
        }
    }

    /// A point and the normal of the working plane.
    pub fn plane_frame(&self) -> (P3, P3) {
        let n = self.plane.normal();
        (n.map(|k| k * self.offset), n)
    }

    pub fn choose(&mut self, tool: SpaceTool) {
        self.finish_shape();
        self.tool = tool;
        self.clicks.clear();
    }

    /// Escape: the shape being drawn is let go; with nothing being drawn, the selection.
    pub fn escape(&mut self) {
        if self.tool == SpaceTool::Spline && self.clicks.len() >= 2 {
            self.finish_shape();
        } else if self.clicks.is_empty() {
            self.selection.clear();
        }
        self.clicks.clear();
        self.drag_draw = None;
    }

    /// End a spline: it is drawn through the clicks so far.
    pub fn finish_shape(&mut self) {
        if self.tool == SpaceTool::Spline && self.clicks.len() >= 2 {
            let pts = std::mem::take(&mut self.clicks);
            self.queue
                .push_back(("sketch.add_space_spline".into(), json!({"points": pts})));
        }
    }

    /// A click of a drawing tool that landed at `at`.
    pub fn click(&mut self, at: P3) {
        match self.tool {
            SpaceTool::Select => {}
            SpaceTool::Point => {
                self.queue
                    .push_back(("sketch.add_space_point".into(), json!({"at": at})));
            }
            SpaceTool::Line => {
                if let Some(&from) = self.clicks.last() {
                    if dist(from, at) > 1e-9 {
                        self.queue.push_back((
                            "sketch.add_space_line".into(),
                            json!({"from": from, "to": at}),
                        ));
                        // the next line goes on from the end of this one
                        self.clicks = vec![at];
                    }
                } else {
                    self.clicks.push(at);
                }
            }
            SpaceTool::Arc => {
                self.clicks.push(at);
                if self.clicks.len() == 3 {
                    let c = std::mem::take(&mut self.clicks);
                    if sf_sketch::space::circle_through(c[0], c[2], c[1]).is_some() {
                        self.queue.push_back((
                            "sketch.add_space_arc".into(),
                            json!({"start": c[0], "through": c[2], "end": c[1]}),
                        ));
                    }
                }
            }
            SpaceTool::Spline => self.clicks.push(at),
        }
    }

    /// The constraint a button makes of the selection, as the arguments of
    /// `sketch.constrain_space`, or why the selection does not fit it.
    pub fn propose(&self, button: &str) -> Result<Value, &'static str> {
        let view = self.view.as_ref().ok_or("The 3D sketch is not read yet.")?;
        let pts: Vec<u64> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                SpacePick::Point(p) => Some(*p),
                SpacePick::Curve(_) => None,
            })
            .collect();
        let curves: Vec<u64> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                SpacePick::Curve(c) => Some(*c),
                SpacePick::Point(_) => None,
            })
            .collect();
        let lines: Vec<u64> = curves
            .iter()
            .copied()
            .filter(|c| view.curve(*c).is_some_and(|c| c.kind == "line"))
            .collect();
        let one_line = || {
            if curves.len() == 1 && lines.len() == 1 && pts.is_empty() {
                Ok(lines[0])
            } else {
                Err("Select one line.")
            }
        };
        let two_lines = || {
            if curves.len() == 2 && lines.len() == 2 && pts.is_empty() {
                Ok(json!(lines))
            } else {
                Err("Select two lines.")
            }
        };
        let axis = |b: &str| match b.chars().last() {
            Some('X') => "x",
            Some('Y') => "y",
            _ => "z",
        };
        Ok(match button {
            "Coincident" => {
                if pts.len() == 2 && curves.is_empty() {
                    json!({"kind": "coincident", "points": pts})
                } else {
                    return Err("Select two points.");
                }
            }
            "Dimension" => {
                let ends = if pts.len() == 2 && curves.is_empty() {
                    pts.clone()
                } else {
                    let l = one_line().map_err(|_| "Select two points or one line.")?;
                    view.curve(l).map(|c| c.points.clone()).unwrap_or_default()
                };
                let (Some(a), Some(b)) = (
                    ends.first().and_then(|p| view.point(*p)),
                    ends.get(1).and_then(|p| view.point(*p)),
                ) else {
                    return Err("Select two points or one line.");
                };
                let now = dist(a.at, b.at);
                let value = if self.distance > 0.0 {
                    self.distance
                } else {
                    now
                };
                if value <= 1e-9 {
                    return Err("The two points are at one place: give a distance.");
                }
                json!({"kind": "distance", "points": [a.id, b.id], "value": value})
            }
            "Fix" => {
                if self.selection.is_empty() {
                    return Err("Select points or curves to hold.");
                }
                json!({"kind": "fix", "points": pts, "entities": curves})
            }
            "On Plane" => {
                if pts.len() == 1 && curves.is_empty() {
                    let (o, n) = self.plane_frame();
                    json!({"kind": "on_plane", "points": pts, "plane": {"origin": o, "normal": n}})
                } else {
                    return Err("Select one point: it is held on the working plane.");
                }
            }
            "Equal" => json!({"kind": "equal", "entities": two_lines()?}),
            "Parallel" => json!({"kind": "parallel", "entities": two_lines()?}),
            "Perpendicular" => json!({"kind": "perpendicular", "entities": two_lines()?}),
            b @ ("Parallel to X" | "Parallel to Y" | "Parallel to Z") => {
                json!({"kind": "parallel_axis", "entities": [one_line()?], "axis": axis(b)})
            }
            b @ ("Perpendicular to X" | "Perpendicular to Y" | "Perpendicular to Z") => {
                json!({"kind": "perpendicular_axis", "entities": [one_line()?], "axis": axis(b)})
            }
            _ => return Err("Not a constraint of a 3D sketch."),
        })
    }

    /// Where a place on the screen lands: a point of the sketch within `SNAP_PX`, else what
    /// `model` finds there (a corner or a face of the part), else the working plane.
    pub fn land(
        &self,
        cam: &OrbitCamera,
        size: (f64, f64),
        at: (f64, f64),
        model: impl Fn(P3, P3) -> Option<P3>,
    ) -> Option<P3> {
        if let Some(v) = &self.view {
            let near = v
                .points
                .iter()
                .filter_map(|p| {
                    let (x, y, _) = cam.project(p.at, size.0, size.1)?;
                    let d = (x - at.0).hypot(y - at.1);
                    (d <= f64::from(SNAP_PX)).then_some((d, p.at))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p)) = near {
                return Some(p);
            }
        }
        let (o, d) = cam.ray(at.0, at.1, size.0, size.1);
        if let Some(hit) = model(o, d) {
            return Some(hit);
        }
        let (po, n) = self.plane_frame();
        ray_plane(o, d, po, n)
    }

    /// What a Select click picks: a grip, else a curve.
    pub fn pick(&self, at: Pos2) -> Option<SpacePick> {
        let grip = self
            .grips
            .iter()
            .map(|(id, p)| ((*p - at).length(), *id))
            .filter(|(d, _)| *d <= SNAP_PX)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = grip {
            return Some(SpacePick::Point(id));
        }
        let mut best: Option<(f32, u64)> = None;
        for (id, line) in &self.lines {
            for w in line.windows(2) {
                let d = segment_px(at, w[0], w[1]);
                if d <= CURVE_PX && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, *id));
                }
            }
        }
        best.map(|(_, id)| SpacePick::Curve(id))
    }
}

pub fn dist(a: P3, b: P3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Where a ray meets a plane (only ahead of its start).
pub fn ray_plane(o: P3, d: P3, po: P3, n: P3) -> Option<P3> {
    let dn = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
    if dn.abs() < 1e-12 {
        return None;
    }
    let t = ((po[0] - o[0]) * n[0] + (po[1] - o[1]) * n[1] + (po[2] - o[2]) * n[2]) / dn;
    (t > 0.0).then(|| [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t])
}

fn segment_px(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 <= f32::EPSILON {
        0.0
    } else {
        ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
    };
    (p - (a + ab * t)).length()
}

/// A button of the 3D Sketch window, with its tip (`space:<label>`); `on` draws it pressed in.
fn button(ui: &mut Ui, label: &str, on: bool, why_not: Option<&str>) -> bool {
    let r = ui.add_enabled(why_not.is_none(), egui::Button::selectable(on, label));
    r.widget_info(|| WidgetInfo::selected(WidgetType::Button, why_not.is_none(), on, label));
    crate::tips::on(r, &format!("space:{label}"), label, why_not).clicked()
}

/// The constraint buttons of the window, in their rows.
pub const CONSTRAINT_ROWS: [&[&str]; 3] = [
    &["Coincident", "Dimension", "Fix", "On Plane"],
    &["Equal", "Parallel", "Perpendicular"],
    &[
        "Parallel to X",
        "Parallel to Y",
        "Parallel to Z",
        "Perpendicular to X",
        "Perpendicular to Y",
        "Perpendicular to Z",
    ],
];

/// Every tip key of the window, for the test of the tips.
pub fn tip_keys() -> Vec<String> {
    let mut v: Vec<String> = SpaceTool::ALL
        .iter()
        .map(|t| format!("space:{}", t.label()))
        .collect();
    v.extend(
        WorkPlane::ALL
            .iter()
            .map(|p| format!("space:{}", p.label())),
    );
    for row in CONSTRAINT_ROWS {
        v.extend(row.iter().map(|b| format!("space:{b}")));
    }
    for k in [
        "Plane offset",
        "Distance value",
        "End Spline",
        "Delete",
        "Finish 3D Sketch",
    ] {
        v.push(format!("space:{k}"));
    }
    v
}

impl crate::shell::Shell {
    /// Start editing a 3D sketch.
    pub fn space_enter(&mut self, feature: i64) {
        self.sketch = None;
        self.space = Some(SpaceEdit::new(self.active, feature));
        self.status = format!("3D sketch {feature}: {}", SpaceTool::Line.prompt(0));
    }

    /// Leave the 3D sketch; it stays in the part.
    pub fn space_finish(&mut self) {
        if let Some(mut e) = self.space.take() {
            e.finish_shape();
            if let (Some(l), false) = (&self.live, e.queue.is_empty()) {
                for (name, mut args) in e.queue.drain(..) {
                    args["sketch"] = json!(e.feature);
                    l.command(&name, args);
                }
            }
            let unit = self.docs.get(e.doc).map(|d| d.units).unwrap_or_default();
            self.status = match &e.view {
                Some(v) => format!(
                    "Finished {}: a path {} long",
                    v.name,
                    sf_core::units::length(v.path_length, unit)
                ),
                None => "Finished the 3D sketch".into(),
            };
        }
    }

    pub fn space_escape(&mut self) {
        if let Some(e) = &mut self.space {
            e.escape();
        }
    }

    /// An answer to a command of the 3D sketch. True when it is the sketch's own and nothing else
    /// needs it.
    pub fn space_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        if name == "sketch.new_space" {
            if ok && let Some(id) = result["result"]["sketch"].as_i64() {
                self.space_enter(id);
            }
            return false;
        }
        let Some(e) = &mut self.space else {
            return false;
        };
        if name == "session.undo" || name == "session.redo" {
            e.dirty = true;
            return false;
        }
        if !(name.starts_with("sketch.") && (name.contains("space"))) {
            return false;
        }
        e.busy = false;
        if name == "sketch.space_info" {
            if ok && let Some(v) = SpaceView::from_info(&result["result"]) {
                e.selection.retain(|s| match s {
                    SpacePick::Point(p) => v.point(*p).is_some(),
                    SpacePick::Curve(c) => v.curve(*c).is_some(),
                });
                e.view = Some(v);
            }
            return ok;
        }
        e.dirty = true;
        if !ok {
            e.queue.clear();
            self.status = result["error"]["message"]
                .as_str()
                .unwrap_or("The 3D sketch refused that")
                .to_owned();
            return true;
        }
        if let Some(w) = result["warnings"].as_array().and_then(|w| w.first()) {
            self.status = w.as_str().unwrap_or("").to_owned();
        }
        false
    }

    /// Send the next command of the 3D sketch when the session is free; read the sketch again
    /// when it has changed.
    pub fn space_pump(&mut self) {
        let (Some(live), Some(e)) = (&self.live, &mut self.space) else {
            return;
        };
        if e.busy {
            return;
        }
        let next = if let Some(c) = e.queue.pop_front() {
            Some(c)
        } else if e.dirty {
            e.dirty = false;
            Some(("sketch.space_info".to_owned(), json!({})))
        } else {
            None
        };
        if let Some((name, mut args)) = next {
            args["sketch"] = json!(e.feature);
            e.busy = true;
            e.sent += 1;
            live.command(&name, args);
        }
    }

    /// The pointer in the model view while a 3D sketch is edited: a drawing tool takes the left
    /// button (a press and drag draws a line; the view is turned with the right or middle button),
    /// and in Select a grip is dragged. True while the left button is the sketch's.
    pub fn space_pointer(&mut self, ui: &Ui, i: usize, resp: &egui::Response, rect: Rect) -> bool {
        let Some(e) = self.space.as_ref().filter(|e| e.doc == i) else {
            return false;
        };
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        let local = |p: Pos2| (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
        let doc = &self.docs[i];
        let cam = doc.camera;
        let land = |e: &SpaceEdit, p: Pos2| {
            let (x, y) = local(p);
            e.land(&cam, size, (x, y), |o, d| {
                doc.ray_point(o, d)
                    .map(|hit| doc.snap_to_corner(hit, x, y, size.0, size.1))
            })
        };
        let cursor = resp.hover_pos().and_then(|p| land(e, p));
        let drawing = e.tool != SpaceTool::Select;
        let press = ui.input(|inp| inp.pointer.press_origin());
        let started = resp.drag_started_by(egui::PointerButton::Primary);
        let stopped = resp.drag_stopped();
        let grip_at = press.and_then(|p| match e.pick(p) {
            Some(SpacePick::Point(id)) => Some(id),
            _ => None,
        });
        let release = ui.input(|inp| inp.pointer.interact_pos().or(inp.pointer.latest_pos()));
        // the drag's places, worked out before the edit is borrowed again
        let start_at = if started && drawing && e.clicks.is_empty() {
            press.and_then(|p| land(e, p).map(|w| (p, w)))
        } else {
            None
        };
        let end_at = match (stopped, e.drag_draw, release) {
            (true, Some(a), Some(b)) if (b - a).length() > crate::sketchui::DRAG_DRAW_PX => {
                land(e, b)
            }
            _ => None,
        };
        // a grip follows the pointer in the plane through it parallel to the working plane
        let grip_to = |e: &SpaceEdit, id: u64, p: Pos2| -> Option<P3> {
            let at = e.view.as_ref()?.point(id)?.at;
            let (x, y) = local(p);
            let (o, d) = cam.ray(x, y, size.0, size.1);
            ray_plane(o, d, at, e.plane.normal())
        };
        let moving = match (e.grip, resp.interact_pointer_pos()) {
            (Some((id, _)), Some(p)) => grip_to(e, id, p).map(|w| (id, w)),
            _ => None,
        };
        let grip_start = if started && !drawing {
            grip_at.and_then(|id| Some((id, e.view.as_ref()?.point(id)?.at)))
        } else {
            None
        };
        let e = self.space.as_mut().expect("checked");
        e.cursor = cursor;
        if let Some((p, w)) = start_at
            && e.tool == SpaceTool::Line
        {
            e.drag_draw = Some(p);
            e.click(w);
        }
        if stopped
            && e.drag_draw.take().is_some()
            && let Some(w) = end_at
        {
            e.click(w);
            // a line drawn by dragging is one line: the next starts afresh
            e.clicks.clear();
        }
        if let Some(g) = grip_start {
            e.grip = Some(g);
        }
        if let Some(m) = moving {
            e.grip = Some(m);
        }
        if stopped && let Some((id, to)) = e.grip.take() {
            e.queue.push_back((
                "sketch.move_space_point".into(),
                json!({"point": id, "to": to}),
            ));
        }
        drawing || e.grip.is_some()
    }

    /// A click in the model view while a 3D sketch is edited. True when the sketch took it.
    pub fn space_click(&mut self, ui: &Ui, i: usize, at: Option<Pos2>, rect: Rect) -> bool {
        let (Some(e), Some(p)) = (self.space.as_ref().filter(|e| e.doc == i), at) else {
            return false;
        };
        let shift = ui.input(|inp| inp.modifiers.shift || inp.modifiers.ctrl);
        if e.tool == SpaceTool::Select {
            let picked = e.pick(p);
            let e = self.space.as_mut().expect("checked");
            match (picked, shift) {
                (Some(s), true) => {
                    if let Some(k) = e.selection.iter().position(|x| *x == s) {
                        e.selection.remove(k);
                    } else {
                        e.selection.push(s);
                    }
                }
                (Some(s), false) => e.selection = vec![s],
                (None, false) => e.selection.clear(),
                (None, true) => {}
            }
            self.status = format!("3D sketch: {} selected", e.selection.len());
            return true;
        }
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        let (x, y) = (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
        let doc = &self.docs[i];
        let cam = doc.camera;
        let landed = e.land(&cam, size, (x, y), |o, d| {
            doc.ray_point(o, d)
                .map(|hit| doc.snap_to_corner(hit, x, y, size.0, size.1))
        });
        let e = self.space.as_mut().expect("checked");
        match landed {
            Some(w) => {
                e.click(w);
                self.status = format!(
                    "{} (at {:.3}, {:.3}, {:.3})",
                    e.tool.prompt(e.clicks.len()),
                    w[0],
                    w[1],
                    w[2]
                );
            }
            None => {
                self.status = "3D sketch: that is not on the model nor on the working plane".into()
            }
        }
        true
    }

    /// The curves of the 3D sketch over the model view, its grips, and what the clicks so far
    /// would draw.
    pub fn space_overlay(&mut self, ui: &Ui, rect: Rect, i: usize) {
        let Some(e) = self.space.as_mut().filter(|e| e.doc == i) else {
            return;
        };
        let cam = self.docs[i].camera;
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let to = |p: P3| -> Option<Pos2> {
            cam.project(p, w, h)
                .map(|(x, y, _)| pos2(rect.min.x + x as f32, rect.min.y + y as f32))
        };
        let painter = ui.painter_at(rect);
        e.grips.clear();
        e.lines.clear();
        let t = crate::theme::tokens_of(ui);
        let accent = t.view_hover;
        let chosen = t.view_selected;
        // the working plane: a faint square round where it crosses the axes
        let (po, n) = e.plane_frame();
        let (u, v) = match e.plane {
            WorkPlane::XY => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            WorkPlane::XZ => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            WorkPlane::YZ => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        };
        let _ = n;
        let s = 50.0;
        let corner = |a: f64, b: f64| [0, 1, 2].map(|k| po[k] + u[k] * a + v[k] * b);
        let square: Vec<Pos2> = [(-s, -s), (s, -s), (s, s), (-s, s), (-s, -s)]
            .iter()
            .filter_map(|(a, b)| to(corner(*a, *b)))
            .collect();
        if square.len() == 5 {
            for w in square.windows(2) {
                painter.line_segment([w[0], w[1]], Stroke::new(1.0, t.border_strong));
            }
        }
        if let Some(view) = &e.view {
            for c in &view.curves {
                let pts: Vec<Pos2> = c.samples.iter().filter_map(|p| to(*p)).collect();
                if pts.len() < 2 {
                    continue;
                }
                let col = if e.selection.contains(&SpacePick::Curve(c.id)) {
                    chosen
                } else {
                    accent
                };
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.2, col)));
                e.lines.push((c.id, pts));
            }
            for p in &view.points {
                let at = match e.grip {
                    Some((id, to3)) if id == p.id => to3,
                    _ => p.at,
                };
                let Some(q) = to(at) else { continue };
                let col = if e.selection.contains(&SpacePick::Point(p.id)) {
                    chosen
                } else if p.fixed {
                    t.danger
                } else {
                    Color32::WHITE
                };
                let r = Rect::from_center_size(q, vec2(7.0, 7.0));
                painter.rect_filled(r, 1.0, col);
                painter.rect_stroke(r, 1.0, Stroke::new(1.0, accent), egui::StrokeKind::Middle);
                e.grips.push((p.id, q));
            }
        }
        // the preview: from the clicks so far to where the pointer lands
        if let Some(c) = e.cursor {
            let mut pts = e.clicks.clone();
            pts.push(c);
            let shown: Vec<P3> = match (e.tool, pts.len()) {
                (SpaceTool::Arc, 3) => sf_sketch::space::arc_samples(pts[0], pts[2], pts[1], 32),
                (SpaceTool::Spline, n) if n >= 3 => sf_sketch::space::spline_samples3(&pts, 24 * n),
                _ => pts,
            };
            let screen: Vec<Pos2> = shown.iter().filter_map(|p| to(*p)).collect();
            if screen.len() >= 2 {
                painter.add(egui::Shape::line(screen, Stroke::new(1.4, t.success)));
            }
            if let Some(q) = to(c) {
                painter.circle_stroke(q, 4.0, Stroke::new(1.2, t.success));
            }
        }
    }

    /// The floating *3D Sketch* window: tools, working plane, constraints, Finish.
    pub fn space_window(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.space.take() else {
            return;
        };
        let mut finish = false;
        let mut status: Option<String> = None;
        let unit = self.docs.get(e.doc).map(|d| d.units).unwrap_or_default();
        let centre = self.viewport_rects.get(&e.doc).map_or_else(
            || ctx.content_rect().center(),
            |r| r.right_top() + vec2(-170.0, 120.0),
        );
        egui::Window::new("3D Sketch")
            .default_pos(centre)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Draw").strong());
                ui.horizontal_wrapped(|ui| {
                    for t in SpaceTool::ALL {
                        if button(ui, t.label(), e.tool == t, None) {
                            e.choose(t);
                            status = Some(t.prompt(0).to_owned());
                        }
                    }
                    let why = (e.tool != SpaceTool::Spline || e.clicks.len() < 2)
                        .then_some("Click two or more points with Spline first");
                    if button(ui, "End Spline", false, why) {
                        e.finish_shape();
                    }
                });
                ui.label(egui::RichText::new("Working plane").strong());
                ui.horizontal(|ui| {
                    for p in WorkPlane::ALL {
                        if button(ui, p.label(), e.plane == p, None) {
                            e.plane = p;
                        }
                    }
                    let r = ui.add(egui::DragValue::new(&mut e.offset).speed(1.0).suffix(" mm"));
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::DragValue, true, "Plane offset")
                    });
                    crate::tips::on(r, "space:Plane offset", "Plane offset", None);
                });
                ui.label(egui::RichText::new("Constrain").strong());
                for row in CONSTRAINT_ROWS {
                    ui.horizontal_wrapped(|ui| {
                        for b in row {
                            let fit = e.propose(b);
                            let why = fit.as_ref().err().copied();
                            if button(ui, b, false, why)
                                && let Ok(args) = fit
                            {
                                e.queue.push_back(("sketch.constrain_space".into(), args));
                                e.selection.clear();
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Distance");
                    let r = ui.add(
                        egui::DragValue::new(&mut e.distance)
                            .speed(0.5)
                            .range(0.0..=1.0e6)
                            .suffix(" mm"),
                    );
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::DragValue, true, "Distance value")
                    });
                    crate::tips::on(r, "space:Distance value", "Distance value", None);
                });
                ui.separator();
                if let Some(v) = &e.view {
                    ui.label(format!(
                        "{}: {} DOF, path {}{}",
                        v.name,
                        v.dof,
                        sf_core::units::length(v.path_length, unit),
                        if v.solved { "" } else { " (does not solve)" }
                    ));
                }
                ui.horizontal(|ui| {
                    let curves: Vec<u64> = e
                        .selection
                        .iter()
                        .filter_map(|s| match s {
                            SpacePick::Curve(c) => Some(*c),
                            SpacePick::Point(_) => None,
                        })
                        .collect();
                    let why = curves.is_empty().then_some("Select curves first");
                    if button(ui, "Delete", false, why) {
                        for c in curves {
                            e.queue.push_back((
                                "sketch.remove_space_entity".into(),
                                json!({"entity": c}),
                            ));
                        }
                        e.selection.clear();
                    }
                    if button(ui, "Finish 3D Sketch", false, None) {
                        finish = true;
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !ctx.egui_wants_keyboard_input() {
            e.finish_shape();
        }
        if let Some(s) = status {
            self.status = s;
        }
        self.space = Some(e);
        if finish {
            self.space_finish();
        }
        self.space_pump();
    }
}

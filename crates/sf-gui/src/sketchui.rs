//! The sketch in the window: the canvas the person draws on, the tools and constraints round it,
//! and the list of constraints and dimensions beside it. Everything the person does becomes a
//! command on the session (`sketch.add_line`, `sketch.constrain` and so on), one at a time and
//! in order, so a sketch drawn here is the sketch an agent would have drawn with the same
//! commands, and Undo is the session's.

use std::collections::{HashMap, VecDeque};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, WidgetInfo, WidgetType, pos2, vec2,
};
use serde_json::{Value, json};

use crate::shell::Shell;
use crate::sketchedit::{
    Cam2, Ghost, Pick, Proposal, SCons, SketchView, Snap, SnapKind, Tool, V2, build,
    constraint_label, dist, ghosts, grid_step, pick_ghost, propose, shapes, snap,
};

/// A sketch being edited.
pub struct SketchEdit {
    /// The document it is in (an index into the window's documents).
    pub doc: usize,
    /// The sketch's feature number.
    pub feature: i64,
    pub view: Option<SketchView>,
    pub cam: Cam2,
    pub fitted: bool,
    pub tool: Tool,
    pub clicks: Vec<V2>,
    pub selection: Vec<Pick>,
    pub snap_grid: bool,
    /// The grid is drawn (snapping to it is `snap_grid`).
    pub show_grid: bool,
    pub sides: usize,
    /// A point being dragged.
    pub drag: Option<u64>,
    /// Where the dragged point should be next: the newest wish, sent when the session is free.
    pub pending_move: Option<(u64, V2)>,
    /// A line, circle or arc being dragged (not one of its points): the shape and where the
    /// pointer was when the last shift was asked for.
    pub drag_shape: Option<(u64, V2)>,
    /// How far the dragged shape still has to move: summed, sent when the session is free.
    pub pending_shift: Option<(u64, V2)>,
    /// Commands waiting their turn: the session takes one at a time so they happen in order.
    pub queue: VecDeque<(String, Value)>,
    /// A command has gone out and not come back.
    pub busy: bool,
    /// The sketch has changed (or nothing is known of it): ask for it again.
    pub dirty: bool,
    /// Where the pointer is, after snapping.
    pub hover: Option<Snap>,
    /// A dimension waiting for its number: what it measures now, and what has been typed.
    pub dimension: Option<(Proposal, String)>,
    /// What is typed into the number of a dimension in the list, by constraint.
    pub dim_buf: HashMap<u64, String>,
    /// The Dimension tool and the box that changes a dimension (see `sketchdim`).
    pub dim: crate::sketchdim::DimState,
    /// How many commands have gone out, for tests and the status.
    pub sent: u64,
    /// What is drawn is guide geometry, not part of the profile.
    pub construction: bool,
    /// Lines that are nearly level or upright are made so.
    pub auto_constrain: bool,
    /// Curves and points the constraints still leave loose are drawn in their own colour
    /// ([`free_colour`]); the Format button Free Colour switches it.
    pub free_colour: bool,
    /// What the status line was last given about the freedom of the sketch, so that a later
    /// answer replaces it and nothing else (see [`status_yields`]).
    pub freedom_said: String,
    /// The shadows of the part's edges on the plane, and what they were made from.
    pub ghosts: Vec<Ghost>,
    /// The numbers and choices of the edit tools (fillet radius, offset distance, count ...).
    pub opts: crate::sketchtools::EditOpts,
    ghost_key: Option<(u64, [i64; 6])>,
    /// Where the pointer last was over the canvas (the Offset box needs it after the pointer has
    /// gone up to the box).
    pub last_hover: Option<V2>,
    /// The shape being drawn was started by pressing and dragging (see `drag_draw`).
    draw_drag: Option<Pos2>,
    /// The Tangent arc tool: the line or arc it leaves from, and whether from its last point.
    pub tangent_from: Option<(u64, bool)>,
    /// The Import DXF window, while it is open.
    pub dxf_in: crate::sketchimport::DxfIn,
    /// The Text window.
    pub text: crate::sketchtext::TextDialog,
    /// The Image window, and the pictures it has read.
    pub image: crate::sketchimage::ImageDialog,
    pub pictures: crate::sketchimage::Pictures,
}

/// How far (in screen pixels) the pointer has to travel between press and release for the
/// gesture to be a drag that draws the shape, not a click.
pub const DRAG_DRAW_PX: f32 = 5.0;

impl SketchEdit {
    /// Click-drag-release with a drawing tool of two or more clicks: pressing at P1, dragging
    /// further than `DRAG_DRAW_PX` and releasing at P2 gives the same two points as clicking at
    /// P1 and at P2. A release within the distance leaves the first point waiting, so the shape
    /// goes on as click-move-click.
    fn drag_draw(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, view: &SketchView) {
        if !self.tool.clicks().is_some_and(|n| n >= 2) {
            return;
        }
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        let at = |e: &SketchEdit, p: Pos2| {
            let w = e.cam.to_world(
                (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)),
                size,
            );
            snap(view, w, e.reach(), e.grid()).at
        };
        if resp.drag_started_by(egui::PointerButton::Primary)
            && self.clicks.is_empty()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && rect.contains(p)
        {
            let first = at(self, p);
            self.draw_drag = Some(p);
            self.click(first);
        }
        if let Some(a) = self.draw_drag
            && resp.drag_stopped()
        {
            self.draw_drag = None;
            let end = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()));
            if let Some(b) = end
                && (b - a).length() > DRAG_DRAW_PX
            {
                let second = at(self, b);
                self.click(second);
            }
        }
    }

    pub fn new(doc: usize, feature: i64) -> SketchEdit {
        SketchEdit {
            doc,
            feature,
            view: None,
            cam: Cam2 {
                centre: [0.0, 0.0],
                scale: 4.0,
            },
            fitted: false,
            tool: Tool::Select,
            clicks: vec![],
            selection: vec![],
            // common parametric CAD: the grid is drawn, but clicks land where they are put
            // (and on points and curves), not on the grid, until Snap to Grid is switched on
            snap_grid: false,
            show_grid: true,
            sides: 6,
            drag: None,
            pending_move: None,
            drag_shape: None,
            pending_shift: None,
            queue: VecDeque::new(),
            busy: false,
            dirty: true,
            hover: None,
            dimension: None,
            dim_buf: HashMap::new(),
            dim: crate::sketchdim::DimState::default(),
            sent: 0,
            construction: false,
            auto_constrain: false,
            free_colour: true,
            freedom_said: String::new(),
            ghosts: vec![],
            opts: crate::sketchtools::EditOpts::default(),
            ghost_key: None,
            last_hover: None,
            draw_drag: None,
            tangent_from: None,
            dxf_in: crate::sketchimport::DxfIn::default(),
            text: crate::sketchtext::TextDialog::default(),
            image: crate::sketchimage::ImageDialog::default(),
            pictures: crate::sketchimage::Pictures::default(),
        }
    }

    /// The arc the Tangent arc tool would draw to the pointer.
    pub fn tangent_preview(&self, cursor: V2) -> Vec<crate::sketchedit::Shape> {
        let (Some((id, at_end)), Some(start), Some(v)) =
            (self.tangent_from, self.clicks.first(), &self.view)
        else {
            return vec![];
        };
        v.continuation(id, at_end)
            .and_then(|d| crate::sketchedit::tangent_arc(*start, d, cursor))
            .map_or_else(Vec::new, |(c, r, a0, a1)| {
                vec![crate::sketchedit::Shape::Arc(c, r, a0, a1)]
            })
    }

    /// Give the session a command for this sketch, after those already waiting.
    pub fn send(&mut self, name: &str, args: Value) {
        self.queue.push_back((name.to_owned(), args));
    }

    pub fn choose(&mut self, tool: Tool) {
        self.tool = tool;
        self.image.picks.clear();
        self.image.scaling = None;
        if tool == Tool::Image {
            self.image.open = true;
        }
        self.clicks.clear();
        self.tangent_from = None;
        self.dim.disarm();
        if tool.takes_selection() {
            // what was picked with the Select tool is what the edit tool works on; a sketch
            // point picked is the point's own entity
            let own: Vec<(u64, u64)> = self.view.as_ref().map_or_else(Vec::new, |v| {
                v.entities
                    .iter()
                    .filter(|e| e.kind == "point")
                    .filter_map(|e| Some((*e.points.first()?, e.id)))
                    .collect()
            });
            for s in &mut self.selection {
                if let Pick::Point(p) = *s
                    && let Some((_, ent)) = own.iter().find(|(pid, _)| *pid == p)
                {
                    *s = Pick::Entity(*ent);
                }
            }
            self.selection.retain(|s| matches!(s, Pick::Entity(_)));
        } else {
            self.selection.clear();
        }
    }

    /// A click on the canvas with a drawing tool: the point is kept, and the shape is drawn when
    /// the tool has what it needs. Returns what was said, if the shape could not be drawn.
    pub fn click(&mut self, at: V2) -> Option<String> {
        let tool = self.tool;
        if tool == Tool::ArcTangent && self.clicks.is_empty() {
            // the first click must be on an end of a line or arc: the new arc leaves from there
            let found = self.view.as_ref().and_then(|v| v.curve_end_at(at));
            match found {
                Some(f) => self.tangent_from = Some(f),
                None => return Some("Tangent arc: click the end of a line or an arc".into()),
            }
        }
        self.clicks.push(at);
        if tool.clicks().is_some_and(|n| self.clicks.len() >= n) {
            return self.finish_shape();
        }
        // a polyline closed by a click on its start is done
        if tool == Tool::Polyline
            && self.clicks.len() >= 4
            && dist(self.clicks[0], *self.clicks.last().unwrap_or(&at)) < 1e-6
        {
            return self.finish_shape();
        }
        None
    }

    /// Draw what the clicks so far make, and start over.
    pub fn finish_shape(&mut self) -> Option<String> {
        let pts = std::mem::take(&mut self.clicks);
        if self.tool == Tool::ArcTangent {
            let from = self.tangent_from.take();
            let (Some((id, at_end)), Some(to), Some(v)) = (from, pts.get(1), &self.view) else {
                return Some("Tangent arc: click the end of a line or an arc first".into());
            };
            let Some(d) = v.continuation(id, at_end) else {
                return Some("That curve has no direction to continue".into());
            };
            let start = pts.first()?;
            if crate::sketchedit::tangent_arc(*start, d, *to).is_none() {
                return Some("The end is straight ahead of the curve: an arc needs a bend".into());
            }
            let mut args = json!({"from_entity": id, "at_end": at_end, "to": to});
            if self.construction {
                args["construction"] = json!(true);
            }
            self.send("sketch.add_arc_tangent", args);
            return None;
        }
        match build(self.tool, &pts, self.sides) {
            Ok((name, mut args)) => {
                if name == "sketch.add_point"
                    && let (Some(v), Some(at)) = (&self.view, pts.first())
                    && let Some(extra) = v.point_ties(*at).as_object()
                {
                    for (k, x) in extra {
                        args[k.as_str()] = x.clone();
                    }
                }
                let takes = |n: &str| {
                    matches!(
                        n,
                        "sketch.add_point"
                            | "sketch.add_arc_three_points"
                            | "sketch.add_line"
                            | "sketch.add_polyline"
                            | "sketch.add_circle"
                            | "sketch.add_arc"
                            | "sketch.add_spline"
                    )
                };
                if self.construction && takes(name) {
                    args["construction"] = json!(true);
                }
                if self.auto_constrain && matches!(name, "sketch.add_line" | "sketch.add_polyline")
                {
                    args["auto_constrain"] = json!(true);
                }
                self.send(name, args);
                None
            }
            Err(why) => Some(why.to_owned()),
        }
    }

    /// Escape: take back the clicks, then the tool, then the selection.
    pub fn escape(&mut self) {
        if self.dimension.take().is_some() {
            self.dim.message.clear();
            return;
        }
        if self.dim.escape() {
            return;
        }
        if !self.clicks.is_empty() {
            self.clicks.clear();
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else {
            self.selection.clear();
        }
    }

    /// Take away the curves that are selected (the Delete button and the Delete key).
    pub fn delete_selected(&mut self) {
        for s in std::mem::take(&mut self.selection) {
            match s {
                Pick::Entity(id) => self.send("sketch.remove_entity", json!({"entity": id})),
                // a sketch point is picked by its point: its entity is what goes
                Pick::Point(p) => {
                    let own = self.view.as_ref().and_then(|v| {
                        v.entities
                            .iter()
                            .find(|e| e.kind == "point" && e.points.first() == Some(&p))
                            .map(|e| e.id)
                    });
                    if let Some(id) = own {
                        self.send("sketch.remove_entity", json!({"entity": id}));
                    }
                }
            }
        }
    }

    /// Whether a constraint of this kind fits what is selected, and if it does, what it would be.
    pub fn constraint_fit(&self, kind: &str) -> Option<Result<Proposal, String>> {
        self.view
            .as_ref()
            .map(|v| propose(v, kind, &self.selection))
    }

    /// The button of a constraint: it is sent to the session, or, when it takes a number, asked
    /// for. Returns what to say in the status line.
    pub fn apply_constraint(&mut self, kind: &str) -> Option<String> {
        let label = constraint_label(kind);
        match self.constraint_fit(kind)? {
            Ok(p) if p.value.is_some() => {
                let text = crate::params::trim_number(p.value.unwrap_or(0.0));
                self.dimension = Some((p, text));
                None
            }
            Ok(p) => {
                self.send("sketch.constrain", p.args(None));
                Some(format!("{label}..."))
            }
            Err(why) => Some(why),
        }
    }

    pub fn is_selected(&self, p: Pick) -> bool {
        self.selection.contains(&p)
    }

    pub fn select(&mut self, p: Option<Pick>, add: bool) {
        match (p, add) {
            (None, false) => self.selection.clear(),
            (None, true) => {}
            (Some(p), false) => self.selection = vec![p],
            (Some(p), true) => {
                if let Some(at) = self.selection.iter().position(|s| *s == p) {
                    self.selection.remove(at);
                } else {
                    self.selection.push(p);
                }
            }
        }
    }

    /// The tolerance for picking, in millimetres: eight points on the screen.
    pub fn reach(&self) -> f64 {
        8.0 / self.cam.scale
    }

    pub(crate) fn grid(&self) -> Option<f64> {
        self.snap_grid.then(|| grid_step(self.cam.scale))
    }
}

pub(crate) fn kind_name(kind: &str) -> String {
    let mut s = kind.replace('_', " ");
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    s
}

/// A short mark for a constraint on the canvas.
fn glyph(kind: &str) -> &'static str {
    match kind {
        "horizontal" => "H",
        "vertical" => "V",
        "parallel" => "//",
        "perpendicular" => "_|_",
        "equal" => "=",
        "tangent" => "T",
        "concentric" => "(o)",
        "collinear" => "==",
        "point_on" => "on",
        "midpoint" => "M",
        "symmetric" => "S",
        "coincident" => "C",
        "fix" | "ground" => "F",
        _ => "",
    }
}

/// Whether the status line may be given the sketch's freedom now: it is empty, still has what the
/// sketch put there last time, is the greeting of a new sketch, or is a message that was only
/// waiting for the answer ("Coincident...") or the plain "sketch.add_slot: done" of an answered
/// command. Anything else (a warning, "Snap to Grid is on") stays
/// until something replaces it.
pub fn status_yields(status: &str, last_freedom: &str) -> bool {
    status.is_empty()
        || status == last_freedom
        || status.starts_with("Sketch ")
        || status.ends_with("...")
        || (status.starts_with("sketch.") && status.ends_with(": done"))
}

/// The colour of a curve or point that is not yet held by the constraints, on the dark or the
/// light canvas: violet, not the blue of the hover and of the shape being drawn. Held geometry
/// keeps the ink of the canvas. Both are at least 4.5:1 against the canvas.
pub fn free_colour(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(176, 140, 255)
    } else {
        Color32::from_rgb(100, 50, 190)
    }
}

/// The ground of the sketch canvas and the ink of held geometry on it, dark or light.
pub fn canvas_colours(dark: bool) -> (Color32, Color32) {
    if dark {
        (
            Color32::from_rgb(28, 30, 34),
            Color32::from_rgb(225, 228, 232),
        )
    } else {
        (
            Color32::from_rgb(250, 250, 248),
            Color32::from_rgb(30, 32, 36),
        )
    }
}

/// What the status line says when a new dimension would have over-constrained the sketch and
/// was made a reference dimension instead (`actions::said`).
pub const OVER_TO_REFERENCE: &str = "That dimension would over-constrain the sketch, so it is a \
     reference dimension (in brackets): it shows the size and does not drive it.";

impl Shell {
    /// Start a new sketch on a plane, or edit one that is there.
    pub fn sketch_enter(&mut self, feature: i64) {
        self.space = None;
        let mut e = SketchEdit::new(self.active, feature);
        (e.snap_grid, e.show_grid) = self.sketch_grid;
        e.free_colour = self.sketch_free_colour;
        self.sketch = Some(e);
        self.status = format!("Sketch {feature}: draw with the tools of the Sketch tab");
    }

    pub fn sketch_new(&mut self, plane: &str) {
        if let Some(l) = &self.live {
            l.command("sketch.new", json!({"plane": plane}));
            self.status = format!("Sketch on {plane}...");
        }
        self.plane_open = false;
    }

    /// Leave the sketch. It stays in the part, as a feature.
    pub fn sketch_finish(&mut self) {
        if let Some(e) = self.sketch.take() {
            self.status = match e.view {
                Some(v) if v.regions.unwrap_or(0) > 0 => {
                    format!(
                        "Finished {}: {} closed region(s) to use",
                        v.name,
                        v.regions.unwrap_or(0)
                    )
                }
                Some(v) => format!("Finished {}", v.name),
                None => "Finished the sketch".into(),
            };
        }
    }

    pub fn sketch_escape(&mut self) {
        if let Some(e) = &mut self.sketch {
            e.escape();
        }
    }

    /// An answer to a command of the sketch. Returns true when it was one.
    pub fn sketch_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        if name == "sketch.new" {
            if ok && let Some(id) = result["result"]["sketch"].as_i64() {
                self.sketch_enter(id);
            }
            return false;
        }
        let undo = name == "session.undo" || name == "session.redo";
        let Some(e) = &mut self.sketch else {
            return false;
        };
        if undo {
            e.dirty = true;
            return false;
        }
        if !name.starts_with("sketch.") {
            return false;
        }
        e.busy = false;
        if name == "sketch.info" {
            if ok && let Some(v) = SketchView::from_info(&result["result"]) {
                e.selection.retain(|s| match s {
                    Pick::Point(i) => v.point(*i).is_some(),
                    Pick::Entity(i) => v.entity(*i).is_some(),
                });
                e.dim.rebase(&v);
                // the status line tells how far the sketch is held, unless it is telling
                // something else that the person has not read yet
                if let Some(said) = v.freedom_text() {
                    if status_yields(&self.status, &e.freedom_said) {
                        self.status.clone_from(&said);
                    }
                    e.freedom_said = said;
                }
                e.view = Some(v);
                e.images_wanted();
            }
            return !ok;
        }
        if name == "sketch.underlay_data" {
            if ok && let Some(why) = e.image_arrived(&result["result"]) {
                self.status = why;
            }
            return false;
        }
        // something changed it, or failed to
        if name == "sketch.constrain" && ok {
            e.dim.constrained(&result["result"]);
        }
        if name == "sketch.import_dxf" && ok {
            let r = &result["result"];
            let left_out: Vec<String> = r["skipped"]
                .as_object()
                .map(|o| o.iter().map(|(k, n)| format!("{k} x{n}")).collect())
                .unwrap_or_default();
            let mut said = format!(
                "Read {} lines, {} circles and {} arcs from the DXF file",
                r["lines"], r["circles"], r["arcs"]
            );
            if !left_out.is_empty() {
                said += &format!("; not read: {}", left_out.join(", "));
            }
            e.dirty = true;
            self.status = said;
            return false;
        }
        e.dirty = true;
        if !ok {
            e.queue.clear();
        }
        false
    }

    /// Send the next command of the sketch if the session is free, and ask for the sketch when
    /// it has changed.
    pub fn sketch_pump(&mut self) {
        let Some(live) = &self.live else {
            return;
        };
        let Some(e) = &mut self.sketch else {
            return;
        };
        if e.busy {
            return;
        }
        let next = if let Some(c) = e.queue.pop_front() {
            Some(c)
        } else if let Some((p, to)) = e.pending_move.take() {
            Some((
                "sketch.move_point".to_owned(),
                json!({"point": p, "to": to}),
            ))
        } else if let Some((id, d)) = e.pending_shift.take() {
            Some((
                "sketch.move".to_owned(),
                json!({"entities": [id], "delta": d}),
            ))
        } else if e.dirty {
            e.dirty = false;
            Some(("sketch.info".to_owned(), json!({})))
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

    /// The window that asks which plane to draw on.
    pub fn sketch_plane_ui(&mut self, ctx: &egui::Context) {
        if !self.plane_open {
            return;
        }
        let mut open = true;
        let mut chosen: Option<&'static str> = None;
        let mut chosen_named: Option<String> = None;
        let mut on_face: Option<[f64; 3]> = None;
        // in the middle of the view, not in the corner of the window
        let centre = self
            .viewport_rects
            .get(&self.active)
            .map_or_else(|| ctx.content_rect().center(), |r| r.center());
        egui::Window::new("Sketch plane")
            .pivot(Align2::CENTER_CENTER)
            .default_pos(centre)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Draw on which plane?");
                for (plane, label) in [
                    ("XY", "XY plane (top)"),
                    ("XZ", "XZ plane (front)"),
                    ("YZ", "YZ plane (right)"),
                ] {
                    if ui.button(label).clicked() {
                        chosen = Some(plane);
                    }
                }
                // the work planes, and the planes of the coordinate systems, of the part
                if let Some(doc) = self.docs.get(self.active) {
                    let names = crate::workui::WorkNames::from_features(&doc.features);
                    for (value, label) in names.planes.iter().skip(3) {
                        if ui.button(label).clicked() {
                            chosen_named = Some(value.clone());
                        }
                    }
                }
                let face = self
                    .docs
                    .get(self.active)
                    .filter(|d| d.face_selected())
                    .and_then(|d| d.element_point());
                let b = ui.add_enabled(face.is_some(), egui::Button::new("On the selected face"));
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, face.is_some(), "On the selected face")
                });
                if b.clicked() {
                    on_face = face;
                }
            });
        if let Some(p) = chosen {
            self.sketch_new(p);
        }
        if let Some(p) = chosen_named {
            self.sketch_new(&p);
        }
        if let Some(at) = on_face {
            if let Some(l) = &self.live {
                l.command("sketch.new", json!({"face": {"near": at}}));
                self.status = "Sketch on the face...".into();
            }
            self.plane_open = false;
        }
        if !open {
            self.plane_open = false;
        }
    }

    /// The canvas and what is round it, in place of the 3D view.
    pub fn sketch_canvas(&mut self, ui: &mut egui::Ui, reserve: f32) {
        let Some(mut e) = self.sketch.take() else {
            return;
        };
        let mut status: Option<String> = None;
        self.refresh_ghosts(&mut e);
        self.sketch_strip(ui, &mut e, &mut status);
        let mut avail = ui.available_size();
        avail.y = (avail.y - reserve - 22.0).max(60.0);
        let list_w = 250.0_f32.min(avail.x * 0.4);
        ui.horizontal_top(|ui| {
            let (rect, resp) = ui.allocate_exact_size(
                vec2(avail.x - list_w - 8.0, avail.y),
                Sense::click_and_drag(),
            );
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "Sketch canvas"));
            self.sketch_input(ui, &resp, rect, &mut e, &mut status);
            sketch_paint(ui, rect, &e, self.dark);
            // (inside a horizontal row the list would run sideways: one row down for each constraint)
            ui.allocate_ui_with_layout(
                vec2(list_w, avail.y),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    self.sketch_list(ui, &mut e, &mut status);
                },
            );
        });
        // the prompt for the next click
        let prompt = crate::sketchdim::prompt(&e).unwrap_or_else(|| e.prompt().to_owned());
        ui.label(prompt);
        self.sketch_dimension_window(ui.ctx(), &mut e);
        self.sketch_import_window(ui.ctx(), &mut e);
        self.sketch_text_window(ui.ctx(), &mut e);
        self.sketch_image_window(ui.ctx(), &mut e);
        if let Some(s) = status {
            self.status = s;
        }
        self.sketch = Some(e);
        self.quick_flush();
        self.sketch_pump();
    }

    /// Make the shadows of the part again when the part or the plane has changed.
    fn refresh_ghosts(&self, e: &mut SketchEdit) {
        let (Some(v), Some(d)) = (&e.view, self.docs.get(e.doc)) else {
            return;
        };
        let shown = d.bodies.iter().filter(|b| !d.hidden.contains(&b.id));
        let revs: u64 = shown
            .clone()
            .map(|b| b.revision.wrapping_add(u64::from(b.id)))
            .fold(0, u64::wrapping_add);
        let plane = [v.origin, v.normal].concat();
        let key = (
            revs,
            std::array::from_fn(|i| (plane[i] * 1000.0).round() as i64),
        );
        if e.ghost_key != Some(key) {
            e.ghosts = ghosts(v, shown);
            e.ghost_key = Some(key);
        }
    }

    /// What is under the ribbon's tools and above the canvas: the number of sides of a polygon,
    /// the numbers of an edit tool, and how far the sketch is solved. (The tools, the
    /// constraints and the rest are the buttons of the Sketch tab of the ribbon.)
    fn sketch_strip(&mut self, ui: &mut egui::Ui, e: &mut SketchEdit, status: &mut Option<String>) {
        if e.tool.is_edit() {
            ui.horizontal_wrapped(|ui| {
                if let Some(s) = crate::sketchtools::options_row(ui, e) {
                    *status = Some(s);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if e.tool == Tool::Polygon {
                ui.add(
                    egui::DragValue::new(&mut e.sides)
                        .range(3..=64)
                        .prefix("sides "),
                )
                .widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, "Polygon sides"));
            }
            // the badge
            if let Some(v) = &e.view {
                let (text, colour) = if !v.conflicting.is_empty() || !v.solved {
                    (
                        if v.conflicting.is_empty() {
                            "Cannot be solved".to_owned()
                        } else {
                            format!("Conflicting constraints: {}", v.conflicting.len())
                        },
                        Color32::from_rgb(220, 70, 60),
                    )
                } else if v.fully {
                    (
                        "Fully constrained".to_owned(),
                        Color32::from_rgb(60, 170, 90),
                    )
                } else {
                    (
                        format!("{} degrees of freedom", v.dof),
                        Color32::from_rgb(220, 160, 40),
                    )
                };
                ui.colored_label(colour, text);
            }
        });
    }

    /// The pointer on the canvas.
    fn sketch_input(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        rect: Rect,
        e: &mut SketchEdit,
        status: &mut Option<String>,
    ) {
        let size = (f64::from(rect.width()), f64::from(rect.height()));
        if !e.fitted
            && let Some(v) = &e.view
        {
            let (lo, hi) = v.bounds();
            e.cam = Cam2::fit(lo, hi, size);
            if v.entities.is_empty() {
                e.cam.scale = 4.0;
            }
            e.fitted = true;
        }
        let to_screen = |p: Pos2| (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
        let hover = resp.hover_pos().filter(|p| rect.contains(*p));
        e.hover = match (&e.view, hover) {
            (Some(v), Some(p)) => {
                let w = e.cam.to_world(to_screen(p), size);
                Some(if !e.tool.snaps() {
                    Snap {
                        at: w,
                        kind: SnapKind::Free,
                    }
                } else if e.tool == Tool::Point {
                    crate::sketchedit::snap_for_point(v, w, e.reach(), e.grid())
                } else {
                    snap(v, w, e.reach(), e.grid())
                })
            }
            _ => None,
        };
        if let Some(h) = e.hover {
            e.last_hover = Some(h.at);
        }
        // zoom with the wheel, about the pointer
        if let Some(p) = hover {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                e.cam
                    .zoom((f64::from(scroll) * 0.0015).exp(), to_screen(p), size);
            }
        }
        // a right drag that starts on a sketch object opens the radial quick menu (Ctrl: the set
        // of the open sketch); one that starts on nothing moves the view
        use crate::quickmenu::{Context, Scope};
        self.quick_start(ui, resp, Scope::Sketch, Context::Sketch, |_| {
            let p = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| rect.contains(*p))?;
            let w = e.cam.to_world(to_screen(p), size);
            let pick = e.view.as_ref().and_then(|v| v.pick(w, e.reach()))?;
            if !e.is_selected(pick) {
                e.select(Some(pick), false);
            }
            Some(Context::SketchEntity)
        });
        let radial = self.quick_step(ui, Scope::Sketch, Some(&*e));
        // pan with the middle or right button
        if resp.dragged_by(egui::PointerButton::Middle)
            || (resp.dragged_by(egui::PointerButton::Secondary) && !radial)
        {
            let d = resp.drag_delta();
            e.cam.pan(f64::from(d.x), f64::from(d.y));
        }
        let shift = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let Some(view) = e.view.clone() else {
            return;
        };
        // the Dimension tool, and a double click on the number of a dimension
        if crate::sketchdim::input(resp, rect, e, status, &view) {
            return;
        }
        if e.tool == Tool::Select {
            // pick up a point
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
                && rect.contains(p)
            {
                let w = e.cam.to_world(to_screen(p), size);
                if let Some(Pick::Point(id)) = view.pick(w, e.reach())
                    && view.point(id).is_some_and(|q| !q.origin)
                {
                    e.drag = Some(id);
                    e.selection = vec![Pick::Point(id)];
                } else if let Some(Pick::Entity(id)) = view.pick(w, e.reach()) {
                    // a line, circle or arc is dragged whole, as it lies
                    e.drag_shape = Some((id, w));
                    e.selection = vec![Pick::Entity(id)];
                }
            }
            if let (Some((id, last)), true) =
                (e.drag_shape, resp.dragged_by(egui::PointerButton::Primary))
                && let Some(p) = resp.interact_pointer_pos()
            {
                let w = e.cam.to_world(to_screen(p), size);
                let d = [w[0] - last[0], w[1] - last[1]];
                if d[0].hypot(d[1]) > 1e-9 {
                    let (_, sum) = e.pending_shift.take().unwrap_or((id, [0.0, 0.0]));
                    e.pending_shift = Some((id, [sum[0] + d[0], sum[1] + d[1]]));
                    e.drag_shape = Some((id, w));
                }
            }
            if let (Some(id), true) = (e.drag, resp.dragged_by(egui::PointerButton::Primary))
                && let Some(p) = resp.interact_pointer_pos()
            {
                let w = e.cam.to_world(to_screen(p), size);
                let to = snap(&view, w, 0.0, e.grid()).at;
                e.pending_move = Some((id, to));
            }
            if resp.drag_stopped() {
                let point = e.drag.take().is_some();
                let shape = e.drag_shape.take().is_some();
                e.dirty |= point || shape;
            }
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                let w = e.cam.to_world(to_screen(p), size);
                e.select(view.pick(w, e.reach()), shift);
            }
            // a double click on a text changes it
            // (a click soon after another one, on a button say, makes the second of a double click a triple)
            if (resp.double_clicked_by(egui::PointerButton::Primary)
                || resp.triple_clicked_by(egui::PointerButton::Primary))
                && let Some(p) = resp.interact_pointer_pos()
                && let Some(Pick::Entity(id)) =
                    view.pick(e.cam.to_world(to_screen(p), size), e.reach())
                && view.entity(id).is_some_and(|x| x.text.is_some())
            {
                e.text_edit(id);
            }
            // delete what is selected
            if ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
                && !ui.ctx().egui_wants_keyboard_input()
            {
                e.delete_selected();
            }
        } else if e.tool.is_edit() {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                let raw = e.cam.to_world(to_screen(p), size);
                let snapped = snap(&view, raw, e.reach(), e.grid()).at;
                if let Some(why) = e.edit_click(&view, raw, snapped, shift) {
                    *status = Some(why);
                }
            }
        } else if e.tool == Tool::Image {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(s) = e.hover
                && let Some(why) = e.image_click(s.at)
            {
                *status = Some(why);
            }
        } else if e.tool == Tool::Text {
            if resp.clicked_by(egui::PointerButton::Primary)
                && !e.text.open
                && let Some(s) = e.hover
            {
                e.text_new(s.at);
            }
        } else if e.tool == Tool::Project {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(s) = e.hover
            {
                match pick_ghost(&e.ghosts, s.at, e.reach()) {
                    Some(g) => {
                        let args = json!({"edges": [{"near": g.mid}]});
                        e.send("sketch.project_edges", args);
                        *status = Some("Projecting the edge...".into());
                    }
                    None => *status = Some("There is no edge of the part there".into()),
                }
            }
        } else {
            e.drag_draw(ui, resp, rect, &view);
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(s) = e.hover
            {
                if resp.double_clicked() {
                    // the second click of a double click ends the shape; it is not a point
                    if e.clicks.len() >= 2 {
                        *status = e.finish_shape();
                    }
                } else if let Some(why) = e.click(s.at) {
                    *status = Some(why);
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !ui.ctx().egui_wants_keyboard_input()
                && e.tool.clicks().is_none()
                && e.clicks.len() >= 2
            {
                *status = e.finish_shape();
            }
        }
    }

    /// The constraints and dimensions of the sketch, with their numbers.
    fn sketch_list(&mut self, ui: &mut egui::Ui, e: &mut SketchEdit, status: &mut Option<String>) {
        ui.heading("Constraints");
        let Some(v) = e.view.clone() else {
            ui.label("Reading the sketch...");
            return;
        };
        if !v.conflicts.is_empty() {
            let red = Color32::from_rgb(220, 70, 60);
            ui.colored_label(red, format!("Conflicts ({})", v.conflicts.len()));
            ui.label("These cannot all hold. Delete one to put the sketch right:");
            for c in &v.conflicts {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(red, &c.description);
                    let b = ui.small_button("Delete");
                    b.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Delete conflicting constraint {}", c.constraint),
                        )
                    });
                    let b = crate::tips::on(
                        b,
                        "sketch:Delete conflicting constraint",
                        "Delete conflicting constraint",
                        None,
                    );
                    if b.clicked() {
                        e.send(
                            "sketch.remove_constraint",
                            json!({"constraint": c.constraint}),
                        );
                    }
                });
            }
            ui.separator();
        }
        if v.constraints.is_empty() {
            ui.label("None yet.");
        }
        egui::ScrollArea::vertical()
            .id_salt("sketch-constraints")
            .show(ui, |ui| {
                e.dim.row_hover = None;
                for c in &v.constraints {
                    let row = ui.horizontal(|ui| self.sketch_constraint_row(ui, e, c, status));
                    if c.is_dimension() && ui.rect_contains_pointer(row.response.rect) {
                        e.dim.row_hover = Some(c.id);
                    }
                }
            });
    }

    fn sketch_constraint_row(
        &mut self,
        ui: &mut egui::Ui,
        e: &mut SketchEdit,
        c: &SCons,
        status: &mut Option<String>,
    ) {
        let title = if c.is_dimension() {
            c.name.clone()
        } else {
            kind_name(&c.kind)
        };
        let colour = if c.conflicting {
            Color32::from_rgb(220, 70, 60)
        } else {
            ui.visuals().text_color()
        };
        // a click on the name of a dimension takes its number to be typed over
        let name_click = ui
            .add(
                egui::Label::new(egui::RichText::new(title.clone()).color(colour))
                    .sense(Sense::click()),
            )
            .clicked();
        if c.is_dimension() {
            let shown = if c.expression.is_empty() {
                crate::params::trim_number(c.value)
            } else {
                c.expression.clone()
            };
            let buf = e.dim_buf.entry(c.id).or_insert_with(|| shown.clone());
            // a reference dimension only reports: its number cannot be typed over
            let t = ui.add_enabled(
                c.driving,
                egui::TextEdit::singleline(buf).desired_width(70.0),
            );
            t.widget_info(|| {
                WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{title} value"))
            });
            let typed = buf.clone();
            if name_click {
                t.request_focus();
                crate::sketchdim::select_all(ui.ctx(), t.id, typed.chars().count());
            }
            if t.lost_focus() {
                if typed != shown
                    && ui
                        .input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab))
                {
                    *status = Some(match self.dim_change(e, c.id, &typed) {
                        Ok(()) => format!("{title}..."),
                        Err(why) => why,
                    });
                }
                e.dim_buf.remove(&c.id);
            } else if !t.has_focus() && typed != shown {
                e.dim_buf.remove(&c.id);
            }
            let mut driving = c.driving;
            let r = ui.checkbox(&mut driving, "").on_hover_text(
                "Driving: the number moves the geometry. Off, it is a reference dimension: \
                     shown in brackets, it only reports what the geometry measures",
            );
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    c.driving,
                    format!("{title} driving"),
                )
            });
            if driving != c.driving {
                e.send(
                    "sketch.set_driving",
                    json!({"constraint": c.id, "driving": driving}),
                );
            }
        }
        let del = ui.small_button("x");
        del.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, true, format!("Delete {title} {}", c.id))
        });
        if del.clicked() {
            e.send("sketch.remove_constraint", json!({"constraint": c.id}));
        }
    }
}

fn sketch_paint(ui: &egui::Ui, rect: Rect, e: &SketchEdit, dark: bool) {
    let painter = ui.painter_at(rect);
    let (bg, ink) = canvas_colours(dark);
    let faint = if dark {
        Color32::from_rgb(52, 56, 62)
    } else {
        Color32::from_rgb(222, 224, 226)
    };
    painter.rect_filled(rect, 0.0, bg);
    let size = (f64::from(rect.width()), f64::from(rect.height()));
    let at = |p: V2| {
        let (x, y) = e.cam.to_screen(p, size);
        pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    };
    // pictures to trace over, behind the grid
    crate::sketchimage::paint_underlays(&painter, ui.ctx(), e, &at);
    // the box a picture is being placed in, or the two places of a scale
    if let (Tool::Image, Some(first), Some(h)) = (e.tool, e.image.picks.first(), e.hover) {
        let stroke = Stroke::new(1.5, Color32::from_rgb(60, 140, 240));
        if e.image.scaling.is_some() {
            let b = e.image.picks.get(1).copied().unwrap_or(h.at);
            painter.line_segment([at(*first), at(b)], stroke);
        } else {
            painter.rect_stroke(
                egui::Rect::from_two_pos(at(*first), at(h.at)),
                0.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
    }
    // the grid
    let step = grid_step(e.cam.scale);
    let (lo, hi) = (
        e.cam.to_world((0.0, size.1), size),
        e.cam.to_world((size.0, 0.0), size),
    );
    if e.show_grid {
        let mut x = (lo[0] / step).floor() * step;
        while x <= hi[0] {
            painter.line_segment([at([x, lo[1]]), at([x, hi[1]])], Stroke::new(1.0, faint));
            x += step;
        }
        let mut y = (lo[1] / step).floor() * step;
        while y <= hi[1] {
            painter.line_segment([at([lo[0], y]), at([hi[0], y])], Stroke::new(1.0, faint));
            y += step;
        }
    }
    // the axes
    painter.line_segment(
        [at([lo[0], 0.0]), at([hi[0], 0.0])],
        Stroke::new(1.5, Color32::from_rgb(200, 80, 70)),
    );
    painter.line_segment(
        [at([0.0, lo[1]]), at([0.0, hi[1]])],
        Stroke::new(1.5, Color32::from_rgb(70, 170, 90)),
    );
    let accent = Color32::from_rgb(60, 140, 240);
    let hot = Color32::from_rgb(255, 170, 40);
    let free = free_colour(dark);
    let Some(v) = &e.view else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Reading the sketch...",
            FontId::proportional(14.0),
            ink,
        );
        return;
    };
    let under = e.hover.and_then(|h| match e.tool {
        Tool::Select => v.pick(h.at, e.reach()),
        t if t.is_edit() => crate::sketchtools::pick_entity(v, h.at, e.reach()).map(Pick::Entity),
        _ => None,
    });
    // the part behind the sketch
    let shadow = Color32::from_rgb(150, 160, 175).gamma_multiply(0.55);
    let near = e
        .hover
        .filter(|_| e.tool == Tool::Project)
        .and_then(|h| pick_ghost(&e.ghosts, h.at, e.reach()))
        .map(|g| (g.body, g.edge));
    for g in &e.ghosts {
        let pts: Vec<Pos2> = g.pts.iter().copied().map(at).collect();
        let hot_edge = near == Some((g.body, g.edge));
        let stroke = if hot_edge {
            Stroke::new(3.0, accent)
        } else {
            Stroke::new(1.0, shadow)
        };
        painter.add(egui::Shape::line(pts, stroke));
    }
    // what a dimension measures lights up when the pointer is over it
    let dim_hot = crate::sketchdim::hot(e, v);
    // curves
    for ent in &v.entities {
        let sel = e.is_selected(Pick::Entity(ent.id));
        let colour = if sel {
            hot
        } else if under == Some(Pick::Entity(ent.id)) || dim_hot.0.contains(&ent.id) {
            accent
        } else if ent.construction {
            Color32::from_rgb(120, 130, 150)
        } else if e.free_colour && v.solved && v.entity_free(ent) {
            free
        } else {
            ink
        };
        let width = if sel { 3.0 } else { 1.8 };
        for line in v.outlines(ent, 64) {
            let pts: Vec<Pos2> = line.into_iter().map(at).collect();
            if ent.construction {
                painter.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.2, colour),
                    6.0,
                    4.0,
                ));
            } else if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts, Stroke::new(width, colour)));
            }
        }
    }
    // points
    let own: std::collections::BTreeSet<u64> = v
        .entities
        .iter()
        .filter(|x| x.kind == "point")
        .filter_map(|x| x.points.first().copied())
        .collect();
    for p in &v.points {
        let c = at(p.at);
        if own.contains(&p.id) {
            // a sketch point of its own is drawn with a cross
            let k = if v
                .entities
                .iter()
                .any(|x| x.kind == "point" && x.construction && x.points.first() == Some(&p.id))
            {
                0.6
            } else {
                1.0
            };
            let ink = if e.is_selected(Pick::Point(p.id)) {
                hot
            } else {
                ink
            };
            painter.line_segment(
                [c + vec2(-5.0 * k, 0.0), c + vec2(5.0 * k, 0.0)],
                Stroke::new(1.5, ink),
            );
            painter.line_segment(
                [c + vec2(0.0, -5.0 * k), c + vec2(0.0, 5.0 * k)],
                Stroke::new(1.5, ink),
            );
        }
        let sel = e.is_selected(Pick::Point(p.id));
        let colour = if sel {
            hot
        } else if under == Some(Pick::Point(p.id)) || dim_hot.1.contains(&p.id) {
            accent
        } else if p.fixed || p.origin {
            Color32::from_rgb(220, 110, 60)
        } else if e.free_colour && v.solved && v.free_points.contains(&p.id) {
            free
        } else {
            ink
        };
        if p.origin {
            painter.circle_stroke(c, 5.0, Stroke::new(1.5, colour));
        } else if p.fixed {
            painter.rect_filled(Rect::from_center_size(c, vec2(7.0, 7.0)), 0.0, colour);
        } else {
            painter.circle_filled(c, if sel { 4.5 } else { 3.0 }, colour);
        }
    }
    // marks of the constraints, and the dimensions
    for c in &v.constraints {
        if c.is_dimension() {
            crate::sketchdim::paint_one(&painter, e, v, c, rect, bg);
        } else {
            paint_constraint(&painter, e, v, c, &at, ink);
        }
    }
    crate::sketchdim::paint_preview(&painter, e, v, rect, bg);
    // what the tool would draw
    if e.tool != Tool::Select
        && let Some(h) = e.hover
    {
        let mut drawn = shapes(e.tool, &e.clicks, h.at, e.sides);
        drawn.extend(e.offset_preview());
        drawn.extend(e.tangent_preview(h.at));
        for s in drawn {
            let stroke = Stroke::new(1.5, accent);
            match s {
                crate::sketchedit::Shape::Line(a, b) => {
                    painter.line_segment([at(a), at(b)], stroke);
                }
                crate::sketchedit::Shape::Circle(c, r) => {
                    let pts: Vec<Pos2> = crate::sketchedit::arc_points(c, r, 0.0, 360.0, 64)
                        .into_iter()
                        .map(at)
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
                crate::sketchedit::Shape::Arc(c, r, a0, a1) => {
                    let pts: Vec<Pos2> = crate::sketchedit::arc_points(c, r, a0, a1, 64)
                        .into_iter()
                        .map(at)
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
                crate::sketchedit::Shape::Poly(p) => {
                    let pts: Vec<Pos2> = p.into_iter().map(at).collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
            }
        }
        // the place the click will land
        let c = at(h.at);
        match h.kind {
            SnapKind::Point(_) | SnapKind::Middle(_) => {
                painter.circle_stroke(c, 7.0, Stroke::new(2.0, hot));
            }
            SnapKind::OnCurve(_) => {
                painter.rect_stroke(
                    Rect::from_center_size(c, vec2(10.0, 10.0)),
                    0.0,
                    Stroke::new(2.0, hot),
                    egui::StrokeKind::Middle,
                );
            }
            _ => {
                painter.circle_stroke(c, 4.0, Stroke::new(1.0, accent));
            }
        }
        let text = format!("{:.2}, {:.2}", h.at[0], h.at[1]);
        painter.text(
            c + vec2(10.0, -10.0),
            Align2::LEFT_BOTTOM,
            text,
            FontId::monospace(11.0),
            ink,
        );
    }
}

fn paint_constraint(
    painter: &egui::Painter,
    e: &SketchEdit,
    v: &SketchView,
    c: &SCons,
    at: &impl Fn(V2) -> Pos2,
    ink: Color32,
) {
    let colour = if c.conflicting {
        Color32::from_rgb(220, 70, 60)
    } else if c.is_dimension() {
        Color32::from_rgb(40, 130, 220)
    } else {
        Color32::from_rgb(130, 140, 160)
    };
    let _ = (e, ink);
    // where the mark goes: the middle of what the constraint holds
    let mut spots: Vec<V2> = c
        .points
        .iter()
        .filter_map(|p| v.point(*p).map(|q| q.at))
        .collect();
    for id in &c.entities {
        if let Some(ent) = v.entity(*id) {
            let o = v.outline(ent, 16);
            if let Some(m) = o.get(o.len() / 2) {
                spots.push(*m);
            }
        }
    }
    if spots.is_empty() {
        return;
    }
    let n = spots.len() as f64;
    let mid = [
        spots.iter().map(|s| s[0]).sum::<f64>() / n,
        spots.iter().map(|s| s[1]).sum::<f64>() / n,
    ];
    let p = at(mid);
    let g = glyph(&c.kind);
    if !g.is_empty() {
        painter.text(
            p + vec2(6.0, -6.0),
            Align2::LEFT_BOTTOM,
            g,
            FontId::monospace(11.0),
            colour,
        );
    }
}

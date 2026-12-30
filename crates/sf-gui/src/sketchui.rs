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
    /// The size of the canvas the sketch was first shown in, and how much it is zoomed out
    /// now because the canvas is smaller than that.
    pub shown_in: Option<(f64, f64)>,
    pub shrunk: f64,
    /// A dimension field of the list left without Enter, and what was typed in it.
    pub dim_left: Option<(u64, String)>,
    /// The pass in which Escape was last pressed over the list (egui lets go of a field's focus
    /// on Escape a pass later, when the key is no longer seen as pressed).
    pub dim_esc_pass: Option<u64>,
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
    /// A dimension with a formula reads "30 = a * 2" (Format > Show Formulas), else "30".
    pub show_formulas: bool,
    /// A selection box being dragged on empty space: where it started, in the sketch.
    pub boxing: Option<V2>,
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
    /// Constraints are inferred while drawing (Settings > Sketch, on at first).
    pub infer: bool,
    /// Shift is held: the click to come is drawn without inference.
    pub infer_held: bool,
    /// What the place under the pointer suggests for the click to come (see `sketchinfer`).
    pub hint: Option<crate::sketchinfer::Inference>,
    /// What was suggested at the clicks of the shape being drawn, by click number: the command
    /// that draws the shape adds it.
    pub hints: Vec<(usize, crate::sketchinfer::Inference)>,
    /// Numbers being typed for the click to come (a length, an angle).
    pub typing: Option<crate::sketchinfer::Typing>,
    /// Numbers typed for the clicks of the shape being drawn: they become its dimensions.
    pub typed: Vec<(usize, crate::sketchinfer::Typed)>,
    /// What the status line was given about the constraints the last shape was drawn with, so
    /// that the freedom of the sketch is said after it rather than over it.
    pub inferred_said: Option<String>,
    /// A constraint button pressed with nothing that fits it selected: it waits for its points
    /// and curves to be clicked (`sketchedit::constraint_wants`), until Esc or another tool.
    pub constrain: Option<&'static str>,
    /// Undo or Redo has run since the sketch was last read: if the sketch is gone now, it was
    /// taken away by them (and the editor closes).
    pub history_ran: bool,
    /// The points the pointer has been moved onto while drawing, newest first: a click that
    /// lines up with one of them is held level or upright with it (`sketchinfer::align_marks`).
    /// A point that only appears under a pointer standing still (the end just clicked) is not
    /// among them, so a shape is not tied to points the person never pointed at.
    pub acquired: Vec<u64>,
    /// Where the pointer was in the last frame, in the sketch (before snapping).
    pointer_was: Option<V2>,
}

/// How many points the pointer is remembered to have been on.
pub const ACQUIRED_KEPT: usize = 8;

/// How far (in screen pixels) the pointer has to travel between press and release for the
/// gesture to be a drag that draws the shape, not a click.
pub const DRAG_DRAW_PX: f32 = 5.0;

/// The id of the window that asks which plane to draw on (egui's id of its title, as before).
pub const PLANE_WINDOW: &str = "Sketch plane";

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
            e.infer_at(view, snap(view, w, e.reach(), e.grid()))
        };
        if resp.drag_started_by(egui::PointerButton::Primary)
            && self.clicks.is_empty()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && rect.contains(p)
        {
            let (first, hint) = at(self, p);
            self.draw_drag = Some(p);
            self.hint = hint;
            self.click(first.at);
        }
        if let Some(a) = self.draw_drag
            && resp.drag_stopped()
        {
            self.draw_drag = None;
            let end = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()));
            if let Some(b) = end
                && (b - a).length() > DRAG_DRAW_PX
            {
                let (second, hint) = at(self, b);
                self.hint = hint;
                self.click(second.at);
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
            shown_in: None,
            shrunk: 1.0,
            dim_left: None,
            dim_esc_pass: None,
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
            show_formulas: true,
            boxing: None,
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
            infer: true,
            infer_held: false,
            hint: None,
            hints: vec![],
            typing: None,
            typed: vec![],
            inferred_said: None,
            constrain: None,
            history_ran: false,
            acquired: vec![],
            pointer_was: None,
        }
    }

    /// The pointer was moved onto the point `id`: it is the newest of those a click can line up
    /// with and be held to.
    pub fn acquire(&mut self, id: u64) {
        self.acquired.retain(|p| *p != id);
        self.acquired.insert(0, id);
        self.acquired.truncate(ACQUIRED_KEPT);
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
        self.constrain = None;
        self.image.picks.clear();
        self.image.scaling = None;
        if tool == Tool::Image {
            self.image.open = true;
        }
        self.clicks.clear();
        self.hints.clear();
        self.typed.clear();
        self.typing = None;
        self.hint = None;
        self.tangent_from = None;
        self.acquired.clear();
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
        if self.clicks.is_empty() {
            self.hints.clear();
            self.typed.clear();
        }
        // what was suggested for this place goes with the click (a click somewhere else, as a
        // test or the typed numbers make it, has its own or none)
        if let Some(h) = self.hint.take().filter(|h| dist(h.at, at) < 1e-9) {
            self.hints.push((self.clicks.len(), h));
        }
        self.typing = None;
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
        let hints = std::mem::take(&mut self.hints);
        let typed = std::mem::take(&mut self.typed);
        self.typing = None;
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
                if crate::sketchinfer::takes_infer(name) {
                    let wanted = crate::sketchinfer::specs(self.tool, &pts, &hints, &typed);
                    if !wanted.is_empty() {
                        args["infer"] = Value::Array(wanted);
                    }
                }
                self.send(name, args);
                None
            }
            Err(why) => Some(why.to_owned()),
        }
    }

    /// A right click on the canvas (not a drag): the tool that is on ends and the Select arrow
    /// is back. A polyline or spline keeps what its clicks have drawn; a shape that is not
    /// finished is let go. With the Select arrow already on, it does nothing. Returns what to
    /// say.
    pub fn right_click(&mut self) -> Option<String> {
        let busy_tool = self.tool != Tool::Select
            || self.dim.armed
            || self.constrain.is_some()
            || self.dimension.is_some();
        if !busy_tool {
            return None;
        }
        let mut said = None;
        if self.tool.clicks().is_none() && self.clicks.len() >= 2 {
            said = self.finish_shape();
        }
        self.dimension = None;
        self.dim.message.clear();
        self.choose(Tool::Select);
        Some(said.unwrap_or_else(|| "The tool is off: Select".into()))
    }

    /// Escape: take back the clicks, then the tool, then the selection.
    pub fn escape(&mut self) {
        // the numbers being typed while drawing go first, the shape stays
        if self.typing.take().is_some() {
            return;
        }
        if self.dimension.take().is_some() {
            self.dim.message.clear();
            return;
        }
        if self.dim.escape() {
            return;
        }
        // the Text and Import DXF windows ("Esc cancels" in their footers)
        if self.text.open {
            self.text.open = false;
            self.text.error.clear();
            return;
        }
        if self.dxf_in.open {
            self.dxf_in.open = false;
            self.dxf_in.error.clear();
            return;
        }
        // a constraint button pressed first stops waiting, and what was clicked for it goes
        if self.constrain.take().is_some() {
            self.selection.clear();
            return;
        }
        // a picture being scaled first gives up its two places
        if self.image.scaling.take().is_some() {
            self.image.picks.clear();
            return;
        }
        if !self.clicks.is_empty() {
            self.clicks.clear();
            self.hints.clear();
            self.typed.clear();
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else if self.image.open {
            // (then the Image window, "Esc closes" in its footer)
            self.image.open = false;
            self.image.picks.clear();
        } else {
            self.selection.clear();
        }
    }

    /// Take away the curves that are selected (the Delete button and the Delete key).
    pub fn delete_selected(&mut self) {
        for s in std::mem::take(&mut self.selection) {
            match s {
                // (an axis is not something drawn)
                Pick::Entity(id) if crate::sketchedit::is_axis(id) => {}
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

    /// A constraint button pressed: with a selection that fits, the constraint is made as before;
    /// otherwise the button stays pressed in and waits for its points and curves to be clicked
    /// (pressed again, it stops). What was selected and can be part of it stays picked.
    pub fn press_constraint(&mut self, kind: &'static str) -> Option<String> {
        if self.constrain == Some(kind) {
            self.constrain = None;
            self.selection.clear();
            return Some(format!("{}: off", constraint_label(kind)));
        }
        let Some(wants) = crate::sketchedit::constraint_wants(kind) else {
            return self.apply_constraint(kind);
        };
        if matches!(self.constraint_fit(kind), Some(Ok(_))) {
            return self.apply_constraint(kind);
        }
        self.view.as_ref()?;
        self.choose(Tool::Select);
        self.constrain = Some(kind);
        // keep a selection that can be the start of this constraint, drop one that cannot
        let fits_so_far = self.selection.iter().all(|s| self.can_take(wants, *s))
            && self.over_wanted(wants).is_none();
        if !fits_so_far {
            self.selection.clear();
        }
        Some(crate::sketchedit::constraint_prompt(kind, &self.selection))
    }

    /// Whether a constraint that wants `wants` can take this pick, by its kind.
    fn can_take(&self, wants: crate::sketchedit::Wants, p: Pick) -> bool {
        match p {
            Pick::Point(_) => wants.points > 0 || wants.any,
            Pick::Entity(id) if crate::sketchedit::is_axis(id) => {
                self.constrain.is_some_and(crate::sketchedit::takes_axis)
            }
            Pick::Entity(id) => self
                .view
                .as_ref()
                .and_then(|v| v.entity(id))
                .is_some_and(|e| wants.curve.contains(&e.kind.as_str())),
        }
    }

    /// `Some` when the selection has more points or curves than `wants` takes.
    fn over_wanted(&self, wants: crate::sketchedit::Wants) -> Option<()> {
        let points = self
            .selection
            .iter()
            .filter(|s| matches!(s, Pick::Point(_)))
            .count();
        let curves = self.selection.len() - points;
        // (Coincident takes a point and an axis as well as two points)
        let axis = wants.points == 2
            && wants.curves == 0
            && self
                .selection
                .iter()
                .any(|s| matches!(s, Pick::Entity(e) if crate::sketchedit::is_axis(*e)));
        let over = if axis {
            points > 1 || curves > 1
        } else if wants.any {
            self.selection.len() > 1
        } else {
            points > wants.points || curves > wants.curves
        };
        over.then_some(())
    }

    /// What a click at `at` picks for the constraint button pressed first.
    pub fn constrain_pick(&self, view: &SketchView, at: V2) -> Option<Pick> {
        let wants = crate::sketchedit::constraint_wants(self.constrain?)?;
        let (p, c) = crate::sketchedit::still_wanted(wants, &self.selection);
        let any = wants.any;
        let found = view.pick_for(
            at,
            self.reach(),
            p > 0 || any,
            (c > 0 || any).then_some(wants.curve),
        );
        // nothing drawn there: one of the axes, where the constraint can use one
        let kind = self.constrain?;
        let has_axis = self
            .selection
            .iter()
            .any(|s| matches!(s, Pick::Entity(e) if crate::sketchedit::is_axis(*e)));
        let coincident = kind == "coincident" && !has_axis;
        found.or_else(|| {
            (crate::sketchedit::takes_axis(kind) && (c > 0 || coincident))
                .then(|| crate::sketchedit::axis_at(at, self.reach()))
                .flatten()
                .filter(|p| !self.selection.contains(p))
        })
    }

    /// A click on the canvas while a constraint button pressed first waits: the point or curve
    /// is added (clicked again, it is taken back), and when all are there the constraint is made
    /// and the button waits for the next. Returns what to say in the status line.
    pub fn constrain_click(&mut self, view: &SketchView, at: V2) -> Option<String> {
        let kind = self.constrain?;
        let wants = crate::sketchedit::constraint_wants(kind)?;
        let label = constraint_label(kind);
        // a second click on what is picked takes it back
        let again = view
            .pick(at, self.reach())
            .or_else(|| crate::sketchedit::axis_at(at, self.reach()))
            .filter(|p| self.selection.contains(p));
        if let Some(p) = again {
            self.selection.retain(|s| *s != p);
            return Some(crate::sketchedit::constraint_prompt(kind, &self.selection));
        }
        let Some(pick) = self.constrain_pick(view, at) else {
            let prompt = crate::sketchedit::constraint_prompt(kind, &self.selection);
            return Some(format!("Nothing {label} can take there. {prompt}"));
        };
        self.selection.push(pick);
        if crate::sketchedit::still_wanted(wants, &self.selection) != (0, 0) {
            return Some(crate::sketchedit::constraint_prompt(kind, &self.selection));
        }
        // all there: the constraint is made (or its number asked for), and the tool goes on
        let said = match self.constraint_fit(kind) {
            Some(Ok(_)) => self.apply_constraint(kind),
            Some(Err(why)) => Some(format!("{why} Start again: the picks were let go.")),
            None => None,
        };
        self.selection.clear();
        let next = crate::sketchedit::constraint_prompt(kind, &[]);
        Some(match said {
            Some(s) if s.ends_with("...") => format!("{label} added. Next: {}", lower_first(&next)),
            Some(s) => s,
            None => next,
        })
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

/// `text` with its first letter small ("Coincident: click ..." after "Next:").
fn lower_first(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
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
/// waiting for the answer ("Coincident...") or the plain "Slot added" of an answered
/// command. Anything else (a warning, "Snap to Grid is on") stays
/// until something replaces it.
pub fn status_yields(status: &str, last_freedom: &str) -> bool {
    status.is_empty()
        || status == last_freedom
        || status.starts_with("Sketch ")
        || status.ends_with("...")
        || crate::actions::is_sketch_phrase(status)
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

/// The colour of a curve or point held by constraints that conflict or repeat each other
/// (over-constrained), on the dark or the light canvas: red, at least 4.5:1 against the canvas
/// and not the colour of the free geometry, the ink or the axes.
pub fn over_colour(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(255, 112, 96)
    } else {
        Color32::from_rgb(196, 30, 20)
    }
}

/// The colour geometry is drawn in for how far it is held (with Free Colour on).
pub fn held_colour(held: crate::sketchedit::Held, dark: bool) -> Color32 {
    match held {
        crate::sketchedit::Held::Free => free_colour(dark),
        crate::sketchedit::Held::Over => over_colour(dark),
        crate::sketchedit::Held::Held | crate::sketchedit::Held::Empty => canvas_colours(dark).1,
    }
}

/// The name of the inference switch over the canvas.
pub const INFER_SWITCH: &str = "Infer constraints";

/// The key of the colours, beside the badge: a short bar in each colour and its word.
fn held_key(ui: &mut egui::Ui, dark: bool) {
    use crate::sketchedit::Held;
    let r = ui
        .horizontal(|ui| {
            for (held, word) in [
                (Held::Free, "Free"),
                (Held::Held, "Held"),
                (Held::Over, "Over"),
            ] {
                let (rect, _) = ui.allocate_exact_size(vec2(14.0, 10.0), Sense::hover());
                ui.painter().rect_filled(
                    rect.shrink2(vec2(0.0, 3.0)),
                    1.0,
                    held_colour(held, dark),
                );
                ui.label(egui::RichText::new(word).small());
            }
        })
        .response;
    r.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Label,
            true,
            "Colours: violet free, ink held, red over-constrained",
        )
    });
}

/// The ground of the sketch canvas and the ink of held geometry on it, dark or light.
pub fn canvas_colours(dark: bool) -> (Color32, Color32) {
    canvas_colours_of(&crate::theme::Tokens::of_dark(
        crate::theme::Look::Frost,
        dark,
    ))
}

/// The same in the look and mode now shown: the ground of the 3D view and the text colour.
pub fn canvas_colours_of(t: &crate::theme::Tokens) -> (Color32, Color32) {
    (t.view_bg, t.text)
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
        e.show_formulas = self.sketch_formulas;
        self.sketch = Some(e);
        self.status = format!("Sketch {feature}: draw with the tools of the Sketch tab");
    }

    /// A new scene of a document is about to be taken. When the parameters in it differ from
    /// the ones the document had and a sketch of that document is open, the sketch is read
    /// again, so a dimension that uses a parameter is drawn with its new number at once,
    /// whoever changed it (the Parameters panel, a script, an agent).
    pub fn sketch_scene_arrived(&mut self, scene: &sf_bridge::Scene) {
        let Some(e) = &mut self.sketch else {
            return;
        };
        let Some(d) = self.docs.get(e.doc) else {
            return;
        };
        if d.id.as_deref().is_some_and(|id| id != scene.doc) {
            return;
        }
        let key = |p: &sf_bridge::Param| (p.name.clone(), p.expression.clone(), p.value.to_bits());
        let before: Vec<_> = d.params.iter().map(key).collect();
        let after: Vec<_> = scene.params.iter().map(key).collect();
        if before != after {
            e.dirty = true;
        }
    }

    /// The name of the work plane selected (in the Model tree or in the 3D view) in the document
    /// in front, if one is: Start 2D Sketch draws on it rather than asking.
    pub fn selected_work_plane(&self) -> Option<String> {
        let d = self.docs.get(self.active)?;
        let id = d.selected_feature?;
        d.features
            .iter()
            .find(|f| f.id == id && f.kind == "workplane" && !f.suppressed)
            .map(|f| f.name.clone())
    }

    /// Start 2D Sketch: on the flat face that is selected, else on the work plane that is
    /// selected, else the plane window asks which plane.
    pub fn sketch_start(&mut self) {
        // (a Redefine Sketch Plane given up with Escape is not what this is)
        self.plane_for = None;
        let face = self
            .docs
            .get(self.active)
            .filter(|d| d.face_selected())
            .and_then(|d| d.element_point());
        if let (Some(at), Some(l)) = (face, &self.live) {
            l.command("sketch.new", json!({"face": {"near": at}}));
            self.status = "Sketch on the selected face...".into();
        } else if let Some(plane) = self.selected_work_plane() {
            self.sketch_new(&plane);
        } else {
            self.plane_open = true;
        }
    }

    pub fn sketch_new(&mut self, plane: &str) {
        if let Some(for_sketch) = self.plane_for.take() {
            self.sketch_move_to(for_sketch, json!({"plane": plane}));
            return;
        }
        if let Some(l) = &self.live {
            l.command("sketch.new", json!({"plane": plane}));
            self.status = format!("Sketch on {plane}...");
        }
        self.plane_open = false;
    }

    /// Redefine Sketch Plane (the Model tree): the plane window opens to ask where the sketch
    /// goes; the plane chosen there moves it.
    pub fn sketch_redefine_start(&mut self, sketch: i64) {
        self.plane_for = Some(sketch);
        self.plane_open = true;
        let name = self
            .docs
            .get(self.active)
            .and_then(|d| d.features.iter().find(|f| f.id == sketch))
            .map_or_else(|| "the sketch".to_owned(), |f| f.name.clone());
        self.status = format!("Redefine Sketch Plane: pick the plane {name} is to move to");
    }

    /// Move a sketch to the plane or face `to` (`sketch.set_plane`).
    fn sketch_move_to(&mut self, sketch: i64, mut to: Value) {
        to["sketch"] = json!(sketch);
        if let Some(l) = &self.live {
            l.command("sketch.set_plane", to);
            self.status = "Moving the sketch...".into();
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
            e.history_ran = true;
            return false;
        }
        if !name.starts_with("sketch.") {
            return false;
        }
        e.busy = false;
        if name == "sketch.info" {
            // the sketch is gone (Undo went past its start): close the editor and say so,
            // rather than stay open on a sketch every tool fails on
            let history_ran = std::mem::take(&mut e.history_ran);
            if !ok && history_ran && result["error"]["code"] == json!("unknown_feature") {
                self.sketch = None;
                self.status = "Undo took away the sketch itself, so the sketch editor closed. \
                               Redo brings it back."
                    .into();
                // the ribbon goes back now, in the same frame, so the words are not cleared
                // as words of a tab that was left (`status_scope_tick`)
                self.sync_sketch_tab();
                return false;
            }
            if ok && let Some(v) = SketchView::from_info(&result["result"]) {
                e.selection.retain(|s| match s {
                    Pick::Point(i) => v.point(*i).is_some(),
                    Pick::Entity(i) => crate::sketchedit::is_axis(*i) || v.entity(*i).is_some(),
                });
                e.dim.rebase(&v);
                // the status line tells how far the sketch is held, unless it is telling
                // something else that the person has not read yet
                if let Some(said) = v.freedom_text() {
                    if let Some(drawn) = e.inferred_said.take()
                        && self.status == drawn
                    {
                        let both = format!("{drawn}. {said}");
                        self.status.clone_from(&both);
                        e.freedom_said = both;
                    } else {
                        if status_yields(&self.status, &e.freedom_said) {
                            self.status.clone_from(&said);
                        }
                        e.freedom_said = said;
                    }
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
        // a shape drawn with inferred constraints: the status line says them (`actions::said`),
        // and the freedom of the sketch comes after, not over them
        e.inferred_said = if ok {
            crate::sketchinfer::said(
                &crate::actions::command_phrase(name),
                &result["result"]["inferred"],
            )
        } else {
            None
        };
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
        // in the middle of the view, not in the corner of the window, and kept whole in a low
        // view (it may then reach over the ribbon)
        let id = egui::Id::new(PLANE_WINDOW);
        let win = self.centred_fitting(ctx, egui::Window::new("Sketch plane").resizable(false), id);
        let purpose = match self.plane_for {
            Some(_) => "Move the sketch to which plane?",
            None => "Draw on which plane?",
        };
        let head = crate::dialogshell::Head::new("Sketch plane")
            .purpose(Some(purpose))
            .closable();
        let mut cancel = false;
        let shown = crate::dialogshell::show(ctx, id, win, &head, |ui| {
            for (plane, label) in [
                ("XY", "XY plane (top)"),
                ("XZ", "XZ plane (front)"),
                ("YZ", "YZ plane (right)"),
            ] {
                if crate::tips::button(ui, label, None, "sketch:Pick plane", None).clicked() {
                    chosen = Some(plane);
                }
            }
            // the work planes, and the planes of the coordinate systems, of the part
            if let Some(doc) = self.docs.get(self.active) {
                let names = crate::workui::WorkNames::from_features(&doc.features);
                for (value, label) in names.planes.iter().skip(3) {
                    if crate::tips::button(ui, label, None, "sketch:Pick plane", None).clicked() {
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
            crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
                c.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Cancel the sketch plane")
                });
                cancel = crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked();
            });
        });
        if shown.closed || cancel {
            open = false;
        }
        if let Some(p) = chosen {
            self.sketch_new(p);
        }
        if let Some(p) = chosen_named {
            self.sketch_new(&p);
        }
        if let Some(at) = on_face {
            if let Some(for_sketch) = self.plane_for.take() {
                self.sketch_move_to(for_sketch, json!({"face": {"near": at}}));
            } else if let Some(l) = &self.live {
                l.command("sketch.new", json!({"face": {"near": at}}));
                self.status = "Sketch on the face...".into();
            }
            self.plane_open = false;
        }
        if !open {
            self.plane_open = false;
            self.plane_for = None;
        }
    }

    /// The canvas and what is round it, in place of the 3D view.
    pub fn sketch_canvas(&mut self, ui: &mut egui::Ui, reserve: f32) {
        let Some(mut e) = self.sketch.take() else {
            return;
        };
        let mut status: Option<String> = None;
        e.infer = self.sketch_infer;
        self.refresh_ghosts(&mut e);
        self.sketch_strip(ui, &mut e, &mut status);
        let mut avail = ui.available_size();
        avail.y = (avail.y - reserve - 22.0).max(60.0);
        let list_w = 250.0_f32.min(avail.x * 0.4);
        // the list keeps clear of the floating layout's cards (under them, or beside them)
        let top = ui.cursor().top();
        let col = egui::Rect::from_min_size(
            egui::pos2(ui.max_rect().right() - list_w, top),
            vec2(list_w, avail.y),
        );
        let list = self.column_clear_of_cards(col);
        let shift = (col.left() - list.left()).clamp(0.0, (avail.x - list_w - 68.0).max(0.0));
        ui.horizontal_top(|ui| {
            let (rect, resp) = ui.allocate_exact_size(
                vec2(avail.x - list_w - 8.0 - shift, avail.y),
                Sense::click_and_drag(),
            );
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "Sketch canvas"));
            self.sketch_input(ui, &resp, rect, &mut e, &mut status);
            sketch_paint(ui, rect, &e);
            // (inside a horizontal row the list would run sideways: one row down for each constraint)
            ui.allocate_ui_with_layout(
                vec2(list_w, avail.y),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    let m = ui.max_rect();
                    let room = egui::Rect::from_x_y_ranges(m.x_range(), list.y_range());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                        self.sketch_list(ui, &mut e, &mut status);
                    });
                },
            );
        });
        // the prompt for the next click
        let prompt = crate::sketchdim::prompt(&e).unwrap_or_else(|| e.prompt().to_owned());
        // and beside it what a click adds, or what is being typed
        ui.horizontal(|ui| {
            ui.label(prompt);
            if let Some(more) = e.infer_words() {
                ui.colored_label(crate::theme::tokens_of(ui).text_muted, more);
            }
        });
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
            // the badge: how far the whole sketch is held, in the colour of its state
            if let Some(v) = &e.view {
                let t = crate::theme::tokens_of(ui);
                let (text, held) = v.badge();
                let colour = match held {
                    crate::sketchedit::Held::Empty => t.text_muted,
                    crate::sketchedit::Held::Over => t.danger,
                    crate::sketchedit::Held::Held => t.success,
                    crate::sketchedit::Held::Free => t.warning,
                };
                ui.colored_label(colour, text);
                // what keeps it from solving or closing, as a list (P1 error UX)
                crate::sketchproblems::badge_button(ui, v, &mut self.msgs);
                // what the colours of the canvas mean
                if e.free_colour {
                    held_key(ui, ui.visuals().dark_mode);
                }
            }
            // inference while drawing, on and off (the same switch as Settings > Sketch)
            let mut on = self.sketch_infer;
            let c = crate::theme::paint::checkbox(ui, &mut on, INFER_SWITCH);
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, on, INFER_SWITCH)
            });
            if crate::tips::on(c, "sketch:Infer constraints", INFER_SWITCH, None).changed() {
                self.sketch_infer = on;
                e.infer = on;
                *status = Some(if on {
                    "Inference on: what a click lines up with or lands on is held by a constraint (hold Shift to draw without)".into()
                } else {
                    "Inference off: shapes are drawn without constraints".into()
                });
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
        // a canvas made smaller (a panel opened beside it) zooms out, so that what was in
        // sight stays in sight; it zooms back as the room comes back
        if e.fitted && size.0 > 1.0 && size.1 > 1.0 {
            let first = *e.shown_in.get_or_insert(size);
            let now = (size.0 / first.0).min(size.1 / first.1).min(1.0);
            if (now - e.shrunk).abs() > 1e-3 {
                e.cam.scale *= now / e.shrunk;
                e.shrunk = now;
            }
        }
        let to_screen = |p: Pos2| (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
        let hover = resp.hover_pos().filter(|p| rect.contains(*p));
        e.infer_held = ui.input(|i| i.modifiers.shift);
        let raw = hover.map(|p| e.cam.to_world(to_screen(p), size));
        e.hover = match (&e.view, raw) {
            (Some(v), Some(w)) => Some(if !e.tool.snaps() {
                Snap {
                    at: w,
                    kind: SnapKind::Free,
                }
            } else if e.tool == Tool::Point {
                crate::sketchedit::snap_for_point(v, w, e.reach(), e.grid())
            } else {
                snap(v, w, e.reach(), e.grid())
            }),
            _ => None,
        };
        // what the place suggests (a level line, the middle of a line ...), and where the click
        // then lands
        e.hint = None;
        // a point the pointer was moved onto is one a click can be lined up with and held to
        if let (Some(h), Some(w)) = (e.hover, raw)
            && let SnapKind::Point(id) = h.kind
            && e.pointer_was.is_none_or(|was| dist(was, w) > 1e-9)
        {
            e.acquire(id);
        }
        e.pointer_was = raw;
        if let (Some(v), Some(h)) = (&e.view, e.hover)
            && e.tool.snaps()
        {
            let (at, hint) = e.infer_at(v, h);
            e.hover = Some(at);
            e.hint = hint;
        }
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
        // a right click (not a drag) ends the drawing tool: back to the Select arrow
        if resp.clicked_by(egui::PointerButton::Secondary)
            && !radial
            && let Some(said) = e.right_click()
        {
            *status = Some(said);
            return;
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
            // pick up a point (not while a constraint button waits for clicks)
            if e.constrain.is_none()
                && resp.drag_started_by(egui::PointerButton::Primary)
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
                } else if view.pick(w, e.reach()).is_none() {
                    // on empty space: a selection box
                    e.boxing = Some(w);
                }
            }
            if let Some(from) = e.boxing
                && resp.drag_stopped_by(egui::PointerButton::Primary)
            {
                e.boxing = None;
                if let Some(p) = resp.interact_pointer_pos() {
                    let to = e.cam.to_world(to_screen(p), size);
                    if !shift {
                        e.selection.clear();
                    }
                    for pick in view.pick_box(from, to) {
                        if !e.is_selected(pick) {
                            e.selection.push(pick);
                        }
                    }
                    let n = e.selection.len();
                    *status = Some(format!("{n} selected"));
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
                if e.constrain.is_some() {
                    *status = e.constrain_click(&view, w);
                } else {
                    let hit = view
                        .pick(w, e.reach())
                        .or_else(|| crate::sketchedit::axis_at(w, e.reach()));
                    e.select(hit, shift);
                }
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
            // numbers typed while drawing: a length, an angle (Enter places the click)
            if let Some(why) = e.type_keys(ui) {
                *status = Some(why);
            }
            e.drag_draw(ui, resp, rect, &view);
            if resp.clicked_by(egui::PointerButton::Primary)
                && e.typing.is_some()
                && !resp.double_clicked()
            {
                // a click while numbers are typed places what they say, as Enter does
                if let Some(why) = e.accept_typed() {
                    *status = Some(why);
                }
            } else if resp.clicked_by(egui::PointerButton::Primary)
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
            let red = crate::theme::tokens_of(ui).danger;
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
        // (the raw events: the window's own Escape handling may have taken the key already)
        let esc = ui.input(|i| {
            i.raw.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        if esc {
            e.dim_esc_pass = Some(ui.ctx().cumulative_pass_nr());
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
            crate::theme::tokens_of(ui).danger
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
            // (a click on a parameter's name takes the focus from the field before it is
            // seen: what was typed there comes back to take the name)
            let field_id = egui::Id::new(("sketch-dimension-value", c.id));
            let pending = crate::exprfield::pending_for(ui.ctx(), field_id);
            if pending && let Some((_, kept)) = e.dim_left.take_if(|(id, _)| *id == c.id) {
                e.dim_buf.insert(c.id, kept);
            } else if !pending
                && !ui.memory(|m| m.has_focus(field_id))
                && let Some((_, kept)) = e.dim_left.take_if(|(id, _)| *id == c.id)
            {
                // the field was left by a click elsewhere (not Enter, not Escape) and no
                // parameter name came to it: what was typed is set, as Enter would
                *status = Some(match self.dim_change(e, c.id, &kept) {
                    Ok(()) => format!("{title}..."),
                    Err(why) => why,
                });
            }
            let buf = e.dim_buf.entry(c.id).or_insert_with(|| shown.clone());
            // (as wide as its text, up to what the row has beside the tick box and the cross)
            let text_width = ui
                .painter()
                .layout_no_wrap(
                    buf.clone(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x;
            let wide = (text_width + 8.0)
                .min(ui.available_width() - 120.0)
                .max(70.0);
            // a reference dimension only reports: its number cannot be typed over
            let t = ui.add_enabled(
                c.driving,
                egui::TextEdit::singleline(buf)
                    .id(field_id)
                    .desired_width(wide),
            );
            t.widget_info(|| {
                WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{title} value"))
            });
            if c.driving {
                crate::exprfield::track(ui, &t, buf);
            }
            let typed = buf.clone();
            let t = if text_width + 8.0 > wide {
                t.on_hover_text(typed.clone())
            } else {
                t
            };
            if name_click {
                t.request_focus();
                crate::sketchdim::select_all(ui.ctx(), t.id, typed.chars().count());
            }
            if t.lost_focus() {
                let enter =
                    ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab));
                let now = ui.ctx().cumulative_pass_nr();
                let escape = e.dim_esc_pass.is_some_and(|p| p + 1 >= now);
                if typed != shown && enter {
                    *status = Some(match self.dim_change(e, c.id, &typed) {
                        Ok(()) => format!("{title}..."),
                        Err(why) => why,
                    });
                } else if typed != shown && !escape {
                    // left by a click: set in the next pass, unless the click was on a
                    // parameter name that is to go into the field (`exprfield`)
                    e.dim_left = Some((c.id, typed.clone()));
                }
                e.dim_buf.remove(&c.id);
            } else if !t.has_focus() && typed != shown {
                e.dim_buf.remove(&c.id);
            }
            let mut driving = c.driving;
            let r = crate::theme::paint::checkbox(ui, &mut driving, "Drives");
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    c.driving,
                    format!("{title} driving"),
                )
            });
            crate::tips::on(r, "sketch:Driving dimension", "Driving dimension", None);
            if driving != c.driving {
                e.send(
                    "sketch.set_driving",
                    json!({"constraint": c.id, "driving": driving}),
                );
            }
        }
        let del = crate::dialogshell::remove_button(ui, &format!("Delete {title} {}", c.id));
        if del.clicked() {
            e.send("sketch.remove_constraint", json!({"constraint": c.id}));
        }
    }
}

fn sketch_paint(ui: &egui::Ui, rect: Rect, e: &SketchEdit) {
    let painter = ui.painter_at(rect);
    let t = crate::theme::tokens_of(ui);
    let dark = t.dark();
    let (bg, ink) = canvas_colours_of(&t);
    let faint = t.view_grid;
    painter.rect_filled(rect, 0.0, bg);
    // a soft ground, lighter at the top, as the 3D view has
    let mut ground = egui::Mesh::default();
    let (top, foot) = (
        bg.lerp_to_gamma(t.view_top, 0.55),
        bg.lerp_to_gamma(t.view_bottom, 0.55),
    );
    for (corner, colour) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), foot),
        (rect.left_bottom(), foot),
    ] {
        ground.colored_vertex(corner, colour);
    }
    ground.add_triangle(0, 1, 2);
    ground.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(ground));
    let size = (f64::from(rect.width()), f64::from(rect.height()));
    let at = |p: V2| {
        let (x, y) = e.cam.to_screen(p, size);
        pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    };
    // pictures to trace over, behind the grid
    crate::sketchimage::paint_underlays(&painter, ui.ctx(), e, &at);
    // the box a picture is being placed in, or the two places of a scale
    if let (Tool::Image, Some(first), Some(h)) = (e.tool, e.image.picks.first(), e.hover) {
        let stroke = Stroke::new(1.5, t.view_hover);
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
        // quiet small squares, and every fifth line a little stronger
        let minor = Stroke::new(1.0, faint.gamma_multiply(0.45));
        let major = Stroke::new(1.0, faint);
        let line = |n: f64| {
            if n.rem_euclid(5.0) < 0.5 {
                major
            } else {
                minor
            }
        };
        let mut n = (lo[0] / step).floor();
        while n * step <= hi[0] {
            painter.line_segment([at([n * step, lo[1]]), at([n * step, hi[1]])], line(n));
            n += 1.0;
        }
        let mut n = (lo[1] / step).floor();
        while n * step <= hi[1] {
            painter.line_segment([at([lo[0], n * step]), at([hi[0], n * step])], line(n));
            n += 1.0;
        }
    }
    // the axes
    painter.line_segment(
        [at([lo[0], 0.0]), at([hi[0], 0.0])],
        Stroke::new(1.2, t.danger.gamma_multiply(0.75)),
    );
    painter.line_segment(
        [at([0.0, lo[1]]), at([0.0, hi[1]])],
        Stroke::new(1.2, t.success.gamma_multiply(0.75)),
    );
    let accent = t.view_hover;
    let hot = t.view_selected;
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
        Tool::Select if e.constrain.is_some() => e.constrain_pick(v, h.at),
        Tool::Select => v
            .pick(h.at, e.reach())
            .or_else(|| crate::sketchedit::axis_at(h.at, e.reach())),
        t if t.is_edit() => crate::sketchtools::pick_entity(v, h.at, e.reach()).map(Pick::Entity),
        _ => None,
    });
    // the part behind the sketch
    let shadow = t.view_wire.gamma_multiply(0.55);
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
    // an axis picked, or under the pointer
    for (id, ends) in [
        (crate::sketchedit::AXIS_X, [[lo[0], 0.0], [hi[0], 0.0]]),
        (crate::sketchedit::AXIS_Y, [[0.0, lo[1]], [0.0, hi[1]]]),
    ] {
        let pick = Pick::Entity(id);
        let colour = if e.is_selected(pick) {
            hot
        } else if under == Some(pick) {
            accent
        } else {
            continue;
        };
        painter.line_segment([at(ends[0]), at(ends[1])], Stroke::new(3.0, colour));
    }
    // the selection box: solid when it takes what is inside, dashed when it takes what it
    // touches (dragged to the left)
    if let (Some(from), Some(to)) = (e.boxing, e.hover.map(|h| h.at)) {
        let (a, b) = (at(from), at(to));
        let r = Rect::from_two_pos(a, b);
        let left = b.x < a.x;
        let colour = if left { t.success } else { t.accent };
        painter.rect_filled(r, 0.0, colour.gamma_multiply(0.12));
        let ring = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        if left {
            painter.extend(egui::Shape::dashed_line(
                &ring,
                Stroke::new(1.2, colour),
                6.0,
                4.0,
            ));
        } else {
            painter.add(egui::Shape::line(ring.to_vec(), Stroke::new(1.2, colour)));
        }
    }
    // what a dimension measures lights up when the pointer is over it
    let dim_hot = crate::sketchdim::hot(e, v);
    // what conflicting or repeated constraints hold is drawn red, Free Colour on or off: it is
    // something to put right, not a look
    let over_held = v.over_held();
    let over = over_colour(dark);
    // curves
    for ent in &v.entities {
        let sel = e.is_selected(Pick::Entity(ent.id));
        let colour = if sel {
            hot
        } else if under == Some(Pick::Entity(ent.id)) || dim_hot.0.contains(&ent.id) {
            accent
        } else if over_held.0.contains(&ent.id) {
            over
        } else if ent.construction {
            t.text_muted
        } else if e.free_colour && v.solved && v.entity_free(ent) {
            free
        } else {
            ink
        };
        let width = if sel { 3.5 } else { 2.4 };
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
        } else if over_held.1.contains(&p.id) && !p.origin {
            over
        } else if p.fixed || p.origin {
            t.accent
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
            // a ring of the ground round the dot, so it stands clear of its lines
            let r = if sel { 5.0 } else { 3.8 };
            painter.circle_filled(c, r + 1.3, bg);
            painter.circle_filled(c, r, colour);
        }
    }
    // marks of the constraints, and the dimensions
    for c in &v.constraints {
        if c.is_dimension() {
            crate::sketchdim::paint_one(&painter, e, v, c, rect, bg, &t);
        } else {
            paint_constraint(&painter, e, v, c, &at, ink, &t);
        }
    }
    crate::sketchdim::paint_preview(&painter, e, v, rect, bg, &t);
    // what the tool would draw
    if e.tool != Tool::Select
        && let Some(h) = e.hover
    {
        // (to where the typed numbers put the next click, while they are typed)
        let to = e.drawn_to().unwrap_or(h.at);
        let mut drawn = shapes(e.tool, &e.clicks, to, e.sides);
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
        // what the click would add, and the numbers being typed
        crate::sketchinferui::paint(&painter, e, v, &at, &t);
    }
}

fn paint_constraint(
    painter: &egui::Painter,
    e: &SketchEdit,
    v: &SketchView,
    c: &SCons,
    at: &impl Fn(V2) -> Pos2,
    ink: Color32,
    t: &crate::theme::Tokens,
) {
    let colour = if c.conflicting {
        t.danger
    } else if c.is_dimension() {
        t.view_hover
    } else {
        t.text_muted
    };
    let _ = (e, ink);
    // two points held level or upright with each other: a thin dashed line between them
    if matches!(c.kind.as_str(), "horizontal" | "vertical")
        && c.entities.is_empty()
        && let [a, b] = c.points[..]
        && let (Some(a), Some(b)) = (v.point(a), v.point(b))
    {
        painter.extend(egui::Shape::dashed_line(
            &[at(a.at), at(b.at)],
            Stroke::new(0.8, colour.gamma_multiply(0.7)),
            2.0,
            4.0,
        ));
    }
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

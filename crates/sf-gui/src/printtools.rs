//! The toolbar of the Print tab, drawn over the top of the 3D view (F20 step 5), as in a slicer:
//! Move (M), Rotate (R), Lay flat, Scale to fit (S), Support paint (L), Colour paint (N), Cut view
//! (C), Measure and Check. A tool opens a small card with its numbers and a green Return button.
//! Move and Rotate also have a gizmo in the view (axis arrows, rings) that a drag works.
//!
//! Nothing here changes the engine: a tool sends the `print.place`, `print.orient` and
//! `print.check` commands the sidebar sends, and switches the same states the sidebar's tabs
//! switch (supports, brush, cut view), so an agent can do all of it with the same commands. The
//! keys work only while the Print tab is in front and nobody is typing.

use eframe::egui::{
    self, Align2, Color32, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Vec2, WidgetInfo,
    WidgetType, pos2, vec2,
};
use serde_json::{Value, json};

use crate::icons::{Place, State, state_of};
use crate::printsupport::{KINDS, on_plane};
use crate::shell::Shell;

/// The tools of the toolbar, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Move,
    Rotate,
    LayFlat,
    Scale,
    Support,
    Colour,
    Cut,
    Measure,
    Check,
}

/// What a tool is called, its key, its icon and the key of its tip.
pub struct ToolInfo {
    pub tool: Tool,
    pub name: &'static str,
    pub key: Option<Key>,
    pub icon: &'static str,
    pub tip: &'static str,
}

/// The toolbar. The keys are the slicer's, except that F stays Fit in this program.
pub const TOOLS: [ToolInfo; 9] = [
    ToolInfo {
        tool: Tool::Move,
        name: "Move",
        key: Some(Key::M),
        icon: "pt_move",
        tip: "print:Tool Move",
    },
    ToolInfo {
        tool: Tool::Rotate,
        name: "Rotate",
        key: Some(Key::R),
        icon: "pt_rotate",
        tip: "print:Tool Rotate",
    },
    ToolInfo {
        tool: Tool::LayFlat,
        name: "Lay flat",
        key: None,
        icon: "pt_layflat",
        tip: "print:Tool Lay flat",
    },
    ToolInfo {
        tool: Tool::Scale,
        name: "Scale to fit",
        key: Some(Key::S),
        icon: "pt_scale",
        tip: "print:Tool Scale to fit",
    },
    ToolInfo {
        tool: Tool::Support,
        name: "Support paint",
        key: Some(Key::L),
        icon: "pt_support",
        tip: "print:Tool Support paint",
    },
    ToolInfo {
        tool: Tool::Colour,
        name: "Colour paint",
        key: Some(Key::N),
        icon: "pt_paint",
        tip: "print:Tool Colour paint",
    },
    ToolInfo {
        tool: Tool::Cut,
        name: "Cut view",
        key: Some(Key::C),
        icon: "pt_cut",
        tip: "print:Tool Cut view",
    },
    ToolInfo {
        tool: Tool::Measure,
        name: "Measure",
        key: None,
        icon: "measure",
        tip: "print:Tool Measure",
    },
    ToolInfo {
        tool: Tool::Check,
        name: "Check",
        key: None,
        icon: "pt_check",
        tip: "print:Tool Check",
    },
];

/// The tips of the fields and buttons in the cards (the tools' own are `ToolInfo::tip`).
pub const CARD_TIPS: [&str; 16] = [
    "print:Tool return",
    "print:Tool place x",
    "print:Tool place y",
    "print:Tool place apply",
    "print:Tool turn field",
    "print:Tool turn apply",
    "print:Tool turn reset",
    "print:Tool lay flat pick",
    "print:Tool scale field",
    "print:Tool scale fit",
    "print:Tool scale apply",
    "print:Tool support kind",
    "print:Tool pen size",
    "print:Tool check again",
    "print:Tool paint",
    "print:Tool erase",
];

/// Every tip key the toolbar uses (for the test that no tip is without a button).
pub fn tip_keys() -> Vec<String> {
    TOOLS
        .iter()
        .map(|t| t.tip.to_owned())
        .chain(CARD_TIPS.iter().map(|s| (*s).to_owned()))
        .collect()
}

impl Tool {
    pub fn info(self) -> &'static ToolInfo {
        TOOLS
            .iter()
            .find(|t| t.tool == self)
            .expect("every tool is in the table")
    }
}

/// What the name of a tool button says: with its key, if it has one.
pub fn title(t: &ToolInfo) -> String {
    match t.key {
        Some(k) => format!("{} ({})", t.name, k.name()),
        None => t.name.to_owned(),
    }
}

/// The handle of a gizmo that a drag has hold of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    MoveX,
    MoveY,
    MoveXY,
    /// A ring about the plate's axis 0, 1 or 2 (X, Y, Z).
    Ring(usize),
}

/// A drag on a gizmo.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub grip: Grip,
    pub body: String,
    /// Where the pointer pressed on the plane of the drag (moves), plate mm.
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// The turn so far about the ring's axis, degrees (rings).
    pub turned: f64,
    angle_before: f64,
}

/// Where a body stands: the middle of its footprint, its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    pub name: String,
    pub centre: [f64; 2],
    /// Width (x), depth (y), height (z), mm, of the body as printed (scaled).
    pub size: [f64; 3],
    /// The print scale of the body (1 is as modelled).
    pub scale: f64,
}

/// What the toolbar holds between frames.
#[derive(Default)]
pub struct ToolsUi {
    pub tool: Option<Tool>,
    /// The Move card: x, y as typed, and the stand they were taken from.
    pub place: [f64; 2],
    place_of: Option<(String, [f64; 2])>,
    /// The Rotate card: the degrees about X, Y, Z as typed.
    pub rot: [f64; 3],
    /// The Scale card: the factor as typed, and the body and scale it was taken from.
    pub scale: f64,
    scale_of: Option<(String, f64)>,
    pub drag: Option<Drag>,
    /// Where the toolbar and the card were drawn last (for tests).
    pub bar: Option<Rect>,
    pub card: Option<Rect>,
    /// The 3D view is wide enough for the bar; if not (a window with the sidebar nearly alone
    /// in it) nothing is drawn over it, and the keys wait.
    pub room: bool,
}

/// How wide the 3D view has to be, in points, for the bar and its card.
pub const ROOM: f32 = 150.0;

/// The least size of the 3D view, in points, for the plate strip and the tool bar in full: the
/// strip with its Body row is about 280 by 65 points and the bar 300 by 40, and together they
/// must leave most of the view to the model. A smaller view (a small window at a large interface
/// size) gets the compact row: a Plates button and a Tools button at its top left corner, with
/// the strip and the bar in their menus.
pub const FULL_SIZE: Vec2 = vec2(300.0, 240.0);

/// The view is too small for the plate strip in full: it goes into the Plates menu.
pub fn compact(view: Rect) -> bool {
    view.width() < FULL_SIZE.x || view.height() < FULL_SIZE.y
}

/// The view is too low for the tool bar in full (in one or two rows under the strip): it goes
/// into the Print tools menu. A narrow but tall view keeps the bar, in two rows.
pub fn compact_bar(view: Rect) -> bool {
    view.height() < FULL_SIZE.y
}

/// The two vectors that span the plane a ring about `axis` lies in, right-handed: turning the
/// first towards the second is a positive turn about the axis.
pub fn ring_basis(axis: usize) -> ([f64; 3], [f64; 3]) {
    match axis {
        0 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        1 => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    }
}

/// The angle of a point about a ring's axis through `centre`, degrees, right-handed.
pub fn ring_angle(axis: usize, centre: [f64; 3], p: [f64; 3]) -> f64 {
    let (u, v) = ring_basis(axis);
    let q = [0, 1, 2].map(|k| p[k] - centre[k]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    dot(q, v).atan2(dot(q, u)).to_degrees()
}

/// A difference of two angles brought into -180 to 180.
pub fn wrap(a: f64) -> f64 {
    let m = (a + 180.0).rem_euclid(360.0) - 180.0;
    if m == -180.0 { 180.0 } else { m }
}

/// The plane an axis is the normal of.
fn axis_vec(axis: usize) -> [f64; 3] {
    let mut v = [0.0; 3];
    v[axis] = 1.0;
    v
}

/// The lines of the gizmo of a tool: for each handle the points of a polyline, plate mm.
fn gizmo_lines(tool: Tool, s: &Stand) -> Vec<(Grip, Vec<[f64; 3]>)> {
    let [cx, cy] = s.centre;
    let reach = 0.5 * s.size[0].max(s.size[1]).max(s.size[2]);
    match tool {
        Tool::Move => {
            let len = 0.5 * s.size[0].max(s.size[1]) + 18.0;
            vec![
                (Grip::MoveX, vec![[cx, cy, 0.0], [cx + len, cy, 0.0]]),
                (Grip::MoveY, vec![[cx, cy, 0.0], [cx, cy + len, 0.0]]),
                (Grip::MoveXY, vec![[cx, cy, 0.0]]),
            ]
        }
        Tool::Rotate => {
            let r = reach + 10.0;
            let c = [cx, cy, 0.5 * s.size[2]];
            (0..3)
                .map(|axis| {
                    let (u, v) = ring_basis(axis);
                    let pts = (0..=64)
                        .map(|k| {
                            let a = f64::from(k) / 64.0 * std::f64::consts::TAU;
                            let (sn, cs) = a.sin_cos();
                            [0, 1, 2].map(|j| c[j] + r * (cs * u[j] + sn * v[j]))
                        })
                        .collect();
                    (Grip::Ring(axis), pts)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The colour of an axis: red X, green Y, blue Z, as in the slicers.
fn axis_colour(axis: usize) -> Color32 {
    [
        Color32::from_rgb(230, 70, 70),
        Color32::from_rgb(70, 190, 90),
        Color32::from_rgb(80, 140, 240),
    ][axis]
}

fn grip_colour(g: Grip) -> Color32 {
    match g {
        Grip::MoveX => axis_colour(0),
        Grip::MoveY => axis_colour(1),
        Grip::MoveXY => Color32::from_rgb(240, 200, 60),
        Grip::Ring(a) => axis_colour(a),
    }
}

fn seg_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 < 1e-6 {
        0.0
    } else {
        ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
    };
    (p - (a + ab * t)).length()
}

/// How close, in points, a press has to be to a handle.
pub const GRIP_REACH: f32 = 9.0;

fn round_to(x: f64, step: f64) -> f64 {
    (x / step).round() * step
}

impl Shell {
    /// Whether the toolbar is shown: the Print tab in front, with a part.
    pub fn print_tools_wanted(&self) -> bool {
        self.print_sidebar_wanted()
    }

    /// The body the tools work on: the one selected in the sidebar or the view, else the first
    /// one on the plate.
    pub fn print_tool_stand(&self) -> Option<Stand> {
        let st = self.print.state.as_ref()?;
        let bodies = st["bodies"].as_array()?;
        let on_plate = |b: &&Value| b.get("footprint").is_some_and(|f| !f.is_null());
        let want = self.print.side.selected.as_deref();
        let b = bodies
            .iter()
            .filter(on_plate)
            .find(|b| want.is_some() && b["body"].as_str() == want)
            .or_else(|| bodies.iter().find(on_plate))?;
        let f = &b["footprint"];
        let n = crate::printui::num;
        let (lo, hi) = (&f["min"], &f["max"]);
        Some(Stand {
            name: b["body"].as_str()?.to_owned(),
            centre: [(n(&lo[0]) + n(&hi[0])) / 2.0, (n(&lo[1]) + n(&hi[1])) / 2.0],
            size: [
                n(&hi[0]) - n(&lo[0]),
                n(&hi[1]) - n(&lo[1]),
                n(&b["height"]),
            ],
            scale: b["scale"].as_f64().unwrap_or(1.0),
        })
    }

    /// Open a tool, or close it when it is the one open (what its button and its key do).
    pub fn print_tool_toggle(&mut self, t: Tool) {
        if self.print.tools.tool == Some(t) {
            self.print_tool_set(None);
        } else {
            self.print_tool_set(Some(t));
        }
    }

    /// Put a tool in hand (`None`: none). The one in hand before is put away.
    pub fn print_tool_set(&mut self, t: Option<Tool>) {
        let before = self.print.tools.tool;
        if before == t {
            return;
        }
        match before {
            Some(Tool::Support) => self.print.support.tool = None,
            Some(Tool::Colour) => {
                self.print.brush.paint = false;
                self.print.brush.hover = None;
            }
            Some(Tool::Cut) => {
                self.print.support.cavity.cuts_on = false;
                self.print_cuts_apply(false);
            }
            Some(Tool::Measure) if self.measuring => self.run_command("Measure"),
            _ => {}
        }
        self.print.tools.drag = None;
        self.print.tools.tool = t;
        let Some(t) = t else { return };
        match t {
            Tool::Move | Tool::Rotate => {
                self.print_open();
                if !self.print.colour.on_plate {
                    self.status = "Switch Show on plate on to use the arrows and rings".into();
                }
            }
            Tool::LayFlat => {
                self.print_open();
                self.status = "Lay flat: pick a flat face of the model".into();
            }
            Tool::Scale => self.print_open(),
            Tool::Support => {
                self.print_press("Supports");
            }
            Tool::Colour => {
                self.print_open();
                self.print.colour.mode = "brush".to_owned();
                self.print.brush.paint = true;
                let mut notes = Vec::new();
                self.print_brush_show_plate(&mut notes);
                for (n, a) in notes {
                    self.print_send(n, a);
                }
                self.status = "Colour paint: drag over the model (Esc stops)".into();
            }
            Tool::Cut => {
                self.print_support_open();
                let any = self.print_cavity_any();
                if any {
                    self.print.support.cavity.cuts_on = true;
                    self.print_cuts_apply(true);
                } else {
                    self.status = "Cut view: switch a cavity on in the Support tab first".into();
                }
            }
            Tool::Measure => {
                if !self.measuring {
                    self.run_command("Measure");
                }
            }
            Tool::Check => {
                self.print_press("Print Check");
            }
        }
    }

    /// Whether some cavity option is switched on (the cut view needs one).
    fn print_cavity_any(&self) -> bool {
        self.print
            .state
            .as_ref()
            .and_then(|s| s["cavities"].as_array())
            .is_some_and(|a| a.iter().any(|x| x["enabled"] == json!(true)))
    }

    /// Esc puts the tool in hand away. `true`: it was used.
    pub fn print_tool_escape(&mut self) -> bool {
        if self.print.tools.tool.is_none() || !self.print_tools_wanted() {
            return false;
        }
        if self.print.tools.drag.take().is_some() {
            return true;
        }
        self.print_tool_set(None);
        true
    }

    /// The keys of the tools: only in the Print tab, and not while somebody is typing.
    pub fn print_tool_keys(&mut self, ctx: &egui::Context) {
        if !self.print_tools_wanted() || !self.print.tools.room || ctx.egui_wants_keyboard_input() {
            return;
        }
        for t in &TOOLS {
            let Some(key) = t.key else { continue };
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                self.print_tool_toggle(t.tool);
            }
        }
    }

    // ------------------------------------------------------------------ the gizmos

    /// Where the handles of the gizmo are on the screen (points from the view's corner), each
    /// as a polyline.
    fn print_gizmo_screen(&self, i: usize, view: Rect) -> Vec<(Grip, Vec<Pos2>)> {
        let (Some(tool), Some(stand)) = (self.print.tools.tool, self.print_tool_stand()) else {
            return Vec::new();
        };
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        gizmo_lines(tool, &stand)
            .into_iter()
            .map(|(g, pts)| {
                let px = pts
                    .iter()
                    .filter_map(|p| {
                        self.docs[i]
                            .camera
                            .project(*p, w, h)
                            .map(|(x, y, _)| pos2(x as f32, y as f32))
                    })
                    .collect();
                (g, px)
            })
            .collect()
    }

    fn print_gizmo_wanted(&self, i: usize) -> bool {
        i == self.active
            && self.print_tools_wanted()
            && matches!(self.print.tools.tool, Some(Tool::Move | Tool::Rotate))
            && self.docs.get(i).is_some_and(crate::docs::Doc::on_plate)
            && self.print_tool_stand().is_some()
    }

    /// A point on a handle, on the screen, for a test or a hint: a quarter of the way along an
    /// arrow, the middle mark, a point on a ring.
    pub fn print_tool_grip_point(&self, i: usize, view: Rect, grip: Grip) -> Option<Pos2> {
        let (_, line) = self
            .print_gizmo_screen(i, view)
            .into_iter()
            .find(|(g, _)| *g == grip)?;
        let p = match grip {
            Grip::MoveX | Grip::MoveY => {
                let (a, b) = (*line.first()?, *line.last()?);
                a + (b - a) * 0.7
            }
            Grip::MoveXY => *line.first()?,
            Grip::Ring(_) => *line.get(line.len() / 8)?,
        };
        Some(view.min + p.to_vec2())
    }

    fn print_grip_at(&self, i: usize, view: Rect, at: Pos2) -> Option<Grip> {
        let local = at - view.min;
        let local = pos2(local.x, local.y);
        let mut best: Option<(f32, Grip)> = None;
        for (g, line) in self.print_gizmo_screen(i, view) {
            let mut d = match line.as_slice() {
                [] => continue,
                [p] => (*p - local).length(),
                _ => line
                    .windows(2)
                    .map(|s| seg_distance(local, s[0], s[1]))
                    .fold(f32::MAX, f32::min),
            };
            if g == Grip::MoveXY {
                // the middle mark wins over the arrows it sits on
                d -= 5.0;
            }
            if d <= GRIP_REACH && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, g));
            }
        }
        best.map(|(_, g)| g)
    }

    /// The pointer over the 3D view while Move or Rotate is in hand: a handle pressed and
    /// dragged moves or turns the body when it is let go. `true` while a drag is going (the
    /// camera is left alone).
    pub fn print_tool_pointer(&mut self, i: usize, resp: &egui::Response) -> bool {
        if !self.print_gizmo_wanted(i) {
            self.print.tools.drag = None;
            return false;
        }
        let view = resp.rect;
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let ray = |s: &Shell, p: Pos2| {
            s.docs[i].camera.ray(
                f64::from(p.x - view.min.x),
                f64::from(p.y - view.min.y),
                w,
                h,
            )
        };
        let Some(stand) = self.print_tool_stand() else {
            return false;
        };
        let centre_z = match self.print.tools.tool {
            Some(Tool::Rotate) => 0.5 * stand.size[2],
            _ => 0.0,
        };
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = resp.ctx.input(|inp| inp.pointer.press_origin())
            && let Some(grip) = self.print_grip_at(i, view, p)
        {
            let (o, d) = ray(self, p);
            let c = [stand.centre[0], stand.centre[1], centre_z];
            let (hit, angle) = match grip {
                Grip::Ring(a) => {
                    let hit = on_plane(o, d, c, axis_vec(a)).unwrap_or(c);
                    (hit, ring_angle(a, c, hit))
                }
                _ => (on_plane(o, d, c, [0.0, 0.0, 1.0]).unwrap_or(c), 0.0),
            };
            self.print.tools.drag = Some(Drag {
                grip,
                body: stand.name.clone(),
                from: hit,
                to: hit,
                turned: 0.0,
                angle_before: angle,
            });
        }
        let Some(mut d) = self.print.tools.drag.clone() else {
            return false;
        };
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let (o, dir) = ray(self, p);
            let c = [stand.centre[0], stand.centre[1], centre_z];
            match d.grip {
                Grip::Ring(a) => {
                    if let Some(hit) = on_plane(o, dir, c, axis_vec(a)) {
                        let now = ring_angle(a, c, hit);
                        d.turned += wrap(now - d.angle_before);
                        d.angle_before = now;
                        d.to = hit;
                    }
                }
                _ => {
                    if let Some(hit) = on_plane(o, dir, c, [0.0, 0.0, 1.0]) {
                        d.to = hit;
                    }
                }
            }
            self.print.tools.drag = Some(d);
            return true;
        }
        // let go: the body is moved or turned
        self.print.tools.drag = None;
        if resp.drag_stopped() {
            match d.grip {
                Grip::Ring(a) => {
                    let deg = round_to(d.turned, 1.0);
                    if deg.abs() >= 1.0 {
                        let mut r = [0.0; 3];
                        r[a] = deg;
                        self.print_send("print.orient", json!({"body": d.body, "rotate": r}));
                    }
                }
                g => {
                    let dx = if g == Grip::MoveY {
                        0.0
                    } else {
                        d.to[0] - d.from[0]
                    };
                    let dy = if g == Grip::MoveX {
                        0.0
                    } else {
                        d.to[1] - d.from[1]
                    };
                    if dx.abs() >= 0.05 || dy.abs() >= 0.05 {
                        let at = [
                            round_to(stand.centre[0] + dx, 0.1),
                            round_to(stand.centre[1] + dy, 0.1),
                        ];
                        self.print_send("print.place", json!({"body": d.body, "at": at}));
                    }
                }
            }
        }
        true
    }

    // ------------------------------------------------------------------ drawing

    /// Drawn over the 3D view in the Print tab: the toolbar at the top, the card of the tool in
    /// hand, its gizmo and the outline round the selected body.
    pub fn print_tools_overlay(&mut self, ui: &mut egui::Ui, view: Rect, i: usize) {
        if i != self.active {
            return;
        }
        if !self.print_tools_wanted() {
            if self.print.tools.tool.is_some() {
                self.print_tool_set(None);
            }
            self.print.tools.bar = None;
            self.print.tools.card = None;
            return;
        }
        self.print.tools.room = view.width() >= ROOM;
        if !self.print.tools.room {
            if self.print.tools.tool.is_some() {
                self.print_tool_set(None);
            }
            self.print.tools.bar = None;
            self.print.tools.card = None;
            return;
        }
        // Lay flat waits for a face; when one is picked it is done
        if self.print.tools.tool == Some(Tool::LayFlat) && self.print_why_grey("Lay Flat").is_none()
        {
            self.print_press("Lay Flat");
            self.print_tool_set(None);
        }
        self.print_selection_outline(ui, view, i);
        self.print_gizmo_paint(ui, view, i);
        let ctx = ui.ctx().clone();
        let compact = compact_bar(view);
        // the plate strip (printplates.rs) is at the top of the view: the bar goes under it, or
        // in a small view beside its button
        let strip = ctx
            .memory(|m| m.area_rect(egui::Id::new(crate::printplates::STRIP)))
            .filter(|r| view.intersects(*r));
        let area = egui::Area::new(egui::Id::new("print_toolbar"))
            .order(crate::printplates::OVERLAY_ORDER)
            .constrain_to(view);
        let bar = if compact {
            let at = strip.map_or(view.left_top() + vec2(6.0, 6.0), |r| {
                r.right_top() + vec2(6.0, 0.0)
            });
            let current = self.print.tools.tool;
            area.pivot(Align2::LEFT_TOP).fixed_pos(at).show(&ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(1))
                    .show(ui, |ui| {
                        let text = TOOLS
                            .iter()
                            .find(|t| Some(t.tool) == current)
                            .map_or("Tools".to_owned(), |t| t.name.to_owned());
                        let r = ui.small_button(format!("{text} \u{25be}"));
                        r.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, true, "Print tools menu")
                        });
                        egui::Popup::menu(&r)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                // three to a row: a small square that fits a small view
                                ui.set_max_width(3.0 * 32.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                                    for t in &TOOLS {
                                        if self.print_tool_button(ui, t) {
                                            ui.close();
                                        }
                                    }
                                });
                            });
                        crate::tips::on(r, "print:Print tools menu", "Print tools menu", None);
                    })
            })
        } else {
            let top = strip.map_or(view.top() + 8.0, |r| r.bottom() + 6.0);
            area.pivot(Align2::CENTER_TOP)
                .fixed_pos(pos2(view.center().x, top))
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        // (in a narrow view the buttons go to a second row)
                        ui.set_max_width((view.width() - 24.0).min(320.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                            for t in &TOOLS {
                                self.print_tool_button(ui, t);
                            }
                        });
                    })
                })
        };
        let bar_rect = bar.response.rect;
        self.print.tools.bar = Some(bar_rect);
        self.print.tools.card = None;
        if self.print.tools.tool.is_none() {
            return;
        }
        // the card under the bar, inside the view; in a small view it scrolls in what is left
        let below = strip.map_or(bar_rect.bottom(), |r| r.bottom().max(bar_rect.bottom())) + 6.0;
        let room = (view.bottom() - below - 6.0).max(24.0);
        let (pivot, at) = if compact {
            (Align2::LEFT_TOP, pos2(view.left() + 6.0, below))
        } else {
            (
                Align2::CENTER_TOP,
                pos2(view.center().x, bar_rect.bottom() + 6.0),
            )
        };
        let card = egui::Area::new(egui::Id::new("print_tool_card"))
            .order(crate::printplates::OVERLAY_ORDER)
            .pivot(pivot)
            .fixed_pos(at)
            .constrain_to(view)
            .show(&ctx, |ui| {
                let frame = if compact {
                    egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(3))
                } else {
                    egui::Frame::popup(ui.style())
                };
                frame.show(ui, |ui| {
                    ui.set_max_width((view.width() - 24.0).min(300.0));
                    if compact {
                        // (scrolls both ways: its rows of fields can be wider than a small view)
                        egui::ScrollArea::both()
                            .id_salt("print tool card")
                            .max_width((view.width() - 20.0).max(40.0))
                            .max_height(room - 10.0)
                            .min_scrolled_height(16.0)
                            .min_scrolled_width(40.0)
                            .show(ui, |ui| self.print_tool_card(ui));
                    } else {
                        self.print_tool_card(ui);
                    }
                })
            });
        self.print.tools.card = Some(card.response.rect);
    }

    /// One button of the bar; true when it was pressed.
    fn print_tool_button(&mut self, ui: &mut egui::Ui, t: &ToolInfo) -> bool {
        let active = self.print.tools.tool == Some(t.tool)
            || (t.tool == Tool::Measure && self.measuring && self.print.tools.tool.is_none());
        let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
        let label = format!("Tool {}", t.name);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label.clone()));
        let v = ui.visuals();
        let fill = if active {
            Some(v.selection.bg_fill)
        } else if r.hovered() {
            Some(v.widgets.hovered.weak_bg_fill)
        } else {
            None
        };
        if let Some(f) = fill {
            ui.painter().rect_filled(rect, 4.0, f);
        }
        self.icons.paint(
            ui,
            t.icon,
            rect.shrink(4.0),
            Place::Tool,
            state_of(true, active, r.hovered()),
        );
        let pressed = crate::tips::on(r, t.tip, &title(t), None).clicked();
        if pressed {
            self.print_tool_toggle(t.tool);
        }
        pressed
    }

    /// The corners of the box round the selected body, like the slicer's selection mark.
    fn print_selection_outline(&self, ui: &egui::Ui, view: Rect, i: usize) {
        let Some(name) = self.print.side.selected.as_deref() else {
            return;
        };
        let Some(s) = self.print_tool_stand().filter(|s| s.name == name) else {
            return;
        };
        if !self.docs[i].on_plate() {
            return;
        }
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let mut lo = pos2(f32::MAX, f32::MAX);
        let mut hi = pos2(f32::MIN, f32::MIN);
        for k in 0..8 {
            let p = [
                s.centre[0] + if k & 1 == 0 { -0.5 } else { 0.5 } * s.size[0],
                s.centre[1] + if k & 2 == 0 { -0.5 } else { 0.5 } * s.size[1],
                if k & 4 == 0 { 0.0 } else { s.size[2] },
            ];
            let Some((x, y, _)) = self.docs[i].camera.project(p, w, h) else {
                return;
            };
            lo = pos2(lo.x.min(x as f32), lo.y.min(y as f32));
            hi = pos2(hi.x.max(x as f32), hi.y.max(y as f32));
        }
        let r = Rect::from_min_max(lo, hi)
            .expand(5.0)
            .translate(view.min.to_vec2());
        let ink = crate::theme::tokens_of(ui).text_strong;
        let painter = ui.painter_at(view);
        let l = (r.width().min(r.height()) * 0.25).clamp(6.0, 18.0);
        let stroke = Stroke::new(2.0, ink);
        for (corner, dx, dy) in [
            (r.left_top(), 1.0, 1.0),
            (r.right_top(), -1.0, 1.0),
            (r.left_bottom(), 1.0, -1.0),
            (r.right_bottom(), -1.0, -1.0),
        ] {
            painter.line_segment([corner, corner + vec2(dx * l, 0.0)], stroke);
            painter.line_segment([corner, corner + vec2(0.0, dy * l)], stroke);
        }
    }

    fn print_gizmo_paint(&self, ui: &egui::Ui, view: Rect, i: usize) {
        if !self.print_gizmo_wanted(i) {
            return;
        }
        let painter = ui.painter_at(view);
        let mut hot = self.print.tools.drag.as_ref().map(|d| d.grip);
        if hot.is_none() {
            hot = ui
                .input(|inp| inp.pointer.hover_pos())
                .and_then(|p| self.print_grip_at(i, view, p));
        }
        for (g, line) in self.print_gizmo_screen(i, view) {
            let pts: Vec<Pos2> = line.iter().map(|p| view.min + p.to_vec2()).collect();
            let lit = hot == Some(g);
            let ink = grip_colour(g);
            let width = if lit { 4.0 } else { 2.5 };
            match g {
                Grip::MoveXY => {
                    if let Some(p) = pts.first() {
                        painter.rect_filled(Rect::from_center_size(*p, vec2(11.0, 11.0)), 2.0, ink);
                    }
                }
                Grip::MoveX | Grip::MoveY => {
                    if let [a, .., b] = pts.as_slice() {
                        painter.line_segment([*a, *b], Stroke::new(width, ink));
                        let d = (*b - *a).normalized();
                        let n = vec2(-d.y, d.x);
                        painter.add(egui::Shape::convex_polygon(
                            vec![*b + d * 11.0, *b + n * 5.0, *b - n * 5.0],
                            ink,
                            Stroke::NONE,
                        ));
                    }
                }
                Grip::Ring(_) => {
                    painter.add(egui::Shape::line(pts, Stroke::new(width, ink)));
                }
            }
        }
        if let Some(d) = &self.print.tools.drag {
            let text = match d.grip {
                Grip::Ring(a) => {
                    format!("{} {:+.0} deg", ["X", "Y", "Z"][a], round_to(d.turned, 1.0))
                }
                g => format!(
                    "dx {:+.1}  dy {:+.1} mm",
                    if g == Grip::MoveY {
                        0.0
                    } else {
                        d.to[0] - d.from[0]
                    },
                    if g == Grip::MoveX {
                        0.0
                    } else {
                        d.to[1] - d.from[1]
                    },
                ),
            };
            if let Some(p) = ui.input(|inp| inp.pointer.hover_pos()) {
                painter.text(
                    p + vec2(14.0, -14.0),
                    Align2::LEFT_BOTTOM,
                    text,
                    egui::FontId::proportional(13.0),
                    ui.visuals().strong_text_color(),
                );
            }
        }
    }

    // ------------------------------------------------------------------ the cards

    fn print_tool_card(&mut self, ui: &mut egui::Ui) {
        let Some(tool) = self.print.tools.tool else {
            return;
        };
        let info = tool.info();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            self.icons
                .paint(ui, info.icon, rect, Place::Tool, State::Normal);
            ui.label(RichText::new(info.name).strong());
        });
        let stand = self.print_tool_stand();
        match tool {
            Tool::Move => self.card_move(ui, stand.as_ref()),
            Tool::Rotate => self.card_rotate(ui, stand.as_ref()),
            Tool::LayFlat => self.card_lay_flat(ui),
            Tool::Scale => self.card_scale(ui, stand.as_ref()),
            Tool::Support => self.card_support(ui),
            Tool::Colour => self.card_colour(ui),
            Tool::Cut => self.card_cut(ui),
            Tool::Measure => {
                ui.label("Click two points on the model: the distance is in the status bar.");
            }
            Tool::Check => self.card_check(ui),
        }
        ui.add_space(4.0);
        if self.return_button(ui, info.name) {
            self.print_tool_set(None);
        }
    }

    /// The Return button (the accent) every card ends with.
    fn return_button(&mut self, ui: &mut egui::Ui, tool: &str) -> bool {
        let t = crate::theme::tokens_of(ui);
        let b = egui::Button::new(RichText::new("Return").color(t.text_on_accent)).fill(t.accent);
        let r = ui.add(b);
        let label = format!("Return from {tool}");
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label.clone()));
        crate::tips::on(r, "print:Tool return", "Return", None).clicked()
    }

    fn card_hint(ui: &mut egui::Ui, text: &str) {
        ui.label(RichText::new(text).weak().small());
    }

    fn card_field(
        ui: &mut egui::Ui,
        value: &mut f64,
        label: &str,
        tip: &str,
        speed: f64,
    ) -> egui::Response {
        let r = ui.add(egui::DragValue::new(value).speed(speed));
        r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, label.to_owned()));
        crate::tips::on(r, tip, label, None)
    }

    fn card_move(&mut self, ui: &mut egui::Ui, stand: Option<&Stand>) {
        let Some(s) = stand else {
            ui.label("No body on the plate.");
            return;
        };
        // the fields follow the body when it moves
        let now = (s.name.clone(), s.centre);
        if self.print.tools.place_of.as_ref() != Some(&now) {
            self.print.tools.place = s.centre;
            self.print.tools.place_of = Some(now);
        }
        ui.label(format!("{} - middle of its footprint (mm)", s.name));
        let mut at = self.print.tools.place;
        let mut apply = false;
        ui.horizontal(|ui| {
            ui.label("X");
            Self::card_field(ui, &mut at[0], "Move x", "print:Tool place x", 1.0);
            ui.label("Y");
            Self::card_field(ui, &mut at[1], "Move y", "print:Tool place y", 1.0);
            let b = ui.button("Place");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Place from the card"));
            apply = crate::tips::on(b, "print:Tool place apply", "Place", None).clicked();
        });
        self.print.tools.place = at;
        if apply {
            self.print_send("print.place", json!({"body": s.name, "at": at}));
        }
        let note = if self.docs[self.active].on_plate() {
            "Drag an arrow in the view: one axis. Drag the square: both."
        } else {
            "Switch Show on plate on to use the arrows."
        };
        Self::card_hint(ui, note);
    }

    fn card_rotate(&mut self, ui: &mut egui::Ui, stand: Option<&Stand>) {
        let Some(s) = stand else {
            ui.label("No body on the plate.");
            return;
        };
        ui.label(format!("{} - turn further (degrees)", s.name));
        let mut rot = self.print.tools.rot;
        let (mut turn, mut reset) = (false, false);
        ui.horizontal(|ui| {
            for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                ui.label(*axis);
                Self::card_field(
                    ui,
                    &mut rot[k],
                    &format!("Turn about {axis}"),
                    "print:Tool turn field",
                    1.0,
                );
            }
        });
        ui.horizontal(|ui| {
            let b = ui.button("Turn");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Turn from the card"));
            turn = crate::tips::on(b, "print:Tool turn apply", "Turn", None).clicked();
            let b = ui.button("Reset turn");
            b.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Reset turn from the card")
            });
            reset = crate::tips::on(b, "print:Tool turn reset", "Reset turn", None).clicked();
        });
        if turn && rot != [0.0; 3] {
            self.print_send("print.orient", json!({"body": s.name, "rotate": rot}));
            rot = [0.0; 3];
        }
        if reset {
            self.print_send("print.orient", json!({"body": s.name, "reset": true}));
            rot = [0.0; 3];
        }
        self.print.tools.rot = rot;
        let note = if self.docs[self.active].on_plate() {
            "Drag a ring in the view: red X, green Y, blue Z."
        } else {
            "Switch Show on plate on to use the rings."
        };
        Self::card_hint(ui, note);
    }

    fn card_lay_flat(&mut self, ui: &mut egui::Ui) {
        match self.print_why_grey("Lay Flat") {
            Some(why) => {
                ui.label(why);
            }
            None => {
                ui.label("Laying the face down...");
            }
        }
        if self.print.colour.on_plate {
            let b = ui.button("Show as modelled");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Show as modelled"));
            if crate::tips::on(b, "print:Tool lay flat pick", "Show as modelled", None).clicked() {
                self.print_show_on_plate(false);
            }
        }
    }

    fn card_scale(&mut self, ui: &mut egui::Ui, stand: Option<&Stand>) {
        let Some(s) = stand else {
            ui.label("No body on the plate.");
            return;
        };
        let plate = self.print.plate;
        ui.label(format!(
            "{}: {:.1} x {:.1} x {:.1} mm",
            s.name, s.size[0], s.size[1], s.size[2]
        ));
        ui.label(format!(
            "Plate: {:.0} x {:.0} x {:.0} mm",
            plate[0], plate[1], plate[2]
        ));
        let fit = (0..3)
            .filter(|&k| s.size[k] > 1e-9 && plate[k] > 0.0)
            .map(|k| plate[k] / s.size[k])
            .fold(f64::MAX, f64::min);
        let line = if fit == f64::MAX {
            "Nothing to measure yet.".to_owned()
        } else if fit >= 1.0 {
            "Fits the plate at 100 %.".to_owned()
        } else {
            format!("Needs {:.1} % of its size to fit.", fit * 100.0)
        };
        ui.label(RichText::new(line).strong());
        // the field follows the body when its scale changes
        let now = (s.name.clone(), s.scale);
        if self.print.tools.scale_of.as_ref() != Some(&now) {
            self.print.tools.scale = s.scale;
            self.print.tools.scale_of = Some(now);
        }
        let (lo, hi) = (0.1, 10.0);
        let mut factor = self.print.tools.scale;
        let (mut fit_it, mut apply) = (false, false);
        ui.horizontal(|ui| {
            ui.label("Scale");
            let r = ui.add(
                egui::DragValue::new(&mut factor)
                    .speed(0.01)
                    .range(lo..=hi)
                    .max_decimals(3),
            );
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::DragValue, true, "Scale factor".to_owned())
            });
            crate::tips::on(r, "print:Tool scale field", "Scale factor", None);
            let b = ui.add_enabled(fit != f64::MAX, egui::Button::new("Fit"));
            b.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, fit != f64::MAX, "Fit to the plate")
            });
            fit_it = crate::tips::on(b, "print:Tool scale fit", "Fit to the plate", None).clicked();
        });
        if fit_it {
            // the largest factor (three decimals, rounded down) at which the body is inside
            factor = ((s.scale * fit * 1000.0).floor() / 1000.0).clamp(lo, hi);
        }
        self.print.tools.scale = factor;
        let changed = (factor - s.scale).abs() > 1e-9;
        let b = ui.add_enabled(changed, egui::Button::new("Apply scale"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, changed, "Apply scale"));
        apply |= crate::tips::on(b, "print:Tool scale apply", "Apply scale", None).clicked();
        if apply {
            self.print_send("print.scale", json!({"body": s.name, "factor": factor}));
        }
    }

    fn card_support(&mut self, ui: &mut egui::Ui) {
        let kind = self.print.support.tool.clone();
        let shown = kind.as_deref().map_or("Select and move", |k| {
            KINDS.iter().find(|(w, _)| *w == k).map_or(k, |(_, l)| *l)
        });
        let mut pick = kind.clone();
        let combo = egui::ComboBox::from_id_salt("print tool support kind")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, "Select and move");
                for (w, l) in KINDS {
                    ui.selectable_value(&mut pick, Some(w.to_owned()), l);
                }
            });
        combo
            .response
            .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Support to place"));
        crate::tips::on(
            combo.response,
            "print:Tool support kind",
            "Support to place",
            None,
        );
        if pick != kind {
            self.print.support.tool = pick;
        }
        Self::card_hint(
            ui,
            "Click on the model to place the kind; drag a support to move it. Sizes: Support tab.",
        );
    }

    fn card_colour(&mut self, ui: &mut egui::Ui) {
        let mut r = self.print.brush.radius;
        ui.horizontal(|ui| {
            ui.label("Pen size (mm)");
            let f = ui.add(egui::DragValue::new(&mut r).range(0.2..=100.0).speed(0.2));
            f.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, "Pen size"));
            crate::tips::on(f, "print:Tool pen size", "Pen size", None);
        });
        self.print.brush.radius = r;
        ui.horizontal(|ui| {
            let mut paint = self.print.brush.paint;
            let c = crate::theme::paint::checkbox(ui, &mut paint, "Paint");
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, paint, "Paint from the card")
            });
            crate::tips::on(c, "print:Tool paint", "Paint", None);
            self.print.brush.paint = paint;
            let mut erase = self.print.brush.erase;
            let c = crate::theme::paint::checkbox(ui, &mut erase, "Erase");
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, erase, "Erase from the card")
            });
            crate::tips::on(c, "print:Tool erase", "Erase", None);
            self.print.brush.erase = erase;
        });
        Self::card_hint(
            ui,
            "Drag over the model. The slot is chosen in the Filaments list.",
        );
    }

    fn card_cut(&mut self, ui: &mut egui::Ui) {
        if !self.print_cavity_any() {
            ui.label("No cavity is switched on, so there is nothing to cut open.");
            Self::card_hint(
                ui,
                "Switch one on in the Support tab, then open this tool again.",
            );
            return;
        }
        let top = self
            .docs
            .get(self.active)
            .and_then(|d| d.bounds)
            .map_or(10.0, |(_, hi)| hi[2]);
        let mut cav = std::mem::take(&mut self.print.support.cavity);
        cav.cuts_on = true;
        let ask = crate::printcavity::cuts_controls(ui, &mut cav, true, top);
        self.print.support.cavity = cav;
        self.print_cuts_apply(ask);
    }

    fn card_check(&mut self, ui: &mut egui::Ui) {
        match self.print.check.clone() {
            Some(c) => {
                let (text, colour) =
                    crate::printui::check_headline_with(&c, &crate::theme::tokens_of(ui));
                ui.label(RichText::new(text).color(colour).strong());
                let n = c["issues"].as_array().map_or(0, Vec::len);
                ui.label(format!("{n} issue(s). Details: Check tab in the sidebar."));
            }
            None => {
                ui.label("Checking the bodies as they stand...");
            }
        }
        let b = ui.button("Check again");
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Check again"));
        if crate::tips::on(b, "print:Tool check again", "Check again", None).clicked() {
            self.print_send("print.check", json!({}));
        }
    }
}

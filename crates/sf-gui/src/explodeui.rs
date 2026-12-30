//! Exploded views in the window: the list of views and their steps, a slider that plays them, and
//! the picture of the parts pulled apart with a line for each trail. Everything is a command on the
//! session (`explode.new`, `explode.add_step` ...), the commands an agent gives; the window only
//! draws what `explode.positions` says.

use std::collections::BTreeSet;

use eframe::egui::{self, Pos2, Stroke, WidgetInfo, WidgetType, pos2};
use serde_json::{Value, json};
use sf_viewport::Body;

use crate::shell::Shell;

/// A step of a view, as `explode.list` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct StepRow {
    pub id: i64,
    pub components: Vec<String>,
    pub direction: String,
    pub distance: f64,
    pub trail: bool,
    pub turns: Option<f64>,
}

/// An exploded view and its steps in the order they play.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    pub id: i64,
    pub name: String,
    pub steps: Vec<StepRow>,
}

/// A line from where a part was to where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trail {
    pub start: [f64; 3],
    /// Where the part is now (the slider's place along the step).
    pub end: [f64; 3],
    /// Where the step takes it in the end: the dashed rest of the path.
    pub full_end: [f64; 3],
    /// Which step of the view this is, counting from 1 in the order the steps play.
    pub step_no: usize,
}

/// Dashes along the segment `a` to `b` (screen points): `dash` long with `gap` between, the first
/// dash starting at `a` and the last one cut at `b`. The pieces lie on the segment, in order.
pub fn dashes(a: [f32; 2], b: [f32; 2], dash: f32, gap: f32) -> Vec<([f32; 2], [f32; 2])> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    let mut out = Vec::new();
    if len < 1e-6 || dash <= 0.0 {
        return out;
    }
    let at = |d: f32| [a[0] + dx * d / len, a[1] + dy * d / len];
    let mut d = 0.0;
    while d < len {
        out.push((at(d), at((d + dash).min(len))));
        d += dash + gap.max(0.0);
    }
    out
}

/// The step number of each trail, from the steps `explode.positions` lists (`index` counts from 0
/// in the order the steps play). A trail whose step is not listed gets 0.
pub fn step_number(steps: &Value, step_id: i64) -> usize {
    steps
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["id"].as_i64() == Some(step_id))
        .and_then(|s| s["index"].as_u64())
        .map_or(0, |i| i as usize + 1)
}

/// The directions the window offers for a step (the session knows more).
pub const DIRECTIONS: &[(&str, &str)] = &[
    ("auto", "Away from the grounded part"),
    ("x", "Along +X"),
    ("-x", "Along -X"),
    ("y", "Along +Y"),
    ("-y", "Along -Y"),
    ("z", "Up (+Z)"),
    ("-z", "Down (-Z)"),
];

/// How long the slider takes to go from assembled to pulled apart when played, in seconds.
const PLAY_SECONDS: f64 = 3.0;

/// What the window keeps about the exploded views of the assembly in front.
#[derive(Debug, Clone, PartialEq)]
pub struct ExploUi {
    pub views: Vec<ViewRow>,
    pub loaded: bool,
    pub sel: Option<i64>,
    /// How far apart: 0 assembled, 1 all the way.
    pub t: f64,
    pub playing: bool,
    /// An answer to `explode.positions` is on its way.
    pub asking: bool,
    /// The slider moved: the picture is not what it says.
    pub want: bool,
    pub trails: Vec<Trail>,
    /// The document the trails belong to (its id): they are drawn in that view and no other.
    pub trails_doc: Option<String>,
    pub note: String,
    // the step being made
    pub ticked: BTreeSet<String>,
    pub direction: usize,
    pub distance: String,
    pub draw_trail: bool,
    /// Whether the dashed trails are drawn over the 3D view.
    pub show_trails: bool,
    /// The note of each step that has one, by (view, step): the assembly instructions
    /// (`presentation.set_note`, see `presentspecs`).
    pub step_notes: std::collections::HashMap<(i64, i64), String>,
}

impl Default for ExploUi {
    fn default() -> Self {
        ExploUi {
            views: Vec::new(),
            loaded: false,
            sel: None,
            t: 0.0,
            playing: false,
            asking: false,
            want: false,
            trails: Vec::new(),
            trails_doc: None,
            note: String::new(),
            ticked: BTreeSet::new(),
            direction: 0,
            distance: "30".to_owned(),
            draw_trail: true,
            show_trails: true,
            step_notes: std::collections::HashMap::new(),
        }
    }
}

/// A 3 x 4 matrix of a turn and a shift: three rows of `[x, y, z, shift]`.
pub type M34 = [[f64; 4]; 3];

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn vec3(v: &Value) -> [f64; 3] {
    [num(&v[0]), num(&v[1]), num(&v[2])]
}

/// The matrix of a turn of `deg` degrees about `axis`, and then the shift to `at`.
fn turn_and_shift(axis: [f64; 3], deg: f64, at: [f64; 3]) -> M34 {
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let (x, y, z) = if n < 1e-12 {
        (0.0, 0.0, 1.0)
    } else {
        (axis[0] / n, axis[1] / n, axis[2] / n)
    };
    let (s, c) = deg.to_radians().sin_cos();
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k - z * s, x * z * k + y * s, at[0]],
        [y * x * k + z * s, c + y * y * k, y * z * k - x * s, at[1]],
        [z * x * k - y * s, z * y * k + x * s, c + z * z * k, at[2]],
    ]
}

/// The inverse of a turn and a shift.
fn inverse(m: &M34) -> M34 {
    let mut r = [[0.0; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = m[j][i];
        }
        r[i][3] = -(0..3).map(|j| m[j][i] * m[j][3]).sum::<f64>();
    }
    r
}

/// `a` after `b`: first `b`, then `a`.
fn after(a: &M34, b: &M34) -> M34 {
    let mut r = [[0.0; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
        r[i][3] = (0..3).map(|k| a[i][k] * b[k][3]).sum::<f64>() + a[i][3];
    }
    r
}

/// What `explode.positions` says, as the move each part makes from where it is assembled to where it
/// is now: `(name, matrix)` for every part that moves.
pub fn deltas_of(result: &Value) -> Vec<(String, M34)> {
    let mut out = Vec::new();
    for c in result["components"].as_array().into_iter().flatten() {
        if c["moved"] != json!(true) {
            continue;
        }
        let Some(name) = c["name"].as_str() else {
            continue;
        };
        let m = &c["matrix"];
        let mut now = [[0.0; 4]; 3];
        for (i, row) in now.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = num(&m[i][j]);
            }
        }
        let a = &c["assembled"];
        let was = turn_and_shift(
            vec3(&a["rotation"]["axis"]),
            num(&a["rotation"]["angle_deg"]),
            vec3(&a["position"]),
        );
        out.push((name.to_owned(), after(&now, &inverse(&was))));
    }
    out
}

/// A body moved by a matrix: its triangles, their normals (turned only) and its edges.
pub fn moved(b: &Body, m: &M34, revision: u64) -> Body {
    let at =
        |p: [f64; 3]| [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3]);
    let turn = |p: [f64; 3]| [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2]);
    let mut out = b.clone();
    for face in out.faces.iter_mut().flatten() {
        for p in face.positions.as_chunks_mut::<3>().0.iter_mut() {
            let q = at([p[0], p[1], p[2]]);
            p.copy_from_slice(&q);
        }
        for n in face.normals.as_chunks_mut::<3>().0.iter_mut() {
            let q = turn([n[0], n[1], n[2]]);
            n.copy_from_slice(&q);
        }
    }
    for line in &mut out.edges {
        for p in line.iter_mut() {
            *p = at(*p);
        }
    }
    out.revision = revision;
    out
}

/// A number for people: at most three decimals, no trailing zeros, no float noise
/// (`60.00000060000001` is `60`).
pub fn short_num(x: f64) -> String {
    let t = format!("{x:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    match t {
        "" | "-" | "-0" => "0".to_owned(),
        t => t.to_owned(),
    }
}

pub fn step_text(s: &StepRow) -> String {
    let way = DIRECTIONS
        .iter()
        .find(|(v, _)| *v == s.direction)
        .map_or_else(|| s.direction.clone(), |(_, l)| (*l).to_owned());
    let mut t = format!(
        "{}  {}, {} mm",
        s.components.join(", "),
        way,
        short_num(s.distance)
    );
    if let Some(d) = s.turns {
        t.push_str(&format!(", turning {} degrees", short_num(d)));
    }
    t
}

impl Shell {
    /// An answer to one of the commands of exploded views. Returns true when it was one.
    pub fn explode_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        if !ok {
            let why = result["error"]["message"].as_str().unwrap_or("it failed");
            self.explo.note = why.to_owned();
            self.explo.asking = false;
            return true;
        }
        let r = &result["result"];
        match name {
            "explode.list" => {
                self.explo.loaded = true;
                self.explo.step_notes = crate::presentspecs::notes_of(r);
                self.explo.views = r["explosions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| ViewRow {
                        id: e["id"].as_i64().unwrap_or(0),
                        name: e["name"].as_str().unwrap_or("").to_owned(),
                        steps: e["steps"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|s| StepRow {
                                id: s["id"].as_i64().unwrap_or(0),
                                components: s["components"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|c| c.as_str().map(str::to_owned))
                                    .collect(),
                                direction: s["direction"].as_str().map_or_else(
                                    || {
                                        // a vector: say it as the nearest word, or as the numbers
                                        let v = vec3(&s["direction"]);
                                        format!(
                                            "{}, {}, {}",
                                            short_num(v[0]),
                                            short_num(v[1]),
                                            short_num(v[2])
                                        )
                                    },
                                    str::to_owned,
                                ),
                                distance: num(&s["distance"]),
                                trail: s["trail"] == json!(true),
                                turns: s["rotation"]["degrees"].as_f64(),
                            })
                            .collect(),
                    })
                    .collect();
                if !self
                    .explo
                    .sel
                    .is_some_and(|s| self.explo.views.iter().any(|v| v.id == s))
                {
                    self.explo.sel = self.explo.views.first().map(|v| v.id);
                }
                self.explo.want = true;
            }
            "explode.positions" => {
                self.explo.asking = false;
                let deltas = deltas_of(r);
                self.explo.trails = r["trails"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| Trail {
                        start: vec3(&t["start"]),
                        end: vec3(&t["end"]),
                        full_end: vec3(&t["full_end"]),
                        step_no: step_number(&r["steps"], t["step"].as_i64().unwrap_or(-1)),
                    })
                    .collect();
                let a = self.active;
                self.explo.trails_doc = self.docs.get(a).and_then(|d| d.id.clone());
                if let Some(d) = self.docs.get_mut(a) {
                    d.set_explosion(deltas);
                }
                self.refit_if_out_of_view(a);
            }
            "explode.new" => {
                self.explo.sel = r["explosion"].as_i64();
                self.explo.t = 0.0;
                self.explo.note.clear();
                self.assembly_command("explode.list", json!({}));
            }
            _ => {
                self.explo.note.clear();
                self.assembly_command("explode.list", json!({}));
            }
        }
        true
    }

    /// After parts were pulled apart: when some of them are outside the picture, fit the camera to
    /// all of them. A part already in view is left alone, so the picture does not jump about
    /// while the slider is moved.
    pub fn refit_if_out_of_view(&mut self, i: usize) {
        let Some(rect) = self.viewport_rects.get(&i).copied() else {
            return;
        };
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height().max(1.0)));
        let Some(d) = self.docs.get_mut(i) else {
            return;
        };
        let Some((lo, hi)) = sf_viewport::bounds_of(&d.bodies) else {
            return;
        };
        let inside = |p: [f64; 3]| {
            d.camera
                .project(p, w, h)
                .is_some_and(|(x, y, _)| x >= 0.0 && x <= w && y >= 0.0 && y <= h)
        };
        let mut all_in = true;
        for x in [lo[0], hi[0]] {
            for y in [lo[1], hi[1]] {
                for z in [lo[2], hi[2]] {
                    all_in &= inside([x, y, z]);
                }
            }
        }
        if !all_in {
            d.camera.fit((lo, hi), w / h, 1.1);
            d.dirty = true;
        }
    }

    /// Once a frame: ask for the picture the slider says, one question at a time, and play.
    pub fn explode_tick(&mut self, dt: f64) {
        if self.explo.playing {
            self.explo.t = (self.explo.t + dt / PLAY_SECONDS).min(1.0);
            self.explo.want = true;
            if self.explo.t >= 1.0 {
                self.explo.playing = false;
            }
        }
        if !self.explo.want || self.explo.asking || !self.assembly_in_front() {
            return;
        }
        self.explo.want = false;
        let Some(sel) = self.explo.sel else {
            return;
        };
        if self.explo.t <= 0.0 {
            // assembled: nothing to ask
            self.explo.trails.clear();
            self.explo.trails_doc = None;
            let a = self.active;
            if let Some(d) = self.docs.get_mut(a) {
                d.set_explosion(Vec::new());
            }
            return;
        }
        if let Some(l) = &self.live {
            self.explo.asking = true;
            l.command(
                "explode.positions",
                json!({"explosion": sel, "t": self.explo.t}),
            );
        }
    }

    /// The part of the assembly panel for exploded views.
    pub fn explode_panel(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.docs[self.active].assembly.clone() else {
            return;
        };
        if !self.explo.loaded {
            self.explo.loaded = true;
            self.assembly_command("explode.list", json!({}));
        }
        ui.add_space(crate::theme::space::MD);
        ui.separator();
        crate::theme::panel::section(ui, "Exploded views");
        let mut cmd: Option<(&'static str, Value)> = None;
        ui.horizontal_wrapped(|ui| {
            let b = ui.button("New exploded view");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New exploded view"));
            if crate::tips::on(b, "explode:New view", "New exploded view", None).clicked() {
                let n = self.explo.views.len() + 1;
                cmd = Some(("explode.new", json!({"name": format!("Exploded view {n}")})));
            }
            if let Some(sel) = self.explo.sel {
                let b = ui.button("Remove the view");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove the view"));
                if crate::tips::on(b, "explode:Remove view", "Remove the view", None).clicked() {
                    cmd = Some(("explode.remove", json!({"explosion": sel})));
                    self.explo.t = 0.0;
                    self.explo.want = true;
                }
            }
        });
        if self.explo.views.is_empty() {
            crate::theme::panel::empty(
                ui,
                "None yet. Make one, then add steps that pull parts apart.",
            );
        }
        if let Some(sel) = self.explo.sel {
            let names: Vec<(i64, String)> = self
                .explo
                .views
                .iter()
                .map(|v| (v.id, v.name.clone()))
                .collect();
            let shown = names
                .iter()
                .find(|(i, _)| *i == sel)
                .map_or(String::new(), |(_, n)| n.clone());
            ui.horizontal(|ui| {
                ui.label("View");
                crate::featureui::combo(ui, "Exploded view", "explode_view", shown, |ui| {
                    for (id, n) in &names {
                        if ui.selectable_label(*id == sel, n).clicked() {
                            self.explo.sel = Some(*id);
                            self.explo.want = true;
                        }
                    }
                });
            });
            // the slider and play
            ui.horizontal(|ui| {
                let mut t = self.explo.t;
                let r = crate::theme::paint::slider(
                    ui,
                    egui::Slider::new(&mut t, 0.0..=1.0).text("Explode"),
                );
                r.widget_info(|| WidgetInfo::slider(true, t, "Explode"));
                if r.changed() {
                    self.explo.t = t;
                    self.explo.want = true;
                }
                let label = if self.explo.playing { "Stop" } else { "Play" };
                let b = ui.button(label);
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Play the view"));
                if crate::tips::on(b, "explode:Play", label, None).clicked() {
                    if self.explo.playing {
                        self.explo.playing = false;
                    } else {
                        if self.explo.t >= 1.0 {
                            self.explo.t = 0.0;
                        }
                        self.explo.playing = true;
                    }
                }
            });
            // the steps
            crate::theme::panel::section(ui, "Steps");
            let steps = self
                .explo
                .views
                .iter()
                .find(|v| v.id == sel)
                .map(|v| v.steps.clone())
                .unwrap_or_default();
            if steps.is_empty() {
                crate::theme::panel::empty(ui, "No steps yet.");
            }
            for (n, s) in steps.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}. {}", n + 1, step_text(s)));
                    let name = format!("Remove step {}", n + 1);
                    if crate::dialogshell::remove_button_for(ui, &name, "explode:Remove step", None)
                        .clicked()
                    {
                        cmd = Some((
                            "explode.remove_step",
                            json!({"explosion": sel, "step": s.id}),
                        ));
                    }
                });
            }
            // the same steps turned round: the order the parts go together in, with notes
            self.assembly_order_panel(ui);
            // a new step
            crate::theme::panel::section(ui, "A new step");
            ui.horizontal_wrapped(|ui| {
                for c in info.components.iter().filter(|c| !c.suppressed) {
                    let mut on = self.explo.ticked.contains(&c.name);
                    let r = crate::theme::paint::checkbox(ui, &mut on, &c.name);
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            on,
                            format!("Move {}", c.name),
                        )
                    });
                    if r.changed() {
                        if on {
                            self.explo.ticked.insert(c.name.clone());
                        } else {
                            self.explo.ticked.remove(&c.name);
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Direction");
                let cur = DIRECTIONS[self.explo.direction.min(DIRECTIONS.len() - 1)].1;
                crate::featureui::combo(
                    ui,
                    "Step direction",
                    "explode_dir",
                    cur.to_owned(),
                    |ui| {
                        for (i, (_, l)) in DIRECTIONS.iter().enumerate() {
                            if ui.selectable_label(self.explo.direction == i, *l).clicked() {
                                self.explo.direction = i;
                            }
                        }
                    },
                );
            });
            ui.horizontal(|ui| {
                ui.label("Distance (mm)");
                let r = ui
                    .add(egui::TextEdit::singleline(&mut self.explo.distance).desired_width(60.0));
                r.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Step distance (mm)")
                });
            });
            let r = crate::theme::paint::checkbox(ui, &mut self.explo.draw_trail, "Draw a trail");
            crate::tips::on(r, "explode:Draw a trail", "Draw a trail", None);
            let r = crate::theme::paint::checkbox(
                ui,
                &mut self.explo.show_trails,
                "Show trails in the view",
            );
            crate::tips::on(r, "explode:Show trails", "Show trails in the view", None);
            let distance = self.explo.distance.trim().parse::<f64>().ok();
            let can = !self.explo.ticked.is_empty() && distance.is_some_and(|d| d >= 0.0);
            ui.horizontal_wrapped(|ui| {
                let b = ui.add_enabled(can, egui::Button::new("Add step"));
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add step"));
                let why = (!can).then_some("Tick the parts to move and give a distance first.");
                if crate::tips::on(b, "explode:Add step", "Add step", why).clicked()
                    && let Some(d) = distance
                {
                    cmd = Some((
                        "explode.add_step",
                        json!({
                            "explosion": sel,
                            "components": self.explo.ticked.iter().collect::<Vec<_>>(),
                            "direction": DIRECTIONS[self.explo.direction.min(DIRECTIONS.len() - 1)].0,
                            "distance": d,
                            "trail": self.explo.draw_trail,
                        }),
                    ));
                    self.explo.ticked.clear();
                    self.explo.want = true;
                }
                let b = ui.button("Automatic steps");
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Automatic steps")
                });
                if crate::tips::on(b, "explode:Automatic", "Automatic steps", None).clicked() {
                    cmd = Some((
                        "explode.auto",
                        json!({"explosion": sel, "trail": self.explo.draw_trail}),
                    ));
                    self.explo.want = true;
                }
            });
        }
        if !self.explo.note.is_empty() {
            ui.colored_label(crate::theme::tokens_of(ui).warning, self.explo.note.clone());
        }
        if let Some((name, args)) = cmd {
            self.assembly_command(name, args);
        }
    }

    /// Whether the trails are drawn in the view of document `i`: only in the one they were made
    /// for, which must be in front.
    pub fn explo_trail_shown(&self, i: usize) -> bool {
        self.explo.show_trails
            && !self.explo.trails.is_empty()
            && i == self.active
            && self
                .docs
                .get(i)
                .is_some_and(|d| d.assembly.is_some() && self.explo.trails_doc == d.id)
    }

    /// The trails of the view, drawn over the picture.
    pub fn explode_overlay(&self, ui: &egui::Ui, view: egui::Rect, i: usize) {
        if !self.explo_trail_shown(i) {
            return;
        }
        let doc = &self.docs[i];
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let to = |p: [f64; 3]| {
            doc.camera
                .project(p, w, h)
                .map(|(x, y, _)| pos2(view.left() + x as f32, view.top() + y as f32))
        };
        let painter = ui.painter_at(view);
        let ink = crate::theme::tokens_of(ui).warning;
        let faint = ink.gamma_multiply(0.4);
        let dashed = |a: Pos2, b: Pos2, stroke: Stroke| {
            for (p, q) in dashes([a.x, a.y], [b.x, b.y], 7.0, 4.0) {
                painter.line_segment([pos2(p[0], p[1]), pos2(q[0], q[1])], stroke);
            }
        };
        for t in &self.explo.trails {
            let (Some(a), Some(b), Some(f)) = (to(t.start), to(t.end), to(t.full_end)) else {
                continue;
            };
            // what is still to go, faint; what has been gone, bright; the step number at the end
            dashed(b, f, Stroke::new(1.0, faint));
            dashed(a, b, Stroke::new(1.5, ink));
            painter.circle_filled(b, 3.0, ink);
            if t.step_no > 0 {
                painter.text(
                    f + egui::vec2(5.0, -5.0),
                    egui::Align2::LEFT_BOTTOM,
                    t.step_no.to_string(),
                    egui::FontId::proportional(12.0),
                    ink,
                );
            }
        }
    }
}

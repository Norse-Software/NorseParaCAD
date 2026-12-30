//! The *Motion* window (F13.8): a joint driven by a law of time, how long and in how many steps,
//! a point of a component to follow; *Run* keeps the study in the assembly (`assembly.motion_set`)
//! and runs it (`assembly.simulate`); the *Time* slider and Play / Stop move through the result as
//! a preview (`assembly.motion_at`, tried and taken back), with the point's position and speed at
//! that time; *Export CSV* writes the table; OK keeps the assembly at the time shown.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The laws a driver can follow, as the window names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LawKind {
    Constant,
    Harmonic,
    Ramp,
    Smooth,
}

impl LawKind {
    pub const ALL: [LawKind; 4] = [
        LawKind::Constant,
        LawKind::Harmonic,
        LawKind::Ramp,
        LawKind::Smooth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LawKind::Constant => "Constant rate",
            LawKind::Harmonic => "Harmonic",
            LawKind::Ramp => "Ramp",
            LawKind::Smooth => "Smooth ramp",
        }
    }

    fn key(self) -> &'static str {
        match self {
            LawKind::Constant => "constant",
            LawKind::Harmonic => "harmonic",
            LawKind::Ramp => "ramp",
            LawKind::Smooth => "smooth",
        }
    }

    /// The names of the numbers the law takes, in order.
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            LawKind::Constant => &["Start value", "Rate (per second)"],
            LawKind::Harmonic => &["Centre", "Amplitude", "Frequency (Hz)", "Phase (degrees)"],
            LawKind::Ramp | LawKind::Smooth => &["From", "To", "Start time (s)", "End time (s)"],
        }
    }

    fn keys(self) -> &'static [&'static str] {
        match self {
            LawKind::Constant => &["start", "rate"],
            LawKind::Harmonic => &["centre", "amplitude", "frequency", "phase"],
            LawKind::Ramp | LawKind::Smooth => &["from", "to", "start", "end"],
        }
    }

    fn defaults(self) -> [&'static str; 4] {
        match self {
            LawKind::Constant => ["0", "360", "", ""],
            LawKind::Harmonic => ["0", "30", "1", "0"],
            LawKind::Ramp | LawKind::Smooth => ["0", "90", "0", "1"],
        }
    }

    fn from_key(k: &str) -> LawKind {
        match k {
            "harmonic" => LawKind::Harmonic,
            "ramp" => LawKind::Ramp,
            "smooth" => LawKind::Smooth,
            _ => LawKind::Constant,
        }
    }
}

/// The Motion window.
#[derive(Debug, Clone)]
pub struct MotionWin {
    pub joint: Option<String>,
    pub law: LawKind,
    pub numbers: [String; 4],
    pub duration: String,
    pub steps: String,
    pub component: Option<String>,
    pub point: [String; 3],
    pub csv_path: String,
    /// What `assembly.simulate` said last.
    pub result: Option<Value>,
    /// The row shown.
    pub row: usize,
    /// The rows still to be shown by Play.
    pub queue: Vec<usize>,
    pub inflight: bool,
    pub token: u64,
    /// The row a preview was asked for.
    pub asked: Option<usize>,
    /// How many rows have been shown in the view.
    pub shown: usize,
    /// Waiting for the answer of a command of the window.
    pub pending: bool,
    pub note: String,
    pub error: Option<String>,
}

impl MotionWin {
    fn new(joint: Option<String>, component: Option<String>) -> Self {
        MotionWin {
            joint,
            law: LawKind::Constant,
            numbers: LawKind::Constant.defaults().map(str::to_owned),
            duration: "1".into(),
            steps: "36".into(),
            component,
            point: ["0".into(), "0".into(), "0".into()],
            csv_path: "motion.csv".into(),
            result: None,
            row: 0,
            queue: Vec::new(),
            inflight: false,
            token: 0,
            asked: None,
            shown: 0,
            pending: false,
            note: String::new(),
            error: None,
        }
    }

    /// The study the fields describe, as `assembly.motion_set` takes it.
    pub fn study(&self) -> Result<Value, String> {
        let joint = self.joint.clone().ok_or("Choose the joint to drive.")?;
        let num = |label: &str, t: &str| {
            t.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(format!("{label} must be a number."))
        };
        let mut law = json!({"kind": self.law.key()});
        for (k, (key, label)) in self.law.keys().iter().zip(self.law.fields()).enumerate() {
            law[*key] = json!(num(label, &self.numbers[k])?);
        }
        let duration = num("Duration", &self.duration)?;
        if duration <= 0.0 {
            return Err("Duration must be more than 0 seconds.".into());
        }
        let steps = self
            .steps
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|s| (1..=1999).contains(s))
            .ok_or("Steps must be a whole number from 1 to 1999.")?;
        let mut points = Vec::new();
        if let Some(c) = &self.component {
            let p = [
                num("X", &self.point[0])?,
                num("Y", &self.point[1])?,
                num("Z", &self.point[2])?,
            ];
            points.push(json!({"occurrence": c, "point": p, "name": "Point"}));
        }
        Ok(
            json!({"drivers": [{"joint": joint, "law": law}], "duration": duration,
                  "steps": steps, "points": points}),
        )
    }

    /// Fill the fields from a study the assembly keeps.
    fn take(&mut self, study: &Value) {
        let Some(d) = study["drivers"].get(0) else {
            return;
        };
        self.joint = d["joint"].as_str().map(str::to_owned);
        self.law = LawKind::from_key(d["law"]["kind"].as_str().unwrap_or(""));
        let defaults = self.law.defaults();
        for (k, key) in self.law.keys().iter().enumerate() {
            self.numbers[k] = d["law"][*key]
                .as_f64()
                .map_or_else(|| defaults[k].to_owned(), crate::params::trim_number);
        }
        if let Some(v) = study["duration"].as_f64() {
            self.duration = crate::params::trim_number(v);
        }
        if let Some(v) = study["steps"].as_u64() {
            self.steps = v.to_string();
        }
        if let Some(p) = study["points"].get(0) {
            self.component = p["occurrence"].as_str().map(str::to_owned);
            for k in 0..3 {
                if let Some(v) = p["point"][k].as_f64() {
                    self.point[k] = crate::params::trim_number(v);
                }
            }
        }
    }

    /// How many rows the result has.
    pub fn rows(&self) -> usize {
        self.result
            .as_ref()
            .and_then(|r| r["times"].as_array())
            .map_or(0, Vec::len)
    }

    /// The time of a row, seconds.
    pub fn time_of(&self, row: usize) -> f64 {
        self.result
            .as_ref()
            .and_then(|r| r["times"].get(row))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    }

    /// What the window says about the row shown: the time, the driven value, the point and its
    /// speed.
    pub fn readout(&self) -> Vec<String> {
        let Some(r) = &self.result else {
            return Vec::new();
        };
        let k = self.row;
        let n = |v: &Value| v.as_f64().map_or("-".to_owned(), |x| format!("{x:.3}"));
        let mut out = vec![format!("Time {} s", n(&r["times"][k]))];
        if let Some(d) = r["drivers"].get(0) {
            out.push(format!(
                "{} at {}",
                d["joint"].as_str().unwrap_or(""),
                n(&d["values"][k])
            ));
        }
        if let Some(p) = r["points"].get(0) {
            let at = &p["position"][k];
            out.push(format!(
                "Point at ({}, {}, {}) mm",
                n(&at[0]),
                n(&at[1]),
                n(&at[2])
            ));
            out.push(format!("Speed {} mm/s", n(&p["speed"][k])));
        }
        out
    }
}

/// The keys of the window's tips.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = [
        "Joint to drive",
        "Law",
        "Duration (s)",
        "Steps",
        "Component",
        "Point",
        "Run",
        "Play",
        "Stop",
        "Time",
        "CSV file",
        "Export CSV",
    ]
    .iter()
    .map(|k| format!("motion:{k}"))
    .collect();
    for law in LawKind::ALL {
        for f in law.fields() {
            let k = format!("motion:{f}");
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

/// What the shell keeps for the window.
#[derive(Default)]
pub struct MotionState {
    pub win: Option<MotionWin>,
}

impl Shell {
    /// The Motion button. True when it was this one.
    pub fn motion_button(&mut self, name: &str) -> bool {
        if name != "Motion" {
            return false;
        }
        if !self.assembly_in_front() {
            self.status = "Motion: it works on an assembly".into();
            return true;
        }
        let info = self.docs[self.active].assembly.clone().unwrap_or_default();
        let joint = info
            .joints
            .iter()
            .find(|j| matches!(j.kind.as_str(), "revolute" | "slider" | "cylindrical"))
            .map(|j| j.name.clone());
        if joint.is_none() {
            self.status =
                "Motion: make a revolute, slider or cylindrical joint to drive first".into();
            return true;
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            d.clear_preview();
        }
        let component = info
            .components
            .iter()
            .find(|c| !c.grounded)
            .or(info.components.first())
            .map(|c| c.name.clone());
        self.motion.win = Some(MotionWin::new(joint, component));
        // the study the assembly keeps, if any, fills the fields
        self.assembly_command("assembly.motion", json!({}));
        true
    }

    /// An answer to a command of the window. True when it was dealt with in full.
    pub fn motion_answered(&mut self, name: &str, result: &Value) -> bool {
        if !matches!(
            name,
            "assembly.motion"
                | "assembly.motion_set"
                | "assembly.simulate"
                | "assembly.motion_export"
                | "assembly.motion_at"
        ) {
            return false;
        }
        let Some(w) = &mut self.motion.win else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let error = || {
            result["error"]["message"]
                .as_str()
                .unwrap_or("it failed")
                .to_owned()
        };
        match name {
            "assembly.motion" => {
                if ok && r["study"].is_object() {
                    w.take(&r["study"]);
                }
            }
            "assembly.motion_set" => {
                if !ok {
                    w.pending = false;
                    w.error = Some(error());
                }
            }
            "assembly.simulate" => {
                w.pending = false;
                if ok {
                    w.result = Some(r.clone());
                    w.row = 0;
                    w.shown = 0;
                    w.error = None;
                    w.note = match r["failed"]["time"].as_f64() {
                        Some(t) => {
                            format!("Stopped at {t} s: the assembly cannot be solved there.")
                        }
                        None => format!("{} rows", w.rows()),
                    };
                    w.queue = vec![0];
                } else {
                    w.error = Some(error());
                }
            }
            "assembly.motion_export" => {
                w.pending = false;
                if ok {
                    w.note = format!("Written to {}", r["path"].as_str().unwrap_or(""));
                    w.error = None;
                } else {
                    w.error = Some(error());
                }
            }
            "assembly.motion_at" => {
                w.pending = false;
                if ok {
                    self.status = format!("Placed at {} s", r["time"]);
                    self.motion.win = None;
                } else {
                    w.error = Some(error());
                }
            }
            _ => {}
        }
        true
    }

    /// A preview of a row came back: show it, and ask for the next.
    pub fn motion_previewed(
        &mut self,
        p: crate::live::Previewed,
    ) -> Option<crate::live::Previewed> {
        let a = self.active;
        let Some(w) = &mut self.motion.win else {
            return Some(p);
        };
        if p.token != w.token || !w.inflight {
            return Some(p);
        }
        w.inflight = false;
        if p.answer["ok"] != json!(true) {
            w.queue.clear();
            w.error = Some(
                p.answer["error"]["message"]
                    .as_str()
                    .unwrap_or("The session could not show it.")
                    .to_owned(),
            );
            return None;
        }
        if let Some(row) = w.asked {
            w.row = row;
        }
        w.shown += 1;
        w.error = None;
        if let Some(scene) = p.scene
            && let Some(d) = self.docs.get_mut(a)
        {
            d.set_preview(scene.bodies);
        }
        None
    }

    /// Ask the session for the next row to show, when it is free.
    fn motion_tick(&mut self) {
        let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
        let token = self.next_preview_token();
        let Some(w) = &mut self.motion.win else {
            return;
        };
        if w.inflight || w.queue.is_empty() {
            return;
        }
        let Some(doc) = doc else {
            return;
        };
        let row = w.queue.remove(0);
        let time = w.time_of(row);
        w.asked = Some(row);
        w.inflight = true;
        w.token = token;
        if let Some(l) = &self.live {
            l.preview(
                token,
                &doc,
                "assembly.motion_at",
                json!({"doc": doc, "time": time}),
            );
        }
    }

    /// The Motion window, when it is open.
    pub fn motion_ui(&mut self, ctx: &egui::Context) {
        if self.motion.win.is_none() {
            return;
        }
        if !self.assembly_in_front() {
            self.motion.win = None;
            return;
        }
        let info = self.docs[self.active].assembly.clone().unwrap_or_default();
        let joints: Vec<String> = info
            .joints
            .iter()
            .filter(|j| matches!(j.kind.as_str(), "revolute" | "slider" | "cylindrical"))
            .map(|j| j.name.clone())
            .collect();
        let components: Vec<String> = info.components.iter().map(|c| c.name.clone()).collect();
        let mut w = self.motion.win.take().expect("open");
        let mut open = true;
        let mut ok = false;
        let mut cancel = false;
        let mut run = false;
        let mut export = false;
        let mut scrub: Option<usize> = None;
        let mut play = false;
        let head = crate::dialogshell::Head::new("Motion")
            .purpose(crate::dialogshell::purpose_of("Motion"))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("Motion"),
            self.centred(egui::Window::new("Motion")).resizable(false),
            &head,
            |ui| {
                let busy = w.pending;
                ui.label(RichText::new("Driver").strong());
                let pick = w.joint.clone().unwrap_or_else(|| "Choose one".into());
                combo(ui, "Joint to drive", "motion_joint", pick, |ui| {
                    for j in &joints {
                        let on = w.joint.as_deref() == Some(j.as_str());
                        let r = ui.selectable_label(on, j.as_str());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                on,
                                format!("Joint to drive: {j}"),
                            )
                        });
                        if r.clicked() {
                            w.joint = Some(j.clone());
                        }
                    }
                });
                combo(ui, "Law", "motion_law", w.law.label().into(), |ui| {
                    for l in LawKind::ALL {
                        let on = w.law == l;
                        let r = ui.selectable_label(on, l.label());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                on,
                                format!("Law: {}", l.label()),
                            )
                        });
                        if r.clicked() && !on {
                            w.law = l;
                            w.numbers = l.defaults().map(str::to_owned);
                        }
                    }
                });
                let law = w.law;
                egui::Grid::new("motion_numbers")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (k, label) in law.fields().iter().enumerate() {
                            text_row(ui, label, &mut w.numbers[k], &format!("motion:{label}"));
                        }
                        text_row(ui, "Duration (s)", &mut w.duration, "motion:Duration (s)");
                        text_row(ui, "Steps", &mut w.steps, "motion:Steps");
                    });
                ui.label(RichText::new("Point to follow").strong());
                let pick = w.component.clone().unwrap_or_else(|| "None".into());
                combo(ui, "Component", "motion_component", pick, |ui| {
                    for c in &components {
                        let on = w.component.as_deref() == Some(c.as_str());
                        let r = ui.selectable_label(on, c.as_str());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                on,
                                format!("Component: {c}"),
                            )
                        });
                        if r.clicked() {
                            w.component = Some(c.clone());
                        }
                    }
                });
                egui::Grid::new("motion_point")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                            let label = format!("Point {axis} (mm)");
                            text_row(ui, &label, &mut w.point[k], "motion:Point");
                        }
                    });
                ui.horizontal(|ui| {
                    let b = ui.add_enabled(!busy, egui::Button::new("Run"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !busy, "Run"));
                    if crate::tips::on(b, "motion:Run", "Run", None).clicked() {
                        run = true;
                    }
                    let rows = w.rows();
                    let moving = !w.queue.is_empty() || w.inflight;
                    let can = rows > 1 && !busy && !moving;
                    let b = ui.add_enabled(can, egui::Button::new("Play"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Play"));
                    if crate::tips::on(b, "motion:Play", "Play", None).clicked() {
                        play = true;
                    }
                    let b = ui.add_enabled(moving, egui::Button::new("Stop"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, moving, "Stop"));
                    if crate::tips::on(b, "motion:Stop", "Stop", None).clicked() {
                        w.queue.clear();
                    }
                });
                let rows = w.rows();
                if rows > 0 {
                    let mut row = w.row;
                    ui.horizontal(|ui| {
                        ui.label("Time");
                        let s = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(&mut row, 0..=rows - 1).show_value(false),
                        );
                        s.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Time"));
                        if crate::tips::on(s, "motion:Time", "Time", None).changed() {
                            scrub = Some(row);
                        }
                    });
                    for line in w.readout() {
                        ui.label(line);
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("CSV file");
                    let t =
                        ui.add(egui::TextEdit::singleline(&mut w.csv_path).desired_width(140.0));
                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "CSV file"));
                    crate::tips::on(t, "motion:CSV file", "CSV file", None);
                    let can = !busy && !w.csv_path.trim().is_empty();
                    let b = ui.add_enabled(can, egui::Button::new("Export CSV"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Export CSV"));
                    if crate::tips::on(b, "motion:Export CSV", "Export CSV", None).clicked() {
                        export = true;
                    }
                });
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                } else if !w.note.is_empty() {
                    ui.label(w.note.as_str());
                }
                let why = if w.result.is_none() {
                    Some("Run the motion first.")
                } else if busy {
                    Some("The session is working.")
                } else {
                    None
                };
                let answer = crate::dialogshell::ok_cancel(ui, why.is_none(), why);
                ok |= answer.ok;
                cancel |= answer.cancel;
            },
        );
        if shown.closed {
            open = false;
        }
        if shown.inner.is_some()
            && !ok
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            cancel = true;
        }
        if run {
            match w.study() {
                Ok(study) => {
                    w.pending = true;
                    w.error = None;
                    w.note = "Running...".into();
                    w.queue.clear();
                    self.assembly_command("assembly.motion_set", json!({"study": study}));
                    self.assembly_command("assembly.simulate", json!({}));
                }
                Err(e) => w.error = Some(e),
            }
        }
        if export {
            w.pending = true;
            self.assembly_command(
                "assembly.motion_export",
                json!({"path": w.csv_path.trim(), "overwrite": true}),
            );
        }
        if let Some(row) = scrub {
            w.row = row;
            w.queue = vec![row];
        }
        if play {
            let rows = w.rows();
            let from = if w.row + 1 >= rows { 0 } else { w.row };
            w.queue = (from..rows).collect();
        }
        if ok {
            w.queue.clear();
            w.pending = true;
            let time = w.time_of(w.row);
            self.assembly_command("assembly.motion_at", json!({"time": time}));
        }
        if (!open || cancel || ok)
            && let Some(d) = self.docs.get_mut(self.active)
        {
            d.clear_preview();
        }
        if open && !cancel {
            self.motion.win = Some(w);
            self.motion_tick();
        }
    }
}

/// A label and a text field in a grid row, with its tip.
fn text_row(ui: &mut egui::Ui, label: &str, text: &mut String, tip: &str) {
    ui.label(label);
    let t = ui.add(egui::TextEdit::singleline(text).desired_width(80.0));
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
    crate::tips::on(t, tip, label, None);
    ui.end_row();
}

/// A drop-down list named by the label beside it, with its tip (`motion:<label>`).
fn combo(
    ui: &mut egui::Ui,
    label: &str,
    id: &str,
    selected: String,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .show_ui(ui, items);
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
    crate::tips::on(r.response, &format!("motion:{label}"), label, None);
}

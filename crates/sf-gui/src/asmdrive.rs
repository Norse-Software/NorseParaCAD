//! Driving a constraint or a joint in the window (F13.8b), the way a common parametric CAD drives
//! one: the *Drive* dialog with the start, the end and the number of steps, *Collision
//! detection*, the contact set, and Play / Reverse / Stop, then OK to keep where it ended or
//! Cancel to leave the assembly as it was. Play shows each step as a preview (the session tries
//! `assembly.drive` and takes it back), so playing leaves no undo steps; OK gives the real command.
//!
//! The list of constraints in the panel says which constraints fight each other when the solver
//! cannot satisfy them all (`assembly.conflicts`).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// What can be driven: a constraint (by name) or a joint.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Constraint(String),
    Joint(String),
}

impl Target {
    pub fn label(&self) -> String {
        match self {
            Target::Constraint(n) => format!("Constraint {n}"),
            Target::Joint(n) => format!("Joint {n}"),
        }
    }

    fn args(&self) -> Value {
        match self {
            Target::Constraint(n) => json!({"constraint": n}),
            Target::Joint(n) => json!({"joint": n}),
        }
    }
}

/// The Drive dialog.
#[derive(Debug, Clone)]
pub struct DriveWin {
    pub target: Option<Target>,
    pub start: String,
    pub end: String,
    pub steps: String,
    pub collision: bool,
    pub contact_only: bool,
    /// The values still to be shown, and the one asked for now.
    pub queue: Vec<f64>,
    pub showing: Option<f64>,
    pub token: u64,
    pub inflight: bool,
    /// What the window says: where it is, or where it stopped and why.
    pub note: String,
    pub error: Option<String>,
    /// How many steps have been shown.
    pub shown: usize,
    pub pending: bool,
}

impl DriveWin {
    fn new(target: Option<Target>, start: f64) -> Self {
        DriveWin {
            target,
            start: crate::params::trim_number(start),
            end: crate::params::trim_number(start + 10.0),
            steps: "10".into(),
            collision: true,
            contact_only: false,
            queue: Vec::new(),
            showing: None,
            token: 0,
            inflight: false,
            note: String::new(),
            error: None,
            shown: 0,
            pending: false,
        }
    }

    /// The start, end and steps typed, as numbers.
    pub fn numbers(&self) -> Result<(f64, f64, usize), String> {
        let n = |label: &str, t: &str| {
            t.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(format!("{label} must be a number."))
        };
        let steps = self
            .steps
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|s| (1..=720).contains(s))
            .ok_or("Steps must be a whole number from 1 to 720.")?;
        Ok((n("Start", &self.start)?, n("End", &self.end)?, steps))
    }

    /// The values a play shows, start to end (or end to start).
    pub fn values(&self, reverse: bool) -> Result<Vec<f64>, String> {
        let (a, b, n) = self.numbers()?;
        let (a, b) = if reverse { (b, a) } else { (a, b) };
        Ok((0..=n).map(|k| a + (b - a) * k as f64 / n as f64).collect())
    }
}

/// What the window keeps for driving and for constraints that fight.
#[derive(Default)]
pub struct AsmMore {
    pub drive: Option<DriveWin>,
    /// What `assembly.conflicts` said last: the constraints to remove one of, and its sentence.
    pub conflicts: Option<(Vec<String>, String)>,
    pub conflicts_asked: bool,
    /// The components in the contact set, as `assembly.info` last said.
    pub contact: Vec<(String, bool)>,
    /// The parts list level by level, when *Structured* is ticked in the parts list.
    pub bom_levels: Option<Vec<Value>>,
}

/// The value a constraint's offset stands at, when it is a plain number.
fn number_of(text: &str) -> f64 {
    text.trim().parse::<f64>().unwrap_or(0.0)
}

impl Shell {
    /// The Drive button and the buttons of this module. True when it was one of them.
    pub fn more_button(&mut self, name: &str) -> bool {
        match name {
            "Drive" => {
                if !self.assembly_in_front() {
                    self.status = "Drive: it works on an assembly".into();
                    return true;
                }
                let info = self.docs[self.active].assembly.clone().unwrap_or_default();
                // the first constraint with a value, else the first joint that moves
                let target = info
                    .constraints
                    .iter()
                    .find(|c| drivable_kind(&c.kind))
                    .map(|c| (Target::Constraint(c.name.clone()), number_of(&c.offset)))
                    .or_else(|| {
                        info.joints
                            .iter()
                            .find(|j| {
                                matches!(j.kind.as_str(), "revolute" | "slider" | "cylindrical")
                            })
                            .map(|j| {
                                let v = if j.kind == "slider" { j.slide } else { j.value };
                                (Target::Joint(j.name.clone()), v)
                            })
                    });
                if target.is_none() {
                    self.status =
                        "Drive: make a constraint with a distance or angle, or a joint, first"
                            .into();
                    return true;
                }
                self.drive_open(target);
                true
            }
            "Conflicts" => {
                if !self.assembly_in_front() {
                    self.status = "Conflicts: it works on an assembly".into();
                    return true;
                }
                self.asm_more.conflicts_asked = true;
                self.assembly_command("assembly.conflicts", json!({}));
                true
            }
            _ => false,
        }
    }

    /// Open the Drive dialog on a target that stands at `value` now.
    pub fn drive_open(&mut self, target: Option<(Target, f64)>) {
        let (t, v) = match target {
            Some((t, v)) => (Some(t), v),
            None => (None, 0.0),
        };
        if let Some(d) = self.docs.get_mut(self.active) {
            d.clear_preview();
        }
        self.asm_more.drive = Some(DriveWin::new(t, v));
        // what is in the contact set now
        self.assembly_command("assembly.info", json!({}));
    }

    /// An answer to a command of this module. True when it was dealt with in full.
    pub fn more_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        match name {
            "assembly.bom" => {
                if ok {
                    self.asm_more.bom_levels =
                        result["result"]["structured_rows"].as_array().cloned();
                }
                false
            }
            "assembly.conflicts" => {
                self.asm_more.conflicts_asked = false;
                if ok {
                    let r = &result["result"];
                    let names = r["remove_one_of"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect();
                    self.asm_more.conflicts =
                        Some((names, r["message"].as_str().unwrap_or("").to_owned()));
                    self.status = r["message"].as_str().unwrap_or("").to_owned();
                }
                true
            }
            "assembly.info" => {
                if ok {
                    self.asm_more.contact = result["result"]["occurrences"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|o| {
                            (
                                o["name"].as_str().unwrap_or("").to_owned(),
                                o["contact_set"].as_bool().unwrap_or(false),
                            )
                        })
                        .collect();
                }
                false
            }
            "assembly.contact_set" => {
                if ok {
                    let set: Vec<String> = result["result"]["contact_set"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect();
                    for c in &mut self.asm_more.contact {
                        c.1 = set.contains(&c.0);
                    }
                }
                false
            }
            "assembly.drive" => {
                if let Some(w) = &mut self.asm_more.drive
                    && w.pending
                {
                    w.pending = false;
                    if ok {
                        let r = &result["result"];
                        if r["stopped"].is_null() {
                            self.asm_more.drive = None;
                            self.status = format!("Driven to {}", r["reached"]);
                        } else {
                            w.note = stop_text(&r["stopped"]);
                            w.error = None;
                        }
                    } else {
                        w.error = Some(
                            result["error"]["message"]
                                .as_str()
                                .unwrap_or("it failed")
                                .to_owned(),
                        );
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// A preview of a step came back: show it, and ask for the next.
    pub fn drive_previewed(&mut self, p: crate::live::Previewed) -> Option<crate::live::Previewed> {
        let a = self.active;
        let Some(w) = &mut self.asm_more.drive else {
            return Some(p);
        };
        if p.token != w.token || !w.inflight {
            return Some(p);
        }
        w.inflight = false;
        let ok = p.answer["ok"] == json!(true);
        let r = &p.answer["result"];
        if !ok {
            w.queue.clear();
            w.error = Some(
                p.answer["error"]["message"]
                    .as_str()
                    .unwrap_or("The session could not drive it.")
                    .to_owned(),
            );
            return None;
        }
        if !r["stopped"].is_null() {
            // the step before stays in the view
            w.queue.clear();
            w.note = stop_text(&r["stopped"]);
            return None;
        }
        if !r["failed"].is_null() {
            w.queue.clear();
            w.note = format!(
                "Stopped at {}: the assembly cannot be solved there.",
                r["failed"]["value"]
            );
            return None;
        }
        w.shown += 1;
        w.note = format!(
            "At {}",
            crate::params::trim_number(w.showing.unwrap_or(0.0))
        );
        w.error = None;
        if let Some(scene) = p.scene
            && let Some(d) = self.docs.get_mut(a)
        {
            d.set_preview(scene.bodies);
        }
        None
    }

    /// Ask the session for the next step of a play, when it is free.
    fn drive_tick(&mut self) {
        let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
        let token = self.next_preview_token();
        let Some(w) = &mut self.asm_more.drive else {
            return;
        };
        if w.inflight || w.queue.is_empty() {
            return;
        }
        let (Some(doc), Some(target)) = (doc, w.target.clone()) else {
            return;
        };
        let v = w.queue.remove(0);
        let mut args = target.args();
        args["doc"] = json!(doc);
        args["to"] = json!(v);
        args["steps"] = json!(1);
        args["collision"] = json!(w.collision);
        args["contact_set"] = json!(w.contact_only);
        w.showing = Some(v);
        w.inflight = true;
        w.token = token;
        if let Some(l) = &self.live {
            l.preview(token, &doc, "assembly.drive", args);
        }
    }

    /// The Drive dialog, when it is open.
    pub fn more_ui(&mut self, ctx: &egui::Context) {
        if self.asm_more.drive.is_none() {
            return;
        }
        if !self.assembly_in_front() {
            self.asm_more.drive = None;
            return;
        }
        let info = self.docs[self.active].assembly.clone().unwrap_or_default();
        let mut targets: Vec<(Target, f64)> = info
            .constraints
            .iter()
            .filter(|c| drivable_kind(&c.kind))
            .map(|c| (Target::Constraint(c.name.clone()), number_of(&c.offset)))
            .collect();
        targets.extend(
            info.joints
                .iter()
                .filter(|j| matches!(j.kind.as_str(), "revolute" | "slider" | "cylindrical"))
                .map(|j| {
                    let v = if j.kind == "slider" { j.slide } else { j.value };
                    (Target::Joint(j.name.clone()), v)
                }),
        );
        let contact = self.asm_more.contact.clone();
        let mut w = self.asm_more.drive.take().expect("open");
        let mut open = true;
        let mut ok = false;
        let mut cancel = false;
        let mut play: Option<bool> = None;
        let mut toggle: Option<(String, bool)> = None;
        let head = crate::dialogshell::Head::new("Drive")
            .purpose(crate::dialogshell::purpose_of("Drive"))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("Drive"),
            self.centred(egui::Window::new("Drive")).resizable(false),
            &head,
            |ui| {
                let shown = w
                    .target
                    .as_ref()
                    .map_or("Choose one".to_owned(), Target::label);
                ui.label("Drive");
                crate::featureui::combo(ui, "What to drive", "drive_target", shown, |ui| {
                    for (t, v) in &targets {
                        let r = ui.selectable_label(w.target.as_ref() == Some(t), t.label());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                w.target.as_ref() == Some(t),
                                t.label(),
                            )
                        });
                        if r.clicked() {
                            w.target = Some(t.clone());
                            w.start = crate::params::trim_number(*v);
                            w.end = crate::params::trim_number(*v + 10.0);
                        }
                    }
                });
                egui::Grid::new("drive_numbers")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (label, text) in [
                            ("Start", &mut w.start),
                            ("End", &mut w.end),
                            ("Steps", &mut w.steps),
                        ] {
                            ui.label(label);
                            let t = ui.add(egui::TextEdit::singleline(text).desired_width(70.0));
                            t.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, label)
                            });
                            ui.end_row();
                        }
                    });
                let c = crate::theme::paint::checkbox(ui, &mut w.collision, "Collision detection");
                c.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        w.collision,
                        "Collision detection",
                    )
                });
                crate::tips::on(c, "drive:Collision detection", "Collision detection", None);
                let c = crate::theme::paint::check_enabled(
                    ui,
                    w.collision,
                    egui::Checkbox::new(&mut w.contact_only, "Contact set only"),
                );
                c.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        w.collision,
                        w.contact_only,
                        "Contact set only",
                    )
                });
                crate::tips::on(c, "drive:Contact set only", "Contact set only", None);
                if w.collision && w.contact_only {
                    ui.label(RichText::new("Contact set").weak());
                    for (name, on) in &contact {
                        let mut v = *on;
                        let r = crate::theme::paint::checkbox(ui, &mut v, name.as_str());
                        let label = format!("{name} in the contact set");
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Checkbox, true, *on, label.clone())
                        });
                        if r.changed() {
                            toggle = Some((name.clone(), v));
                        }
                    }
                }
                ui.horizontal(|ui| {
                    let busy = !w.queue.is_empty() || w.inflight;
                    for (label, rev) in [("Play", false), ("Reverse", true)] {
                        let b =
                            ui.add_enabled(w.target.is_some() && !busy, egui::Button::new(label));
                        b.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                w.target.is_some() && !busy,
                                label,
                            )
                        });
                        if crate::tips::on(b, &format!("drive:{label}"), label, None).clicked() {
                            play = Some(rev);
                        }
                    }
                    let b = ui.add_enabled(busy, egui::Button::new("Stop"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, busy, "Stop"));
                    if crate::tips::on(b, "drive:Stop", "Stop", None).clicked() {
                        w.queue.clear();
                    }
                });
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                } else if !w.note.is_empty() {
                    let colour = if w.note.starts_with("Stopped") {
                        crate::theme::tokens_of(ui).danger
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(colour, w.note.as_str());
                }
                let why = if w.target.is_none() {
                    Some("Choose what to drive first.")
                } else if w.pending {
                    Some("The drive is being made.")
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
        if let Some((name, on)) = toggle {
            self.assembly_command(
                "assembly.contact_set",
                json!({"components": [name], "on": on}),
            );
        }
        if let Some(rev) = play {
            match w.values(rev) {
                Ok(v) => {
                    w.queue = v;
                    w.shown = 0;
                    w.error = None;
                    w.note.clear();
                }
                Err(e) => w.error = Some(e),
            }
        }
        if ok && let Some(t) = w.target.clone() {
            match w.numbers() {
                Ok((start, end, steps)) => {
                    let mut args = t.args();
                    args["from"] = json!(start);
                    args["to"] = json!(end);
                    args["steps"] = json!(steps);
                    args["collision"] = json!(w.collision);
                    args["contact_set"] = json!(w.contact_only);
                    w.queue.clear();
                    w.pending = true;
                    self.assembly_command("assembly.drive", args);
                }
                Err(e) => w.error = Some(e),
            }
        }
        if (!open || cancel || ok)
            && let Some(d) = self.docs.get_mut(self.active)
        {
            d.clear_preview();
        }
        if open && !cancel {
            // OK waits for the answer (the window closes then, or says where it stopped)
            self.asm_more.drive = Some(w);
            self.drive_tick();
        }
    }

    /// Under the constraints in the panel: which ones fight, when some cannot be satisfied.
    pub fn conflicts_panel(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.docs[self.active].assembly.clone() else {
            return;
        };
        let fighting = info.constraints.iter().any(|c| {
            c.error
                .as_deref()
                .is_some_and(|e| e.contains("cannot be satisfied"))
        });
        if !fighting {
            self.asm_more.conflicts = None;
            return;
        }
        let b = ui.add_enabled(
            !self.asm_more.conflicts_asked,
            egui::Button::new("Show conflicts"),
        );
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Show conflicts"));
        if crate::tips::on(b, "assembly:Show conflicts", "Show conflicts", None).clicked() {
            self.asm_more.conflicts_asked = true;
            self.assembly_command("assembly.conflicts", json!({}));
        }
        let Some((names, message)) = self.asm_more.conflicts.clone() else {
            return;
        };
        ui.colored_label(crate::theme::tokens_of(ui).danger, message);
        for n in names {
            let r = ui.small_button(format!("Leave out {n}"));
            let label = format!("Leave out {n}");
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label.clone()));
            if crate::tips::on(r, "assembly:Leave out", "Leave out", None).clicked() {
                self.asm_more.conflicts = None;
                self.assembly_command(
                    "assembly.set_constraint",
                    json!({"constraint": n, "suppressed": true}),
                );
            }
        }
    }
}

impl Shell {
    /// The top of the parts list: *Structured* and, when it is ticked, the list level by level
    /// (item numbers 1, 1.1, 1.1.1, indented). True when that list was drawn instead of the flat one.
    pub fn bom_levels_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut on = self.asm_more.bom_levels.is_some();
        let c = crate::theme::paint::checkbox(ui, &mut on, "Structured");
        c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Structured"));
        if crate::tips::on(c, "bom:Structured", "Structured", None).changed() {
            if on {
                self.assembly_command("assembly.bom", json!({"structured": true}));
                self.asm_more.bom_levels = Some(Vec::new());
            } else {
                self.asm_more.bom_levels = None;
            }
        }
        let Some(rows) = self.asm_more.bom_levels.clone() else {
            return false;
        };
        egui::Grid::new("bom_levels").striped(true).show(ui, |ui| {
            for h in ["Item", "Quantity", "Part number", "Kind"] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for r in &rows {
                let level = r["level"].as_u64().unwrap_or(1) as usize;
                let item = r["item"].as_str().unwrap_or("");
                ui.label(format!("{}{item}", "    ".repeat(level.saturating_sub(1))));
                ui.label(r["quantity"].to_string());
                ui.label(r["part_number"].as_str().unwrap_or(""));
                ui.label(r["kind"].as_str().unwrap_or(""));
                ui.end_row();
            }
        });
        true
    }
}

/// Whether a constraint of this kind has a value the Drive dialog can step.
pub fn drivable_kind(kind: &str) -> bool {
    matches!(
        kind,
        "mate" | "flush" | "angle" | "tangent" | "insert" | "distance" | "gear" | "rack"
    )
}

fn stop_text(s: &Value) -> String {
    format!(
        "Stopped at {}: {} runs into {} ({:.1} mm\u{b3}).",
        s["value"],
        s["a"].as_str().unwrap_or("?"),
        s["b"].as_str().unwrap_or("?"),
        s["volume"].as_f64().unwrap_or(0.0)
    )
}

//! The *Bolted Connection* window: pick a hole in the assembly (its wall, or the circle at one end)
//! and the session works out the bolt, washers and nut with a length that fits the stack
//! (`assembly.bolt_add`, tried and taken back: the preview); every measure is listed with where it
//! comes from and how far it is checked. Another bolt, size, length, washer or nut can be chosen;
//! OK puts the parts in, held by constraints, as one undo step. Ctrl and a click adds a hole, and
//! *Every hole like it* takes the rest of a pattern.
//!
//! Below stand the connections the assembly has, each with whether it still fits: when a plate has
//! become thicker, *Update* gives it the length it needs now (`assembly.bolt_update`). A connection
//! that no longer fits is a problem in the Messages window too, with the same button.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Map, Value, json};
use sf_assembly::bolt_plan as plan;

use crate::messages::{Fix, ProblemKey, Report, Severity, Subject, problem_doc};
use crate::shell::Shell;

/// The button in the ribbon.
pub const BUTTON: &str = "Bolt";
/// The title of the window.
pub const TITLE: &str = "Bolted Connection";
/// The code of the problem "a bolted connection does not fit".
pub const MISFIT: &str = "bolted.misfit";

const WINDOW: &str = "bolted_connection";
const WIDTH: f32 = 340.0;

/// The keys of the window's tips.
pub fn tip_keys() -> Vec<String> {
    [
        "Bolt",
        "Size",
        "Length",
        "Head washer",
        "Nut washer",
        "Nut",
        "Thread out of nut",
        "Thread held",
        "Every hole like it",
        "Head at the other end",
        "Numbers",
        "Change",
        "Update",
        "Update all",
    ]
    .iter()
    .map(|k| format!("bolt:{k}"))
    .collect()
}

/// What is asked for; `None` (or an empty field) leaves it to the session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wanted {
    pub kind: Option<String>,
    pub size: Option<String>,
    pub length: Option<f64>,
    pub washer: Option<String>,
    pub nut_washer: Option<String>,
    pub nut: Option<String>,
    pub protrusion: String,
    pub engagement: String,
    pub alike: bool,
    pub flip: bool,
}

impl Wanted {
    /// The `choice` of the commands.
    fn choice(&self) -> Result<Value, String> {
        let mut m = Map::new();
        for (key, v) in [
            ("kind", &self.kind),
            ("size", &self.size),
            ("washer", &self.washer),
            ("nut_washer", &self.nut_washer),
            ("nut", &self.nut),
        ] {
            if let Some(v) = v {
                m.insert(key.into(), json!(v));
            }
        }
        if let Some(l) = self.length {
            m.insert("length".into(), json!(l));
        }
        for (key, label, text) in [
            ("protrusion", "Thread out of nut", &self.protrusion),
            ("engagement", "Thread held", &self.engagement),
        ] {
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let v: f64 = text
                .replace(',', ".")
                .parse()
                .ok()
                .filter(|v: &f64| v.is_finite() && *v >= 0.0)
                .ok_or(format!("{label} must be a number, 0 or more."))?;
            m.insert(key.into(), json!(v));
        }
        Ok(Value::Object(m))
    }
}

/// The window.
#[derive(Debug, Clone, Default)]
pub struct BoltWin {
    /// The holes picked, as the commands name them.
    pub holes: Vec<Value>,
    /// The connection being changed, by name; a new one is made when `None`.
    pub changing: Option<String>,
    pub want: Wanted,
    /// The session's last account of the connection shown: the answer to the try.
    pub answer: Option<Value>,
    /// What can be chosen, as the last try that worked said.
    pub choices: Value,
    pub error: Option<String>,
    /// The request the answer (or the error) is of, and the one that is out.
    asked: Option<String>,
    token: u64,
    inflight: bool,
    /// Waiting for a real command of the window; whether the window closes when it is done.
    pending: Option<bool>,
    /// The selection as last looked at.
    seen: Vec<crate::docs::Sel>,
    content_h: f32,
    footer_h: f32,
}

impl BoltWin {
    /// The command OK gives, or what is missing.
    pub fn request(&self) -> Result<(&'static str, Value), String> {
        if let Some(name) = &self.changing {
            return Ok((
                "assembly.bolt_update",
                json!({"connection": name, "choice": self.want.choice()?,
                       "flip": self.want.flip}),
            ));
        }
        if self.holes.is_empty() {
            return Err("Click the wall of a hole, or the circle at the end the head goes.".into());
        }
        Ok((
            "assembly.bolt_add",
            json!({"holes": self.holes, "alike": self.want.alike, "flip": self.want.flip,
                   "choice": self.want.choice()?}),
        ))
    }

    /// The connections the last try gave.
    fn connections(&self) -> &[Value] {
        self.answer
            .as_ref()
            .and_then(|a| {
                a["connections"]
                    .as_array()
                    .or_else(|| a["updated"].as_array())
            })
            .map_or(&[], Vec::as_slice)
    }

    /// The first connection in full: its stack, its parts and its numbers.
    fn first(&self) -> Option<&Value> {
        self.connections().first().map(|c| &c["proposal"])
    }

    /// The lines that say how the length comes about: what is clamped, and the bolt.
    pub fn summary(&self) -> Vec<String> {
        let Some(p) = self.first() else {
            return Vec::new();
        };
        let n = |v: &Value| v.as_f64().map_or_else(|| "-".into(), plan::mm);
        let mut out = Vec::new();
        let stack: Vec<String> = p["stack"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|s| {
                        format!(
                            "{} {}",
                            s["component"].as_str().unwrap_or(""),
                            n(&s["thickness"])
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(format!(
            "Clamped {} mm ({})",
            n(&p["clamped"]),
            stack.join(", ")
        ));
        let bolt = p["bolt"]["title"].as_str().unwrap_or("");
        out.push(match (p["stands_out"].as_f64(), p["into"].is_object()) {
            (_, true) => format!(
                "{bolt}: at least {} mm long, {} mm held in the thread",
                n(&p["needed"]),
                n(&p["into"]["held"])
            ),
            (Some(o), _) => format!(
                "{bolt}: at least {} mm long, {} mm out of the nut",
                n(&p["needed"]),
                plan::mm(o)
            ),
            _ => format!("{bolt}: at least {} mm long", n(&p["needed"])),
        });
        let many = self.connections().len();
        if many > 1 {
            out.push(format!("{many} connections"));
        }
        out
    }

    /// The parts it takes, counted: "1 x ISO 4017 M6x35, 2 x ISO 7089 M6 ...". In a connection
    /// being changed, the bolt.
    pub fn parts(&self) -> Option<String> {
        if let Some(l) = self.answer.as_ref()?["parts"].as_array() {
            let parts: Vec<String> = l
                .iter()
                .map(|p| format!("{} x {}", p["quantity"], p["title"].as_str().unwrap_or("")))
                .collect();
            return Some(parts.join(", "));
        }
        self.connections()
            .first()
            .and_then(|c| c["title"].as_str())
            .map(str::to_owned)
    }

    /// What the session warns of, and the holes it left out.
    fn cautions(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in self.connections() {
            for w in c["warnings"].as_array().into_iter().flatten() {
                let w = w.as_str().unwrap_or("").to_owned();
                if !out.contains(&w) {
                    out.push(w);
                }
            }
        }
        if let Some(l) = self.answer.as_ref().and_then(|a| a["skipped"].as_array())
            && let Some(why) = l.first().and_then(|s| s["why"].as_str())
        {
            out.push(format!("{} hole(s) left out: {why}", l.len()));
        }
        out
    }

    /// Every measure used: what it is, where it comes from and how far it is checked.
    pub fn numbers(&self) -> Vec<String> {
        self.first()
            .and_then(|p| p["numbers"].as_array())
            .map(|l| {
                l.iter()
                    .map(|n| {
                        format!(
                            "{} {}: {} ({})",
                            n["what"].as_str().unwrap_or(""),
                            n["value"].as_f64().map_or_else(|| "-".into(), plan::mm),
                            n["source"].as_str().unwrap_or(""),
                            n["verified"].as_str().unwrap_or("")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// What the shell keeps for the window.
#[derive(Default)]
pub struct BoltState {
    pub win: Option<BoltWin>,
}

/// The faces and edges of a selection, as the commands name them.
fn sides(d: &crate::docs::Doc, set: &[crate::docs::Sel]) -> Vec<Value> {
    set.iter()
        .filter_map(|(body, el)| {
            let name = d.body(*body)?.name.clone();
            Some(match (*el)? {
                sf_viewport::Element::Face(k) => json!({"occurrence": name, "face": {"index": k}}),
                sf_viewport::Element::Edge(k) => json!({"occurrence": name, "edge": {"index": k}}),
            })
        })
        .collect()
}

fn message(answer: &Value) -> String {
    let e = &answer["error"];
    let said = e["message"].as_str().unwrap_or("The session refused it.");
    match e["hint"].as_str() {
        Some(h) if !h.is_empty() => format!("{said} {h}"),
        _ => said.to_owned(),
    }
}

impl Shell {
    /// The Bolt button. True when it was this one.
    pub fn bolt_button(&mut self, name: &str) -> bool {
        if name != BUTTON {
            return false;
        }
        if !self.assembly_in_front() {
            self.status = format!("{TITLE}: it works on an assembly");
            return true;
        }
        self.bolt_open(None);
        true
    }

    /// Open the window, on a connection to change when one is named.
    pub fn bolt_open(&mut self, changing: Option<String>) {
        if let Some(d) = self.docs.get_mut(self.active) {
            d.clear_preview();
        }
        self.bolts.win = Some(BoltWin {
            changing,
            ..BoltWin::default()
        });
    }

    /// Whether a click in the view names a face or an edge.
    pub fn bolt_wants_sides(&self) -> bool {
        self.bolts.win.is_some()
    }

    /// The answer to a command the window gave. True when it was dealt with in full.
    pub fn bolt_answered(&mut self, name: &str, result: &Value) -> bool {
        if !matches!(name, "assembly.bolt_add" | "assembly.bolt_update") {
            return false;
        }
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let said = {
            let l = r["connections"].as_array().or(r["updated"].as_array());
            let parts: Vec<String> = l
                .into_iter()
                .flatten()
                .map(|c| {
                    format!(
                        "{} is {}",
                        c["name"].as_str().unwrap_or(""),
                        c["title"].as_str().unwrap_or("")
                    )
                })
                .collect();
            match parts.len() {
                0 => "Every bolted connection fits".to_owned(),
                1..=3 => parts.join(", "),
                n => format!("{n} bolted connections: {} and so on", parts[0]),
            }
        };
        let Some(w) = self.bolts.win.as_mut().filter(|w| w.pending.is_some()) else {
            // the Update button of a problem, with no window open
            if ok {
                self.status = said;
            }
            return ok;
        };
        let close = w.pending.take() == Some(true);
        if !ok {
            let why = message(result);
            w.error = Some(why.clone());
            self.notify_in_place(Severity::Error, format!("{TITLE}: {why}"));
            return true;
        }
        w.error = None;
        w.asked = None;
        self.status = said;
        if close {
            self.bolt_close();
        }
        true
    }

    fn bolt_close(&mut self) {
        self.bolts.win = None;
        if let Some(d) = self.docs.get_mut(self.active) {
            d.clear_preview();
        }
    }

    /// The try of the window came back.
    pub fn bolt_previewed(&mut self, p: crate::live::Previewed) -> Option<crate::live::Previewed> {
        let Some(w) = &mut self.bolts.win else {
            return Some(p);
        };
        if p.token != w.token || !w.inflight {
            return Some(p);
        }
        w.inflight = false;
        let ok = p.answer["ok"] == json!(true);
        if ok {
            w.error = None;
            if p.answer["result"]["choices"].is_object() {
                w.choices = p.answer["result"]["choices"].clone();
            }
            w.answer = Some(p.answer["result"].clone());
        } else {
            w.error = Some(message(&p.answer));
            w.answer = None;
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            match p.scene.filter(|_| ok) {
                Some(scene) => d.set_preview(scene.bodies),
                None => d.clear_preview(),
            }
        }
        None
    }

    /// Follow the selection, and ask the session for what the window now says.
    fn bolt_tick(&mut self, w: &mut BoltWin) {
        let Some(d) = self.docs.get(self.active) else {
            return;
        };
        let set = d.selected_set();
        if set != w.seen {
            let picked = sides(d, &set);
            w.seen = set;
            if !picked.is_empty() {
                if w.changing.take().is_some() {
                    w.want = Wanted::default();
                }
                w.holes = picked;
            }
        }
        if w.inflight || w.pending.is_some() {
            return;
        }
        let Ok((name, mut args)) = w.request() else {
            if w.asked.take().is_some() {
                w.answer = None;
                w.error = None;
                self.docs[self.active].clear_preview();
            }
            return;
        };
        // the assembly may have changed under the window: another scene asks again
        let key = format!("{} {name} {args}", d.scene_gen);
        if w.asked.as_ref() == Some(&key) {
            return;
        }
        let (Some(doc), Some(l)) = (d.id.clone(), &self.live) else {
            return;
        };
        self.preview_token += 1;
        args["doc"] = json!(doc);
        args["detail"] = json!(true);
        w.token = self.preview_token;
        w.asked = Some(key);
        w.inflight = true;
        l.preview_newest(w.token, &doc, name, args);
    }

    /// The window, when it is open.
    pub fn bolt_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.bolts.win.take() else {
            return;
        };
        if !self.assembly_in_front() {
            return;
        }
        self.bolt_tick(&mut w);
        let there = self.docs[self.active]
            .assembly
            .as_ref()
            .map(|a| a.bolted.clone())
            .unwrap_or_default();
        let mut act = Act::default();
        let request = w.request();
        // (sized as the Joint window is: the fields as tall as they were or as the view allows,
        // the messages and the buttons under them always in sight)
        let cap = {
            let (room, is_view) = self.dialog_room();
            let down = if is_view {
                crate::dialogplace::UNDER_CUBE
            } else {
                12.0
            };
            (room.height() - down - 24.0).max(180.0)
        };
        let inner = (w.content_h + w.footer_h + 8.0).min(cap).max(100.0);
        let room = (inner - w.footer_h - 8.0).max(40.0);
        let head = crate::dialogshell::Head::new(TITLE)
            .purpose(crate::dialogshell::purpose_of(BUTTON))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new(WINDOW),
            self.at_view_right(egui::Window::new(TITLE))
                .fixed_size(egui::vec2(WIDTH, inner)),
            &head,
            |ui| {
                let head_h = ui.cursor().top() - ui.min_rect().top();
                let scrolled = egui::ScrollArea::vertical()
                    .id_salt("bolt-scroll")
                    .min_scrolled_height(room)
                    .max_height(room)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        holes_ui(ui, &w);
                        form_ui(ui, &mut w);
                        result_ui(ui, &w);
                        list_ui(ui, &there, w.pending.is_some(), &mut act);
                    });
                w.content_h = scrolled.content_size.y;
                let top = ui.cursor().top();
                ui.add_space(6.0);
                let t = crate::theme::tokens_of(ui);
                if let Some(e) = &w.error {
                    ui.label(RichText::new(e).color(t.danger));
                } else if let Err(m) = &request {
                    ui.label(RichText::new(m).weak());
                } else if let Some(p) = w.parts() {
                    // (what OK puts in is in sight without scrolling)
                    ui.label(RichText::new(p).strong());
                }
                let why = match &request {
                    Err(m) => Some(m.as_str()),
                    Ok(_) if w.pending.is_some() => Some("The session is working."),
                    Ok(_) if w.error.is_some() => w.error.as_deref(),
                    Ok(_) if w.answer.is_none() => Some("It is being worked out."),
                    Ok(_) => None,
                };
                let answer = crate::dialogshell::ok_cancel(ui, why.is_none(), why);
                act.ok |= answer.ok;
                act.cancel |= answer.cancel;
                w.footer_h = ui.min_rect().bottom() - top + head_h;
            },
        );
        if shown.closed
            || (shown.inner.is_some()
                && !act.ok
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            act.cancel = true;
        }
        if act.cancel {
            self.bolt_close();
            return;
        }
        if act.ok
            && let Ok((name, args)) = request
        {
            w.pending = Some(true);
            self.assembly_command(name, args);
        } else if let Some(which) = act.update {
            w.pending = Some(false);
            self.assembly_command(
                "assembly.bolt_update",
                which.map_or_else(|| json!({}), |n| json!({"connection": n})),
            );
        } else if let Some(name) = act.change {
            w.changing = Some(name);
            w.want = Wanted::default();
            w.holes.clear();
            w.answer = None;
            w.error = None;
        }
        self.bolts.win = Some(w);
    }

    /// The connections that no longer fit, as problems of their assemblies.
    pub fn bolt_reports(&self) -> Vec<Report> {
        let mut out = Vec::new();
        for d in &self.docs {
            let Some(a) = &d.assembly else {
                continue;
            };
            for (order, c) in a.bolted.iter().enumerate() {
                if c.state == "ok" {
                    continue;
                }
                let can = !matches!(c.state.as_str(), "broken") && !c.should_be.is_empty();
                let text = if can && c.should_be != c.title {
                    format!("{} It should be {} now.", c.says, c.should_be)
                } else {
                    c.says.clone()
                };
                out.push(Report {
                    key: ProblemKey {
                        code: MISFIT,
                        doc: problem_doc(d),
                        subject: Subject::Bolted(c.id),
                    },
                    severity: Severity::Warning,
                    title: format!("{} does not fit any more", c.name),
                    text,
                    order,
                    fix: can.then_some(Fix::UpdateBolts(c.id)),
                });
            }
        }
        out
    }

    /// The Update button of such a problem.
    pub fn bolt_put_right(&mut self, id: i64) {
        let at = self.docs.iter().position(|d| {
            d.assembly
                .as_ref()
                .is_some_and(|a| a.bolted.iter().any(|c| c.id == id && c.state != "ok"))
        });
        // the assembly in front, when it has such a connection; else the first that has
        let front = self
            .docs
            .get(self.active)
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|a| a.bolted.iter().any(|c| c.id == id && c.state != "ok"));
        let Some(doc) =
            (if front { Some(self.active) } else { at }).and_then(|i| self.docs[i].id.clone())
        else {
            return;
        };
        self.assembly_command(
            "assembly.bolt_update",
            json!({"doc": doc, "connection": id}),
        );
    }
}

/// What was clicked.
#[derive(Default)]
struct Act {
    ok: bool,
    cancel: bool,
    /// Update a connection by name, or all.
    update: Option<Option<String>>,
    change: Option<String>,
}

/// What the window works on: the holes picked, or the connection being changed.
fn holes_ui(ui: &mut egui::Ui, w: &BoltWin) {
    if let Some(n) = &w.changing {
        ui.label(format!("Changing {n}. Click a hole to make a new one."));
        return;
    }
    let of = |s: &Value| s["occurrence"].as_str().unwrap_or("").to_owned();
    match w.holes.as_slice() {
        [] => {}
        [one] => {
            ui.label(format!("Hole in {}", of(one)));
        }
        many => {
            ui.label(format!(
                "{} holes, the first in {}",
                many.len(),
                of(&many[0])
            ));
        }
    }
}

/// One line of the form: a drop-down list named by its label. `None` is the first entry.
fn pick<T: Clone + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    none: &str,
    value: &mut Option<T>,
    entries: &[(T, String)],
) {
    ui.label(label);
    let name = |v: &Option<T>| {
        v.as_ref().map_or_else(
            || none.to_owned(),
            |v| {
                entries
                    .iter()
                    .find(|e| &e.0 == v)
                    .map_or_else(String::new, |e| e.1.clone())
            },
        )
    };
    let mut now = value.clone();
    let r = egui::ComboBox::from_id_salt(("bolt", label))
        .selected_text(name(value))
        .width(190.0)
        .truncate()
        .show_ui(ui, |ui| {
            let all = std::iter::once(None).chain(entries.iter().map(|e| Some(e.0.clone())));
            for v in all {
                let on = &v == value;
                let text = name(&v);
                let r = ui.selectable_label(on, text.as_str());
                r.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        on,
                        format!("{label}: {text}"),
                    )
                });
                if r.clicked() {
                    now = v;
                }
            }
        });
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
    crate::tips::on(r.response, &format!("bolt:{label}"), label, None);
    ui.end_row();
    *value = now;
}

fn number_row(ui: &mut egui::Ui, label: &str, hint: &str, text: &mut String) {
    ui.label(label);
    let t = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(182.0),
    );
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
    crate::tips::on(t, &format!("bolt:{label}"), label, None);
    ui.end_row();
}

fn kinds(ids: &[&str]) -> Vec<(String, String)> {
    ids.iter()
        .map(|k| ((*k).to_owned(), plan::kind_label(k)))
        .collect()
}

/// What can be chosen.
fn form_ui(ui: &mut egui::Ui, w: &mut BoltWin) {
    let none = if w.changing.is_some() {
        "As it is"
    } else {
        "Automatic"
    };
    // the kind the lists of sizes are of: the one chosen, else the one the session took
    let kind = w
        .want
        .kind
        .clone()
        .or_else(|| {
            w.first()
                .and_then(|p| p["bolt"]["kind"].as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| plan::HEADS[0].to_owned());
    let mut sizes: Vec<String> = w.choices["sizes"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_else(|| plan::sizes_of(&kind));
    let mut lengths: Vec<f64> = w.choices["lengths"]
        .as_array()
        .map(|l| l.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    // what is chosen stays in its list
    if let Some(s) = &w.want.size
        && !sizes.contains(s)
    {
        sizes.insert(0, s.clone());
    }
    if let Some(l) = w.want.length
        && !lengths.contains(&l)
    {
        lengths.insert(0, l);
    }
    let sizes: Vec<(String, String)> = sizes.into_iter().map(|s| (s.clone(), s)).collect();
    let lengths: Vec<(f64, String)> = lengths
        .into_iter()
        .map(|l| (l, format!("{} mm", plan::mm(l))))
        .collect();
    let mut washers = vec![(plan::NONE.to_owned(), "No washer".to_owned())];
    washers.extend(kinds(&plan::WASHERS));
    let before = (w.want.kind.clone(), w.want.size.clone());
    crate::dialogshell::form(ui, "bolt_form", |ui| {
        pick(ui, "Bolt", none, &mut w.want.kind, &kinds(&plan::HEADS));
        pick(ui, "Size", none, &mut w.want.size, &sizes);
        pick(ui, "Length", none, &mut w.want.length, &lengths);
        pick(ui, "Head washer", none, &mut w.want.washer, &washers);
        // a bolt into a threaded hole has neither of the next two
        let into = w.first().is_some_and(|p| p["into"].is_object());
        if into {
            number_row(ui, "Thread held", "diameters", &mut w.want.engagement);
        } else {
            pick(ui, "Nut washer", none, &mut w.want.nut_washer, &washers);
            pick(ui, "Nut", none, &mut w.want.nut, &kinds(&plan::NUTS));
            number_row(ui, "Thread out of nut", "pitches", &mut w.want.protrusion);
            // (a hole whose thread is too short for the rule is refused before it is known here)
            number_row(ui, "Thread held", "diameters", &mut w.want.engagement);
        }
    });
    if before != (w.want.kind.clone(), w.want.size.clone()) {
        // another bolt has other lengths
        w.want.length = None;
    }
    if w.changing.is_none() {
        tick(ui, "Every hole like it", &mut w.want.alike);
    }
    tick(ui, "Head at the other end", &mut w.want.flip);
}

fn tick(ui: &mut egui::Ui, label: &str, on: &mut bool) {
    let c = crate::theme::paint::checkbox(ui, on, label);
    c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
    crate::tips::on(c, &format!("bolt:{label}"), label, None);
}

/// What will be made, and the measures it is worked out from.
fn result_ui(ui: &mut egui::Ui, w: &BoltWin) {
    if w.first().is_none() {
        return;
    }
    crate::dialogshell::section(ui, "How long it must be");
    for l in w.summary() {
        ui.label(l);
    }
    let t = crate::theme::tokens_of(ui);
    for c in w.cautions() {
        ui.label(RichText::new(c).color(t.warning));
    }
    let title = "Where the numbers are from";
    let r = egui::CollapsingHeader::new(title)
        .id_salt("bolt-numbers")
        .show(ui, |ui| {
            for l in w.numbers() {
                ui.label(RichText::new(l).weak().small());
            }
        });
    r.header_response
        .widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, title));
    crate::tips::on(r.header_response, "bolt:Numbers", title, None);
}

/// The connections the assembly has.
fn list_ui(ui: &mut egui::Ui, there: &[sf_bridge::BoltedConnection], busy: bool, act: &mut Act) {
    if there.is_empty() {
        return;
    }
    crate::dialogshell::section(ui, "In this assembly");
    let t = crate::theme::tokens_of(ui);
    let why = busy.then_some("The session is working.");
    let button = |ui: &mut egui::Ui, text: &str, name: String, key: &str| {
        let b = ui.add_enabled(!busy, egui::Button::new(text));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !busy, name.as_str()));
        crate::tips::on(b, key, text, why).clicked()
    };
    for c in there {
        let fits = c.state == "ok";
        ui.horizontal(|ui| {
            ui.label(format!("{}  {}", c.name, c.title));
            if button(ui, "Change", format!("Change {}", c.name), "bolt:Change") {
                act.change = Some(c.name.clone());
            }
            if !fits && button(ui, "Update", format!("Update {}", c.name), "bolt:Update") {
                act.update = Some(Some(c.name.clone()));
            }
        });
        if !fits {
            ui.label(RichText::new(&c.says).color(t.warning));
        }
    }
    if there.iter().filter(|c| c.state != "ok").count() > 1
        && button(ui, "Update all", "Update all".into(), "bolt:Update all")
    {
        act.update = Some(None);
    }
}

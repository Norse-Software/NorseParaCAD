//! Several plates in the Print tab (F20): a strip of tabs at the top of the 3D view, `Plate 1`,
//! `Plate 2`, ... and `+` to add one, a small `x` after an empty plate to remove it, a drop-down
//! to put a body on a plate, and `Export all plates`. Every control gives one of the `print.*`
//! commands (`print.plate_add`, `print.plate_remove`, `print.assign`, `print.export`); nothing is
//! worked out here.
//!
//! The 3D view shows one plate at a time: the bed of the active plate with its number on it, and
//! only the bodies on that plate (the bodies of the other plates are hidden, not drawn as ghosts:
//! their places are on other beds and would only stand in the way). The ribbon's *Export 3MF*
//! writes the active plate; *Export all plates* writes one file per plate. A document with one
//! plate shows the strip with `Plate 1` and `+` only.
//!
//! Hooks in other files (all one or two lines): `PrintUi::plates` (printui.rs), the call of
//! [`Shell::print_plates_view`] in `print_apply_plate` and of [`Shell::print_plates_answered`]
//! in `print_answered`, [`Shell::print_plates_export_args`] where the export command is made
//! (documents.rs) and [`Shell::print_plates_ui`] in app.rs.

use eframe::egui::{self, Align2, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::printview::PlateView;
use crate::shell::Shell;

/// The layer order of what the Print tab lays over its 3D view (the plate strip, the tool bar,
/// the tool card, the info card): over the view (the background layer, which egui paints first
/// in this order) but under every window (`Order::Middle`), so a Catalogue left open is not
/// covered by the strip and a click on the window reaches the window (run 3). A press on one of
/// them moves it up only among the background layers. Popups of them (the strip's menu in a
/// small view) are popups and stay above everything.
pub const OVERLAY_ORDER: egui::Order = egui::Order::Background;

/// The id of the strip, for tests.
pub const STRIP: &str = "print_plates";

/// What the plate controls remember.
#[derive(Default)]
pub struct PlatesUi {
    /// The plate shown (0: not chosen yet, which is plate 1).
    pub active: u32,
    /// The next export (the file dialog is open) writes every plate.
    pub export_all: bool,
    /// The body the drop-down is about (the selected body wins when there is one).
    pub body: Option<String>,
    /// The selected body last seen, to notice a new selection.
    seen_selection: Option<String>,
    /// Where the strip (or its button, in a small view) was drawn last: what Fit keeps free.
    pub strip: Option<egui::Rect>,
}

/// One plate as `print.get` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateInfo {
    pub number: u32,
    pub bodies: Vec<String>,
}

/// The plates of a `print.get` answer; plate 1 alone when it lists none.
pub fn plates_of(state: &Value) -> Vec<PlateInfo> {
    let list: Vec<PlateInfo> = state["plates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            Some(PlateInfo {
                number: u32::try_from(p["number"].as_u64()?).ok()?,
                bodies: p["bodies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b.as_str().map(str::to_owned))
                    .collect(),
            })
        })
        .collect();
    if list.is_empty() {
        vec![PlateInfo {
            number: 1,
            bodies: Vec::new(),
        }]
    } else {
        list
    }
}

/// The plate a body of the answer is on.
pub fn plate_of(state: &Value, body: &str) -> u32 {
    state["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["body"] == body)
        .and_then(|b| b["plate"].as_u64())
        .map_or(1, |n| n as u32)
}

/// The view of one plate: its bed with the plate's number, and only its bodies (the others are
/// left off, as a body that is not on the plate is).
pub fn plate_view(mut view: PlateView, state: &Value, active: u32) -> PlateView {
    let Some(p) = state["plates"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["number"] == json!(active))
    else {
        return view;
    };
    view.bed = crate::printbed::Bed::from_json(&p["bed"]).map(|mut b| {
        b.number = active;
        b
    });
    for b in &mut view.bodies {
        if plate_of(state, &b.name) != active {
            b.include = false;
        }
    }
    view
}

impl Shell {
    /// The plates of the last answer.
    pub fn print_plates(&self) -> Vec<PlateInfo> {
        self.print
            .state
            .as_ref()
            .map_or_else(|| plates_of(&Value::Null), plates_of)
    }

    /// The plate shown: the chosen one while it exists, else plate 1.
    pub fn print_active_plate(&self) -> u32 {
        let a = self.print.plates.active.max(1);
        if self.print_plates().iter().any(|p| p.number == a) {
            a
        } else {
            1
        }
    }

    /// Show another plate: the picture and the bed are asked for again.
    pub fn print_plate_switch(&mut self, number: u32) {
        if self.print_active_plate() == number {
            return;
        }
        self.print.plates.active = number;
        self.status = format!("Plate {number}");
        self.print_plates_refit();
        self.print_request();
    }

    /// The view is framed again on the next picture (the beds can differ).
    fn print_plates_refit(&mut self) {
        if let Some(d) = self.docs.get_mut(self.active) {
            d.fitted = false;
        }
    }

    /// Hook for `print_apply_plate`: the view of the active plate.
    pub(crate) fn print_plates_view(&mut self, view: PlateView, state: &Value) -> PlateView {
        let a = self.print_active_plate();
        plate_view(view, state, a)
    }

    /// Hook for `print_answered`: the plate commands. `true`: handled.
    pub(crate) fn print_plates_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["result"]["plates"].is_array() && result["ok"] == json!(true);
        match name {
            "print.plate_add" | "print.plate_remove" | "print.plate_set" | "print.assign" if ok => {
                let before: Vec<u32> = self.print_plates().iter().map(|p| p.number).collect();
                let now = plates_of(&result["result"]);
                if name == "print.plate_add"
                    && let Some(new) = now.iter().find(|p| !before.contains(&p.number))
                {
                    self.print.plates.active = new.number;
                    self.status = format!("Plate {} added", new.number);
                    self.print_plates_refit();
                }
                if name == "print.plate_remove" {
                    self.status = "Plate removed".into();
                    self.print_plates_refit();
                }
                self.print.error = None;
                self.print.check = None;
                self.print.state = Some(result["result"].clone());
                // the answer is the new recipe; the picture is asked for again
                self.print_request();
                true
            }
            "print.plate_list" => true,
            "print.export" if result["ok"] == json!(true) => {
                let files = result["result"]["files"].as_array().map_or(0, Vec::len);
                if files > 1 {
                    let w = result["result"]["files"].as_array().into_iter().flatten();
                    let names: Vec<String> = w
                        .filter_map(|f| f["file"].as_str())
                        .map(|f| {
                            std::path::Path::new(f)
                                .file_name()
                                .map_or_else(|| f.to_owned(), |n| n.to_string_lossy().into_owned())
                        })
                        .collect();
                    self.print.error = None;
                    self.status = format!("{files} plates written: {}", names.join(", "));
                    self.file_cmd = None;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Hook where the export command is made: which plate goes in the file.
    pub(crate) fn print_plates_export_args(&mut self, args: &mut Value) {
        if self.print_plates().len() < 2 {
            self.print.plates.export_all = false;
            return;
        }
        if std::mem::take(&mut self.print.plates.export_all) {
            args["all"] = json!(true);
        } else {
            args["plate"] = json!(self.print_active_plate());
        }
    }

    fn selected_body_name(&self) -> Option<String> {
        let d = self.docs.get(self.active)?;
        let (id, _) = d.selected?;
        d.bodies.iter().find(|b| b.id == id).map(|b| b.name.clone())
    }

    /// The strip at the top of the 3D view, while the Print tab is in front.
    pub fn print_plates_ui(&mut self, ctx: &egui::Context) {
        // an "export all" that was asked for and not followed (the dialog was closed)
        if self.picking.is_none() {
            self.print.plates.export_all = false;
        }
        if !self.on_print_tab() || self.print_part().is_none() || self.print.state.is_none() {
            self.print.plates.strip = None;
            return;
        }
        let plates = self.print_plates();
        let active = self.print_active_plate();
        let state = self.print.state.clone().unwrap_or(Value::Null);
        let names: Vec<String> = state["bodies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["body"].as_str().map(str::to_owned))
            .collect();
        // the body the drop-down is about: a newly selected body, else the one before
        let sel = self.selected_body_name();
        if sel != self.print.plates.seen_selection {
            if let Some(s) = sel.clone().filter(|s| names.contains(s)) {
                self.print.plates.body = Some(s);
            }
            self.print.plates.seen_selection = sel;
        }
        let body = self
            .print
            .plates
            .body
            .clone()
            .filter(|b| names.contains(b))
            .or_else(|| names.first().cloned());
        // the 3D view itself (not the room a dialog is given: when the view is small that is the
        // whole middle of the window, and the strip went over the sidebar)
        let view = self
            .viewport_rects
            .get(&self.active)
            .copied()
            .filter(|r| r.is_finite() && r.width() > 1.0 && r.height() > 1.0)
            .unwrap_or_else(|| self.dialog_area());
        let compact = crate::printtools::compact(view);
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut switch: Option<u32> = None;
        let mut export_all = false;
        let mut pick_body: Option<String> = None;
        let mut contents = |ui: &mut egui::Ui| {
            ui.horizontal(|ui| {
                for p in &plates {
                    let text = format!("Plate {}", p.number);
                    let name = format!("Show plate {}", p.number);
                    let r = ui.selectable_label(p.number == active, text.clone());
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            p.number == active,
                            name.clone(),
                        )
                    });
                    if crate::tips::on(r, "print:Plate tab", &text, None).clicked() {
                        switch = Some(p.number);
                    }
                    if p.number != 1 && p.bodies.is_empty() {
                        let label = format!("Remove plate {}", p.number);
                        if crate::dialogshell::remove_button_for(
                            ui,
                            &label,
                            "print:Remove plate",
                            None,
                        )
                        .clicked()
                        {
                            send.push(("print.plate_remove", json!({"number": p.number})));
                        }
                    }
                    ui.add_space(4.0);
                }
                let add = ui.small_button("+");
                add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add plate"));
                if crate::tips::on(add, "print:Add plate", "Add plate", None).clicked() {
                    send.push(("print.plate_add", json!({})));
                }
            });
            if let Some(body) = &body
                && compact
            {
                // in the menu: no drop-downs (a list opened from a menu closes the menu),
                // the bodies and the plates as rows to press
                ui.separator();
                ui.label(RichText::new("Body").weak().small());
                for n in &names {
                    let label = format!("Plate body {n}");
                    let r = ui.selectable_label(n == body, n);
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            n == body,
                            label.clone(),
                        )
                    });
                    if r.clicked() {
                        pick_body = Some(n.clone());
                    }
                }
                let mine = plate_of(&state, body);
                ui.label(RichText::new(format!("{body} is on")).weak().small());
                ui.horizontal_wrapped(|ui| {
                    for p in &plates {
                        let t = format!("Plate {}", p.number);
                        let label = format!("Body on plate {}", p.number);
                        let r = ui.selectable_label(p.number == mine, t.clone());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                p.number == mine,
                                label.clone(),
                            )
                        });
                        if crate::tips::on(r, "print:Body plate", &t, None).clicked()
                            && p.number != mine
                        {
                            send.push(("print.assign", json!({"body": body, "plate": p.number})));
                        }
                    }
                });
                if plates.len() > 1 {
                    let e = ui.button("Export all plates");
                    if crate::tips::on(e, "print:Export all plates", "Export all plates", None)
                        .clicked()
                    {
                        export_all = true;
                    }
                }
            } else if let Some(body) = &body {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Body").weak().small());
                    let c = egui::ComboBox::from_id_salt("print plate body")
                        .selected_text(body.clone())
                        .show_ui(ui, |ui| {
                            for n in &names {
                                if ui.selectable_label(n == body, n).clicked() {
                                    pick_body = Some(n.clone());
                                }
                            }
                        });
                    c.response.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::ComboBox, true, "Plate body")
                    });
                    ui.label(RichText::new("on").weak().small());
                    let mine = plate_of(&state, body);
                    let c = egui::ComboBox::from_id_salt("print plate of body")
                        .selected_text(format!("Plate {mine}"))
                        .show_ui(ui, |ui| {
                            for p in &plates {
                                let t = format!("Plate {}", p.number);
                                if ui.selectable_label(p.number == mine, t).clicked() {
                                    send.push((
                                        "print.assign",
                                        json!({"body": body, "plate": p.number}),
                                    ));
                                }
                            }
                        });
                    c.response.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::ComboBox, true, "Body plate")
                    });
                    crate::tips::on(c.response, "print:Body plate", "Body plate", None);
                    if plates.len() > 1 {
                        let e = ui.button("Export all plates");
                        if crate::tips::on(e, "print:Export all plates", "Export all plates", None)
                            .clicked()
                        {
                            export_all = true;
                        }
                    }
                });
            }
        };
        let area = egui::Area::new(egui::Id::new(STRIP))
            .order(OVERLAY_ORDER)
            .constrain_to(view);
        let shown = if compact {
            // a small view: one button at its top left corner, the strip in its menu
            area.pivot(Align2::LEFT_TOP)
                .fixed_pos(view.left_top() + egui::vec2(6.0, 6.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::same(1))
                        .show(ui, |ui| {
                            let r = ui.small_button(format!("Plate {active} \u{25be}"));
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, "Plates menu")
                            });
                            egui::Popup::menu(&r)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| contents(ui));
                            crate::tips::on(r, "print:Plates menu", "Plates menu", None);
                        });
                })
        } else {
            area.pivot(Align2::CENTER_TOP)
                .fixed_pos(egui::pos2(view.center().x, view.top() + 6.0))
                .show(ctx, |ui| {
                    egui::Frame::window(ui.style()).show(ui, |ui| contents(ui));
                })
        };
        self.print.plates.strip = Some(shown.response.rect);
        if let Some(b) = pick_body {
            self.print.plates.body = Some(b);
        }
        if let Some(n) = switch {
            self.print_plate_switch(n);
        }
        for (n, a) in send {
            if n == "print.assign"
                && let (Some(b), Some(p)) = (a["body"].as_str(), a["plate"].as_u64())
            {
                self.status = format!("{b} goes to plate {p}");
            }
            self.print_send(n, a);
        }
        if export_all {
            self.print.plates.export_all = true;
            self.ask_file(crate::files::Purpose::ExportPrint);
            if self.picking.is_none() {
                self.print.plates.export_all = false;
            }
        }
    }
}

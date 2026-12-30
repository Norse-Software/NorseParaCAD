//! The Print tab (F16, preview): getting a part ready for a slicer. Shown only when the setting
//! "Show Print (preview)" is on. The tab's buttons and its docked sidebar (printsidebar.rs) give
//! the `print.*` commands (the same an agent gives) and show their answers: the plate size,
//! every body with its filament slot, role and place, turns and lay-flat, the slot colours, the
//! print check and the 3MF export. Nothing is worked out here. The floating windows the tab had
//! before are gone; the tab's buttons bring the matching part of the sidebar into view.
//!
//! "Open" below means: the sidebar is shown (the Print tab is in front with a part).

use eframe::egui::{self, Color32, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The name of the tab.
pub const TAB: &str = "Print";

/// The buttons of the tab: label and the key of its tooltip.
pub const BUTTONS: [(&str, &str); 7] = [
    ("Print Setup", "print:Print Setup"),
    ("Lay Flat", "print:Lay Flat"),
    ("Supports", "print:Supports"),
    ("Filament", "print:Filament"),
    ("Print Check", "print:Print Check"),
    ("Export 3MF", "print:Export 3MF"),
    (crate::slicerui::BUTTON, "print:Send to Slicer"),
];

/// The colours a slot can be shown in: name and `#RRGGBB`.
pub const COLOURS: [(&str, &str); 8] = [
    ("Grey", "#D9D9D9"),
    ("Red", "#D62828"),
    ("Blue", "#1D70B8"),
    ("Green", "#2A9D3F"),
    ("Yellow", "#F2C230"),
    ("Purple", "#7B3FA0"),
    ("Orange", "#F07F2E"),
    ("Black", "#303030"),
];

/// The slots the window offers.
pub const SLOTS: u32 = 8;

/// What the window holds.
#[derive(Default)]
pub struct PrintUi {
    pub open: bool,
    /// The right-hand panel was asked for once since the Print tab came to the front (it can be
    /// closed again by the person and stays closed until the tab is left and entered again).
    pub right_asked: bool,
    /// The panel was closed and the tab opened it: it is closed again when the tab is left.
    pub right_opened: bool,
    /// The document the window is about.
    pub doc: Option<String>,
    /// The last answer of `print.get` (or of a command that changed the recipe).
    pub state: Option<Value>,
    /// The last answer of `print.check`.
    pub check: Option<Value>,
    pub error: Option<String>,
    /// The plate size as typed.
    pub plate: [f64; 3],
    /// Where each body is to be placed, as typed: (x, y) by body name.
    pub at: std::collections::HashMap<String, [f64; 2]>,
    /// The document the Print tab was in front of when last looked at (to see it come to the
    /// front).
    tab_seen: Option<usize>,
    /// The scene the state was asked for, to ask again when the part changes.
    asked: Option<(String, u64)>,
    /// How many answers came back, for tests.
    pub answers: u64,
    /// The Filament / Colour part (printcolour.rs).
    pub colour: crate::printcolour::ColourUi,
    /// The brush for filament zones (printbrush.rs).
    pub brush: crate::printbrush::BrushState,
    /// The sidebar (printsidebar.rs).
    pub side: crate::printsidebar::SideUi,
    /// The Support tab (printsupport.rs).
    pub support: crate::printsupport::SupportUi,
    /// The Bed part (printbedui.rs).
    pub bed: crate::printbedui::BedUi,
    /// The plate tabs above the 3D view (printplates.rs).
    pub plates: crate::printplates::PlatesUi,
    /// The toolbar in the 3D view (printtools.rs).
    pub tools: crate::printtools::ToolsUi,
}

/// Who the exported 3MF says wrote it: the word the command takes and what the window shows.
pub const WRITERS: [(&str, &str); 2] = [
    ("bambu_studio", "Bambu Studio"),
    ("norse_paracad", "Norse ParaCAD"),
];

/// What the window shows for a writer word.
pub fn writer_label(word: &str) -> &'static str {
    WRITERS
        .iter()
        .find(|(w, _)| *w == word)
        .map_or("Bambu Studio", |(_, l)| l)
}

/// The line under the choice: what it means, honestly.
pub fn writer_note(word: &str) -> &'static str {
    if word == "norse_paracad" {
        "Plain file for scripts on the slicer's command line. The slicer asks once about an \"invalid config\" (press OK), then shows the shapes only: all objects in the default filament, no colours."
    } else {
        "Colours and filament slots arrive. Open the file IN the slicer (double-click or File > Open): its command line cannot reload such files and crashes (its own exports too). That is a quirk of the slicer, not an error of the file."
    }
}

/// What the status line adds after an export, short and plain.
pub fn export_quirk(word: &str) -> &'static str {
    if word == "norse_paracad" {
        "open it in the slicer, press OK on \"invalid config\": shapes only, default filament"
    } else {
        "open it IN the slicer (double-click or File > Open); its command line crashes on it"
    }
}

/// Is this a button of the Print tab?
pub fn is_label(label: &str) -> bool {
    BUTTONS.iter().any(|(l, _)| *l == label)
}

/// The name of a colour, or the colour itself when it is not one of [`COLOURS`].
pub fn colour_name(hex: &str) -> String {
    COLOURS
        .iter()
        .find(|(_, h)| h.eq_ignore_ascii_case(hex))
        .map_or_else(|| hex.to_owned(), |(n, _)| (*n).to_owned())
}

pub(crate) fn colour32(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    Color32::from_rgb(b(0), b(2), b(4))
}

pub(crate) fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

pub(crate) fn nice(x: f64) -> String {
    crate::sheetui::nice(x)
}

/// A button with its accessible name and tooltip.
pub(crate) fn button(ui: &mut egui::Ui, enabled: bool, text: &str, name: &str, key: &str) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(text));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    crate::tips::on(b, key, text, None).clicked()
}

impl Shell {
    /// The part in front that the Print tab works on.
    pub(crate) fn print_part(&self) -> Option<String> {
        self.docs
            .get(self.active)
            .filter(|d| {
                !self.home
                    && d.session
                    && d.session_kind == Some(sf_core::model::DocKind::Part)
                    && self.live.is_some()
            })
            .and_then(|d| d.id.clone())
    }

    /// Switch "Show on plate" on or off (what its check box does).
    pub fn print_show_on_plate(&mut self, on: bool) {
        self.print.colour.on_plate = on;
        if on {
            self.print_request();
        } else if let Some(d) = self.docs.get_mut(self.active) {
            d.set_plate_view(None);
        }
    }

    /// Whether the Print tab is the ribbon tab in front.
    pub fn on_print_tab(&self) -> bool {
        if self.home || !self.show_print {
            return false;
        }
        let Some(d) = self.docs.get(self.active) else {
            return false;
        };
        let assembly = d.kind == crate::docs::Kind::Assembly;
        if assembly {
            return false;
        }
        let mut tabs = crate::ribbon::tabs_now(false, self.ribbon_before_sketch.is_some());
        tabs.push(TAB);
        tabs.get(self.ribbon_tab) == Some(&TAB)
    }

    /// Called every frame: the bed is drawn in the 3D view while the Print tab is in front. When
    /// the tab comes to the front (or another part is in front of it) "Show on plate" is switched
    /// on, so the bodies stand on the bed; it can be switched off again in the window and stays
    /// off until the tab is left and entered again.
    pub fn sync_print_tab(&mut self) {
        let now = (self.on_print_tab() && self.print_part().is_some()).then_some(self.active);
        if now.is_some() && now != self.print.tab_seen {
            self.print.colour.on_plate = true;
            // the sidebar is there as long as the tab is in front: what the windows opened
            // for is ready (the recipe, the supports, the bed list)
            self.print_support_open();
            self.print_open();
        } else if now.is_some() {
            // the part or the plate changed (also by an agent) while the window is shut: the bed
            // follows
            let key = self
                .docs
                .get(self.active)
                .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
            if key != self.print.asked {
                self.print_request();
            }
        }
        if now.is_none() && self.print.tab_seen.is_some() {
            // the tab was left: what belongs to the sidebar is put away (the cut view, a tool)
            self.print_support_close();
            self.print.open = false;
        }
        self.print.tab_seen = now;
        let active = self.active;
        let hidden = self.print.bed.hidden;
        for (i, d) in self.docs.iter_mut().enumerate() {
            d.set_bed_on(now == Some(i) && i == active && !hidden);
            // "Show on plate" belongs to the Print tab (Tux, 10 Nov 2026): in every other tab,
            // and for a part that is no longer in front of it, the bodies are drawn where they
            // are modelled, so the view, a dialog's preview and what a command makes (the halves
            // of a mould) are seen together; the view is framed on them again
            if now != Some(i) && d.on_plate() {
                d.set_plate_view(None);
                d.fitted = false;
            }
        }
    }

    /// Why a button of the Print tab is grey, if it is.
    pub fn print_why_grey(&self, label: &str) -> Option<String> {
        if self.print_part().is_none() {
            return Some("Needs a part: open or make one".into());
        }
        if label == "Lay Flat" && self.print.colour.on_plate {
            return Some("Switch Show on plate off to select a face".into());
        }
        if label == "Lay Flat"
            && !self
                .docs
                .get(self.active)
                .is_some_and(crate::docs::Doc::face_selected)
        {
            return Some("Select a flat face of a body in the 3D view first".into());
        }
        None
    }

    pub(crate) fn print_send(&mut self, name: &str, mut args: Value) {
        let Some(doc) = self.print_part() else {
            self.status = "Print: open a part first".into();
            return;
        };
        args["doc"] = json!(doc);
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    /// A button of the Print tab. `true`: it was one.
    pub fn print_press(&mut self, label: &str) -> bool {
        if !is_label(label) {
            return false;
        }
        if let Some(why) = self.print_why_grey(label) {
            self.status = format!("{label}: {why}");
            return true;
        }
        match label {
            "Print Setup" => {
                self.print_open();
                self.print_focus("Printer", None);
            }
            "Filament" => {
                self.print_open();
                self.print_focus("Filaments", None);
            }
            "Supports" => {
                self.print_support_open();
                self.print_focus("Settings", Some("Support"));
                self.status =
                    "Supports: suggest them, or choose a kind and click on the model".into();
            }
            "Lay Flat" => {
                let p = self
                    .docs
                    .get(self.active)
                    .filter(|d| d.face_selected())
                    .and_then(|d| d.element_point());
                if let Some(p) = p {
                    self.print_open();
                    self.print_focus("Settings", Some("Placement"));
                    self.print_send("print.orient", json!({"face": {"near": p}}));
                    self.status = "Lay Flat: the selected face goes down onto the plate".into();
                }
            }
            "Print Check" => {
                self.print_open();
                self.print_focus("Settings", Some("Check"));
                self.print_send("print.check", json!({}));
                self.status = "Print Check...".into();
            }
            "Export 3MF" => self.ask_file(crate::files::Purpose::ExportPrint),
            crate::slicerui::BUTTON => self.slicer_open(),
            _ => {}
        }
        true
    }

    /// Take the sidebar into use and ask for the recipe.
    pub fn print_open(&mut self) {
        let doc = self.print_part();
        if doc.is_none() {
            self.status = "Print: open a part first".into();
            return;
        }
        if self.print.doc != doc {
            self.print.check = None;
            self.print.error = None;
            self.print.state = None;
            self.print.at.clear();
        }
        self.print.doc = doc;
        self.print.open = true;
        self.print_request();
        self.print_send("print.bed_list", json!({}));
    }

    pub(crate) fn print_request(&mut self) {
        let now = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
        self.print.asked = now;
        self.print_send("print.get", json!({}));
    }

    /// The session's answers to `print.*`. `true`: nothing more to do with it.
    pub fn print_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("print.") {
            return false;
        }
        self.print.answers += 1;
        if name == "print.export" && self.slicer_answered(result) {
            return true;
        }
        if self.print_plates_answered(name, result) || self.print_support_answered(name, result) {
            return true;
        }
        let ok = result["ok"] == json!(true);
        // the bed lists (the user's settings, not the document)
        if ok
            && matches!(
                name,
                "print.bed_list" | "print.bed_save" | "print.bed_delete"
            )
        {
            self.print.bed.list = Some(result["result"].clone());
            self.print.error = None;
            return true;
        }
        if ok && name == "print.bed_use" {
            // the last-used list has a new first entry
            self.print_send("print.bed_list", json!({}));
        }
        if !ok {
            if name == "print.export" && result["error"]["code"] == "file_exists" {
                // the Replace question takes it from here
                return false;
            }
            self.print.error = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("The print command did not work.")
                    .to_owned(),
            );
            if name.starts_with("print.cavity_") {
                self.print_cavity_refused(result);
            }
            return name != "print.export";
        }
        let r = &result["result"];
        match name {
            "print.check" => {
                self.print.check = Some(r.clone());
                self.print.error = None;
                self.status = match r["status"].as_str() {
                    Some("ready") => "Print Check: ready, nothing to warn about".into(),
                    Some("needs_attention") => {
                        "Print Check: needs attention, see the notes in the Print window".into()
                    }
                    _ => "Print Check: stopped, see the issues in the Print window".into(),
                };
            }
            "print.export" => {
                self.print.error = None;
                // supports are their own objects: the slicer does not know they hold the model
                let supports = if self
                    .print
                    .support
                    .list
                    .as_ref()
                    .is_some_and(|l| l["count"].as_u64().unwrap_or(0) > 0)
                {
                    " with the supports as separate bodies (the slicer may still warn about a floating cantilever: expected)"
                } else {
                    ""
                };
                self.status = format!(
                    "3MF written to {} (as {}){supports}: {}",
                    r["file"].as_str().unwrap_or("the project folder"),
                    writer_label(r["writer"].as_str().unwrap_or("bambu_studio")),
                    export_quirk(r["writer"].as_str().unwrap_or("bambu_studio"))
                );
                // the status line keeps the place and the writer (the general answer would say less)
                self.file_cmd = None;
            }
            "print.region_preview" => {
                if self.print.colour.on_plate {
                    let parts = r.clone();
                    self.print_apply_plate(Some(&parts));
                }
            }
            "print.region_add"
            | "print.region_set"
            | "print.region_remove"
            | "print.region_stroke_add"
            | "print.region_interface" => {
                if name == "print.region_add" {
                    self.print_brush_made(r);
                }
                self.print.colour.regions = Some(r.clone());
                self.print.error = None;
                self.print.check = None;
                self.print_request();
            }
            "print.region_list" => {
                self.print.colour.regions = Some(r.clone());
            }
            // the chamfer with brim and the rafts: made again, drawn on the plate
            "print.chamfer_brim" | "print.raft" => {
                self.print.error = None;
                self.print.check = None;
                let what = if name == "print.raft" {
                    "Raft"
                } else {
                    "Chamfer with brim"
                };
                let problem = r["worked_out"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|w| w["problem"].as_str().map(str::to_owned));
                let first = result["warnings"][0].as_str().map(str::to_owned);
                self.status = match (problem, first) {
                    (Some(p), _) => format!("{what}: {p}"),
                    (None, Some(w)) => format!("{what}: {w}"),
                    (None, None) => format!("{what}: made again on the plate"),
                };
                self.print_request();
            }
            // the cavities (experimental): cut only in the printed object; the panels take the
            // numbers, and Show on plate draws the cut body (the picture is asked for again)
            "print.cavity_add"
            | "print.cavity_set"
            | "print.cavity_remove"
            | "print.cavity_list" => {
                self.print.error = None;
                self.print.check = None;
                let problem = r["worked_out"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|b| b["cavities"].as_array().into_iter().flatten())
                    .find_map(|c| c["problem"].as_str().map(str::to_owned));
                self.status = match problem {
                    Some(p) => format!("Cavity (experimental): {p}"),
                    None => {
                        "Cavity (experimental): worked out; it is cut in the printed object only"
                            .into()
                    }
                };
                self.print_cavity_answered(name, result);
                // a list is the answer to a refresh: no new request, or they would go round
                if name != "print.cavity_list" {
                    self.print_request();
                }
            }
            _ if r.get("plate").is_some() && r.get("bodies").is_some() => {
                let p = &r["plate"];
                self.print.plate = [num(&p["width"]), num(&p["depth"]), num(&p["height"])];
                self.print.bed.follow(p);
                for b in r["bodies"].as_array().into_iter().flatten() {
                    if let (Some(n), Some(c)) = (b["body"].as_str(), b.get("centre")) {
                        self.print.at.insert(n.to_owned(), [num(&c[0]), num(&c[1])]);
                    }
                }
                self.print.state = Some(r.clone());
                self.print.error = None;
                // a change makes an earlier check old
                if name != "print.get" {
                    self.print.check = None;
                }
                // the supports stand where the bodies stand, in their slots' colours
                self.print_support_request();
                if name == "print.get" {
                    let has = r["regions"].as_array().is_some_and(|a| !a.is_empty());
                    let zero_gap = r["interfaces"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|i| i["enabled"] == json!(true)));
                    if has {
                        self.print_send("print.region_list", json!({}));
                    } else {
                        self.print.colour.regions = None;
                    }
                    let bottoms = ["chamfer_brims", "rafts"].iter().any(|k| {
                        r[*k]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|x| x["enabled"] == json!(true)))
                    });
                    // a body with a sculpt is drawn from the preview (the sculpted shape, or
                    // the CAD body when the choice is off: the view's own body is the skin)
                    let sculpted = r["bodies"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|b| b["has_sculpt"] == json!(true)));
                    let cavities_on = r["cavities"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x["enabled"] == json!(true)));
                    self.print_cavity_refresh(cavities_on);
                    if self.print.colour.on_plate {
                        if has || zero_gap || bottoms || sculpted || cavities_on {
                            let xray =
                                self.print.support.cavity.cuts_on && self.print.support.cavity.xray;
                            self.print_send("print.region_preview", json!({"cavities": xray}));
                        } else {
                            self.print_apply_plate(None);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Draw the plate in the 3D view from the last `print.get` (and the parts of cut bodies).
    fn print_apply_plate(&mut self, parts: Option<&Value>) {
        let Some(st) = self.print.state.clone() else {
            return;
        };
        // an answer that comes after the tab was left draws nothing: the plate is the tab's
        if !(self.on_print_tab() && self.print_part().is_some()) {
            return;
        }
        let view = crate::printview::view_from(&st, parts);
        let view = self.print_plates_view(view, &st);
        if let Some(d) = self.docs.get_mut(self.active) {
            let first = !d.on_plate();
            d.set_plate_view(Some(view));
            if first {
                d.fitted = false;
            }
        }
    }

    /// Every frame: while the sidebar is in front the recipe is asked for again when the part
    /// changed (by this window, an agent or an undo); when the sidebar is not in front, what
    /// belongs to it is put away (the cut view, a tool in hand).
    pub fn print_tick(&mut self, _ctx: &egui::Context) {
        let wanted = self.show_print && self.print_sidebar_wanted();
        if !wanted {
            if self.print.open {
                self.print.open = false;
            }
            self.print.side.selected = None;
            return;
        }
        let now = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
        if now.is_some() && now != self.print.asked {
            if now.as_ref().map(|n| &n.0) != self.print.doc.as_ref() {
                self.print_open();
            } else {
                self.print_request();
            }
        }
        self.print_side_sync_selection();
    }
}

/// The headline of the print check and its colour: green Ready, amber Needs attention, red
/// Stopped (from `status` of `print.check`; an answer without it is judged by `ready`).
pub fn check_headline(c: &Value) -> (&'static str, Color32) {
    check_headline_for(c, true)
}

/// As [`check_headline`], in the colours that read on the light or the dark window (4.5:1, held
/// by `tests/contrast_sweep.rs`).
pub fn check_headline_for(c: &Value, dark: bool) -> (&'static str, Color32) {
    check_headline_with(
        c,
        &crate::theme::Tokens::of_dark(crate::theme::Look::Frost, dark),
    )
}

/// As [`check_headline`], in the status colours of the tokens the window shows now.
pub fn check_headline_with(c: &Value, t: &crate::theme::Tokens) -> (&'static str, Color32) {
    let status = match c["status"].as_str() {
        Some(s) => s,
        None if c["ready"] == json!(true) => "ready",
        None => "stopped",
    };
    match status {
        "ready" => ("Ready: nothing to warn about", t.success),
        "needs_attention" => (
            "Needs attention: the print is possible, see the notes",
            t.warning,
        ),
        _ => ("Stopped: see the issues", t.danger),
    }
}

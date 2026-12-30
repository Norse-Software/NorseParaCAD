//! The sidebar of the Print tab (F20, step 3): one docked panel at the
//! left of the 3D view, shown only while the Print tab is in front, with the sections Printer
//! (bed, plate, file writer), Filaments (the slot colours), Objects (a tree: Plate 1, the bodies
//! and under each its supports, brims, rafts, colour regions and cavities), Settings (tabs
//! Placement, Support, Colour, Check) and the places for Plates and Layers; at the bottom the
//! buttons Check and Export 3MF; and a small info card at the lower right of the 3D view. It
//! replaces the floating windows the tab had before. Every control gives one of the `print.*`
//! commands (the same an agent gives); nothing is worked out here.
//!
//! Which sections are open and which Settings tab is in front are kept in `gui.json`
//! (`settings::Sections`). The ribbon buttons of the tab only bring a section into view
//! ([`Shell::print_focus`]).
//!
//! The layer controls and the selected support's numbers are in the right-hand panel
//! (`printright.rs`). HOOK: the "Plate 1" line of the Objects tree is in [`Shell::print_side_objects`].

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::printui::{
    COLOURS, SLOTS, WRITERS, button, check_headline, check_headline_with, colour_name, colour32,
    nice, num, writer_label, writer_note,
};
use crate::settings::{PRINT_SECTIONS, PRINT_TABS};
use crate::shell::Shell;

/// The width the sidebar has to begin with, in points (it can be dragged wider or narrower; in
/// a narrow window it is at most 60 % of it).
pub const WIDTH: f32 = 340.0;

/// The commands a frame of the sidebar gave.
pub type Send = Vec<(&'static str, Value)>;

/// What the sidebar holds besides the settings file's open/closed state.
#[derive(Default)]
pub struct SideUi {
    /// The section to bring into view the next time it is drawn (set by the ribbon buttons).
    pub focus: Option<&'static str>,
    /// Where the sidebar's scrolled part was drawn last (for tests: the controls in it are
    /// visible and clickable only inside this rectangle).
    pub view: Option<egui::Rect>,
    /// The whole sidebar (the scrolled part and the bottom bar).
    pub rect: Option<egui::Rect>,
    /// The body selected in the tree or in the 3D view, by name (a body drawn again, as the
    /// plate is, gets other numbers: the name stays).
    pub selected: Option<String>,
    /// What the view's selection was when the sidebar last set or read it.
    seen: Option<crate::docs::Sel>,
    /// The info card's numbers for the parts they were worked out for: (id, revision) of each.
    info: Option<(Vec<(u32, u64)>, BodyInfo)>,
}

/// What the info card says about a body.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyInfo {
    pub name: String,
    /// The extent in x, y, z (mm).
    pub size: [f64; 3],
    /// The volume (mm3), from the closed mesh.
    pub volume: f64,
    pub triangles: usize,
}

/// The size, volume and triangles of a body from its mesh (the volume is the sum of the signed
/// tetrahedra over the origin, exact for a closed mesh wound outwards).
pub fn body_info(b: &sf_viewport::Body) -> BodyInfo {
    parts_info(&b.name, &[b])
}

/// The same for a body drawn in several parts (a body cut into colour regions is drawn as
/// "Solid1", "Solid1 - Region 1", ...): the size is the whole's, the volume and the triangles
/// are summed.
pub fn parts_info(name: &str, parts: &[&sf_viewport::Body]) -> BodyInfo {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut vol = 0.0;
    let mut triangles = 0;
    for b in parts {
        for f in b.faces.iter().flatten() {
            let p = &f.positions;
            for n in p.as_chunks::<3>().0 {
                for k in 0..3 {
                    lo[k] = lo[k].min(n[k]);
                    hi[k] = hi[k].max(n[k]);
                }
            }
            for t in f.indices.as_chunks::<3>().0 {
                let at = |i: u32| {
                    let i = i as usize * 3;
                    [p[i], p[i + 1], p[i + 2]]
                };
                let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
                vol += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]);
                triangles += 1;
            }
        }
    }
    let size = if triangles == 0 {
        [0.0; 3]
    } else {
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
    };
    BodyInfo {
        name: name.to_owned(),
        size,
        volume: (vol / 6.0).abs(),
        triangles,
    }
}

/// The info card's lines, as the card shows them.
pub fn info_lines(i: &BodyInfo) -> [String; 3] {
    [
        format!(
            "Size {} x {} x {} mm",
            nice(i.size[0]),
            nice(i.size[1]),
            nice(i.size[2])
        ),
        format!("Volume {} mm3", nice(i.volume)),
        format!("Triangles {}", i.triangles),
    ]
}

/// A short word for the bottom bar: the check's headline in one or two words.
fn check_short(c: &Value) -> &'static str {
    match check_headline(c).0 {
        t if t.starts_with("Ready") => "Ready",
        t if t.starts_with("Needs") => "Needs attention",
        _ => "Stopped",
    }
}

fn square(ui: &mut egui::Ui, hex: &str, size: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().rect_filled(r, 2.0, colour32(hex));
}

impl Shell {
    /// Whether the sidebar is shown: the Print tab is in front and a part is open.
    pub fn print_sidebar_wanted(&self) -> bool {
        self.on_print_tab() && self.print_part().is_some()
    }

    /// Bring a section into view (opened if it was shut), and for "Settings" a tab to the front.
    /// What the ribbon buttons of the Print tab do.
    pub fn print_focus(&mut self, section: &'static str, tab: Option<&str>) {
        // (Layers and Plates have no section: the layer controls are in the right-hand panel)
        if matches!(section, "Layers" | "Plates") {
            return;
        }
        self.settings_sections.print_set_open(section, true);
        if let Some(t) = tab {
            self.settings_sections.print_set_tab(t);
        }
        self.print.side.focus = Some(section);
    }

    /// The sidebar: the sections in a scrolled part, the bottom bar under it.
    pub fn print_sidebar_ui(&mut self, ui: &mut egui::Ui) {
        crate::printright::roomier(ui);
        let mut send: Send = Vec::new();
        let mut export = false;
        let mut check = false;
        self.print.side.rect = Some(ui.max_rect());
        // the bottom bar first, so the scrolled part gets what is left
        egui::Panel::bottom("print_sidebar_bottom").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, true, "Check", "Check", "print:Print Check") {
                    check = true;
                }
                let b = ui.add(
                    egui::Button::new(
                        RichText::new("Export 3MF")
                            .strong()
                            .color(crate::theme::tokens_of(ui).text_on_accent),
                    )
                    .fill(crate::theme::tokens_of(ui).accent),
                );
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Export 3MF from the sidebar")
                });
                if crate::tips::on(b, "print:Export 3MF", "Export 3MF", None).clicked() {
                    export = true;
                }
                if let Some(c) = &self.print.check {
                    let (_, colour) = check_headline_with(c, &crate::theme::tokens_of(ui));
                    ui.label(RichText::new(check_short(c)).strong().color(colour));
                }
            });
        });
        // (scrolls in both directions: a vertical-only scroll area takes the width of its widest
        // content, and an item that cannot wrap, a drop-down in a row, would widen the panel;
        // the rows wrap at the width of the panel, and what still does not fit, in a very
        // narrow window, is reached by scrolling sideways)
        let wrap_at = (ui.available_width() - 6.0).max(60.0);
        let out = egui::ScrollArea::both()
            .id_salt("print sidebar")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(wrap_at);
                if let Some(e) = self.print.error.clone() {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                }
                for name in PRINT_SECTIONS {
                    self.print_side_section(ui, name, &mut send);
                }
            });
        self.print.side.view = Some(out.inner_rect);
        for (name, args) in send {
            self.print_send(name, args);
        }
        if check {
            // the result is on the Check tab: bring it to the front
            self.print_focus("Settings", Some("Check"));
            self.print_send("print.check", json!({}));
        }
        if export {
            self.ask_file(crate::files::Purpose::ExportPrint);
        }
    }

    /// One section: a header that opens and closes it (remembered in the settings file) and
    /// its contents.
    fn print_side_section(&mut self, ui: &mut egui::Ui, name: &'static str, send: &mut Send) {
        let focus = self.print.side.focus == Some(name);
        if focus {
            self.settings_sections.print_set_open(name, true);
        }
        let open = self.settings_sections.print_is_open(name);
        let r = egui::CollapsingHeader::new(RichText::new(name).strong())
            .id_salt(("print-section", name))
            .open(Some(open))
            .show(ui, |ui| match name {
                "Printer" => self.print_side_printer(ui, send),
                "Filaments" => self.print_side_filaments(ui, send),
                "Objects" => self.print_side_objects(ui, send),
                _ => self.print_side_settings(ui, send),
            });
        if r.header_response.clicked() {
            self.settings_sections.print_set_open(name, !open);
        }
        if focus {
            r.header_response.scroll_to_me(Some(egui::Align::TOP));
            self.print.side.focus = None;
        }
    }

    // ------------------------------------------------------------------ Printer

    fn print_side_printer(&mut self, ui: &mut egui::Ui, send: &mut Send) {
        ui.label(
            RichText::new(
                "Not a slicer: place, turn and colour the bodies, check them, and export a 3MF for your slicer.",
            )
            .weak()
            .small(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Plate (mm)");
            for (k, what) in ["Plate width", "Plate depth", "Plate height"]
                .iter()
                .enumerate()
            {
                let r = ui.add(
                    egui::DragValue::new(&mut self.print.plate[k])
                        .range(1.0..=10_000.0)
                        .speed(1.0),
                );
                r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, *what));
            }
            if button(ui, true, "Apply", "Apply plate", "print:Apply plate") {
                let p = self.print.plate;
                send.push((
                    "print.set_plate",
                    json!({"width": p[0], "depth": p[1], "height": p[2],
                        "shape": self.print.bed.shape, "front": self.print.bed.front}),
                ));
            }
        });
        let Some(st) = self.print.state.clone() else {
            crate::theme::panel::empty(ui, "Reading the part...");
            return;
        };
        self.print_bed_section(ui, &st["plate"].clone(), send);
        self.print_show_on_plate_box(ui, send);
        // who the exported file says wrote it
        let now = st["writer"].as_str().unwrap_or("bambu_studio").to_owned();
        let mut want = now.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label("File written as");
            let combo = egui::ComboBox::from_id_salt("print writer")
                .selected_text(writer_label(&now))
                .width(120.0)
                .show_ui(ui, |ui| {
                    for (word, label) in WRITERS {
                        ui.selectable_value(&mut want, word.to_owned(), label);
                    }
                });
            combo
                .response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "File written as"));
            crate::tips::on(
                combo.response,
                "print:File written as",
                "File written as",
                None,
            );
        });
        ui.label(RichText::new(writer_note(&now)).weak().small());
        if want != now {
            send.push(("print.set_options", json!({"writer": want})));
        }
    }

    // ------------------------------------------------------------------ Filaments

    fn print_side_filaments(&mut self, ui: &mut egui::Ui, send: &mut Send) {
        let Some(st) = self.print.state.clone() else {
            crate::theme::panel::empty(ui, "Reading the part...");
            return;
        };
        ui.label(
            RichText::new("Filament slots (display colour only)")
                .weak()
                .small(),
        );
        for f in st["filaments"].as_array().into_iter().flatten() {
            let slot = f["slot"].as_u64().unwrap_or(1);
            let hex = f["colour"].as_str().unwrap_or("#D9D9D9").to_owned();
            ui.horizontal_wrapped(|ui| {
                square(ui, &hex, 12.0);
                let mut pick = hex.clone();
                let combo = egui::ComboBox::from_id_salt(("print colour", slot))
                    .selected_text(slot_label(slot, f["name"].as_str().unwrap_or(""), &hex))
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for (n, h) in COLOURS {
                            ui.selectable_value(&mut pick, h.to_owned(), n);
                        }
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::ComboBox,
                        true,
                        format!("Colour of slot {slot}"),
                    )
                });
                crate::tips::on(combo.response, "print:Slot colour", "Slot colour", None);
                if !pick.eq_ignore_ascii_case(&hex) {
                    send.push(("print.set_colour", json!({"slot": slot, "colour": pick})));
                }
            });
        }
    }

    // ------------------------------------------------------------------ Objects

    /// The tree: Plate 1 and its bodies. HOOK (several plates): "Plate 1" is the only plate
    /// for now; a change that adds plates lists them here, each with its bodies.
    fn print_side_objects(&mut self, ui: &mut egui::Ui, send: &mut Send) {
        let Some(st) = self.print.state.clone() else {
            crate::theme::panel::empty(ui, "Reading the part...");
            return;
        };
        let bodies = st["bodies"].as_array().cloned().unwrap_or_default();
        ui.label(RichText::new("Plate 1").strong());
        if bodies.is_empty() {
            crate::theme::panel::empty(ui, "The part has no bodies yet.");
        }
        let supports = self.print.support.supports();
        let regions: Vec<Value> = self
            .print
            .colour
            .regions
            .as_ref()
            .and_then(|r| r["regions"].as_array().cloned())
            .or_else(|| st["regions"].as_array().cloned())
            .unwrap_or_default();
        for b in &bodies {
            self.print_side_body(ui, &st, b, &supports, &regions, send);
        }
    }

    /// The id of the drawn body of that name, if there is one.
    fn print_side_body_id(&self, name: &str) -> Option<u32> {
        self.docs
            .get(self.active)?
            .bodies
            .iter()
            .find(|b| b.name == name)
            .map(|b| b.id)
    }

    /// Select a body (by name) in the tree and in the 3D view, or let go (`None`).
    pub fn print_side_select(&mut self, name: Option<String>) {
        let pick = name
            .as_deref()
            .and_then(|n| self.print_side_body_id(n))
            .map(|id| (id, None));
        if let Some(d) = self.docs.get_mut(self.active) {
            d.select(pick);
            self.print.side.seen = d.selected;
        }
        self.print.side.selected = name;
    }

    /// Every frame: the tree and the 3D view select the same body. A body clicked (or let go
    /// of, by Esc) in the 3D view is the tree's selection; when the plate was drawn again and the
    /// bodies got other numbers, the view's selection is moved to the new number of the same
    /// body.
    pub fn print_side_sync_selection(&mut self) {
        let Some(d) = self.docs.get(self.active) else {
            return;
        };
        let now = d.selected;
        if now != self.print.side.seen {
            // changed in the view: the body whose name (or whose part's name) it is
            let names: Vec<String> = self
                .print
                .state
                .as_ref()
                .and_then(|s| s["bodies"].as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|b| b["body"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let drawn = now.and_then(|(id, _)| d.body(id)).map(|b| b.name.clone());
            self.print.side.selected = drawn.and_then(|n| {
                names
                    .iter()
                    .find(|b| **b == n || n.starts_with(&format!("{b} - ")))
                    .cloned()
            });
            self.print.side.seen = now;
        } else if let Some(name) = self.print.side.selected.clone() {
            let want = self.print_side_body_id(&name);
            if want.is_some() && want != now.map(|(id, _)| id) {
                let pick = want.map(|id| (id, None));
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.select(pick);
                    self.print.side.seen = d.selected;
                }
            }
        }
    }

    fn print_side_body(
        &mut self,
        ui: &mut egui::Ui,
        st: &Value,
        b: &Value,
        supports: &[Value],
        regions: &[Value],
        send: &mut Send,
    ) {
        let name = b["body"].as_str().unwrap_or("").to_owned();
        let colour = b["colour"].as_str().unwrap_or("#D9D9D9").to_owned();
        let selected = self.print.side.selected.as_deref() == Some(name.as_str());
        ui.horizontal_wrapped(|ui| {
            let mut on = b["include"] != json!(false);
            let c = crate::theme::paint::checkbox(ui, &mut on, "");
            c.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    on,
                    format!("{name} on the plate"),
                )
            });
            if crate::tips::on(c, "print:On plate", "On plate", None).changed() {
                send.push(("print.place", json!({"body": name, "include": on})));
            }
            square(ui, &colour, 10.0);
            // (drawn as the Model tree's rows: the raised fill and the accent mark when chosen;
            // not cut short, so a long name still wraps to the next line)
            let t = crate::theme::tokens_of(ui);
            let mut row = egui::Button::selectable(selected, &name);
            if selected {
                row = row.fill(t.raised);
            }
            let r = ui.add(row);
            if selected {
                crate::theme::paint::accent_mark(ui.painter(), r.rect, &t);
            }
            r.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name.clone())
            });
            if crate::tips::on(r, "print:Object row", "Object", None).clicked() {
                self.print_side_select(if selected { None } else { Some(name.clone()) });
            }
            // sculpt or CAD: what is printed
            let sculpt = b["shape"] == json!("sculpt");
            let word = if sculpt { "Sculpt" } else { "CAD" };
            let l = ui.label(RichText::new(word).weak().small());
            l.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Label, true, format!("Shape of {name}: {word}"))
            });
        });
        ui.indent(("print object", &name), |ui| {
            ui.horizontal_wrapped(|ui| {
                let slot = b["slot"].as_u64().unwrap_or(1) as u32;
                let mut pick = slot;
                let combo = egui::ComboBox::from_id_salt(("print slot", &name))
                    .selected_text(format!("{slot}"))
                    .width(44.0)
                    .show_ui(ui, |ui| {
                        for k in 1..=SLOTS {
                            ui.selectable_value(&mut pick, k, format!("Slot {k}"));
                        }
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, format!("Slot of {name}"))
                });
                crate::tips::on(combo.response, "print:Slot", "Slot", None);
                if pick != slot {
                    send.push(("print.set_colour", json!({"body": name, "slot": pick})));
                }
                let role = b["role"].as_str().unwrap_or("model").to_owned();
                let mut want = role.clone();
                let combo = egui::ComboBox::from_id_salt(("print role", &name))
                    .selected_text(if role == "support" {
                        "Support"
                    } else {
                        "Model"
                    })
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut want, "model".to_owned(), "Model");
                        ui.selectable_value(&mut want, "support".to_owned(), "Support");
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, format!("Role of {name}"))
                });
                crate::tips::on(combo.response, "print:Role", "Role", None);
                if want != role {
                    send.push(("print.set_role", json!({"body": name, "role": want})));
                }
            });
            // the supports (a brim is one of them) under this body
            for x in supports.iter().filter(|x| x["body"] == json!(name)) {
                self.print_side_support_row(ui, x, send);
            }
            // rafts that are on
            for r in st["rafts"].as_array().into_iter().flatten() {
                if r["body"] != json!(name) || r["enabled"] != json!(true) {
                    continue;
                }
                let kind = r["type"].as_str().unwrap_or("").to_owned();
                let shown = if kind == "velcro" {
                    "Velcro raft"
                } else {
                    "Anti-warp raft"
                };
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(shown);
                    l.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Label, true, format!("{shown} of {name}"))
                    });
                    if button(
                        ui,
                        true,
                        "Remove",
                        &format!("Remove {shown} of {name}"),
                        "print:Remove raft",
                    ) {
                        send.push(("print.raft", json!({"body": name, "enabled": false})));
                    }
                });
            }
            // colour regions
            for r in regions.iter().filter(|r| r["body"] == json!(name)) {
                self.print_region_row(ui, r, send);
            }
            // cavities that are on
            for c in st["cavities"].as_array().into_iter().flatten() {
                if c["body"] != json!(name) || c["enabled"] != json!(true) {
                    continue;
                }
                let kind = c["type"].as_str().unwrap_or("").to_owned();
                let shown = crate::printsupport::CAVITY_SWITCHES
                    .iter()
                    .find(|x| x.3 == kind)
                    .map_or("Cavity", |x| x.1);
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label(format!("{shown} (cavity)"));
                    l.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Label,
                            true,
                            format!("{shown} cavity of {name}"),
                        )
                    });
                    if button(
                        ui,
                        true,
                        "Remove",
                        &format!("Remove {shown} cavity of {name}"),
                        "print:Remove cavity",
                    ) {
                        send.push(("print.cavity_remove", json!({"body": name, "type": kind})));
                    }
                });
            }
        });
    }

    /// A support in the tree: include box, the row (select it; the same support is selected in
    /// the 3D view), zero gap, Remove.
    fn print_side_support_row(&mut self, ui: &mut egui::Ui, x: &Value, send: &mut Send) {
        use crate::printsupport::{is_flat, support_line};
        let id = x["id"].as_u64().unwrap_or(0) as u32;
        let mut redraw = false;
        ui.horizontal_wrapped(|ui| {
            let mut inc = x["include"] != json!(false);
            let c = crate::theme::paint::checkbox(ui, &mut inc, "");
            c.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    inc,
                    format!("Include support {id}"),
                )
            });
            if crate::tips::on(c, "print:Include support", "Include", None).changed() {
                send.push(("print.support_set", json!({"id": id, "include": inc})));
            }
            let line = support_line(x);
            let sel = self.print.support.selected == Some(id);
            let r = ui.add(egui::Button::selectable(sel, &line));
            r.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, sel, line.clone())
            });
            if crate::tips::on(r, "print:Support row", "Support", None).clicked() {
                self.print.support.selected = if sel { None } else { Some(id) };
                redraw = true;
            }
            // zero gap for this support alone (a flat kind has no contact layers)
            let flat = is_flat(x["type"].as_str().unwrap_or(""));
            let mut zero = x["zero_gap"] == json!(true);
            let z = crate::theme::paint::check_enabled(
                ui,
                !flat,
                egui::Checkbox::new(&mut zero, "Zero gap"),
            );
            z.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    !flat,
                    zero,
                    format!("Zero gap of support {id}"),
                )
            });
            let why = flat.then_some(
                "A mouse ear, brim or sprue ear lies beside the model: it has no contact layers",
            );
            if crate::tips::on(z, "print:Zero-gap support", "Zero gap", why).changed() {
                send.push(("print.support_set", json!({"id": id, "interface": zero})));
            }
            if button(
                ui,
                true,
                "Remove",
                &format!("Remove support {id}"),
                "print:Remove support",
            ) {
                send.push(("print.support_remove", json!({"id": id})));
            }
        });
        if redraw {
            self.print_support_draw();
        }
    }

    // ------------------------------------------------------------------ Settings

    fn print_side_settings(&mut self, ui: &mut egui::Ui, send: &mut Send) {
        let tab = self.settings_sections.print_tab();
        ui.horizontal_wrapped(|ui| {
            for t in PRINT_TABS {
                let on = t == tab;
                let b = ui.add(egui::Button::selectable(on, t));
                // (a name of its own: "Check" is also the button at the bottom)
                b.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        on,
                        format!("{t} settings tab"),
                    )
                });
                if crate::tips::on(b, &format!("print:Tab {t}"), t, None).clicked() {
                    self.settings_sections.print_set_tab(t);
                }
            }
        });
        ui.separator();
        match self.settings_sections.print_tab() {
            "Placement" => self.print_side_placement(ui, send),
            "Support" => self.print_support_tab(ui, send),
            "Colour" => {
                if let Some(st) = self.print.state.clone() {
                    self.print_colour_section(ui, &st, send);
                } else {
                    crate::theme::panel::empty(ui, "Reading the part...");
                }
            }
            _ => self.print_side_check(ui),
        }
    }

    /// Placement: where each body stands, turns, lay flat (on the ribbon), the sculpt shape.
    fn print_side_placement(&mut self, ui: &mut egui::Ui, send: &mut Send) {
        let Some(st) = self.print.state.clone() else {
            crate::theme::panel::empty(ui, "Reading the part...");
            return;
        };
        let bodies = st["bodies"].as_array().cloned().unwrap_or_default();
        if bodies.is_empty() {
            crate::theme::panel::empty(ui, "The part has no bodies yet.");
        }
        for b in &bodies {
            let name = b["body"].as_str().unwrap_or("").to_owned();
            ui.label(RichText::new(name.as_str()).strong());
            ui.horizontal_wrapped(|ui| {
                ui.label("Place x, y (mm)");
                let at = self.print.at.entry(name.clone()).or_insert([0.0, 0.0]);
                for (k, axis) in ["x", "y"].iter().enumerate() {
                    let r = ui.add(egui::DragValue::new(&mut at[k]).speed(1.0));
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::DragValue,
                            true,
                            format!("Place {axis} of {name}"),
                        )
                    });
                }
                let at = *at;
                if button(ui, true, "Place", &format!("Place {name}"), "print:Place") {
                    send.push(("print.place", json!({"body": name, "at": at})));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Turn");
                for (text, key, r) in [
                    ("X+90", "print:Turn X", [90.0, 0.0, 0.0]),
                    ("Y+90", "print:Turn Y", [0.0, 90.0, 0.0]),
                    ("Z+90", "print:Turn Z", [0.0, 0.0, 90.0]),
                ] {
                    if button(ui, true, text, &format!("Turn {name} {text}"), key) {
                        send.push(("print.orient", json!({"body": name, "rotate": r})));
                    }
                }
                if button(
                    ui,
                    true,
                    "Reset",
                    &format!("Reset turn of {name}"),
                    "print:Reset turn",
                ) {
                    send.push(("print.orient", json!({"body": name, "reset": true})));
                }
            });
            // where it stands now, and which shape is printed
            if b.get("footprint").is_some() {
                let f = &b["footprint"];
                ui.label(
                    RichText::new(format!(
                        "Stands at x {} to {}, y {} to {}, {} mm high",
                        nice(num(&f["min"][0])),
                        nice(num(&f["max"][0])),
                        nice(num(&f["min"][1])),
                        nice(num(&f["max"][1])),
                        nice(num(&b["height"])),
                    ))
                    .weak(),
                );
            } else {
                ui.label(RichText::new("Left off the plate").weak());
            }
            // a body with a sculpt can be printed as its sculpted shape
            let has = b["has_sculpt"] == json!(true);
            let mut use_it = b["use_sculpt"] != json!(false);
            let c = crate::theme::paint::check_enabled(
                ui,
                has,
                egui::Checkbox::new(&mut use_it, "Use sculpt shape"),
            );
            let enabled = c.enabled();
            c.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    enabled,
                    use_it,
                    format!("Use sculpt shape of {name}"),
                )
            });
            if crate::tips::on(c, "print:Use sculpt shape", "Use sculpt shape", None).changed()
                && has
            {
                send.push((
                    "print.set_sculpt",
                    json!({"body": name, "use_sculpt": use_it}),
                ));
            }
            ui.add_space(crate::theme::space::SM);
        }
        ui.label(
            RichText::new("Lay Flat (on the tab): select a flat face in the 3D view first.")
                .weak()
                .small(),
        );
    }

    /// Check: the print check's headline, issues, notes and numbers.
    fn print_side_check(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.print.check.clone() else {
            ui.label(
                RichText::new("Press Check below to look at the bodies as they stand.").weak(),
            );
            return;
        };
        let (text, colour) = check_headline_with(&c, &crate::theme::tokens_of(ui));
        let l = ui.label(RichText::new(text).strong().color(colour));
        l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
        for i in c["issues"].as_array().into_iter().flatten() {
            ui.label(RichText::new(i.as_str().unwrap_or("")).color(colour));
        }
        for i in c["attention"].as_array().into_iter().flatten() {
            ui.label(RichText::new(i.as_str().unwrap_or("")).color(ui.visuals().warn_fg_color));
        }
        let sup = &c["supports"];
        if sup["count"].as_u64().unwrap_or(0) > 0 {
            let touching = sup["touching"].as_array().map_or(0, Vec::len);
            let line = format!(
                "Supports: {} of {} made, {touching} pair(s) touching, reach {} mm",
                sup["made"].as_u64().unwrap_or(0),
                sup["count"].as_u64().unwrap_or(0),
                nice(num(&sup["reach_mm"]))
            );
            let l = ui.label(&line);
            l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, line.clone()));
        }
        for b in c["bodies"].as_array().into_iter().flatten() {
            let name = b["body"].as_str().unwrap_or("");
            let wall = match b["wall_thickness"]["min_mm"].as_f64() {
                Some(w) => format!("thinnest wall {} mm", nice(w)),
                None => "wall not measured".to_owned(),
            };
            // with supports: how much of the overhang they reach
            let held = match b["overhang"]["supported_mm2"].as_f64() {
                Some(h) => format!(
                    " ({} held by supports, {} not reached)",
                    nice(h),
                    nice(num(&b["overhang"]["unsupported_mm2"]))
                ),
                None => String::new(),
            };
            ui.label(format!(
                "{name}: overhang {} mm2{held}, {wall}",
                nice(num(&b["overhang"]["area_mm2"])),
            ));
            for n in b["notes"].as_array().into_iter().flatten() {
                ui.label(RichText::new(n.as_str().unwrap_or("")).weak());
            }
        }
    }

    // ------------------------------------------------------------------ the info card

    /// The small card at the lower right of the 3D view: name, size, volume and triangles of
    /// the selected body.
    pub fn print_info_card(&mut self, ctx: &egui::Context, view: egui::Rect, i: usize) {
        if i != self.active || !self.print_sidebar_wanted() {
            return;
        }
        let Some(d) = self.docs.get(i) else {
            return;
        };
        let Some(name) = self.print.side.selected.clone() else {
            return;
        };
        // a body cut into colour regions is drawn in parts: they are one body here
        let prefix = format!("{name} - ");
        let parts: Vec<&sf_viewport::Body> = d
            .bodies
            .iter()
            .filter(|x| x.id < 0x7000_0000 && (x.name == name || x.name.starts_with(&prefix)))
            .collect();
        if parts.is_empty() {
            return;
        }
        let key: Vec<(u32, u64)> = parts.iter().map(|x| (x.id, x.revision)).collect();
        let info = match &self.print.side.info {
            Some((k, info)) if *k == key && info.name == name => info.clone(),
            _ => {
                let info = parts_info(&name, &parts);
                self.print.side.info = Some((key, info.clone()));
                info
            }
        };
        let lines = info_lines(&info);
        egui::Area::new(egui::Id::new("print_info_card"))
            .order(crate::printplates::OVERLAY_ORDER)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(view.right_bottom() - egui::vec2(10.0, 10.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(RichText::new(info.name.as_str()).strong());
                    for l in &lines {
                        let r = ui.label(l);
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, l.clone()));
                    }
                });
            });
    }
}

/// What a filament slot is called in the list: the name it was given (`print.set_colour` with a
/// `name`), else the name of its colour when that is one of the list's, else the colour itself.
pub fn slot_label(slot: u64, name: &str, hex: &str) -> String {
    let name = name.trim();
    let default = format!("Filament {slot}");
    if !name.is_empty() && !name.eq_ignore_ascii_case(&default) {
        return format!("{slot}: {name}");
    }
    let colour = colour_name(hex);
    if colour.starts_with('#') {
        format!("{slot}: {default} ({colour})")
    } else {
        format!("{slot}: {colour}")
    }
}

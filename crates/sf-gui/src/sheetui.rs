//! The flat pattern of a sheet-metal part: a window with the bend table, the size and weight of the
//! blank, a button that writes the pattern as a DXF for cutting, and a switch that shows the part
//! in the 3D view as the flat blank or folded as it is. The numbers come from the session
//! (`sheetmetal.flat_pattern`, the command an agent gives); the window works out nothing itself
//! except the flat plate it shows.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_viewport::Body;

use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "sheet_unfold_window";

/// What the flat blank is called in the view, and the number it has among the bodies.
const FLAT_ID: u32 = 90_001;
const FLAT_COLOUR: [u8; 3] = [150, 175, 200];

#[derive(Default)]
pub struct SheetUi {
    pub open: bool,
    /// The document the pattern is of, and the picture of the session it was asked at.
    pub asked: Option<(String, u64)>,
    /// What `sheetmetal.flat_pattern` answered.
    pub pattern: Option<Value>,
    /// What went wrong, in words.
    pub error: Option<String>,
    /// The part is shown flat in the view.
    pub unfolded: bool,
    /// The flat blank is the preview of this document, and the preview's number then.
    pub shown: Option<(String, u64)>,
    /// Where the flat pattern was last written.
    pub saved: Option<String>,
    /// How many patterns have come back, for tests.
    pub answers: u64,
    /// How many bend lines the last frame drew over the flat blank (for tests).
    pub bend_lines_drawn: std::sync::atomic::AtomicUsize,
    /// The window of the sheet styles.
    pub styles: crate::sheetstyleui::StyleWin,
    /// The rows of the bend deduction table (what `sheetmetal.deduction_list` answered).
    pub deductions: Vec<Value>,
    /// The fields of a new row as typed: inner radius (blank: the sheet's), angle, deduction.
    pub deduction_text: [String; 3],
    revision: u64,
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// A number as a person reads it: two decimals at most, no trailing zeros.
pub fn nice(x: f64) -> String {
    let t = format!("{x:.2}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".to_owned()
    } else {
        t.to_owned()
    }
}

/// The weight as a person reads it: grams below a kilogram.
pub fn weight_text(kg: f64) -> String {
    if kg < 1.0 {
        format!("{} g", nice(kg * 1000.0))
    } else {
        format!("{} kg", nice(kg))
    }
}

/// The flat blank as a plate of the sheet's thickness, to show in the view.
fn flat_body(p: &Value, revision: u64) -> Option<Body> {
    sf_kernel::init();
    let plate = sf_part::flat_blank::blank_of(p).ok()?;
    Body::from_shape(FLAT_ID, "Flat pattern", FLAT_COLOUR, revision, &plate).ok()
}

/// What the flat pattern leaves out, in the window: a DXF saved from it is short of these.
fn notes_ui(ui: &mut egui::Ui, p: &Value) {
    let notes: Vec<&str> = p["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["text"].as_str())
        .collect();
    if notes.is_empty() {
        return;
    }
    let colour = crate::theme::tokens_of(ui).warning;
    ui.add_space(6.0);
    ui.label(RichText::new("Check before cutting").strong().color(colour));
    egui::ScrollArea::vertical()
        .id_salt("sheet_flat_notes")
        .max_height(110.0)
        .show(ui, |ui| {
            for n in notes {
                ui.add(egui::Label::new(RichText::new(n).color(colour)).wrap());
            }
        });
}

impl Shell {
    /// The Unfold button: open the window and ask the session for the pattern.
    pub fn sheet_unfold_open(&mut self) {
        if self.command_target_part().is_err() {
            return;
        }
        self.sheet.open = true;
        self.sheet.saved = None;
        self.sheet_request();
        self.status = "Unfold: the flat pattern of the part".into();
    }

    fn sheet_request(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let (Some(id), gen_) = (doc.id.clone(), doc.scene_gen) else {
            return;
        };
        if let Some(l) = &self.live {
            l.command("sheetmetal.flat_pattern", json!({"doc": id}));
            l.command("sheetmetal.deduction_list", json!({"doc": id}));
            self.sheet.asked = Some((id, gen_));
        }
    }

    /// The session's answers to the commands of this window. `true`: nothing more to do with it.
    pub fn sheet_answered(&mut self, name: &str, result: &Value) -> bool {
        if self.styles_answered(name, result) {
            return true;
        }
        let ok = result["ok"] == json!(true);
        match name {
            "sheetmetal.flat_pattern" => {
                self.sheet.answers += 1;
                if ok {
                    self.sheet.pattern = Some(result["result"].clone());
                    self.sheet.error = None;
                } else {
                    self.sheet.pattern = None;
                    self.sheet.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The flat pattern could not be made.")
                            .to_owned(),
                    );
                    self.sheet.unfolded = false;
                }
                // the flat plate shown is of the old pattern: it is made again from the new
                self.sheet_unshow();
                true
            }
            "sheetmetal.deduction_list" => {
                if ok {
                    self.sheet.deductions = result["result"]["rows"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                }
                true
            }
            "sheetmetal.deduction_set" | "sheetmetal.deduction_remove" => {
                if ok {
                    self.sheet.error = None;
                    // the bends have new allowances: read the pattern and the table again
                    self.sheet_request();
                } else {
                    self.sheet.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The deduction table could not be changed.")
                            .to_owned(),
                    );
                }
                true
            }
            "sheetmetal.export_dxf" => {
                if ok {
                    self.sheet.saved = result["result"]["path"].as_str().map(str::to_owned);
                    self.sheet.error = None;
                } else if result["error"]["code"] != "file_exists" {
                    self.sheet.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The DXF could not be written.")
                            .to_owned(),
                    );
                }
                false
            }
            _ => false,
        }
    }

    /// Take the flat blank out of the view, if it is what the view shows.
    fn sheet_unshow(&mut self) {
        let Some((id, gen_)) = self.sheet.shown.take() else {
            return;
        };
        if let Some(d) = self
            .docs
            .iter_mut()
            .find(|d| d.id.as_deref() == Some(id.as_str()))
            && d.preview.is_some()
            && d.preview_gen == gen_
        {
            d.clear_preview();
        }
    }

    /// Fit the view to the flat blank, or to the part again.
    fn sheet_fit(&mut self, flat: bool) {
        let a = self.active;
        let aspect = self
            .viewport_rects
            .get(&a)
            .map_or(1.6, |r| f64::from(r.width() / r.height().max(1.0)));
        let bounds = if flat {
            self.sheet.pattern.as_ref().map(|p| {
                let z = num(&p["z"]);
                let t = num(&p["sheet"]["thickness"]);
                (
                    [num(&p["blank"]["min"][0]), num(&p["blank"]["min"][1]), z],
                    [
                        num(&p["blank"]["max"][0]),
                        num(&p["blank"]["max"][1]),
                        z + t,
                    ],
                )
            })
        } else {
            self.docs.get(a).and_then(|d| d.bounds)
        };
        if let (Some(b), Some(d)) = (bounds, self.docs.get_mut(a)) {
            d.camera.fit(b, aspect, 1.1);
            d.dirty = true;
        }
    }

    /// Keep the view as the switch says: the flat blank in place of the part, or the part.
    fn sheet_sync_view(&mut self) {
        let want = self.sheet.open && self.sheet.unfolded;
        if !want {
            self.sheet_unshow();
            return;
        }
        let Some(p) = self.sheet.pattern.clone() else {
            return;
        };
        let a = self.active;
        let Some(doc) = self.docs.get(a) else {
            return;
        };
        // a window that is making a feature shows its own preview: the flat blank waits
        if doc.preview.is_some() {
            return;
        }
        self.sheet.revision += 1;
        let Some(body) = flat_body(&p, self.sheet.revision) else {
            self.sheet.error = Some("The flat blank could not be drawn.".to_owned());
            self.sheet.unfolded = false;
            return;
        };
        let doc = &mut self.docs[a];
        doc.preview = Some(vec![body]);
        doc.preview_gen += 1;
        doc.dirty = true;
        if let Some(id) = doc.id.clone() {
            self.sheet.shown = Some((id, doc.preview_gen));
        }
    }

    /// The bend lines over the flat blank in the 3D view: a dashed line at each bend with its
    /// number, angle and direction, orange for a bend up and blue for a bend down.
    pub fn sheet_overlay(&mut self, ui: &egui::Ui, view: egui::Rect, i: usize) {
        self.sheet
            .bend_lines_drawn
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let Some(doc) = self.docs.get(i) else { return };
        let ours = self.sheet.shown.as_ref().is_some_and(|(id, gen_)| {
            doc.id.as_deref() == Some(id.as_str())
                && doc.preview.is_some()
                && doc.preview_gen == *gen_
        });
        if !(self.sheet.open && self.sheet.unfolded && ours) {
            return;
        }
        let Some(p) = &self.sheet.pattern else { return };
        // on the top face of the blank, so that the line is not inside the plate
        let z = num(&p["z"]) + num(&p["sheet"]["thickness"]);
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let painter = ui.painter_at(view);
        let at = |x: f64, y: f64| {
            doc.camera
                .project([x, y, z], w, h)
                .map(|(sx, sy, _)| egui::pos2(view.min.x + sx as f32, view.min.y + sy as f32))
        };
        let mut drawn = 0;
        for b in p["bend_lines"].as_array().into_iter().flatten() {
            let (Some(a), Some(c)) = (
                at(num(&b["from"][0]), num(&b["from"][1])),
                at(num(&b["to"][0]), num(&b["to"][1])),
            ) else {
                continue;
            };
            let down = b["direction"].as_str() == Some("down");
            let colour = if down {
                crate::theme::tokens_of(ui).info
            } else {
                crate::theme::tokens_of(ui).accent
            };
            painter.extend(egui::Shape::dashed_line(
                &[a, c],
                egui::Stroke::new(2.0, colour),
                8.0,
                5.0,
            ));
            painter.text(
                a.lerp(c, 0.5) + egui::vec2(0.0, -8.0),
                egui::Align2::CENTER_BOTTOM,
                format!(
                    "B{} {}\u{b0} {}",
                    b["bend"].as_u64().unwrap_or(0),
                    nice(num(&b["angle"])),
                    b["direction"].as_str().unwrap_or("up")
                ),
                egui::FontId::proportional(12.0),
                colour,
            );
            drawn += 1;
        }
        self.sheet
            .bend_lines_drawn
            .store(drawn, std::sync::atomic::Ordering::Relaxed);
    }

    /// The window: the bend table, the blank, DXF, and the switch.
    pub fn sheet_ui(&mut self, ctx: &egui::Context) {
        if !self.sheet.open {
            self.sheet_unshow();
            return;
        }
        // it is a window of parts: over an assembly or a drawing it waits, and is back when a
        // part is in front again
        if !self.unfold_in_front() {
            return;
        }
        // the part changed under the window (another feature, an undo, another tab): ask again
        let now = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
        if now.is_some() && now != self.sheet.asked {
            self.sheet_request();
        }
        let mut close = false;
        let mut toggle = false;
        let mut save = false;
        let mut deduction: Option<(&'static str, Value)> = None;
        let doc_id = self.docs.get(self.active).and_then(|d| d.id.clone());
        let unit = self
            .docs
            .get(self.active)
            .map(|d| d.units)
            .unwrap_or_default();
        self.at_view_bottom_right(egui::Window::new("Flat pattern"))
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(420.0);
                if let Some(p) = &self.sheet.pattern {
                    summary_ui(ui, p, unit);
                    ui.add_space(6.0);
                    bend_table_ui(ui, p);
                    notes_ui(ui, p);
                } else if self.sheet.error.is_none() {
                    ui.label("Reading the part...");
                }
                deductions_ui(
                    ui,
                    &self.sheet.deductions,
                    &mut self.sheet.deduction_text,
                    &doc_id,
                    &mut deduction,
                );
                if let Some(e) = &self.sheet.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                }
                if let Some(path) = &self.sheet.saved {
                    ui.label(RichText::new(format!("Saved as {path}")).weak());
                }
                ui.add_space(6.0);
                let has = self.sheet.pattern.is_some();
                ui.horizontal(|ui| {
                    let (label, key) = if self.sheet.unfolded {
                        ("Show folded", "sheet:Show folded")
                    } else {
                        ("Show unfolded", "sheet:Show unfolded")
                    };
                    let b = ui.add_enabled(has, egui::Button::new(label));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, has, label));
                    if crate::tips::on(b, key, label, None).clicked() {
                        toggle = true;
                    }
                    let b = ui.add_enabled(has, egui::Button::new("Save DXF"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, has, "Save DXF"));
                    if crate::tips::on(b, "sheet:Save DXF", "Save DXF", None).clicked() {
                        save = true;
                    }
                    let b = ui.button("Close");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close"));
                    if crate::tips::on(b, "sheet:Close", "Close", None).clicked() {
                        close = true;
                    }
                });
            });
        if toggle {
            self.sheet.unfolded = !self.sheet.unfolded;
            self.sheet_unshow();
            self.sheet_sync_view();
            let flat = self.sheet.unfolded;
            self.sheet_fit(flat);
        } else if self.sheet.unfolded {
            // a window that made a feature took the view for its preview, and let it go again:
            // the blank is not in the view then, and is drawn again (also when a new pattern came)
            let ours = self.sheet.shown.as_ref().is_some_and(|(id, gen_)| {
                self.docs.iter().any(|d| {
                    d.id.as_deref() == Some(id.as_str())
                        && d.preview.is_some()
                        && d.preview_gen == *gen_
                })
            });
            if !ours {
                self.sheet.shown = None;
                self.sheet_sync_view();
            }
        }
        if let Some((name, args)) = deduction {
            match &self.live {
                Some(l) => l.command(name, args),
                None => self.sheet.error = Some("The session is not running.".to_owned()),
            }
        }
        if save {
            self.ask_file(crate::files::Purpose::ExportFlat);
        }
        if close {
            self.sheet_close();
        }
    }

    /// Close the window (its Close button, Esc): the part is shown folded again.
    pub fn sheet_close(&mut self) {
        self.sheet.open = false;
        if self.sheet.unfolded {
            self.sheet.unfolded = false;
            self.sheet_unshow();
            self.sheet_fit(false);
        }
    }

    /// Whether the window is drawn (it is not over an assembly or a drawing).
    pub fn unfold_in_front(&self) -> bool {
        !self.home
            && self.docs.get(self.active).is_some_and(|d| {
                d.session_kind
                    .is_none_or(|k| k == sf_core::model::DocKind::Part)
            })
    }
}

fn summary_ui(ui: &mut egui::Ui, p: &Value, unit: sf_core::units::LengthUnit) {
    // in the document's unit: millimetres as before (two decimals), inches with four
    let l = |mm: f64| match unit {
        sf_core::units::LengthUnit::Mm => nice(mm),
        u => sf_core::units::plain_number(u.from_mm(mm), u),
    };
    let sym = unit.symbol();
    let s = &p["sheet"];
    let material = s["material"].as_str().filter(|m| !m.is_empty());
    ui.label(format!(
        "Sheet: {} {sym}{}, inner radius {} {sym}, K-factor {}",
        l(num(&s["thickness"])),
        material.map(|m| format!(" {m}")).unwrap_or_default(),
        l(num(&s["radius"])),
        nice(num(&s["k_factor"])),
    ));
    ui.label(format!(
        "Blank size: {} x {} {sym}",
        l(num(&p["blank"]["width"])),
        l(num(&p["blank"]["height"])),
    ));
    let a = num(&p["area"]);
    let a = match unit {
        sf_core::units::LengthUnit::Mm => nice(a),
        u => sf_core::units::plain_number(u.from_mm(u.from_mm(a)), u),
    };
    ui.label(format!("Blank area: {a} {sym}2"));
    let holes = p["holes"].as_array().map_or(0, Vec::len);
    let forms = p["form_marks"].as_array().map_or(0, Vec::len);
    if holes + forms > 0 {
        ui.label(format!("Cut-outs: {holes}, stamped forms: {forms}"));
    }
    match p["weight"].as_f64() {
        Some(w) => ui.label(format!("Weight: {}", weight_text(w))),
        None => ui.label("Weight: not known (the material is not in the rules table)"),
    };
}

fn bend_table_ui(ui: &mut egui::Ui, p: &Value) {
    let bends = p["bend_lines"].as_array().cloned().unwrap_or_default();
    if bends.is_empty() {
        ui.label("There are no bends: the part is flat already.");
        return;
    }
    ui.label(RichText::new(format!("Bends: {}", bends.len())).strong());
    egui::Grid::new("sheet_bend_table")
        .striped(true)
        .num_columns(7)
        .show(ui, |ui| {
            for h in [
                "No.",
                "Position (mm)",
                "Angle",
                "Radius (mm)",
                "Direction",
                "Allowance (mm)",
                "Length (mm)",
            ] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for b in &bends {
                let at = |k: &str| format!("({}, {})", nice(num(&b[k][0])), nice(num(&b[k][1])),);
                ui.label(format!("{}", b["bend"].as_u64().unwrap_or(0)));
                ui.label(format!("{} to {}", at("from"), at("to")));
                ui.label(format!("{}\u{b0}", nice(num(&b["angle"]))));
                ui.label(nice(num(&b["radius"])));
                ui.label(b["direction"].as_str().unwrap_or("up").to_owned());
                // a bend that takes its allowance from the deduction table says so
                if b["rule"].as_str() == Some("deduction") {
                    ui.label(format!("{} (table)", nice(num(&b["allowance"]))));
                } else {
                    ui.label(nice(num(&b["allowance"])));
                }
                ui.label(nice(num(&b["length"])));
                ui.end_row();
            }
        });
}

/// The bend deduction table: closed by default. The rows of the table, three fields for a new row
/// (inner radius, angle, deduction) and the buttons that set a row and clear the table. What is
/// asked goes out through `deduction`; the session checks the numbers.
fn deductions_ui(
    ui: &mut egui::Ui,
    rows: &[Value],
    text: &mut [String; 3],
    doc: &Option<String>,
    deduction: &mut Option<(&'static str, Value)>,
) {
    egui::CollapsingHeader::new("Bend deductions")
        .id_salt("sheet_deductions")
        .default_open(false)
        .show(ui, |ui| {
            let used = rows.iter().filter(|r| r["applies"] == json!(true)).count();
            if rows.is_empty() {
                ui.label("No rows: every bend uses the K-factor.");
            } else {
                ui.label(format!(
                    "{} rows, {used} for this sheet. A bend with a row uses it, the others use the K-factor.",
                    rows.len()
                ));
                egui::Grid::new("sheet_deduction_rows")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Material", "Thickness", "Radius", "Angle", "Deduction"] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for r in rows {
                            let m = r["material"].as_str().filter(|m| !m.is_empty());
                            ui.label(m.unwrap_or("any"));
                            ui.label(nice(num(&r["thickness"])));
                            ui.label(nice(num(&r["radius"])));
                            ui.label(format!("{}\u{b0}", nice(num(&r["angle"]))));
                            ui.label(nice(num(&r["deduction"])));
                            ui.end_row();
                        }
                    });
            }
            const LABELS: [&str; 3] = ["Inner radius (blank: the sheet's)", "Angle", "Deduction"];
            const KEYS: [&str; 3] = [
                "sheet:Deduction radius",
                "sheet:Deduction angle",
                "sheet:Deduction value",
            ];
            egui::Grid::new("sheet_deduction_fields")
                .num_columns(2)
                .show(ui, |ui| {
                    for i in 0..3 {
                        ui.label(LABELS[i]);
                        let e = ui.add(egui::TextEdit::singleline(&mut text[i]).desired_width(70.0));
                        e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, LABELS[i]));
                        crate::tips::on(e, KEYS[i], LABELS[i], None);
                        ui.end_row();
                    }
                });
            ui.horizontal(|ui| {
                let b = ui.button("Set deduction");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Set deduction"));
                if crate::tips::on(b, "sheet:Set deduction", "Set deduction", None).clicked() {
                    let n = |i: usize| text[i].trim().parse::<f64>().ok();
                    let mut args = json!({"doc": doc, "angle": n(1), "deduction": n(2)});
                    if !text[0].trim().is_empty() {
                        args["radius"] = json!(n(0));
                    }
                    *deduction = Some(("sheetmetal.deduction_set", args));
                }
                let b = ui.add_enabled(!rows.is_empty(), egui::Button::new("Clear deductions"));
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, !rows.is_empty(), "Clear deductions")
                });
                if crate::tips::on(b, "sheet:Clear deductions", "Clear deductions", None).clicked()
                {
                    *deduction = Some(("sheetmetal.deduction_remove", json!({"doc": doc, "all": true})));
                }
            });
        });
}

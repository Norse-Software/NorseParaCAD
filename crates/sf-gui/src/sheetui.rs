//! The flat pattern of a sheet-metal part: a window with the bend table, the size and weight of the
//! blank, a button that writes the pattern as a DXF for cutting, and a switch that shows the part
//! in the 3D view as the flat blank or folded as it is. The numbers come from the session
//! (`sheetmetal.flat_pattern`, the command an agent gives); the window works out nothing itself
//! except the flat plate it shows.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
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
    let z = num(&p["z"]);
    let t = num(&p["sheet"]["thickness"]);
    let points: Vec<[f64; 3]> = p["outline"]
        .as_array()?
        .iter()
        .filter_map(|q| Some([q[0].as_f64()?, q[1].as_f64()?, z]))
        .collect();
    if points.len() < 3 || t <= 0.0 {
        return None;
    }
    sf_kernel::init();
    // the cut-outs are holes in the blank
    let holes: Vec<Vec<[f64; 3]>> = p["holes"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|h| {
                    h["polygon"]
                        .as_array()
                        .map(|q| {
                            q.iter()
                                .filter_map(|c| Some([c[0].as_f64()?, c[1].as_f64()?, z]))
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let hole_refs: Vec<&[[f64; 3]]> = holes.iter().map(Vec::as_slice).collect();
    let face = if hole_refs.is_empty() {
        sf_kernel::polygon_face(&points).ok()?
    } else {
        sf_kernel::polygon_face_with_holes(&points, &hole_refs).ok()?
    };
    let plate = sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t).ok()?;
    Body::from_shape(FLAT_ID, "Flat pattern", FLAT_COLOUR, revision, &plate).ok()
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
                Color32::from_rgb(40, 110, 230)
            } else {
                Color32::from_rgb(235, 120, 20)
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
        self.at_view_bottom_right(egui::Window::new("Flat pattern"))
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(420.0);
                if let Some(p) = &self.sheet.pattern {
                    summary_ui(ui, p);
                    ui.add_space(6.0);
                    bend_table_ui(ui, p);
                } else if self.sheet.error.is_none() {
                    ui.label("Reading the part...");
                }
                if let Some(e) = &self.sheet.error {
                    ui.label(RichText::new(e).color(Color32::from_rgb(220, 80, 70)));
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
        if save {
            self.ask_file(crate::files::Purpose::ExportFlat);
        }
        if close {
            self.sheet.open = false;
            if self.sheet.unfolded {
                self.sheet.unfolded = false;
                self.sheet_unshow();
                self.sheet_fit(false);
            }
        }
    }
}

fn summary_ui(ui: &mut egui::Ui, p: &Value) {
    let s = &p["sheet"];
    let material = s["material"].as_str().filter(|m| !m.is_empty());
    ui.label(format!(
        "Sheet: {} mm{}, inner radius {} mm, K-factor {}",
        nice(num(&s["thickness"])),
        material.map(|m| format!(" {m}")).unwrap_or_default(),
        nice(num(&s["radius"])),
        nice(num(&s["k_factor"])),
    ));
    ui.label(format!(
        "Blank size: {} x {} mm",
        nice(num(&p["blank"]["width"])),
        nice(num(&p["blank"]["height"])),
    ));
    ui.label(format!("Blank area: {} mm2", nice(num(&p["area"]))));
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
                ui.label(nice(num(&b["allowance"])));
                ui.label(nice(num(&b["length"])));
                ui.end_row();
            }
        });
}

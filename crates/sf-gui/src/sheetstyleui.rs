//! The window of sheet styles: for each material the smallest bend radius, the K-factors and the
//! relief a new flange gets. It shows and changes what `sheetmetal.style_list` and
//! `sheetmetal.style_set` give an agent, so the numbers are checked by the same code.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "sheet_styles_window";

/// The window's own state.
#[derive(Default)]
pub struct StyleWin {
    pub open: bool,
    /// What `sheetmetal.style_list` answered: one entry per material.
    pub styles: Vec<Value>,
    /// The material shown.
    pub material: String,
    /// The fields as typed, in the order: smallest radius, K small, K middle, K large, relief
    /// width, relief depth.
    pub text: [String; 6],
    pub relief: String,
    pub error: Option<String>,
    /// Which document and picture of the session the list was asked at.
    pub asked: Option<(String, u64)>,
    /// How many answers have come, for tests.
    pub answers: u64,
}

fn num(v: &Value) -> String {
    crate::params::trim_number(v.as_f64().unwrap_or(0.0))
}

impl StyleWin {
    /// Put the numbers of the chosen material into the fields.
    fn load(&mut self) {
        let Some(s) = self
            .styles
            .iter()
            .find(|s| s["material"].as_str() == Some(self.material.as_str()))
        else {
            return;
        };
        self.text = [
            num(&s["min_radius"]),
            num(&s["k_small"]),
            num(&s["k_middle"]),
            num(&s["k_large"]),
            num(&s["relief_width"]),
            num(&s["relief_depth"]),
        ];
        self.relief = s["relief"].as_str().unwrap_or("rectangular").to_owned();
    }
}

/// The tip keys of the six fields, in the same order.
pub const FIELD_KEYS: [&str; 6] = [
    "styles:Smallest radius",
    "styles:K small",
    "styles:K middle",
    "styles:K large",
    "styles:Relief width",
    "styles:Relief depth",
];

const LABELS: [&str; 6] = [
    "Smallest bend radius (x thickness)",
    "K-factor, radius below the thickness",
    "K-factor, radius up to 3 thicknesses",
    "K-factor, radius of 3 thicknesses or more",
    "Relief width (x thickness)",
    "Relief depth (x thickness)",
];

impl Shell {
    /// The Sheet Styles button: open the window and ask for the styles.
    pub fn styles_open(&mut self) {
        if self.command_target_part().is_err() {
            return;
        }
        self.sheet.styles.open = true;
        self.sheet.styles.error = None;
        self.styles_request();
        self.status = "Sheet Styles: the numbers a material gives new features".into();
    }

    fn styles_request(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let (Some(id), gen_) = (doc.id.clone(), doc.scene_gen) else {
            return;
        };
        if let Some(l) = &self.live {
            l.command("sheetmetal.style_list", json!({"doc": id}));
            self.sheet.styles.asked = Some((id, gen_));
        }
    }

    /// The session's answers to the commands of this window. `true`: nothing more to do with it.
    pub fn styles_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        match name {
            "sheetmetal.style_list" => {
                let w = &mut self.sheet.styles;
                w.answers += 1;
                if ok {
                    w.styles = result["result"]["styles"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if w.material.is_empty() {
                        w.material = result["result"]["default_material"]
                            .as_str()
                            .unwrap_or("steel")
                            .to_owned();
                    }
                    w.load();
                    w.error = None;
                } else {
                    w.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The styles could not be read.")
                            .to_owned(),
                    );
                }
                true
            }
            "sheetmetal.style_set" => {
                if ok {
                    self.sheet.styles.error = None;
                    self.styles_request();
                } else {
                    self.sheet.styles.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The style could not be changed.")
                            .to_owned(),
                    );
                }
                true
            }
            _ => false,
        }
    }

    /// The window: a material, its numbers, Apply, Reset and Close.
    pub fn styles_ui(&mut self, ctx: &egui::Context) {
        if !self.sheet.styles.open {
            return;
        }
        let now = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
        if now.is_some()
            && now.as_ref().map(|n| &n.0) != self.sheet.styles.asked.as_ref().map(|n| &n.0)
        {
            self.styles_request();
        }
        let mut apply = false;
        let mut reset = false;
        let mut close = false;
        let mut chosen: Option<String> = None;
        let doc_id = self.docs.get(self.active).and_then(|d| d.id.clone());
        self.at_view_bottom_right(egui::Window::new("Sheet Styles"))
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                let w = &mut self.sheet.styles;
                let changed = w
                    .styles
                    .iter()
                    .find(|s| s["material"].as_str() == Some(w.material.as_str()))
                    .is_some_and(|s| s["changed"] == json!(true));
                ui.horizontal(|ui| {
                    ui.label("Material");
                    let names: Vec<String> = w
                        .styles
                        .iter()
                        .filter_map(|s| s["material"].as_str().map(str::to_owned))
                        .collect();
                    let cur = w.material.clone();
                    crate::featureui::combo(
                        ui,
                        "Style material",
                        "style_material",
                        cur.clone(),
                        |ui| {
                            for n in &names {
                                if ui.selectable_label(cur == *n, n).clicked() {
                                    chosen = Some(n.clone());
                                }
                            }
                        },
                    );
                    if changed {
                        ui.label(RichText::new("changed in this part").weak());
                    }
                });
                egui::Grid::new("style_grid").num_columns(2).show(ui, |ui| {
                    for (i, label) in LABELS.iter().enumerate() {
                        ui.label(*label);
                        let e =
                            ui.add(egui::TextEdit::singleline(&mut w.text[i]).desired_width(70.0));
                        e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, *label));
                        crate::tips::on(e, FIELD_KEYS[i], label, None);
                        ui.end_row();
                        if i == 3 {
                            ui.label("Relief of a new flange");
                            let cur = w.relief.clone();
                            crate::featureui::combo(
                                ui,
                                "Style relief",
                                "style_relief",
                                if cur == "round" {
                                    "Round-ended slot".to_owned()
                                } else {
                                    "Rectangular notch".to_owned()
                                },
                                |ui| {
                                    for (v, l) in [
                                        ("rectangular", "Rectangular notch"),
                                        ("round", "Round-ended slot"),
                                    ] {
                                        if ui.selectable_label(cur == v, l).clicked() {
                                            w.relief = v.to_owned();
                                        }
                                    }
                                },
                            );
                            ui.end_row();
                        }
                    }
                });
                if let Some(e) = &w.error {
                    ui.label(RichText::new(e).color(Color32::from_rgb(220, 80, 70)));
                }
                ui.horizontal(|ui| {
                    for (label, flag) in [
                        ("Apply", &mut apply),
                        ("Reset to factory", &mut reset),
                        ("Close", &mut close),
                    ] {
                        let b = ui.button(label);
                        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                        if crate::tips::on(b, &format!("styles:{label}"), label, None).clicked() {
                            *flag = true;
                        }
                    }
                });
            });
        if let Some(n) = chosen {
            self.sheet.styles.material = n;
            self.sheet.styles.load();
        }
        if apply || reset {
            let w = &self.sheet.styles;
            let mut args = json!({"doc": doc_id, "material": w.material});
            if reset {
                args["reset"] = json!(true);
            } else {
                let n = |i: usize| w.text[i].trim().parse::<f64>().ok();
                let bad = (0..6).find(|&i| n(i).is_none());
                if let Some(i) = bad {
                    self.sheet.styles.error = Some(format!("{} needs a number.", LABELS[i]));
                    return;
                }
                args["min_radius"] = json!(n(0));
                args["k_small"] = json!(n(1));
                args["k_middle"] = json!(n(2));
                args["k_large"] = json!(n(3));
                args["relief"] = json!(w.relief);
                args["relief_width"] = json!(n(4));
                args["relief_depth"] = json!(n(5));
            }
            if let Some(l) = &self.live {
                l.command("sheetmetal.style_set", args);
            }
        }
        if close {
            self.sheet.styles.open = false;
        }
    }
}

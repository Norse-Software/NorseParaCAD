//! The Filament / Colour part of the Print window (F16.7, F16.10g, F16.10h): choose how a colour
//! region is made (the whole body, the skin under faces picked in the 3D view, or a band of
//! heights), the filament slot, add it, see the list of regions with what each covers, remove one,
//! switch the zero-gap interface of a support body on, and draw the bodies on the plate. Every
//! button sends a `print.region_*` command; nothing is worked out here.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The ways a region is chosen: the word the command takes and what the window shows.
pub const MODES: [(&str, &str); 4] = [
    ("body", "Whole body"),
    ("faces", "Faces"),
    ("height", "Height"),
    ("brush", "Brush"),
];

/// The slots offered to a region.
pub const SLOTS: u32 = 8;

/// What the section holds.
pub struct ColourUi {
    pub mode: String,
    pub slot: u32,
    pub body: Option<String>,
    pub from: f64,
    pub to: f64,
    pub angle: f64,
    pub depth: f64,
    /// The last answer of a `print.region_*` command: the regions worked out.
    pub regions: Option<Value>,
    /// Draw the bodies on the plate in the 3D view.
    pub on_plate: bool,
}

impl Default for ColourUi {
    fn default() -> Self {
        ColourUi {
            mode: "faces".into(),
            slot: 2,
            body: None,
            from: 0.0,
            to: 5.0,
            angle: 0.0,
            depth: 1.2,
            regions: None,
            on_plate: false,
        }
    }
}

fn nice(x: f64) -> String {
    crate::sheetui::nice(x)
}

/// The display colour of a filament slot, from the last `print.get`.
pub fn slot_rgb(state: Option<&Value>, slot: u32) -> [u8; 3] {
    let hex = state
        .and_then(|s| s["filaments"].as_array())
        .and_then(|a| a.iter().find(|f| f["slot"] == json!(slot)))
        .and_then(|f| f["colour"].as_str())
        .unwrap_or("#D62828")
        .trim_start_matches('#');
    let b = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    [b(0), b(2), b(4)]
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// One line about a region: what it covers, its slot and its volume.
pub fn region_line(r: &Value) -> String {
    let what = match r["mode"].as_str().unwrap_or("") {
        "faces" => {
            let found = r["faces_found"].as_u64();
            let n = found.unwrap_or_else(|| r["faces"].as_u64().unwrap_or(0));
            let angle = r["angle_deg"]
                .as_f64()
                .filter(|a| *a > 0.0)
                .map_or(String::new(), |a| format!(", angle {} deg", nice(a)));
            format!("{n} face(s), {} mm skin{angle}", nice(num(&r["depth"])))
        }
        "height" => format!(
            "height {} to {} mm",
            nice(num(&r["from"])),
            nice(num(&r["to"]))
        ),
        "brush" => format!(
            "{} stroke(s), brush {} mm, {} mm skin",
            r["strokes"].as_u64().unwrap_or(0),
            nice(num(&r["radius"])),
            nice(num(&r["depth"]))
        ),
        _ => "whole body".to_owned(),
    };
    let vol = r["volume_mm3"]
        .as_f64()
        .map_or(String::new(), |v| format!(", {} mm3", nice(v)));
    format!(
        "{} - {} of {}: {what}, slot {}{vol}",
        r["id"].as_u64().unwrap_or(0),
        r["name"].as_str().unwrap_or(""),
        r["body"].as_str().unwrap_or(""),
        r["slot"].as_u64().unwrap_or(1),
    )
}

fn button(
    ui: &mut egui::Ui,
    enabled: bool,
    text: &str,
    name: &str,
    key: &str,
    why: Option<&str>,
) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(text));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    crate::tips::on(b, key, text, why).clicked()
}

fn slot_combo(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    key: &str,
    slot: &mut u32,
) {
    let combo = egui::ComboBox::from_id_salt(salt)
        .selected_text(format!("Slot {slot}"))
        .width(70.0)
        .show_ui(ui, |ui| {
            for k in 1..=SLOTS {
                ui.selectable_value(slot, k, format!("Slot {k}"));
            }
        });
    combo
        .response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, name));
    crate::tips::on(combo.response, key, name, None);
}

impl Shell {
    /// Why Add Region is grey, if it is.
    pub fn print_region_why_grey(&self) -> Option<String> {
        let c = &self.print.colour;
        if c.mode == "faces" {
            if c.on_plate {
                return Some("Switch Show on plate off to select faces".into());
            }
            let faces = self
                .docs
                .get(self.active)
                .map_or(0, |d| d.selected_face_points().len());
            if faces == 0 {
                return Some("Select one or more faces in the 3D view first".into());
            }
        }
        if c.mode == "brush" {
            return Some("Turn Paint on and drag over the model".into());
        }
        None
    }

    /// The section. `st` is the last `print.get`; commands go to `send`.
    pub fn print_colour_section(
        &mut self,
        ui: &mut egui::Ui,
        st: &Value,
        send: &mut Vec<(&'static str, Value)>,
    ) {
        ui.add_space(6.0);
        ui.separator();
        ui.label(RichText::new("Filament / Colour regions").strong());
        let names: Vec<String> = st["bodies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["body"].as_str().map(str::to_owned))
            .collect();
        // how a region is made
        let mut mode = self.print.colour.mode.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label("Region mode");
            let label = MODES
                .iter()
                .find(|(w, _)| *w == mode)
                .map_or("Faces", |(_, l)| l);
            let combo = egui::ComboBox::from_id_salt("print region mode")
                .selected_text(label)
                .width(110.0)
                .show_ui(ui, |ui| {
                    for (w, l) in MODES {
                        ui.selectable_value(&mut mode, w.to_owned(), l);
                    }
                });
            combo
                .response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Region mode"));
            crate::tips::on(combo.response, "print:Region mode", "Region mode", None);
            let mut slot = self.print.colour.slot;
            slot_combo(
                ui,
                "print region slot",
                "Region slot",
                "print:Region slot",
                &mut slot,
            );
            self.print.colour.slot = slot;
        });
        self.print.colour.mode = mode.clone();
        if mode != "faces" && mode != "brush" && names.len() > 1 {
            let mut body = self
                .print
                .colour
                .body
                .clone()
                .filter(|b| names.contains(b))
                .unwrap_or_else(|| names[0].clone());
            ui.horizontal_wrapped(|ui| {
                ui.label("Region body");
                let combo = egui::ComboBox::from_id_salt("print region body")
                    .selected_text(body.clone())
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for n in &names {
                            ui.selectable_value(&mut body, n.clone(), n);
                        }
                    });
                combo
                    .response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Region body"));
                crate::tips::on(combo.response, "print:Region body", "Region body", None);
            });
            self.print.colour.body = Some(body);
        }
        let drag = |ui: &mut egui::Ui,
                    v: &mut f64,
                    name: &str,
                    key: &str,
                    range: std::ops::RangeInclusive<f64>| {
            let r = ui.add(egui::DragValue::new(v).range(range).speed(0.1));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, name));
            crate::tips::on(r, key, name, None);
        };
        match mode.as_str() {
            "faces" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Angle (deg)");
                    drag(
                        ui,
                        &mut self.print.colour.angle,
                        "Region angle",
                        "print:Region angle",
                        0.0..=180.0,
                    );
                    ui.label("Depth (mm)");
                    drag(
                        ui,
                        &mut self.print.colour.depth,
                        "Region depth",
                        "print:Region depth",
                        0.1..=50.0,
                    );
                });
                let n = self
                    .docs
                    .get(self.active)
                    .map_or(0, |d| d.selected_face_points().len());
                ui.label(
                    RichText::new(format!(
                        "{n} face(s) selected in the 3D view (Ctrl+click for more)"
                    ))
                    .weak(),
                );
            }
            "height" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("From (mm)");
                    drag(
                        ui,
                        &mut self.print.colour.from,
                        "Region from",
                        "print:Region from",
                        0.0..=10_000.0,
                    );
                    ui.label("To (mm)");
                    drag(
                        ui,
                        &mut self.print.colour.to,
                        "Region to",
                        "print:Region to",
                        0.0..=10_000.0,
                    );
                });
            }
            "brush" => self.print_brush_controls(ui, &drag),
            _ => {}
        }
        let why = self.print_region_why_grey();
        if button(
            ui,
            why.is_none(),
            "Add Region",
            "Add Region",
            "print:Add Region",
            why.as_deref(),
        ) {
            let c = &self.print.colour;
            let mut args = json!({"mode": mode, "slot": c.slot});
            match mode.as_str() {
                "faces" => {
                    let pts = self
                        .docs
                        .get(self.active)
                        .map(|d| d.selected_face_points())
                        .unwrap_or_default();
                    args["faces"] =
                        json!(pts.iter().map(|p| json!({"near": p})).collect::<Vec<_>>());
                    if c.angle > 0.0 {
                        args["angle_deg"] = json!(c.angle);
                    }
                    args["depth"] = json!(c.depth);
                }
                "height" => {
                    args["from"] = json!(c.from);
                    args["to"] = json!(c.to);
                }
                _ => {}
            }
            if mode != "faces"
                && let Some(b) = c.body.clone().or_else(|| names.first().cloned())
            {
                args["body"] = json!(b);
            }
            send.push(("print.region_add", args));
        }
        if (mode == "faces" || mode == "brush") && why.is_some() {
            ui.label(RichText::new(why.unwrap_or_default()).weak().small());
        }
        // the regions
        let regions: Vec<Value> = self
            .print
            .colour
            .regions
            .as_ref()
            .and_then(|r| r["regions"].as_array().cloned())
            .or_else(|| st["regions"].as_array().cloned())
            .unwrap_or_default();
        // the regions are rows of the Objects tree, under their bodies (printsidebar.rs)
        let l = format!("Regions: {}", regions.len());
        ui.label(RichText::new(&l).weak())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, l.clone()));
        // the zero-gap interface of the support bodies
        let interfaces = st["interfaces"].as_array().cloned().unwrap_or_default();
        for b in st["bodies"].as_array().into_iter().flatten() {
            if b["role"] != json!("support") {
                continue;
            }
            let name = b["body"].as_str().unwrap_or("").to_owned();
            let cur = interfaces.iter().find(|i| i["body"] == json!(name));
            let mut on = cur.is_some_and(|i| i["enabled"] == json!(true));
            ui.horizontal_wrapped(|ui| {
                let c = crate::theme::paint::checkbox(ui, &mut on, "Zero gap interface");
                c.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        on,
                        format!("Zero gap interface of {name}"),
                    )
                });
                if crate::tips::on(c, "print:Zero gap", "Zero gap interface", None).changed() {
                    send.push((
                        "print.region_interface",
                        json!({"body": name, "enabled": on}),
                    ));
                }
                ui.label(RichText::new(format!("on {name}")).weak());
            });
            // (a drop-down cannot wrap inside a row: it has a row of its own)
            ui.horizontal(|ui| {
                if let Some(i) = cur {
                    let now = i["slot"].as_u64().unwrap_or(2) as u32;
                    let mut pick = now;
                    slot_combo(
                        ui,
                        ("print interface slot", &name),
                        &format!("Interface slot of {name}"),
                        "print:Interface slot",
                        &mut pick,
                    );
                    if pick != now {
                        send.push((
                            "print.region_interface",
                            json!({"body": name, "slot": pick}),
                        ));
                    }
                }
            });
        }
    }
}

impl Shell {
    /// One colour region as a row of the Objects tree: what it covers, Remove, Paint more (a
    /// brush region), and what is wrong with it.
    pub(crate) fn print_region_row(
        &mut self,
        ui: &mut egui::Ui,
        r: &Value,
        send: &mut Vec<(&'static str, Value)>,
    ) {
        let id = r["id"].as_u64().unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(region_line(r));
            l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, region_line(r)));
            if button(
                ui,
                true,
                "Remove",
                &format!("Remove region {id}"),
                "print:Remove Region",
                None,
            ) {
                send.push(("print.region_remove", json!({"id": id})));
            }
            if r["mode"] == json!("brush")
                && button(
                    ui,
                    true,
                    "Paint more",
                    &format!("Paint more on region {id}"),
                    "print:Paint more",
                    None,
                )
            {
                let body = r["body"].as_str().unwrap_or("").to_owned();
                let slot = r["slot"].as_u64().unwrap_or(1) as u32;
                self.print.brush.region = Some((id as u32, body, slot));
                self.print.colour.slot = slot;
                self.print.brush.paint = true;
                self.print.brush.erase = false;
                self.print_brush_show_plate(send);
            }
        });
        if let Some(p) = r["problem"].as_str() {
            ui.label(
                RichText::new(format!("Region {id}: {p}"))
                    .color(crate::theme::tokens_of(ui).danger)
                    .small(),
            );
        } else if r["points_lost"].as_u64().unwrap_or(0) > 0 {
            ui.label(
                RichText::new(format!(
                    "Region {id}: {} stroke point(s) are not on the body any more",
                    r["points_lost"]
                ))
                .weak()
                .small(),
            );
        } else if r["unsure"].as_u64().unwrap_or(0) > 0 {
            ui.label(
                RichText::new(format!(
                    "Region {id}: {} face(s) found again with doubt",
                    r["unsure"]
                ))
                .weak()
                .small(),
            );
        }
    }
}

impl Shell {
    /// The check box "Show on plate": draw the bodies where they stand on the plate (it is in the
    /// Printer section of the sidebar, next to "Show bed").
    pub(crate) fn print_show_on_plate_box(
        &mut self,
        ui: &mut egui::Ui,
        send: &mut Vec<(&'static str, Value)>,
    ) {
        let mut on = self.print.colour.on_plate;
        let c = crate::theme::paint::checkbox(ui, &mut on, "Show on plate");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, on, "Show on plate".to_owned())
        });
        crate::tips::on(c, "print:Show on plate", "Show on plate", None);
        if on != self.print.colour.on_plate {
            self.print.colour.on_plate = on;
            if on {
                send.push(("print.get", json!({})));
            } else if let Some(d) = self.docs.get_mut(self.active) {
                d.set_plate_view(None);
            }
        }
    }
}

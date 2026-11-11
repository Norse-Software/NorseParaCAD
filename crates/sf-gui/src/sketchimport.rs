//! The Import DXF window of the sketch: a floating window with the file (typed, or chosen with
//! Browse), the unit of the drawing, an extra scale and an offset, and OK and Cancel. OK sends
//! `sketch.import_dxf`, which reads the lines, circles, arcs and polylines of the file into the
//! sketch as one step that Undo takes back. The sketch comes back with the new curves; what the
//! file held that is not read (splines, text ...) is said in the status line.

use eframe::egui::{self, Color32, WidgetInfo, WidgetType};
use serde_json::json;

use crate::shell::Shell;
use crate::sketchui::SketchEdit;

/// What the window holds while it is open.
#[derive(Debug, Clone)]
pub struct DxfIn {
    pub open: bool,
    pub path: String,
    /// `auto`, `mm`, `cm`, `m`, `in` or `ft`.
    pub units: &'static str,
    pub scale: String,
    pub offset_x: String,
    pub offset_y: String,
    pub error: String,
}

impl Default for DxfIn {
    fn default() -> Self {
        DxfIn {
            open: false,
            path: String::new(),
            units: "auto",
            scale: "1".into(),
            offset_x: "0".into(),
            offset_y: "0".into(),
            error: String::new(),
        }
    }
}

const UNITS: [(&str, &str); 6] = [
    ("auto", "As the file says (millimetres if it does not)"),
    ("mm", "Millimetres"),
    ("cm", "Centimetres"),
    ("m", "Metres"),
    ("in", "Inches"),
    ("ft", "Feet"),
];

impl DxfIn {
    /// The arguments of `sketch.import_dxf` for what is typed, or what is wrong with it.
    pub fn args(&self) -> Result<serde_json::Value, String> {
        if self.path.trim().is_empty() {
            return Err("Choose a DXF file.".into());
        }
        let number = |what: &str, text: &str| -> Result<f64, String> {
            text.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{what} is not a number."))
        };
        let scale = number("The scale", &self.scale)?;
        if scale <= 0.0 {
            return Err("The scale must be more than zero.".into());
        }
        Ok(json!({
            "path": self.path.trim(),
            "units": self.units,
            "scale": scale,
            "offset": [number("The X offset", &self.offset_x)?, number("The Y offset", &self.offset_y)?],
        }))
    }
}

impl Shell {
    /// The window, while it is open: path and Browse, units, scale, offset, OK and Cancel.
    pub fn sketch_import_window(&mut self, ctx: &egui::Context, e: &mut SketchEdit) {
        if !e.dxf_in.open {
            return;
        }
        let mut open = true;
        let mut ask_file = false;
        let mut go = false;
        let mut cancel = false;
        let d = &mut e.dxf_in;
        egui::Window::new("Import DXF")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(
                    "Read the lines, circles, arcs and polylines of a DXF file into this sketch.",
                );
                ui.horizontal(|ui| {
                    let t = ui.add(egui::TextEdit::singleline(&mut d.path).desired_width(240.0));
                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "DXF file"));
                    let b = ui.button("Browse...");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Browse for DXF file")
                    });
                    if crate::tips::on(b, "dialog:Browse", "Browse...", None).clicked() {
                        ask_file = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Unit of the drawing");
                    let shown = UNITS
                        .iter()
                        .find(|(k, _)| *k == d.units)
                        .map_or("auto", |(_, n)| *n);
                    crate::featureui::combo(
                        ui,
                        "Drawing unit",
                        "dxf-units",
                        shown.to_owned(),
                        |ui| {
                            for (key, name) in UNITS {
                                if ui.selectable_label(d.units == key, name).clicked() {
                                    d.units = key;
                                }
                            }
                        },
                    );
                });
                for (label, text) in [
                    ("Scale", &mut d.scale),
                    ("Move X (mm)", &mut d.offset_x),
                    ("Move Y (mm)", &mut d.offset_y),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        let t = ui.add(egui::TextEdit::singleline(text).desired_width(80.0));
                        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                    });
                }
                if !d.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(220, 70, 60), &d.error);
                }
                ui.horizontal(|ui| {
                    let ok = ui.button("OK");
                    ok.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Import DXF OK")
                    });
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        go = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Import DXF Cancel")
                    });
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            match e.dxf_in.args() {
                Ok(args) => {
                    e.send("sketch.import_dxf", args);
                    e.dxf_in.error.clear();
                    e.dxf_in.open = false;
                    self.status = "Reading the DXF file...".into();
                }
                Err(why) => e.dxf_in.error = why,
            }
        }
        if cancel || !open {
            e.dxf_in.open = false;
            e.dxf_in.error.clear();
        }
        if ask_file {
            self.ask_file(crate::files::Purpose::SketchDxf);
        }
    }
}

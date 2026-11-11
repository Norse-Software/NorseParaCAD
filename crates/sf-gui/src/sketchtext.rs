//! The Text window of the sketch: a floating window with the string, the height of a capital, the
//! font and the bold and italic switches, and OK and Cancel. The Text tool opens it where the
//! person clicked; a double click on a text (or the Text button with a text selected) opens it on
//! that text. OK sends `sketch.add_text` or `sketch.set_text`, which the sketch answers with the
//! letters as closed loops (see `sf-sketch`, `text.rs`).

use eframe::egui::{self, Color32, WidgetInfo, WidgetType};
use serde_json::json;

use crate::shell::Shell;
use crate::sketchedit::{STextInfo, V2};
use crate::sketchui::SketchEdit;

/// What the window holds while it is open.
#[derive(Debug, Clone)]
pub struct TextDialog {
    pub open: bool,
    /// The text being changed, or `None` for a new one.
    pub editing: Option<u64>,
    /// Where a new text starts.
    pub at: V2,
    pub string: String,
    pub height: String,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub error: String,
}

impl Default for TextDialog {
    fn default() -> Self {
        TextDialog {
            open: false,
            editing: None,
            at: [0.0, 0.0],
            string: String::new(),
            height: "5".into(),
            font: sf_sketch::FONTS[0].to_owned(),
            bold: false,
            italic: false,
            error: String::new(),
        }
    }
}

impl TextDialog {
    /// The arguments of the command for what is typed, or what is wrong with it.
    pub fn args(&self) -> Result<(&'static str, serde_json::Value), String> {
        let height = self
            .height
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|h| h.is_finite() && *h > 0.0)
            .ok_or("The height must be a number above zero.")?;
        if self.string.trim().is_empty() {
            return Err("Type the text.".into());
        }
        if self.bold && self.font == "Noto Sans" {
            return Err("Noto Sans has no bold face here: choose Liberation Sans for bold.".into());
        }
        Ok(match self.editing {
            Some(id) => (
                "sketch.set_text",
                json!({"entity": id, "text": self.string, "height": height, "font": self.font,
                       "bold": self.bold, "italic": self.italic}),
            ),
            None => (
                "sketch.add_text",
                json!({"text": self.string, "at": self.at, "height": height, "font": self.font,
                       "bold": self.bold, "italic": self.italic}),
            ),
        })
    }
}

impl SketchEdit {
    /// The Text tool was clicked at `at`: a new text there.
    pub fn text_new(&mut self, at: V2) {
        let keep = (self.text.height.clone(), self.text.font.clone());
        self.text = TextDialog {
            open: true,
            at,
            height: keep.0,
            font: keep.1,
            ..TextDialog::default()
        };
    }

    /// Change the text with this id: the window opens with what it says now.
    pub fn text_edit(&mut self, id: u64) {
        let Some(info) = self
            .view
            .as_ref()
            .and_then(|v| v.entity(id))
            .and_then(|e| e.text.clone())
        else {
            return;
        };
        let STextInfo {
            string,
            height,
            font,
            bold,
            italic,
            ..
        } = info;
        self.text = TextDialog {
            open: true,
            editing: Some(id),
            at: [0.0, 0.0],
            string,
            height: crate::params::trim_number(height),
            font,
            bold,
            italic,
            error: String::new(),
        };
    }

    /// The text entity that is the only thing selected, if any.
    pub fn selected_text(&self) -> Option<u64> {
        let [crate::sketchedit::Pick::Entity(id)] = self.selection[..] else {
            return None;
        };
        self.view
            .as_ref()?
            .entity(id)
            .filter(|e| e.text.is_some())
            .map(|e| e.id)
    }
}

impl Shell {
    pub fn sketch_text_window(&mut self, ctx: &egui::Context, e: &mut SketchEdit) {
        if !e.text.open {
            return;
        }
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        let d = &mut e.text;
        let title = if d.editing.is_some() {
            "Edit text"
        } else {
            "Text"
        };
        egui::Window::new(title)
            .id(egui::Id::new("sketch-text-window"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("The letters become closed shapes: extrude, cut, emboss or engrave them.");
                let t = ui.add(
                    egui::TextEdit::multiline(&mut d.string)
                        .desired_rows(2)
                        .desired_width(260.0),
                );
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Text string"));
                ui.horizontal(|ui| {
                    ui.label("Height of a capital (mm)");
                    let h = ui.add(egui::TextEdit::singleline(&mut d.height).desired_width(60.0));
                    h.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Text height")
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Font");
                    crate::featureui::combo(
                        ui,
                        "Text font",
                        "sketch-text-font",
                        d.font.clone(),
                        |ui| {
                            for f in sf_sketch::FONTS {
                                if ui.selectable_label(d.font == f, f).clicked() {
                                    d.font = f.to_owned();
                                }
                            }
                        },
                    );
                });
                ui.horizontal(|ui| {
                    let b = ui.checkbox(&mut d.bold, "Bold");
                    b.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, d.bold, "Text bold")
                    });
                    crate::tips::on(b, "sketch:Text bold", "Bold", None);
                    let i = ui.checkbox(&mut d.italic, "Italic");
                    i.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, d.italic, "Text italic")
                    });
                    crate::tips::on(i, "sketch:Text italic", "Italic", None);
                });
                if !d.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(220, 70, 60), &d.error);
                }
                ui.horizontal(|ui| {
                    let ok = ui.button("OK");
                    ok.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Text OK"));
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        go = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Text Cancel"));
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            match e.text.args() {
                Ok((name, args)) => {
                    e.send(name, args);
                    e.text.error.clear();
                    e.text.open = false;
                    self.status = "Setting the text...".into();
                }
                Err(why) => e.text.error = why,
            }
        }
        if cancel || !open {
            e.text.open = false;
            e.text.error.clear();
        }
    }
}

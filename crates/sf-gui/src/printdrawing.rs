//! The Print Drawing window: which sheets, what paper, what scale, what margin, and the PDF that
//! comes out. It sends `drawing.print_plan` whenever a choice changes (and shows what would be
//! printed, including how long 100 mm on the sheet is on the paper) and `drawing.print` for the
//! button. There is no printer driver here: the PDF is the output, and it is handed to whatever
//! prints PDFs. (This is the printing of a drawing; the 3D print tab is `printui.rs` and its kin.)

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;
use crate::theme::paint;

/// The ribbon button this window belongs to.
pub const LABEL: &str = "Print Drawing";

/// The tooltip keys of the window's controls (the ribbon button's key is `Print Drawing`).
pub const TIP_KEYS: [&str; 15] = [
    "printdrawing:All sheets",
    "printdrawing:Current sheet",
    "printdrawing:Range",
    "printdrawing:Range text",
    "printdrawing:Paper",
    "printdrawing:Orientation",
    "printdrawing:Fit",
    "printdrawing:True size",
    "printdrawing:Custom scale",
    "printdrawing:Scale text",
    "printdrawing:Margin",
    "printdrawing:Check bar",
    "printdrawing:Path",
    "printdrawing:Replace",
    "printdrawing:Print",
];

/// The papers offered, in the order of the two rows.
const PAPERS: [&str; 11] = [
    "A4", "A3", "A2", "A1", "A0", "Letter", "Legal", "Tabloid", "ANSI C", "ANSI D", "ANSI E",
];

pub fn is_label(label: &str) -> bool {
    label == LABEL
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    All,
    Current,
    Range,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    Auto,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scale {
    Fit,
    True,
    Custom,
}

pub struct PrintDrawingWin {
    doc: String,
    which: Which,
    range: String,
    paper: usize,
    turn: Turn,
    scale: Scale,
    scale_text: String,
    margin: f32,
    check: bool,
    path: String,
    replace: bool,
    /// The answer of `drawing.print_plan`, and the arguments it was asked with.
    plan: Value,
    asked: Value,
    note: String,
}

impl PrintDrawingWin {
    fn new(doc: String) -> Self {
        PrintDrawingWin {
            doc,
            which: Which::All,
            range: "1".into(),
            paper: 0,
            turn: Turn::Auto,
            scale: Scale::Fit,
            scale_text: "1:2".into(),
            margin: 10.0,
            check: false,
            path: "drawing-print".into(),
            replace: false,
            plan: Value::Null,
            asked: Value::Null,
            note: String::new(),
        }
    }

    /// The choices as the print commands take them.
    fn args(&self) -> Value {
        let which = match self.which {
            Which::All => "all",
            Which::Current => "current",
            Which::Range => "range",
        };
        let turn = match self.turn {
            Turn::Auto => "auto",
            Turn::Portrait => "portrait",
            Turn::Landscape => "landscape",
        };
        let scale = match self.scale {
            Scale::Fit => "fit".to_owned(),
            Scale::True => "1:1".to_owned(),
            Scale::Custom => self.scale_text.trim().to_owned(),
        };
        json!({"doc": self.doc, "sheets": which, "range": self.range.trim(),
               "paper": PAPERS[self.paper], "orientation": turn, "scale": scale,
               "margin": f64::from(self.margin), "check_mark": self.check})
    }
}

fn field(
    ui: &mut egui::Ui,
    text: &mut String,
    name: &str,
    key: &str,
    width: f32,
) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(r, key, name, None)
}

impl Shell {
    fn pd_send(&self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    /// The button is lit while the window is open.
    pub fn print_drawing_lit(&self) -> bool {
        self.printdrawing.is_some()
    }

    /// A press on the button. True when it was this one.
    pub fn print_drawing_press(&mut self, label: &str) -> bool {
        if !is_label(label) {
            return false;
        }
        if let Some(why) = self.why_grey(label) {
            self.status = format!("{label}: {why}");
            return true;
        }
        if self.printdrawing.is_some() {
            self.printdrawing = None;
        } else if let Some(id) = self.docs.get(self.active).and_then(|d| d.id.clone()) {
            self.printdrawing = Some(PrintDrawingWin::new(id));
        }
        true
    }

    /// The answers to the two commands. True when the answer was one of theirs.
    pub fn print_drawing_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let message = result["error"]["message"].as_str().unwrap_or("").to_owned();
        let Some(w) = self.printdrawing.as_mut() else {
            return matches!(name, "drawing.print_plan" | "drawing.print");
        };
        match name {
            "drawing.print_plan" => {
                if ok {
                    w.plan = r.clone();
                    w.note.clear();
                } else {
                    w.plan = Value::Null;
                    w.note = message;
                }
            }
            "drawing.print" => {
                if ok {
                    let path = r["path"].as_str().unwrap_or("").to_owned();
                    let pages = r["pages"].as_array().map_or(0, Vec::len);
                    w.note = format!("Wrote {path}: {pages} page(s).");
                    self.status = format!("Printed to {path}");
                } else {
                    w.note.clone_from(&message);
                    self.status = format!("Could not print: {message}");
                }
            }
            _ => return false,
        }
        true
    }

    /// The window, while it is open.
    pub fn print_drawing_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.printdrawing.take() else {
            return;
        };
        let mut open = true;
        let mut print = false;
        self.centred_tall(egui::Window::new("Print Drawing"))
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                // the choices scroll when the window is short; the file and the button stay put
                let room = (ui.available_height() - FOOTER_HEIGHT).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("print drawing scroll")
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| body(ui, &mut w));
                ui.separator();
                footer(ui, &mut w, &mut print);
            });
        let args = w.args();
        if w.asked != args {
            self.pd_send("drawing.print_plan", args.clone());
            w.asked = args.clone();
        }
        if print {
            let mut a = args;
            a["path"] = json!(w.path.trim());
            a["overwrite"] = json!(w.replace);
            self.pd_send("drawing.print", a);
        }
        if open {
            self.printdrawing = Some(w);
        }
    }
}

/// The height the file row, the box and the note under the choices need.
const FOOTER_HEIGHT: f32 = 100.0;

fn body(ui: &mut egui::Ui, w: &mut PrintDrawingWin) {
    ui.label(RichText::new("Sheets").strong());
    ui.horizontal(|ui| {
        let rs = paint::segmented(
            ui,
            &mut w.which,
            &[
                (Which::All, "All sheets", "Print all sheets"),
                (Which::Current, "Current sheet", "Print the current sheet"),
                (Which::Range, "Range", "Print a range of sheets"),
            ],
        );
        let keys = [
            "printdrawing:All sheets",
            "printdrawing:Current sheet",
            "printdrawing:Range",
        ];
        for (r, k) in rs.into_iter().zip(keys) {
            crate::tips::on(r, k, "Sheets", None);
        }
        if w.which == Which::Range {
            field(
                ui,
                &mut w.range,
                "Sheet range",
                "printdrawing:Range text",
                90.0,
            );
        }
    });
    ui.separator();
    ui.label(RichText::new("Paper").strong());
    for row in [0..5usize, 5..11] {
        let options: Vec<(usize, &str, String)> = row
            .map(|i| (i, PAPERS[i], format!("Paper {}", PAPERS[i])))
            .collect();
        let options: Vec<(usize, &str, &str)> = options
            .iter()
            .map(|(i, p, n)| (*i, *p, n.as_str()))
            .collect();
        for r in paint::segmented(ui, &mut w.paper, &options) {
            crate::tips::on(r, "printdrawing:Paper", "Paper", None);
        }
    }
    ui.horizontal(|ui| {
        ui.label("Direction");
        let rs = paint::segmented(
            ui,
            &mut w.turn,
            &[
                (Turn::Auto, "Auto", "Direction follows the sheet"),
                (Turn::Portrait, "Portrait", "Portrait paper"),
                (Turn::Landscape, "Landscape", "Landscape paper"),
            ],
        );
        for r in rs {
            crate::tips::on(r, "printdrawing:Orientation", "Direction", None);
        }
    });
    let slider = paint::slider(
        ui,
        egui::Slider::new(&mut w.margin, 0.0..=50.0)
            .suffix(" mm")
            .text("Margin"),
    );
    crate::tips::on(slider, "printdrawing:Margin", "Margin", None);
    ui.separator();
    ui.label(RichText::new("Scale").strong());
    ui.horizontal(|ui| {
        let rs = paint::segmented(
            ui,
            &mut w.scale,
            &[
                (Scale::Fit, "Fit to page", "Scale to fit the page"),
                (Scale::True, "1:1", "Print at true size"),
                (Scale::Custom, "Custom", "Print at a scale of your own"),
            ],
        );
        let keys = [
            "printdrawing:Fit",
            "printdrawing:True size",
            "printdrawing:Custom scale",
        ];
        for (r, k) in rs.into_iter().zip(keys) {
            crate::tips::on(r, k, "Scale", None);
        }
        if w.scale == Scale::Custom {
            field(
                ui,
                &mut w.scale_text,
                "Print scale",
                "printdrawing:Scale text",
                80.0,
            );
        }
    });
    let c = paint::checkbox(ui, &mut w.check, "Draw a 100 mm bar to check the size");
    crate::tips::on(c, "printdrawing:Check bar", "Check bar", None);
    ui.separator();
    ui.label(RichText::new("What would be printed").strong());
    match w.plan["pages"].as_array() {
        Some(pages) if !pages.is_empty() => {
            for p in pages {
                let pm = &p["paper_mm"];
                let line = format!(
                    "Page {}: {} on {} x {} mm at {:.1} %, 100 mm becomes {:.1} mm{}",
                    p["page"],
                    p["sheet"].as_str().unwrap_or(""),
                    pm[0],
                    pm[1],
                    p["percent"].as_f64().unwrap_or(0.0),
                    p["printed_100mm"].as_f64().unwrap_or(0.0),
                    if p["cropped"] == json!(true) {
                        " (cut off at the edges)"
                    } else {
                        ""
                    }
                );
                ui.label(line);
            }
        }
        _ => {
            ui.label(RichText::new("Nothing to print with these choices.").weak());
        }
    }
}

fn footer(ui: &mut egui::Ui, w: &mut PrintDrawingWin, print: &mut bool) {
    ui.horizontal(|ui| {
        ui.label("File");
        field(ui, &mut w.path, "PDF file name", "printdrawing:Path", 260.0);
        let r = ui.button("Print to PDF");
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Print to PDF"));
        if crate::tips::on(r, "printdrawing:Print", "Print to PDF", None).clicked() {
            *print = true;
        }
    });
    let rep = paint::checkbox(ui, &mut w.replace, "Replace a file of the same name");
    crate::tips::on(rep, "printdrawing:Replace", "Replace", None);
    if !w.note.is_empty() {
        ui.label(RichText::new(w.note.clone()).weak());
    }
}

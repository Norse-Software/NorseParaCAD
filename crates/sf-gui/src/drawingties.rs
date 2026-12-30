//! What is written on a drawing and no longer follows the model, in the drawing's panel: each such
//! note, cut line, detail circle and hole table with why it is marked, and what can be done about
//! it. `Tie again` takes the clicks that show what the note is about, and `Keep` says it is right
//! as it stands; both are `drawing.tie_annotation`.

use eframe::egui::{self, WidgetInfo, WidgetType};
use serde_json::json;
use sf_bridge::{DrawingInfo, MarkedInfo};

use crate::shell::Shell;
use crate::sketchedit::V2;

/// The name of the tool of the sheet that ties a note to what is clicked.
pub const TOOL: &str = "Tie Again";

/// How many are listed; the rest are counted.
const LISTED: usize = 8;

const TIE_TIP: &str = "drawing:Tie again";
const KEEP_TIP: &str = "drawing:Keep as it stands";

pub fn tip_keys() -> Vec<String> {
    [TIE_TIP, KEEP_TIP].map(str::to_owned).to_vec()
}

/// How many clicks show what a note of a kind is about.
fn clicks(kind: &str) -> usize {
    match kind {
        "angular" => 3,
        "linear" | "aligned" | "ordinate" | "centreline" => 2,
        _ => 1,
    }
}

/// What the note of a kind is called in the window.
fn words(kind: &str) -> String {
    kind.replace('_', " ")
}

fn button(ui: &mut egui::Ui, text: &str, name: String, tip: &str) -> egui::Response {
    let b = ui.small_button(text);
    b.widget_info(move || WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
    crate::tips::on(b, tip, text, None)
}

impl Shell {
    /// The list of what no longer follows the model; nothing when everything does.
    pub fn ties_ui(&mut self, ui: &mut egui::Ui, info: &DrawingInfo) {
        let marked = &info.report.sick;
        if marked.is_empty() {
            return;
        }
        let warning = crate::theme::tokens_of(ui).warning;
        ui.colored_label(
            warning,
            if marked.len() == 1 {
                "1 note no longer follows the model".to_owned()
            } else {
                format!("{} notes no longer follow the model", marked.len())
            },
        );
        for m in marked.iter().take(LISTED) {
            let name = format!("{} {}", words(&m.kind), m.id);
            ui.label(format!("{name} on {}: {}", m.view, m.why));
            ui.horizontal(|ui| {
                // (a cut line, a circle and a table are given again where they are made)
                let note = info
                    .sheet()
                    .is_some_and(|s| s.notes.iter().any(|n| n.id == m.id));
                if note && button(ui, "Tie again", format!("Tie {name} again"), TIE_TIP).clicked() {
                    self.arm_tie(m);
                }
                if button(ui, "Keep", format!("Keep {name}"), KEEP_TIP).clicked() {
                    self.drawing_command(
                        "drawing.tie_annotation",
                        json!({"sheet": m.sheet, "annotation": m.id, "keep": true}),
                    );
                }
            });
        }
        if marked.len() > LISTED {
            ui.label(format!("and {} more", marked.len() - LISTED));
        }
    }

    fn arm_tie(&mut self, m: &MarkedInfo) {
        self.sheet_clicks.clear();
        self.sheet_tool = Some(TOOL.to_owned());
        self.markup.tie = Some((m.id, m.kind.clone()));
        self.sheet_sel = Some(crate::drawingui::SheetPick::Note(m.id));
        self.status = prompt(&m.kind, 0);
    }

    /// A click of the tool at a place on the sheet.
    pub fn tie_click(&mut self, i: usize, p: V2) {
        let Some((id, kind)) = self.markup.tie.clone() else {
            self.sheet_tool = None;
            return;
        };
        let view = self
            .docs
            .get(i)
            .and_then(|d| d.drawing.as_ref())
            .and_then(|d| {
                let s = d.sheet()?;
                let on = s.notes.iter().find(|n| n.id == id)?.view;
                s.views.iter().find(|v| v.id == on)
            });
        let Some((view, at)) = view.map(|v| (v.id, v.at)) else {
            self.sheet_tool = None;
            self.markup.tie = None;
            self.status = format!("{TOOL}: the note is not on this sheet any more");
            return;
        };
        self.sheet_clicks.push((view, [p[0] - at[0], p[1] - at[1]]));
        if self.sheet_clicks.len() < clicks(&kind) {
            self.status = prompt(&kind, self.sheet_clicks.len());
            return;
        }
        let points: Vec<V2> = self.sheet_clicks.drain(..).map(|(_, r)| r).collect();
        let args = if points.len() == 1 {
            json!({"annotation": id, "at": points[0]})
        } else {
            let list: Vec<_> = points.iter().map(|p| json!({"at": p})).collect();
            json!({"annotation": id, "points": list})
        };
        self.sheet_tool = None;
        self.markup.tie = None;
        self.drawing_command("drawing.tie_annotation", args);
    }
}

fn prompt(kind: &str, done: usize) -> String {
    let what = match (kind, done) {
        ("angular", 0) => "click a point on the first arm",
        ("angular", 1) => "click the corner",
        ("angular", _) => "click a point on the second arm",
        ("centreline", 0) => "click one end of the hole or the shaft",
        ("centreline", _) => "click the other end",
        ("linear" | "aligned" | "ordinate", 0) => {
            "click the first point (a corner or the middle of a hole)"
        }
        ("linear" | "aligned" | "ordinate", _) => "click the second point",
        ("leader", _) => "click the hole or the chamfer the note is about",
        _ => "click the circle",
    };
    format!("{TOOL}: {what}")
}

//! The markup of a drawing in the window: centre marks and lines, hole and chamfer notes, stacks of
//! dimensions (baseline, chain, ordinate), tolerances and fits, and the tables (holes, revisions,
//! anything typed in) that can be dragged on the sheet. Every change is one of the commands an
//! agent gives (`drawing.add_centremark`, `drawing.add_baseline_dimensions`, `drawing.add_hole_table`,
//! `drawing.set_annotation` ...); this file is only the clicks, the options and the dialogs.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, WidgetInfo, WidgetType, vec2};
use serde_json::{Value, json};
use sf_bridge::{NoteInfo, SheetInfo, TableInfo};

use crate::shell::Shell;
use crate::sketchedit::V2;

/// The tools of the sheet that take clicks on a view (or, for the hole table, on the sheet).
pub const TOOLS: [&str; 8] = [
    "Centre Mark",
    "Centre Line",
    "Hole Note",
    "Chamfer Dimension",
    "Baseline",
    "Chain",
    "Ordinate",
    "Hole Table",
];

/// The buttons that do something at once or open a window, not a tool.
pub const ACTIONS: [&str; 3] = ["Auto Centre Marks", "Revision Table", "Custom Table"];

pub fn is_tool(name: &str) -> bool {
    TOOLS.contains(&name)
        || crate::drawingsymbols::is_tool(name)
        || crate::drawingnotes::is_tool(name)
}

pub fn is_action(name: &str) -> bool {
    ACTIONS.contains(&name) || crate::drawingnotes::is_action(name)
}

/// A stack of dimensions: clicks are collected until Enter.
pub fn is_stack(tool: &str) -> bool {
    matches!(tool, "Baseline" | "Chain" | "Ordinate") || crate::drawingnotes::is_tool(tool)
}

/// The dimensions a tolerance and a fit may go on.
const TOLERANT: [&str; 5] = ["linear", "aligned", "radius", "diameter", "ordinate"];

const TOLERANCE_KINDS: [(&str, &str); 6] = [
    ("none", "None"),
    ("symmetric", "Symmetric"),
    ("limits", "Limits"),
    ("deviation", "Deviation"),
    ("fit", "From fit"),
    ("fit_limits", "From fit (limits)"),
];

/// The words of the tolerance kinds, for the drop-down.
fn tolerance_labels() -> Vec<&'static str> {
    TOLERANCE_KINDS.iter().map(|(_, label)| *label).collect()
}

/// What the person has typed for a tolerance and a fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TolForm {
    /// An index into the kinds: none, symmetric, limits, deviation, from fit, from fit (limits).
    pub kind: usize,
    pub plus: String,
    pub minus: String,
    pub fit: String,
}

/// A number typed in a box: blank is nothing, a comma is a point, a word is an error.
fn number(text: &str, what: &str) -> Result<Option<f64>, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(Some(v)),
        _ => Err(format!("{what} needs a number")),
    }
}

impl TolForm {
    fn from_note(n: &NoteInfo) -> TolForm {
        match &n.tolerance {
            Some(t) => TolForm {
                kind: TOLERANCE_KINDS
                    .iter()
                    .position(|(k, _)| *k == t.kind)
                    .unwrap_or(1),
                plus: crate::params::trim_number(t.plus),
                minus: if t.kind == "symmetric" {
                    String::new()
                } else {
                    crate::params::trim_number(t.minus)
                },
                fit: n.fit.clone(),
            },
            None => TolForm {
                fit: n.fit.clone(),
                ..TolForm::default()
            },
        }
    }

    /// The `tolerance` argument of a command: nothing for a new dimension with none chosen,
    /// `{kind: none}` for one that takes a tolerance off.
    pub fn tolerance(&self, taking_off: bool) -> Result<Option<Value>, String> {
        let kind = TOLERANCE_KINDS.get(self.kind).map_or("none", |k| k.0);
        Ok(match kind {
            "none" => taking_off.then(|| json!({"kind": "none"})),
            "symmetric" => {
                let Some(p) = number(&self.plus, "The plus")? else {
                    return Err("A symmetric tolerance needs its number in the plus box".into());
                };
                Some(json!({"kind": "symmetric", "plus": p}))
            }
            // the numbers come from the fit class and the size: the session works them out
            "fit" | "fit_limits" => {
                if self.fit.trim().is_empty() {
                    return Err("A tolerance from a fit needs the fit class in the fit box".into());
                }
                Some(json!({"kind": kind}))
            }
            _ => {
                let p = number(&self.plus, "The plus")?.unwrap_or(0.0);
                let m = number(&self.minus, "The minus")?.unwrap_or(0.0);
                Some(json!({"kind": kind, "plus": p, "minus": m}))
            }
        })
    }

    /// Put the tolerance and the fit among a command's arguments.
    pub fn put(&self, args: &mut Value, taking_off: bool) -> Result<(), String> {
        if let Some(t) = self.tolerance(taking_off)? {
            args["tolerance"] = t;
        }
        let fit = self.fit.trim();
        if taking_off || !fit.is_empty() {
            args["fit"] = json!(fit);
        }
        Ok(())
    }
}

/// A table being dragged on the sheet.
#[derive(Debug, Clone)]
pub struct TableDrag {
    pub id: i64,
    /// Where it was placed, and where the pointer was (on the sheet) when the drag began.
    pub from: V2,
    pub start: V2,
    pub now: V2,
    /// The table's rectangle when the drag began: left, bottom, right, top.
    pub bounds: [f64; 4],
}

/// A view being dragged on the sheet.
#[derive(Debug, Clone)]
pub struct ViewDrag {
    pub id: i64,
    /// Where its middle was, and where the pointer was (on the sheet) when the drag began.
    pub from: V2,
    pub start: V2,
    pub now: V2,
    /// Its size on the paper.
    pub size: V2,
}

#[derive(Debug, Clone, Default)]
pub struct RevisionForm {
    pub title: String,
    pub rows: Vec<[String; 4]>,
}

#[derive(Debug, Clone)]
pub struct CustomForm {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Everything the markup tools remember between frames.
#[derive(Debug, Default)]
pub struct Markup {
    /// The hole note's style: 0 plain, 1 thread by pitch, 2 tapped; and a depth for a blind hole.
    pub hole_style: usize,
    pub hole_depth: String,
    /// The direction of a stack of dimensions, and the room between lines.
    pub vertical: bool,
    pub spacing: String,
    /// The tolerance and fit a new dimension is made with.
    pub tol: TolForm,
    /// The form of the dimension picked in the list: its id, what it was made from, the form.
    pub edit_tol: Option<(i64, String, TolForm)>,
    /// The title a hole table is made with.
    pub table_title: String,
    /// A table armed with Move, and one being dragged.
    pub moving: Option<i64>,
    pub drag: Option<TableDrag>,
    /// A view being dragged (a press on a view and a move with the left button).
    pub view_drag: Option<ViewDrag>,
    /// Where the outline of the table being carried was drawn last (left, bottom, right, top).
    pub shown: Option<[f64; 4]>,
    pub revision: Option<RevisionForm>,
    pub custom: Option<CustomForm>,
    /// The window of a symbol tool (surface texture, weld, edge, tolerance frame, datums).
    pub symbols: crate::drawingsymbols::Symbols,
    /// The note that is being tied to the model again: its id and kind.
    pub tie: Option<(i64, String)>,
    /// The windows of the leader note and of the table from CSV text.
    pub notes: crate::drawingnotes::Notes,
}

impl Markup {
    /// Whether a window of the markup is open (Escape closes it).
    pub fn window_open(&self) -> bool {
        self.revision.is_some() || self.custom.is_some() || self.notes.window_open()
    }
}

/// A box to type in, with the name a screen reader (and a test) finds it by.
fn field(ui: &mut egui::Ui, text: &mut String, width: f32, name: &str) -> egui::Response {
    let t = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    let name = name.to_owned();
    t.widget_info(move || WidgetInfo::labeled(WidgetType::TextEdit, true, name.clone()));
    t
}

/// A button with a name and a tip.
fn button(ui: &mut egui::Ui, text: &str, name: &str, tip: &str) -> egui::Response {
    let b = ui.button(text);
    let n = name.to_owned();
    b.widget_info(move || WidgetInfo::labeled(WidgetType::Button, true, n.clone()));
    crate::tips::on(b, tip, text, None)
}

fn small_button(ui: &mut egui::Ui, text: &str, name: &str, tip: &str) -> egui::Response {
    let b = ui.small_button(text);
    let n = name.to_owned();
    b.widget_info(move || WidgetInfo::labeled(WidgetType::Button, true, n.clone()));
    crate::tips::on(b, tip, name, None)
}

/// A drop-down of words, giving the index chosen.
fn choice(ui: &mut egui::Ui, label: &str, items: &[&str], chosen: &mut usize) {
    choice_tip(ui, label, items, chosen, None);
}

/// A drop-down of words with a tip (the key of its short and long line).
fn choice_tip(
    ui: &mut egui::Ui,
    label: &str,
    items: &[&str],
    chosen: &mut usize,
    tip: Option<&str>,
) {
    let shown = items.get(*chosen).copied().unwrap_or("").to_owned();
    let r = egui::ComboBox::from_id_salt(("markup", label))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (k, name) in items.iter().enumerate() {
                if ui.selectable_label(*chosen == k, *name).clicked() {
                    *chosen = k;
                }
            }
        });
    let name = label.to_owned();
    r.response
        .widget_info(move || WidgetInfo::labeled(WidgetType::ComboBox, true, name.clone()));
    if let Some(key) = tip {
        crate::tips::on(r.response, key, label, None);
    }
}

/// The tips of the tolerance panel's own controls.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = ["drawing:Tolerance kind", "drawing:Fit"]
        .iter()
        .map(|k| (*k).to_owned())
        .collect();
    keys.extend(crate::drawingnotes::tip_keys());
    keys.extend(crate::drawingties::tip_keys());
    keys
}

fn table_name(t: &TableInfo) -> String {
    format!("{} table {}", t.kind, t.id)
}

impl Shell {
    // ------------------------------------------------------------------ the panel

    /// The options of the tool in use, under its name.
    pub fn markup_tool_panel(&mut self, ui: &mut egui::Ui, tool: &str, sheet: Option<&SheetInfo>) {
        match tool {
            "Hole Note" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Style");
                    choice(
                        ui,
                        "Hole note style",
                        &["Plain", "Thread by pitch", "Tapped"],
                        &mut self.markup.hole_style,
                    );
                    ui.label("Depth (blank: through)");
                    field(ui, &mut self.markup.hole_depth, 44.0, "Hole note depth");
                });
            }
            "Baseline" | "Chain" | "Ordinate" => {
                let ordinate = tool == "Ordinate";
                ui.horizontal_wrapped(|ui| {
                    ui.label("Direction");
                    let mut k = usize::from(self.markup.vertical);
                    choice(ui, "Stack direction", &["Horizontal", "Vertical"], &mut k);
                    self.markup.vertical = k == 1;
                    let (label, hint) = if ordinate {
                        ("Offset", "-8")
                    } else {
                        ("Spacing", "8")
                    };
                    ui.label(label);
                    let t = ui.add(
                        egui::TextEdit::singleline(&mut self.markup.spacing)
                            .desired_width(44.0)
                            .hint_text(hint),
                    );
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, format!("Stack {label}"))
                    });
                    if button(ui, "Finish", "Finish the dimensions", "drawing:Finish").clicked() {
                        let a = self.active;
                        self.markup_finish_stack(a);
                    }
                });
            }
            "Hole Table" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Title (blank: HOLE TABLE)");
                    field(ui, &mut self.markup.table_title, 110.0, "Hole table title");
                });
                let view = sheet.and_then(|s| {
                    let id = self.active_view_id(s, None)?;
                    s.views.iter().find(|v| v.id == id)
                });
                ui.label(match view {
                    Some(v) => format!("Holes of {}", v.label),
                    None => "Add a view first".to_owned(),
                });
            }
            "Dimension" | "Radius" | "Diameter" => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tolerance");
                    choice_tip(
                        ui,
                        "New tolerance kind",
                        &tolerance_labels(),
                        &mut self.markup.tol.kind,
                        Some("drawing:Tolerance kind"),
                    );
                    ui.label("+");
                    field(ui, &mut self.markup.tol.plus, 40.0, "New tolerance plus");
                    ui.label("-");
                    field(ui, &mut self.markup.tol.minus, 40.0, "New tolerance minus");
                    ui.label("Fit");
                    let f = field(ui, &mut self.markup.tol.fit, 40.0, "New fit");
                    crate::tips::on(f, "drawing:Fit", "Fit", None);
                });
            }
            _ => {}
        }
    }

    /// The tolerance and fit of the dimension picked in the list.
    pub fn markup_selection_ui(&mut self, ui: &mut egui::Ui, sheet: &SheetInfo) {
        let Some(crate::drawingui::SheetPick::Note(id)) = self.sheet_sel else {
            self.markup.edit_tol = None;
            return;
        };
        let Some(note) = sheet
            .notes
            .iter()
            .find(|n| n.id == id && TOLERANT.contains(&n.kind.as_str()))
        else {
            self.markup.edit_tol = None;
            return;
        };
        let made = format!("{:?}|{}", note.tolerance, note.fit);
        // a dimension picked just now: its form is brought into sight (it stands under the list
        // of notes, which can reach below the panel)
        let picked_now = self
            .markup
            .edit_tol
            .as_ref()
            .is_none_or(|(i, _, _)| *i != id);
        if self
            .markup
            .edit_tol
            .as_ref()
            .is_none_or(|(i, m, _)| *i != id || *m != made)
        {
            self.markup.edit_tol = Some((id, made, TolForm::from_note(note)));
        }
        let top = ui.cursor().top();
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Tolerance of the dimension picked").weak());
        let Some((_, _, form)) = self.markup.edit_tol.as_mut() else {
            return;
        };
        let mut apply = false;
        ui.horizontal_wrapped(|ui| {
            choice_tip(
                ui,
                "Tolerance kind",
                &tolerance_labels(),
                &mut form.kind,
                Some("drawing:Tolerance kind"),
            );
            ui.label("+");
            field(ui, &mut form.plus, 40.0, "Tolerance plus");
            ui.label("-");
            field(ui, &mut form.minus, 40.0, "Tolerance minus");
            ui.label("Fit");
            let f = field(ui, &mut form.fit, 40.0, "Fit");
            crate::tips::on(f, "drawing:Fit", "Fit", None);
            apply = button(
                ui,
                "Apply",
                "Apply the tolerance",
                "drawing:Apply tolerance",
            )
            .clicked();
        });
        let drawn = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        if picked_now {
            ui.scroll_to_rect_animation(drawn, None, egui::style::ScrollAnimation::none());
        }
        if apply {
            let mut args = json!({"annotation": id});
            match form.put(&mut args, true) {
                Ok(()) => self.drawing_command("drawing.set_annotation", args),
                Err(e) => self.status = format!("Tolerance: {e}"),
            }
        }
    }

    /// The tables of the sheet, to move and to take off.
    pub fn markup_tables_ui(&mut self, ui: &mut egui::Ui, sheet: &SheetInfo) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Tables").weak());
        if sheet.tables.is_empty() {
            ui.label("None yet.");
        }
        let mut remove = None;
        for t in &sheet.tables {
            ui.horizontal_wrapped(|ui| {
                let name = table_name(t);
                let shown = if t.title.is_empty() {
                    format!("{}: {} rows", t.kind, t.rows.len())
                } else {
                    format!("{}: {} ({} rows)", t.kind, t.title, t.rows.len())
                };
                ui.label(shown);
                let armed = self.markup.moving == Some(t.id);
                let m = ui.selectable_label(armed, "Move");
                let label = format!("Move {name}");
                m.widget_info(move || {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, armed, label.clone())
                });
                if crate::tips::on(m, "drawing:Move table", "Move", None).clicked() {
                    self.markup.moving = if armed { None } else { Some(t.id) };
                    self.status = if armed {
                        "Move is off".into()
                    } else {
                        "Move: drag the table on the sheet".into()
                    };
                }
                if small_button(ui, "x", &format!("Remove {name}"), "drawing:Remove table")
                    .clicked()
                {
                    remove = Some(t.id);
                }
            });
        }
        if let Some(id) = remove {
            if self.markup.moving == Some(id) {
                self.markup.moving = None;
            }
            self.drawing_command("drawing.remove_annotation", json!({"id": id}));
        }
    }

    // ------------------------------------------------------------------ the clicks

    /// The view a command that takes a view works on: the one picked in the list, else the one under
    /// the click, else the first.
    fn active_view_id(&self, sheet: &SheetInfo, under: Option<i64>) -> Option<i64> {
        if let Some(crate::drawingui::SheetPick::View(v)) = self.sheet_sel
            && sheet.views.iter().any(|x| x.id == v)
        {
            return Some(v);
        }
        under.or_else(|| sheet.views.first().map(|v| v.id))
    }

    /// A click of the hole table tool: the place on the sheet where the table goes.
    pub fn hole_table_click(&mut self, i: usize, p: V2) {
        let Some(sheet) = self
            .docs
            .get(i)
            .and_then(|d| d.drawing.as_ref())
            .and_then(|d| d.sheet())
            .cloned()
        else {
            return;
        };
        let under = self.view_at(i, p).map(|v| v.id);
        let Some(view) = self.active_view_id(&sheet, under) else {
            self.status = "Hole Table: the sheet has no view yet".into();
            return;
        };
        let mut args = json!({"view": view, "at": [round2(p[0]), round2(p[1])],
                              "corner": "top-left"});
        let title = self.markup.table_title.trim();
        if !title.is_empty() {
            args["title"] = json!(title);
        }
        self.drawing_command("drawing.add_hole_table", args);
    }

    /// The clicks of a tool are all made: give the command.
    pub fn markup_tool_done(&mut self, tool: &str, view: i64, points: &[V2]) {
        let at = |q: &V2| json!({"at": q});
        match tool {
            t if crate::drawingsymbols::is_tool(t) => self.symbol_click_done(t, view, points[0]),
            "Centre Mark" => self.drawing_command(
                "drawing.add_centremark",
                json!({"view": view, "at": points[0]}),
            ),
            "Centre Line" => self.drawing_command(
                "drawing.add_centreline",
                json!({"view": view, "between": [points[0], points[1]]}),
            ),
            "Chamfer Dimension" => self.drawing_command(
                "drawing.add_chamfer_dimension",
                json!({"view": view, "points": [at(&points[0]), at(&points[1])]}),
            ),
            "Hole Note" => {
                // the text sits where the second click was, from the place of the first
                let mut args = json!({
                    "view": view,
                    "at": points[0],
                    "offset": [round2(points[1][0] - points[0][0]),
                               round2(points[1][1] - points[0][1])],
                });
                match self.markup.hole_style {
                    1 => args["thread_style"] = json!("pitch"),
                    2 => args["thread_style"] = json!("tapped"),
                    _ => {}
                }
                match number(&self.markup.hole_depth, "The depth") {
                    Ok(Some(d)) => args["depth"] = json!(d),
                    Ok(None) => {}
                    Err(e) => {
                        self.status = format!("Hole Note: {e}");
                        return;
                    }
                }
                self.drawing_command("drawing.add_hole_note", args);
            }
            _ => {}
        }
    }

    /// Enter in a stack of dimensions: the first click was the datum, the rest the points.
    pub fn markup_finish_stack(&mut self, _i: usize) {
        let Some(tool) = self.sheet_tool.clone().filter(|t| is_stack(t)) else {
            return;
        };
        if crate::drawingnotes::is_tool(&tool) {
            self.leader_note_finish();
            return;
        }
        if self.sheet_clicks.len() < 2 {
            self.status =
                format!("{tool}: click the origin, then at least one point, then press Enter");
            return;
        }
        let view = self.sheet_clicks[0].0;
        let points: Vec<V2> = self.sheet_clicks.drain(..).map(|(_, r)| r).collect();
        let spec: Vec<Value> = points[1..].iter().map(|q| json!({"at": q})).collect();
        let mut args = json!({
            "view": view,
            "origin": {"at": points[0]},
            "points": spec,
            "direction": if self.markup.vertical { "vertical" } else { "horizontal" },
        });
        match number(&self.markup.spacing, "The spacing") {
            Ok(Some(s)) => {
                args[if tool == "Ordinate" {
                    "offset"
                } else {
                    "spacing"
                }] = json!(s);
            }
            Ok(None) => {}
            Err(e) => {
                self.status = format!("{tool}: {e}");
                self.sheet_clicks = points.iter().map(|q| (view, *q)).collect();
                return;
            }
        }
        let name = match tool.as_str() {
            "Baseline" => "drawing.add_baseline_dimensions",
            "Chain" => "drawing.add_chain_dimensions",
            _ => "drawing.add_ordinate_dimensions",
        };
        self.drawing_command(name, args);
    }

    /// The buttons that do not take clicks: Auto Centre Marks and the two tables with a window.
    pub fn markup_action(&mut self, name: &str) {
        if crate::drawingnotes::is_action(name) {
            self.notes_action(name);
            return;
        }
        if !self.drawing_in_front() {
            self.status = format!("{name}: it works on a drawing");
            return;
        }
        match name {
            "Auto Centre Marks" => {
                let sheet = self
                    .docs
                    .get(self.active)
                    .and_then(|d| d.drawing.as_ref())
                    .and_then(|d| d.sheet())
                    .cloned();
                match sheet.and_then(|s| self.active_view_id(&s, None)) {
                    Some(view) => {
                        self.drawing_command("drawing.auto_centremarks", json!({"view": view}))
                    }
                    None => self.status = "Auto Centre Marks: the sheet has no view yet".into(),
                }
            }
            "Revision Table" => {
                self.markup.revision = Some(RevisionForm {
                    title: String::new(),
                    rows: vec![Default::default()],
                });
                self.status = "Revision Table: fill in the rows".into();
            }
            _ => {
                self.markup.custom = Some(CustomForm {
                    title: String::new(),
                    columns: vec!["Column 1".into(), "Column 2".into()],
                    rows: vec![vec![String::new(); 2]],
                });
                self.status = "Custom Table: write the columns and the rows".into();
            }
        }
    }

    // ------------------------------------------------------------------ dragging a table

    /// Pick a table up (the pointer went down on it, or Move armed one) and carry it. Gives true
    /// while the drag is a table's, so the sheet is not panned by it.
    pub fn table_drag(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        tables: &[TableInfo],
        to_world: &dyn Fn(Pos2) -> V2,
    ) -> bool {
        if resp.drag_started_by(egui::PointerButton::Primary)
            && (self.sheet_tool.is_none() || self.markup.moving.is_some())
        {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos());
            if let Some(p) = press {
                let w = to_world(p);
                let hit = |t: &&TableInfo| {
                    let b = t.bounds();
                    w[0] >= b[0] && w[0] <= b[2] && w[1] >= b[1] && w[1] <= b[3]
                };
                let chosen = match self.markup.moving {
                    Some(id) => tables.iter().find(|t| t.id == id),
                    None => tables.iter().rev().find(hit),
                };
                if let Some(t) = chosen {
                    self.markup.drag = Some(TableDrag {
                        id: t.id,
                        from: t.at,
                        start: w,
                        now: w,
                        bounds: t.bounds(),
                    });
                }
            }
        }
        let Some(mut d) = self.markup.drag.clone() else {
            return false;
        };
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            d.now = to_world(p);
        }
        if resp.drag_stopped() || (!resp.dragged() && !resp.drag_started()) {
            self.markup.drag = None;
            self.markup.moving = None;
            let (dx, dy) = (d.now[0] - d.start[0], d.now[1] - d.start[1]);
            if dx.hypot(dy) > 1e-6 {
                self.drawing_command(
                    "drawing.set_annotation",
                    json!({"annotation": d.id,
                           "at": [round2(d.from[0] + dx), round2(d.from[1] + dy)]}),
                );
            }
        } else {
            self.markup.drag = Some(d);
        }
        true
    }

    /// Pick a view up (the left button went down on it) and carry it; on release it is put where
    /// the pointer took it (`drawing.set_view`). Gives true while the drag is a view's, so the
    /// sheet is not panned by it.
    pub fn view_drag(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        doc: usize,
        to_world: &dyn Fn(Pos2) -> V2,
    ) -> bool {
        if resp.drag_started_by(egui::PointerButton::Primary)
            && self.sheet_tool.is_none()
            && self.markup.moving.is_none()
        {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos());
            if let Some(p) = press {
                let w = to_world(p);
                if let Some(v) = self.view_at(doc, w) {
                    self.markup.view_drag = Some(ViewDrag {
                        id: v.id,
                        from: v.at,
                        start: w,
                        now: w,
                        size: v.size.unwrap_or([0.0, 0.0]),
                    });
                }
            }
        }
        let Some(mut d) = self.markup.view_drag.clone() else {
            return false;
        };
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            d.now = to_world(p);
        }
        if resp.drag_stopped() || (!resp.dragged() && !resp.drag_started()) {
            self.markup.view_drag = None;
            let (dx, dy) = (d.now[0] - d.start[0], d.now[1] - d.start[1]);
            if dx.hypot(dy) > 1e-6 {
                self.drawing_command(
                    "drawing.set_view",
                    json!({"view": d.id, "at": [round2(d.from[0] + dx), round2(d.from[1] + dy)]}),
                );
            }
        } else {
            self.markup.view_drag = Some(d);
        }
        true
    }

    /// The outline of the view being dragged, where it would land.
    pub fn view_drag_paint(
        &self,
        painter: &egui::Painter,
        at: &dyn Fn(V2) -> Pos2,
        accent: Color32,
    ) {
        let Some(d) = &self.markup.view_drag else {
            return;
        };
        let m = [
            d.from[0] + d.now[0] - d.start[0],
            d.from[1] + d.now[1] - d.start[1],
        ];
        let r = Rect::from_two_pos(
            at([m[0] - d.size[0] / 2.0, m[1] - d.size[1] / 2.0]),
            at([m[0] + d.size[0] / 2.0, m[1] + d.size[1] / 2.0]),
        );
        let blue = accent;
        painter.rect_filled(r, 0.0, blue.gamma_multiply(0.15));
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, blue), egui::StrokeKind::Middle);
    }

    /// The outline of the table being dragged, where it would land.
    pub fn table_drag_paint(
        &mut self,
        painter: &egui::Painter,
        at: &dyn Fn(V2) -> Pos2,
        accent: Color32,
    ) {
        let Some(d) = &self.markup.drag else {
            self.markup.shown = None;
            return;
        };
        let (dx, dy) = (d.now[0] - d.start[0], d.now[1] - d.start[1]);
        let b = [
            d.bounds[0] + dx,
            d.bounds[1] + dy,
            d.bounds[2] + dx,
            d.bounds[3] + dy,
        ];
        self.markup.shown = Some(b);
        let r = Rect::from_two_pos(at([b[0], b[1]]), at([b[2], b[3]]));
        let blue = accent;
        painter.rect_filled(r, 0.0, blue.gamma_multiply(0.15));
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, blue), egui::StrokeKind::Middle);
    }

    // ------------------------------------------------------------------ the windows

    /// Escape closes a window of the markup; gives whether one was open.
    pub fn markup_escape(&mut self) -> bool {
        let open = self.markup.window_open();
        self.markup.revision = None;
        self.markup.custom = None;
        self.markup.notes.note = None;
        self.markup.notes.table = None;
        self.markup.notes.edit = None;
        open
    }

    /// The windows of the revision table and of the table typed in.
    pub fn markup_ui(&mut self, ctx: &egui::Context) {
        self.revision_ui(ctx);
        self.custom_ui(ctx);
        self.symbols_ui(ctx);
        self.notes_ui(ctx);
    }

    fn revision_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.revision.clone() else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        egui::Window::new("Revision table")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("One row for each revision.");
                ui.horizontal(|ui| {
                    ui.label("Title (blank: REVISIONS)");
                    field(ui, &mut form.title, 140.0, "Revision table title");
                });
                let widths = [44.0, 200.0, 80.0, 60.0];
                let names = ["rev", "description", "date", "by"];
                let mut remove = None;
                egui::Grid::new("revision-rows").show(ui, |ui| {
                    for h in ["REV", "DESCRIPTION", "DATE", "BY"] {
                        ui.label(egui::RichText::new(h).weak());
                    }
                    ui.end_row();
                    for (n, row) in form.rows.iter_mut().enumerate() {
                        for (c, cell) in row.iter_mut().enumerate() {
                            field(
                                ui,
                                cell,
                                widths[c],
                                &format!("Revision row {} {}", n + 1, names[c]),
                            );
                        }
                        if small_button(
                            ui,
                            "x",
                            &format!("Remove revision row {}", n + 1),
                            "drawing:Remove row",
                        )
                        .clicked()
                        {
                            remove = Some(n);
                        }
                        ui.end_row();
                    }
                });
                if let Some(n) = remove {
                    form.rows.remove(n);
                }
                if button(ui, "Add row", "Add revision row", "drawing:Add row").clicked() {
                    form.rows.push(Default::default());
                }
                ui.horizontal(|ui| {
                    let can = form
                        .rows
                        .iter()
                        .any(|r| r.iter().any(|c| !c.trim().is_empty()));
                    let ok = ui.add_enabled(can, egui::Button::new("OK"));
                    ok.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, can, "Add the revision table")
                    });
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        done = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Cancel the revision table")
                    });
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if done {
            self.markup.revision = None;
            let rows: Vec<Value> = form
                .rows
                .iter()
                .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
                .map(|r| {
                    json!({"rev": r[0].trim(), "description": r[1].trim(),
                           "date": r[2].trim(), "by": r[3].trim()})
                })
                .collect();
            let mut args = json!({"rows": rows});
            if !form.title.trim().is_empty() {
                args["title"] = json!(form.title.trim());
            }
            self.drawing_command("drawing.add_revision_table", args);
        } else if cancel {
            self.markup.revision = None;
        } else {
            self.markup.revision = Some(form);
        }
    }

    fn custom_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.custom.clone() else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        egui::Window::new("Custom table")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("The headings on top, then a row of cells for each line.");
                ui.horizontal(|ui| {
                    ui.label("Title (blank: none)");
                    field(ui, &mut form.title, 140.0, "Custom table title");
                });
                let columns = form.columns.len();
                let (mut remove_row, mut remove_column) = (None, None);
                egui::Grid::new("custom-cells").show(ui, |ui| {
                    for (c, h) in form.columns.iter_mut().enumerate() {
                        field(ui, h, 90.0, &format!("Custom column {} heading", c + 1));
                    }
                    ui.end_row();
                    for c in 0..columns {
                        if columns > 1
                            && small_button(
                                ui,
                                "x",
                                &format!("Remove custom column {}", c + 1),
                                "drawing:Remove column",
                            )
                            .clicked()
                        {
                            remove_column = Some(c);
                        }
                        if columns == 1 {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                    for (r, row) in form.rows.iter_mut().enumerate() {
                        for (c, cell) in row.iter_mut().enumerate() {
                            field(
                                ui,
                                cell,
                                90.0,
                                &format!("Custom row {} column {}", r + 1, c + 1),
                            );
                        }
                        if small_button(
                            ui,
                            "x",
                            &format!("Remove custom row {}", r + 1),
                            "drawing:Remove row",
                        )
                        .clicked()
                        {
                            remove_row = Some(r);
                        }
                        ui.end_row();
                    }
                });
                if let Some(r) = remove_row {
                    form.rows.remove(r);
                }
                if let Some(c) = remove_column {
                    form.columns.remove(c);
                    for row in &mut form.rows {
                        row.remove(c);
                    }
                }
                ui.horizontal(|ui| {
                    if button(ui, "Add row", "Add custom row", "drawing:Add row").clicked() {
                        let n = form.columns.len();
                        form.rows.push(vec![String::new(); n]);
                    }
                    if button(ui, "Add column", "Add custom column", "drawing:Add column").clicked()
                    {
                        let n = form.columns.len() + 1;
                        form.columns.push(format!("Column {n}"));
                        for row in &mut form.rows {
                            row.push(String::new());
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let ok = ui.button("OK");
                    ok.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Add the custom table")
                    });
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        done = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Cancel the custom table")
                    });
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if done {
            self.markup.custom = None;
            let mut args = json!({
                "columns": form.columns.iter().map(|c| c.trim()).collect::<Vec<_>>(),
                "rows": form.rows.iter()
                    .map(|r| r.iter().map(|c| c.trim()).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            });
            if !form.title.trim().is_empty() {
                args["title"] = json!(form.title.trim());
            }
            self.drawing_command("drawing.add_custom_table", args);
        } else if cancel {
            self.markup.custom = None;
        } else {
            self.markup.custom = Some(form);
        }
    }
}

/// A distance on the sheet to hundredths of a millimetre.
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// What to tell the person about the next click of a markup tool.
pub fn prompt(tool: &str, done: usize) -> &'static str {
    match (tool, done) {
        ("Centre Mark", _) => "Centre Mark: click the edge or the middle of a circle",
        ("Centre Line", 0) => "Centre Line: click a point on the first of two parallel lines",
        ("Centre Line", _) => "Centre Line: click a point on the other line",
        ("Hole Note", 0) => "Hole Note: click the edge of the hole",
        ("Hole Note", _) => "Hole Note: click where the note goes",
        ("Chamfer Dimension", 0) => "Chamfer Dimension: click one end of the chamfer's edge",
        ("Chamfer Dimension", _) => "Chamfer Dimension: click the other end",
        ("Baseline" | "Chain" | "Ordinate", 0) => "Click the origin the distances start from",
        ("Baseline" | "Chain" | "Ordinate", _) => {
            "Click each point to dimension, then press Enter (Escape starts again)"
        }
        ("Hole Table", _) => "Hole Table: click where the table goes on the sheet",
        (t, d) if crate::drawingnotes::is_tool(t) => crate::drawingnotes::prompt(d),
        (t, _) if crate::drawingsymbols::is_tool(t) => crate::drawingsymbols::prompt(t),
        _ => "Click on a view",
    }
}

//! The symbols of a drawing in the window: surface texture, weld, edge, tolerance frame, datum
//! feature and datum target. The tools take one click, on an edge of a view, and then a window
//! asks for the rest (the same way the Note tool asks for its words); OK sends the command an
//! agent gives (`drawing.add_surface_texture`, `drawing.add_weld_symbol`, `drawing.add_gdt_frame` ...).

use std::collections::BTreeMap;

use eframe::egui::{self, Align2, WidgetInfo, WidgetType, vec2};
use serde_json::{Value, json};
use sf_bridge::SheetInfo;

use crate::shell::Shell;
use crate::sketchedit::V2;

/// The tools of the sheet that take one click on a view and then a window.
pub const TOOLS: [&str; 6] = [
    "Surface Texture",
    "Weld Symbol",
    "Edge Symbol",
    "Feature Frame",
    "Datum Feature",
    "Datum Target",
];

pub fn is_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// What to tell the person about the click of a symbol tool.
pub fn prompt(tool: &str) -> &'static str {
    match tool {
        "Surface Texture" => "Surface Texture: click the edge the symbol goes on",
        "Weld Symbol" => "Weld Symbol: click the joint the arrow points at",
        "Edge Symbol" => "Edge Symbol: click the edge it is for",
        "Feature Frame" => "Feature Frame: click the edge the frame points at",
        "Datum Feature" => "Datum Feature: click the edge that is the datum",
        "Datum Target" => "Datum Target: click the target point",
        _ => "Click on a view",
    }
}

type Choices = Vec<(String, String)>;

fn pairs(list: &[(&str, &str)]) -> Choices {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[derive(Debug, Clone)]
enum Kind {
    Text,
    Pick(Choices),
    Check,
}

#[derive(Debug, Clone)]
struct Row {
    key: &'static str,
    label: &'static str,
    kind: Kind,
}

fn text(key: &'static str, label: &'static str) -> Row {
    Row {
        key,
        label,
        kind: Kind::Text,
    }
}

fn check(key: &'static str, label: &'static str) -> Row {
    Row {
        key,
        label,
        kind: Kind::Check,
    }
}

fn pick(key: &'static str, label: &'static str, items: &[(&str, &str)]) -> Row {
    Row {
        key,
        label,
        kind: Kind::Pick(pairs(items)),
    }
}

const SURFACE_KINDS: &[(&str, &str)] = &[
    ("machining_required", "Material removal required"),
    ("basic", "Any way of making it"),
    ("machining_prohibited", "Material removal prohibited"),
];
const LAYS: &[(&str, &str)] = &[
    ("", "No lay symbol"),
    ("=", "Parallel (=)"),
    ("perp", "Perpendicular"),
    ("x", "Crossed (X)"),
    ("m", "Many directions (M)"),
    ("c", "Circular (C)"),
    ("r", "Radial (R)"),
];
const WELD_KINDS: &[(&str, &str)] = &[
    ("", "No weld"),
    ("fillet", "Fillet"),
    ("square", "Square butt"),
    ("v", "V"),
    ("bevel", "Bevel (half V)"),
    ("u", "U"),
    ("j", "J"),
];
const EDGE_KINDS: &[(&str, &str)] = &[
    ("break", "Edge broken (-)"),
    ("burr", "Burr allowed (+)"),
    ("either", "Either (+/-)"),
];
const SYMBOLS: &[(&str, &str)] = &[
    ("straightness", "Straightness"),
    ("flatness", "Flatness"),
    ("circularity", "Circularity"),
    ("cylindricity", "Cylindricity"),
    ("line_profile", "Profile of a line"),
    ("surface_profile", "Profile of a surface"),
    ("parallelism", "Parallelism"),
    ("perpendicularity", "Perpendicularity"),
    ("angularity", "Angularity"),
    ("position", "Position"),
    ("concentricity", "Concentricity"),
    ("symmetry", "Symmetry"),
    ("circular_runout", "Circular run-out"),
    ("total_runout", "Total run-out"),
];
const FINISH_CONTOURS: &[(&str, &str)] = &[
    ("", "No contour symbol"),
    ("flat", "Flat"),
    ("convex", "Convex"),
    ("concave", "Concave"),
];
const FINISH_LETTERS: &[(&str, &str)] = &[
    ("", "No finishing method"),
    ("C", "Chipping (C)"),
    ("G", "Grinding (G)"),
    ("H", "Hammering (H)"),
    ("M", "Machining (M)"),
    ("P", "Planishing (P)"),
    ("R", "Rolling (R)"),
    ("U", "Not specified (U)"),
];
/// The modifiers of the zone other than the material conditions: projected zone, free state and
/// tangent plane, alone or the two that go together.
const ZONE_EXTRAS: &[(&str, &str)] = &[
    ("", "None"),
    ("P", "Projected zone (P)"),
    ("F", "Free state (F)"),
    ("T", "Tangent plane (T)"),
    ("FT", "Free state and tangent plane"),
];
/// The form of the zone, written after the figure.
const ZONE_FORMS: &[(&str, &str)] = &[
    ("", "None"),
    ("ST", "Statistical (ST)"),
    ("CZ", "Combined zone (CZ)"),
    ("UZ", "Unequally disposed zone (UZ)"),
];
const CONDITIONS: &[(&str, &str)] = &[
    ("", "None"),
    ("M", "Maximum material (M)"),
    ("L", "Least material (L)"),
];

/// The rows of the window of a tool. The frame's `Attach to` list is made from the sheet.
fn rows(tool: &str, attach: Choices) -> Vec<Row> {
    match tool {
        "Surface Texture" => vec![
            pick("kind", "Surface symbol", SURFACE_KINDS),
            text("ra", "Roughness Ra (um)"),
            pick("lay", "Lay", LAYS),
            text("allowance", "Machining allowance (mm)"),
            text("method", "Production method"),
            check("all_around", "Same all round the outline"),
            check("others", "All other surfaces"),
            check("title_block", "Show it in the title block"),
            check("flip", "Other side of the edge"),
            check("free", "Put it exactly where I clicked"),
        ],
        "Weld Symbol" => vec![
            pick("arrow_kind", "Arrow side weld", WELD_KINDS),
            text("arrow_size", "Arrow side size"),
            text("arrow_length", "Arrow side length"),
            text("arrow_pitch", "Arrow side pitch"),
            text("arrow_count", "Arrow side number"),
            pick("arrow_contour", "Arrow side contour", FINISH_CONTOURS),
            pick("arrow_finish", "Arrow side finish", FINISH_LETTERS),
            pick("other_kind", "Other side weld", WELD_KINDS),
            text("other_size", "Other side size"),
            text("other_length", "Other side length"),
            text("other_pitch", "Other side pitch"),
            text("other_count", "Other side number"),
            pick("other_contour", "Other side contour", FINISH_CONTOURS),
            pick("other_finish", "Other side finish", FINISH_LETTERS),
            check("all_around", "All around"),
            check("field", "Made on site (field weld)"),
            text("tail", "Words in the tail"),
            check("free", "Put it exactly where I clicked"),
        ],
        "Edge Symbol" => vec![
            pick("kind", "Edge condition", EDGE_KINDS),
            text("size", "Edge size (mm)"),
            check("internal", "Inside edge"),
            check("free", "Put it exactly where I clicked"),
        ],
        "Feature Frame" => vec![
            pick("symbol", "Tolerance symbol", SYMBOLS),
            text("zone", "Tolerance zone (mm)"),
            check("diameter", "Diameter zone"),
            pick("modifier", "Material condition", CONDITIONS),
            pick("extras", "Other zone modifiers", ZONE_EXTRAS),
            text("projected", "Projected zone height (mm)"),
            pick("zone_form", "Zone form", ZONE_FORMS),
            text("uz", "Zone offset for UZ (mm, signed)"),
            text("datum1", "Primary datum"),
            text("datum2", "Secondary datum"),
            text("datum3", "Tertiary datum"),
            text("lower_zone", "Lower row zone (mm)"),
            check("lower_diameter", "Lower row diameter zone"),
            text("lower_datums", "Lower row datums"),
            text("above", "Words over the frame"),
            Row {
                key: "attach",
                label: "Attach to",
                kind: Kind::Pick(attach),
            },
            check("free", "Put it exactly where I clicked"),
        ],
        "Datum Feature" => vec![
            text("letter", "Datum feature letter"),
            check("free", "Put it exactly where I clicked"),
        ],
        _ => vec![
            text("letter", "Datum feature letter"),
            text("number", "Target number"),
            text("area", "Target area"),
            check("free", "Put it exactly where I clicked"),
        ],
    }
}

/// The tips of the rows of every window: `symbol:<label>`.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for tool in TOOLS {
        for r in rows(tool, Vec::new()) {
            let k = format!("symbol:{}", r.label);
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

/// The window being filled in.
#[derive(Debug, Clone)]
pub struct Form {
    tool: String,
    view: i64,
    /// Where the click was, from the view's middle.
    at: V2,
    rows: Vec<Row>,
    values: BTreeMap<String, String>,
    /// The command sent by OK that has not been answered yet.
    sent: Option<&'static str>,
    /// What the session said when it refused the command: the window stays open and shows it.
    error: Option<String>,
}

#[derive(Debug, Default)]
pub struct Symbols {
    pub form: Option<Form>,
}

/// The letters a datum may have, in the order they are taken.
const LETTERS: &str = "ABCDEFGHJKLMNPRSTUVWXYZ";

fn next_letter(sheet: &SheetInfo) -> String {
    let used: Vec<String> = sheet
        .notes
        .iter()
        .filter(|n| n.kind == "datum")
        .filter_map(|n| n.caption.strip_prefix("Datum feature ").map(str::to_owned))
        .collect();
    LETTERS
        .chars()
        .map(|c| c.to_string())
        .find(|c| !used.contains(c))
        .unwrap_or_default()
}

/// What a frame can be attached to on a view: its dimensions, notes and leaders.
fn attachable(sheet: &SheetInfo, view: i64) -> Choices {
    let mut out: Choices = vec![(String::new(), "A leader from the edge".to_owned())];
    for n in &sheet.notes {
        if n.view == view
            && matches!(
                n.kind.as_str(),
                "linear" | "aligned" | "radius" | "diameter" | "ordinate" | "note" | "leader"
            )
        {
            out.push((
                n.id.to_string(),
                format!("Under the {} {}", n.kind, n.caption),
            ));
        }
    }
    out
}

impl Shell {
    /// The click of a symbol tool is made: open its window.
    pub fn symbol_click_done(&mut self, tool: &str, view: i64, at: V2) {
        let Some(sheet) = self
            .docs
            .get(self.active)
            .and_then(|d| d.drawing.as_ref())
            .and_then(|d| d.sheet())
            .cloned()
        else {
            return;
        };
        let rows = rows(tool, attachable(&sheet, view));
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        for r in &rows {
            let start = match &r.kind {
                Kind::Pick(items) => items.first().map(|i| i.0.clone()).unwrap_or_default(),
                Kind::Check => "false".to_owned(),
                Kind::Text => String::new(),
            };
            values.insert(r.key.to_owned(), start);
        }
        match tool {
            "Datum Feature" | "Datum Target" => {
                values.insert("letter".into(), next_letter(&sheet));
            }
            _ => {}
        }
        if tool == "Datum Target" {
            values.insert("number".into(), "1".into());
        }
        self.markup.symbols.form = Some(Form {
            tool: tool.to_owned(),
            view,
            at,
            rows,
            values,
            sent: None,
            error: None,
        });
        self.status = format!("{tool}: fill in the window");
    }

    /// The window of a symbol tool.
    pub fn symbols_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.symbols.form.clone() else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        let title = form.tool.clone();
        egui::Window::new(title.clone())
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Grid::new("symbol-form")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for r in &form.rows {
                            ui.label(r.label);
                            let tip = format!("symbol:{}", r.label);
                            let value = form.values.entry(r.key.to_owned()).or_default();
                            match &r.kind {
                                Kind::Text => {
                                    let t = ui.add(
                                        egui::TextEdit::singleline(value).desired_width(130.0),
                                    );
                                    let name = r.label.to_owned();
                                    t.widget_info(move || {
                                        WidgetInfo::labeled(
                                            WidgetType::TextEdit,
                                            true,
                                            name.clone(),
                                        )
                                    });
                                    crate::tips::on(t, &tip, r.label, None);
                                }
                                Kind::Check => {
                                    let mut on = value == "true";
                                    let c = crate::theme::paint::checkbox(ui, &mut on, "");
                                    let name = r.label.to_owned();
                                    c.widget_info(move || {
                                        WidgetInfo::selected(
                                            WidgetType::Checkbox,
                                            true,
                                            on,
                                            name.clone(),
                                        )
                                    });
                                    if c.changed() {
                                        *value = on.to_string();
                                    }
                                    crate::tips::on(c, &tip, r.label, None);
                                }
                                Kind::Pick(items) => {
                                    let shown = items
                                        .iter()
                                        .find(|i| i.0 == *value)
                                        .map(|i| i.1.clone())
                                        .unwrap_or_default();
                                    // (tall enough for the fourteen tolerance symbols without scrolling)
                                    let combo = egui::ComboBox::from_id_salt(("symbol", r.key))
                                        .height(420.0)
                                        .selected_text(shown)
                                        .show_ui(ui, |ui| {
                                            for (v, label) in items {
                                                if ui.selectable_label(value == v, label).clicked()
                                                {
                                                    *value = v.clone();
                                                }
                                            }
                                        });
                                    let name = r.label.to_owned();
                                    combo.response.widget_info(move || {
                                        WidgetInfo::labeled(
                                            WidgetType::ComboBox,
                                            true,
                                            name.clone(),
                                        )
                                    });
                                    crate::tips::on(combo.response, &tip, r.label, None);
                                }
                            }
                            ui.end_row();
                        }
                    });
                if let Some(why) = &form.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, why);
                }
                ui.horizontal(|ui| {
                    let ok = ui.add_enabled(form.sent.is_none(), egui::Button::new("OK"));
                    let name = format!("Add the {}", title.to_lowercase());
                    ok.widget_info(move || {
                        WidgetInfo::labeled(WidgetType::Button, true, name.clone())
                    });
                    if crate::tips::on(ok, "dialog:OK", "OK", None).clicked() {
                        done = true;
                    }
                    let c = ui.button("Cancel");
                    let name = format!("Cancel the {}", title.to_lowercase());
                    c.widget_info(move || {
                        WidgetInfo::labeled(WidgetType::Button, true, name.clone())
                    });
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if done {
            match command_of(&form) {
                Ok((name, args)) if self.live.is_some() => {
                    // the window stays until the session has answered: a refusal is shown in it
                    form.sent = Some(name);
                    form.error = None;
                    self.markup.symbols.form = Some(form);
                    self.drawing_command(name, args);
                }
                Ok(_) => self.markup.symbols.form = None,
                Err(e) => {
                    self.status = format!("{}: {e}", form.tool);
                    form.error = Some(e);
                    self.markup.symbols.form = Some(form);
                }
            }
        } else if cancel {
            self.markup.symbols.form = None;
        } else {
            self.markup.symbols.form = Some(form);
        }
    }
}

impl Shell {
    /// The answer to the command the window of a symbol sent: done closes the window; a refusal
    /// is written inside it, in the session's own words, and the window stays open.
    pub fn symbols_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(form) = self.markup.symbols.form.as_mut() else {
            return false;
        };
        if form.sent != Some(name) {
            return false;
        }
        form.sent = None;
        if result["ok"] == json!(true) {
            // the "all other surfaces" symbol asked to stand in the title block too
            let link = name == "drawing.add_surface_texture"
                && flag(form, "others")
                && flag(form, "title_block");
            self.markup.symbols.form = None;
            if link {
                self.drawing_command("drawing.link_rest_roughness", json!({}));
            }
            return false;
        }
        let e = &result["error"];
        let mut why = e["message"]
            .as_str()
            .or(e["code"].as_str())
            .unwrap_or("The session refused it.")
            .to_owned();
        if let Some(hint) = e["hint"].as_str().filter(|h| !h.is_empty()) {
            why = format!("{why} {hint}");
        }
        form.error = Some(why);
        // (written in the window, so no toast card repeats it and stays after the fix)
        self.notify_in_place(
            crate::messages::Severity::Error,
            crate::actions::said(name, result),
        );
        true
    }
}

fn value<'a>(f: &'a Form, key: &str) -> &'a str {
    f.values.get(key).map_or("", |s| s.trim())
}

fn flag(f: &Form, key: &str) -> bool {
    value(f, key) == "true"
}

/// A weld on one side, from the rows with this prefix.
fn weld_side(f: &Form, prefix: &str) -> Option<Value> {
    let kind = value(f, &format!("{prefix}_kind"));
    if kind.is_empty() {
        return None;
    }
    let mut side = json!({"kind": kind});
    for what in ["size", "length", "pitch", "count", "contour", "finish"] {
        let v = value(f, &format!("{prefix}_{what}"));
        if !v.is_empty() {
            side[what] = json!(v);
        }
    }
    Some(side)
}

/// The command a finished window gives, and its arguments.
fn command_of(f: &Form) -> Result<(&'static str, Value), String> {
    let mut args = json!({"view": f.view, "at": [f.at[0], f.at[1]]});
    if flag(f, "free") {
        args["free"] = json!(true);
    }
    let put = |args: &mut Value, key: &str, from: &str| {
        let v = value(f, from);
        if !v.is_empty() {
            args[key] = json!(v);
        }
    };
    let name = match f.tool.as_str() {
        "Surface Texture" => {
            args["kind"] = json!(value(f, "kind"));
            put(&mut args, "ra", "ra");
            put(&mut args, "lay", "lay");
            put(&mut args, "allowance", "allowance");
            put(&mut args, "method", "method");
            args["all_around"] = json!(flag(f, "all_around"));
            if flag(f, "others") {
                args["others"] = json!(true);
            }
            args["flip"] = json!(flag(f, "flip"));
            "drawing.add_surface_texture"
        }
        "Weld Symbol" => {
            if let Some(s) = weld_side(f, "arrow") {
                args["arrow_side"] = s;
            }
            if let Some(s) = weld_side(f, "other") {
                args["other_side"] = s;
            }
            args["all_around"] = json!(flag(f, "all_around"));
            args["field"] = json!(flag(f, "field"));
            put(&mut args, "tail", "tail");
            "drawing.add_weld_symbol"
        }
        "Edge Symbol" => {
            args["kind"] = json!(value(f, "kind"));
            put(&mut args, "size", "size");
            args["internal"] = json!(flag(f, "internal"));
            "drawing.add_edge_symbol"
        }
        "Feature Frame" => {
            args["symbol"] = json!(value(f, "symbol"));
            let zone = value(f, "zone");
            if zone.is_empty() {
                return Err("write the tolerance zone".into());
            }
            args["zone"] = json!(zone);
            args["diameter"] = json!(flag(f, "diameter"));
            let modifier = format!("{}{}", value(f, "modifier"), value(f, "extras"));
            if !modifier.is_empty() {
                args["modifier"] = json!(modifier);
            }
            put(&mut args, "projected", "projected");
            put(&mut args, "zone_form", "zone_form");
            put(&mut args, "uz", "uz");
            let lower_zone = value(f, "lower_zone");
            if !lower_zone.is_empty() {
                let datums: Vec<&str> = value(f, "lower_datums")
                    .split([',', ' '])
                    .filter(|d| !d.is_empty())
                    .collect();
                args["lower"] = json!({"zone": lower_zone, "diameter": flag(f, "lower_diameter"),
                    "datums": datums});
            }
            let datums: Vec<&str> = ["datum1", "datum2", "datum3"]
                .iter()
                .map(|k| value(f, k))
                .filter(|d| !d.is_empty())
                .collect();
            args["datums"] = json!(datums);
            put(&mut args, "above", "above");
            if let Ok(id) = value(f, "attach").parse::<i64>() {
                args["attach"] = json!(id);
            }
            "drawing.add_gdt_frame"
        }
        "Datum Feature" => {
            args["letter"] = json!(value(f, "letter"));
            "drawing.add_datum"
        }
        _ => {
            args["letter"] = json!(value(f, "letter"));
            let n = value(f, "number");
            if !n.is_empty() {
                args["number"] = json!(
                    n.parse::<i64>()
                        .map_err(|_| "the target number is a whole number".to_owned())?
                );
            }
            put(&mut args, "area", "area");
            "drawing.add_datum_target"
        }
    };
    Ok((name, args))
}

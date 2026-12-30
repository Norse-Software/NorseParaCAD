//! What the window is told about a drawing: its sheets, views and notes, the title block's words,
//! how the drawing generated, and the active sheet as things to draw.

use serde_json::Value;

pub use sf_drawing::{Item, Mark, Pen, font_size};

#[derive(Debug, Clone, PartialEq)]
pub struct ViewInfo {
    pub id: i64,
    /// `base`, `projected`, `section`, `detail` or `auxiliary`.
    pub kind: String,
    pub name: String,
    /// The name as written on the sheet (with the section's letter and so on).
    pub label: String,
    /// The view it comes from, or 0.
    pub parent: i64,
    /// Where its middle is on the sheet, in millimetres from the lower left corner.
    pub at: [f64; 2],
    pub scale: f64,
    /// `visible` or `hidden`.
    pub display: String,
    pub file: Option<String>,
    pub orientation: Option<String>,
    /// How big it is on the sheet, when it has been drawn.
    pub size: Option<[f64; 2]>,
    pub error: Option<String>,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NoteInfo {
    pub id: i64,
    /// `linear`, `aligned`, `angular`, `radius`, `diameter`, `ordinate`, `note`, `leader`,
    /// `centre_mark`, `centreline`, `balloon` and so on.
    pub kind: String,
    pub view: i64,
    /// What it says.
    pub caption: String,
    /// It is fixed to a corner of the model and follows it.
    pub anchored: bool,
    /// It cannot be drawn since the model it was made on has changed.
    pub sick: bool,
    /// A stacked dimension's direction, `horizontal` or `vertical`; empty for the others.
    pub axis: String,
    /// A dimension's tolerance: `symmetric`, `limits` or `deviation`, and the two numbers.
    pub tolerance: Option<ToleranceInfo>,
    /// A dimension's fit, such as `H7`; empty for none.
    pub fit: String,
    /// The table a note belongs to (a hole's tag), or 0.
    pub owner: i64,
    /// How a note is drawn (`mark`, `line`, `callout`), when it says.
    pub shape: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToleranceInfo {
    pub kind: String,
    pub plus: f64,
    pub minus: f64,
}

/// A table of words on a sheet: the holes of a view, the revisions, or anything typed in.
#[derive(Debug, Clone, PartialEq)]
pub struct TableInfo {
    pub id: i64,
    /// `hole`, `revision` or `custom`.
    pub kind: String,
    pub title: String,
    /// The corner it is placed by, in millimetres from the sheet's lower left corner.
    pub at: [f64; 2],
    /// Which corner `at` is: `bottom-left`, `bottom-right`, `top-left` or `top-right`.
    pub corner: String,
    pub columns: Vec<String>,
    pub widths: Vec<f64>,
    pub rows: Vec<Vec<String>>,
    /// Width and height on the sheet.
    pub size: [f64; 2],
    /// The view a hole table was made from, or 0.
    pub view: i64,
    /// The column names are shown as a row of their own.
    pub heading: bool,
    /// Millimetres.
    pub row_height: f64,
    /// Capital height in millimetres.
    pub text_height: f64,
}

impl TableInfo {
    /// The table's rectangle on the sheet: left, bottom, right, top.
    pub fn bounds(&self) -> [f64; 4] {
        let x = if self.corner.contains("right") {
            self.at[0] - self.size[0]
        } else {
            self.at[0]
        };
        let y = if self.corner.contains("bottom") {
            self.at[1]
        } else {
            self.at[1] - self.size[1]
        };
        [x, y, x + self.size[0], y + self.size[1]]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetInfo {
    pub id: i64,
    pub name: String,
    pub size: String,
    pub orientation: String,
    pub width: f64,
    pub height: f64,
    pub border: String,
    pub title_block: String,
    pub views: Vec<ViewInfo>,
    pub notes: Vec<NoteInfo>,
    pub parts_lists: Vec<i64>,
    pub tables: Vec<TableInfo>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawingReport {
    pub ok: bool,
    pub message: String,
    pub stale: Vec<String>,
    pub missing: Vec<String>,
    pub errors: Vec<String>,
    /// What is missing from views that were drawn all the same.
    pub warnings: Vec<String>,
    /// What is written on the views and no longer follows the model.
    pub sick: Vec<MarkedInfo>,
}

/// A note, cut line, detail circle or hole table that no longer follows the model.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkedInfo {
    pub id: i64,
    pub kind: String,
    /// The label of the view it is on, and the id of the sheet.
    pub view: String,
    pub sheet: i64,
    pub why: String,
}

/// A drawing, as the window needs it.
#[derive(Debug, Clone)]
pub struct DrawingInfo {
    pub standard: String,
    /// The title block's words: title, author, company, revision, date and so on.
    pub properties: Vec<(String, String)>,
    pub active_sheet: i64,
    pub sheets: Vec<SheetInfo>,
    pub report: DrawingReport,
    /// The active sheet's size in millimetres, and what is drawn on it, in order.
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
    /// Where the active sheet's symbols are drawn, to pick them up and move them.
    pub marks: Vec<Mark>,
}

impl DrawingInfo {
    pub fn sheet(&self) -> Option<&SheetInfo> {
        self.sheets
            .iter()
            .find(|s| s.id == self.active_sheet)
            .or_else(|| self.sheets.first())
    }
}

fn text_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// From the answer of `sf_drawing::commands::active_sheet`.
pub fn drawing_info_from(info: &Value, scene: sf_drawing::Scene) -> DrawingInfo {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
    let pair = |v: &Value| [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0)];
    let sheets = info["sheets"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|sh| SheetInfo {
                    id: sh["id"].as_i64().unwrap_or(0),
                    name: s(sh, "name"),
                    size: s(sh, "size"),
                    orientation: s(sh, "orientation"),
                    width: sh["width"].as_f64().unwrap_or(0.0),
                    height: sh["height"].as_f64().unwrap_or(0.0),
                    border: s(sh, "border"),
                    title_block: s(sh, "title_block"),
                    views: sh["views"]
                        .as_array()
                        .map(|vs| {
                            vs.iter()
                                .map(|v| ViewInfo {
                                    id: v["id"].as_i64().unwrap_or(0),
                                    kind: s(v, "kind"),
                                    name: s(v, "name"),
                                    label: s(v, "label"),
                                    parent: v["parent"].as_i64().unwrap_or(0),
                                    at: pair(&v["at"]),
                                    scale: v["scale"].as_f64().unwrap_or(1.0),
                                    display: s(v, "display"),
                                    file: v["file"].as_str().map(str::to_owned),
                                    orientation: v["orientation"].as_str().map(str::to_owned),
                                    size: v["size"].as_object().map(|o| {
                                        [
                                            o["width"].as_f64().unwrap_or(0.0),
                                            o["height"].as_f64().unwrap_or(0.0),
                                        ]
                                    }),
                                    error: v["error"].as_str().map(str::to_owned),
                                    stale: v["stale"].as_bool().unwrap_or(false),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    notes: sh["annotations"]
                        .as_array()
                        .map(|ns| {
                            ns.iter()
                                .map(|n| NoteInfo {
                                    id: n["id"].as_i64().unwrap_or(0),
                                    kind: s(n, "kind"),
                                    view: n["view"].as_i64().unwrap_or(0),
                                    caption: s(n, "caption"),
                                    anchored: n["anchored"].as_bool().unwrap_or(false),
                                    sick: n["sick"].as_bool().unwrap_or(false),
                                    axis: s(n, "axis"),
                                    tolerance: n["tolerance"].as_object().map(|_| ToleranceInfo {
                                        kind: s(&n["tolerance"], "kind"),
                                        plus: n["tolerance"]["plus"].as_f64().unwrap_or(0.0),
                                        minus: n["tolerance"]["minus"].as_f64().unwrap_or(0.0),
                                    }),
                                    fit: s(n, "fit"),
                                    owner: n["owner"]
                                        .as_i64()
                                        .or_else(|| n["table"].as_i64())
                                        .unwrap_or(0),
                                    shape: s(n, "shape"),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    parts_lists: sh["parts_lists"]
                        .as_array()
                        .map(|l| l.iter().filter_map(|t| t["id"].as_i64()).collect())
                        .unwrap_or_default(),
                    tables: sh["tables"]
                        .as_array()
                        .map(|ts| {
                            ts.iter()
                                .map(|t| TableInfo {
                                    id: t["id"].as_i64().unwrap_or(0),
                                    kind: s(t, "kind"),
                                    title: s(t, "title"),
                                    at: pair(&t["at"]),
                                    corner: s(t, "corner"),
                                    columns: text_list(&t["columns"]),
                                    widths: t["widths"]
                                        .as_array()
                                        .map(|w| w.iter().filter_map(Value::as_f64).collect())
                                        .unwrap_or_default(),
                                    rows: t["rows"]
                                        .as_array()
                                        .map(|r| r.iter().map(text_list).collect())
                                        .unwrap_or_default(),
                                    size: pair(&t["size"]),
                                    view: t["view"].as_i64().unwrap_or(0),
                                    heading: t["heading"].as_bool().unwrap_or(true),
                                    row_height: t["row_height"].as_f64().unwrap_or(7.0),
                                    text_height: t["text_height"].as_f64().unwrap_or(3.0),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let r = &info["report"];
    DrawingInfo {
        standard: s(info, "standard"),
        properties: info["properties"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        active_sheet: info["active_sheet"].as_i64().unwrap_or(0),
        sheets,
        report: DrawingReport {
            sick: r["sick"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| MarkedInfo {
                    id: m["id"].as_i64().unwrap_or(0),
                    kind: s(m, "kind"),
                    view: s(m, "view"),
                    sheet: m["sheet_id"].as_i64().unwrap_or(0),
                    why: s(m, "why"),
                })
                .collect(),
            ok: r["ok"].as_bool().unwrap_or(true),
            message: s(r, "message"),
            stale: text_list(&r["stale"]),
            missing: text_list(&r["missing"]),
            errors: text_list(&r["errors"]),
            warnings: text_list(&r["warnings"]),
        },
        width: scene.width,
        height: scene.height,
        items: scene.items,
        marks: info["marks"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|m| {
                        let four = |v: &Value| {
                            let n = |k: usize| v[k].as_f64().unwrap_or(0.0);
                            [n(0), n(1), n(2), n(3)]
                        };
                        Mark {
                            id: m["id"].as_i64().unwrap_or(0),
                            kind: s(m, "kind"),
                            bounds: four(&m["bounds"]),
                            offset: pair(&m["offset"]),
                            at: pair(&m["at"]),
                            free: m["free"].as_bool().unwrap_or(false),
                            fixed: m["fixed"].as_bool().unwrap_or(false),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

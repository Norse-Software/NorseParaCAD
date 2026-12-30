//! Machining a part in the window: the large button *Machining* in the Cutting group of the Manage
//! tab opens the Machining window (the setup, the tools, the operations in order, the time), and
//! its drop-down holds the dialogs: *Machine Setup*, *Tool Library*, the operations (*Facing*,
//! *Pocket*, *Adaptive Clearing*, *Contour*, *Drilling*, *Trace*, *Parallel Finish*, *Waterline Finish*, *Trochoidal
//! Slot*), *Simulate* and *Post Process*. The *G-code* button of a cutting sheet opens a dialog
//! like *Post Process* for the sheet's cuts (`cam.sheet_post`, `cam.sheet_export_gcode`).
//! The dialogs are floating windows like the feature dialogs: fields, OK and Cancel, and a live
//! preview of the toolpath in the 3D view (rapid moves dashed red, cutting moves blue, the preview
//! green). Nothing is worked out here: every change is a `cam.*` command on the session, the same
//! an agent gives, and what is drawn is what `cam.toolpath` answered.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, WidgetInfo, WidgetType, pos2};
use serde_json::{Map, Value, json};

use crate::shell::Shell;

const WINDOW: &str = "machining-window";
const DIALOG: &str = "machining-dialog";
const SIM_WINDOW: &str = "machining-simulate";

/// The large button and the entries under its arrow: label and icon.
pub const BUTTON: &str = "Machining";

/// The shell round the fields of a machining dialog (the title row with its purpose, the footer,
/// the margins), about, in points: for where it opens.
const DIALOG_CHROME: f32 = 150.0;

/// How wide the inside of the Machining window is.
const WINDOW_WIDTH: f32 = 360.0;

/// How tall the body of a machining window may be before it scrolls: the room it is kept in less
/// its title row, its footer, its margins and its edge.
fn body_room(ui: &egui::Ui, keep: Rect, purpose: bool) -> f32 {
    let sp = ui.spacing();
    let below = crate::dialogshell::footer_height(ui)
        + sp.window_margin.sum().y
        + 2.0 * crate::theme::stroke::HAIRLINE
        + sp.item_spacing.y;
    (keep.height() - crate::dialogshell::title_height(ui, purpose) - below)
        .max(3.0 * sp.interact_size.y)
}

pub const ENTRIES: [(&str, &str); 13] = [
    ("Machine Setup", "settings"),
    ("Tool Library", "tool"),
    ("Facing", "toolpath"),
    ("Pocket", "toolpath"),
    ("Adaptive Clearing", "toolpath"),
    ("Contour", "toolpath"),
    ("Drilling", "toolpath"),
    ("Trace", "toolpath"),
    ("Parallel Finish", "toolpath"),
    ("Waterline Finish", "toolpath"),
    ("Trochoidal Slot", "toolpath"),
    ("Simulate", "measure"),
    ("Post Process", "gcode"),
];

/// The tip key of the arrow under Machining.
pub const DROP_KEY: &str = "Machining menu";

/// Is this a button of machining?
pub fn is_label(label: &str) -> bool {
    label == BUTTON || ENTRIES.iter().any(|(l, _)| *l == label)
}

/// The operation a button makes.
pub fn kind_of(label: &str) -> Option<&'static str> {
    Some(match label {
        "Facing" => "face",
        "Pocket" => "pocket",
        "Adaptive Clearing" => "adaptive",
        "Contour" => "contour",
        "Drilling" => "drill",
        "Trace" => "trace",
        "Parallel Finish" => "parallel",
        "Waterline Finish" => "waterline",
        "Trochoidal Slot" => "trochoidal",
        _ => return None,
    })
}

fn title_of(kind: &str) -> &'static str {
    match kind {
        "face" => "Facing",
        "pocket" => "Pocket",
        "adaptive" => "Adaptive Clearing",
        "contour" => "Contour",
        "drill" => "Drilling",
        "trace" => "Trace",
        "waterline" => "Waterline Finish",
        "trochoidal" => "Trochoidal Slot",
        _ => "Parallel Finish",
    }
}

// ------------------------------------------------------------------ the fields of the dialogs

#[derive(Clone, Copy)]
enum Fk {
    Num(f64),
    /// A number that may be left empty.
    Opt,
    Choice(&'static [(&'static str, &'static str)]),
    Check(bool),
    Sketch {
        optional: bool,
    },
    /// Faces of the part selected in the 3D view, instead of a sketch.
    Faces,
    Tool,
    Text,
    Origin,
    Library,
}

#[derive(Clone, Copy)]
struct Field {
    key: &'static str,
    label: &'static str,
    kind: Fk,
}

const fn fd(key: &'static str, label: &'static str, kind: Fk) -> Field {
    Field { key, label, kind }
}

const DIRECTIONS: &[(&str, &str)] = &[("climb", "Climb"), ("conventional", "Conventional")];
const SIDES: &[(&str, &str)] = &[("outside", "Outside"), ("inside", "Inside")];
const CYCLES: &[(&str, &str)] = &[("drill", "Drill (G81)"), ("peck", "Peck (G83)")];
const WCS: &[(&str, &str)] = &[
    ("54", "G54"),
    ("55", "G55"),
    ("56", "G56"),
    ("57", "G57"),
    ("58", "G58"),
    ("59", "G59"),
];
const MATERIALS: &[(&str, &str)] = &[
    ("aluminium", "Aluminium"),
    ("steel", "Steel"),
    ("plastic", "Plastic"),
    ("wood", "Wood"),
];
const TOOL_KINDS: &[(&str, &str)] = &[
    ("flat", "Flat end mill"),
    ("ball", "Ball end mill"),
    ("drill", "Drill"),
    ("chamfer", "Chamfer mill"),
];
const SOURCES: &[(&str, &str)] = &[("library", "From the library"), ("new", "A new tool")];
const DIALECTS: &[(&str, &str)] = &[
    ("generic", "Generic RS-274"),
    ("grbl", "GRBL"),
    ("mach3", "Mach3"),
    ("linuxcnc", "LinuxCNC"),
    ("marlin", "Marlin"),
];
const UNITS: &[(&str, &str)] = &[("mm", "Millimetres (G21)"), ("inch", "Inches (G20)")];
const ENTRY_KINDS: &[(&str, &str)] = &[
    ("plunge", "Plunge straight down"),
    ("helix", "Helix"),
    ("ramp", "Ramp along the first pass"),
];
/// The ways in of an adaptive clearing: the helix first, as the planner's own default is.
const ADAPTIVE_ENTRY_KINDS: &[(&str, &str)] = &[
    ("helix", "Helix"),
    ("plunge", "Plunge straight down"),
    ("ramp", "Ramp along the first pass"),
];
const SHEET_MATERIALS: &[(&str, &str)] = &[
    ("wood", "Wood"),
    ("plastic", "Plastic"),
    ("aluminium", "Aluminium"),
    ("steel", "Steel"),
];

fn op_fields(kind: &str) -> Vec<Field> {
    let sketch = fd("sketch", "Sketch", Fk::Sketch { optional: false });
    let faces = fd("faces", "Faces", Fk::Faces);
    let down = fd("down_to_face", "Cut down to the face", Fk::Check(false));
    let way_in = [
        fd("entry", "Way in", Fk::Choice(ENTRY_KINDS)),
        fd("entry_angle", "Entry angle (degrees)", Fk::Num(3.0)),
        fd(
            "helix_diameter",
            "Helix diameter (mm, 0: half the tool)",
            Fk::Num(0.0),
        ),
    ];
    let tool = fd("tool", "Tool", Fk::Tool);
    let depth = fd("depth", "Depth (mm)", Fk::Num(5.0));
    let top = fd("top", "Start height (mm)", Fk::Opt);
    let stepdown = fd("stepdown", "Stepdown (mm)", Fk::Num(2.0));
    let stepover = fd("stepover", "Stepover (mm)", Fk::Num(0.0));
    let leave = fd("leave", "Stock to leave (mm)", Fk::Num(0.0));
    let finish = fd("finish", "Finishing pass", Fk::Check(true));
    let lead = fd("lead_in", "Lead-in radius (mm)", Fk::Num(0.0));
    let direction = fd("direction", "Direction", Fk::Choice(DIRECTIONS));
    match kind {
        "face" => vec![
            tool,
            fd("depth", "Depth (mm, empty: to the part)", Fk::Opt),
            stepdown,
            stepover,
        ],
        "pocket" => {
            let mut v = vec![
                sketch, faces, down, tool, top, depth, stepdown, stepover, leave, finish, lead,
                direction,
            ];
            v.extend(way_in);
            v
        }
        "adaptive" => {
            let mut v = vec![
                sketch,
                faces,
                down,
                tool,
                top,
                depth,
                stepdown,
                fd(
                    "stepover",
                    "Most engagement (mm, 0: 15% of the tool)",
                    Fk::Num(0.0),
                ),
                fd(
                    "turn_radius",
                    "Turn radius (mm, 0: half the tool)",
                    Fk::Num(0.0),
                ),
                leave,
                finish,
                direction,
            ];
            v.extend(way_in);
            if let Some(e) = v.iter_mut().find(|f| f.key == "entry") {
                e.kind = Fk::Choice(ADAPTIVE_ENTRY_KINDS);
            }
            v
        }
        "waterline" => vec![
            tool,
            top,
            fd("depth", "Depth (mm, empty: to the lowest point)", Fk::Opt),
            fd(
                "stepdown",
                "Stepdown (mm, 0: from the scallop)",
                Fk::Num(1.0),
            ),
            fd("scallop", "Scallop height (mm)", Fk::Num(0.0)),
            fd("resolution", "Resolution (mm)", Fk::Num(0.25)),
        ],
        "trochoidal" => vec![
            sketch,
            faces,
            down,
            tool,
            top,
            depth,
            stepdown,
            fd("slot_width", "Slot width (mm)", Fk::Num(9.0)),
            fd("engagement", "Most engagement (degrees)", Fk::Num(90.0)),
            fd("entry_angle", "Entry angle (degrees)", Fk::Num(3.0)),
            direction,
        ],
        "contour" => {
            let mut v = vec![
                sketch,
                faces,
                down,
                tool,
                fd("side", "Side", Fk::Choice(SIDES)),
                top,
                depth,
                stepdown,
                leave,
                finish,
                lead,
                direction,
                fd("tabs", "Tabs", Fk::Num(0.0)),
                fd("tab_width", "Tab width (mm)", Fk::Num(4.0)),
                fd("tab_height", "Tab height (mm)", Fk::Num(1.0)),
            ];
            v.extend(way_in);
            v
        }
        "drill" => vec![
            sketch,
            tool,
            top,
            depth,
            fd("cycle", "Cycle", Fk::Choice(CYCLES)),
            fd("peck", "Peck (mm)", Fk::Num(0.0)),
        ],
        "trace" => {
            let mut v = vec![sketch, faces, down, tool, top, depth, stepdown, direction];
            v.extend(way_in);
            v
        }
        _ => vec![
            fd(
                "sketch",
                "Area (sketch, or the whole stock)",
                Fk::Sketch { optional: true },
            ),
            tool,
            fd("stepover", "Stepover (mm)", Fk::Num(0.6)),
            fd("resolution", "Resolution (mm)", Fk::Num(0.25)),
        ],
    }
}

const SETUP_FIELDS: [Field; 9] = [
    fd("wcs", "Work offset", Fk::Choice(WCS)),
    fd("origin", "Work zero", Fk::Origin),
    fd("stock_side", "Stock at the sides (mm)", Fk::Num(2.0)),
    fd("stock_top", "Stock on top (mm)", Fk::Num(1.0)),
    fd("stock_bottom", "Stock below (mm)", Fk::Num(0.0)),
    fd("clearance", "Clearance height (mm)", Fk::Num(10.0)),
    fd("retract", "Retract height (mm)", Fk::Num(2.0)),
    fd("rapid_rate", "Rapid speed (mm/min)", Fk::Num(3000.0)),
    fd("material", "Material", Fk::Choice(MATERIALS)),
];

const TOOL_FIELDS: [Field; 10] = [
    fd("source", "Tool from", Fk::Choice(SOURCES)),
    fd("from_library", "Library tool", Fk::Library),
    fd("number", "Number (T)", Fk::Num(1.0)),
    fd("name", "Name", Fk::Text),
    fd("kind", "Kind", Fk::Choice(TOOL_KINDS)),
    fd("diameter", "Diameter (mm)", Fk::Num(6.0)),
    fd("flutes", "Flutes", Fk::Num(2.0)),
    fd("flute_length", "Flute length (mm)", Fk::Num(20.0)),
    fd("stickout", "Stickout (mm)", Fk::Num(30.0)),
    fd("holder_diameter", "Holder diameter (mm)", Fk::Num(20.0)),
];

/// The G-code of a cutting sheet.
const SHEET_FIELDS: [Field; 12] = [
    fd("dialect", "Dialect", Fk::Choice(DIALECTS)),
    fd("units", "Units", Fk::Choice(UNITS)),
    fd("material", "Material", Fk::Choice(SHEET_MATERIALS)),
    fd(
        "stepdown",
        "Stepdown (mm, 0: through at once)",
        Fk::Num(0.0),
    ),
    fd("breakthrough", "Below the sheet (mm)", Fk::Num(0.2)),
    fd("entry_angle", "Entry angle (degrees)", Fk::Num(3.0)),
    fd("tabs", "Holding tabs per outline", Fk::Num(0.0)),
    fd("tab_width", "Tab length (mm)", Fk::Num(6.0)),
    fd("tab_height", "Tab height (mm)", Fk::Num(1.0)),
    fd("line_numbers", "Line numbers", Fk::Check(false)),
    fd("path", "File", Fk::Text),
    fd("overwrite", "Replace the file", Fk::Check(false)),
];

const POST_FIELDS: [Field; 7] = [
    fd("dialect", "Dialect", Fk::Choice(DIALECTS)),
    fd("units", "Units", Fk::Choice(UNITS)),
    fd("line_numbers", "Line numbers", Fk::Check(false)),
    fd("comments", "Comments", Fk::Check(true)),
    fd("arcs", "Arcs as G2/G3", Fk::Check(true)),
    fd("path", "File", Fk::Text),
    fd("overwrite", "Replace the file", Fk::Check(false)),
];

/// The tip key of a field of a dialog.
fn field_key(what: &What, key: &str) -> String {
    match what {
        What::Op(_) => format!("field:mill.{key}"),
        What::Setup => format!("field:mill_setup.{key}"),
        What::Tool => format!("field:mill_tool.{key}"),
        What::Post => format!("field:mill_post.{key}"),
        What::Sheet => format!("field:mill_sheet.{key}"),
    }
}

/// What the Simulate window says when every cut below the top of the part counts as a gouge: the
/// part model has no matching cut.
pub const MODEL_LACKS_CUTS: &str =
    "The part model does not contain these cuts; compare with a part that has them";

/// The line under the Simulate result when there are gouges.
pub const GOUGE_EXPLAINED: &str = "Gouges are cells cut deeper than the part model allows; if the model has no matching cut they are expected.";

/// The line under the Simulate result when the program removed nothing at all (a pocket
/// sketched on the bottom of the part cuts in the air below it).
pub const NOTHING_REMOVED: &str = "Nothing was removed: the toolpath lies completely below the part or outside the stock. The warnings of the operations say where they start.";

/// The window's own buttons (tip keys).
pub const WINDOW_KEYS: [&str; 11] = [
    "mill:Edit",
    "mill:Leave out",
    "mill:Remove",
    "mill:Show the toolpath",
    "mill:Run",
    "mill:Save to library",
    "mill:Clear faces",
    "mill:Setup",
    "mill:Simulate",
    "mill:Post",
    "field:mill_sim.cell",
];

/// Every tip key machining has: the buttons, the arrow, the fields and the window's buttons.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = vec![BUTTON.into(), DROP_KEY.into()];
    keys.extend(ENTRIES.iter().map(|(l, _)| (*l).to_owned()));
    for k in [
        "face",
        "pocket",
        "adaptive",
        "contour",
        "drill",
        "trace",
        "parallel",
        "waterline",
        "trochoidal",
    ] {
        for f in op_fields(k) {
            keys.push(field_key(&What::Op(k), f.key));
        }
    }
    for (what, fields) in [
        (What::Setup, &SETUP_FIELDS[..]),
        (What::Tool, &TOOL_FIELDS[..]),
        (What::Post, &POST_FIELDS[..]),
        (What::Sheet, &SHEET_FIELDS[..]),
    ] {
        for f in fields {
            keys.push(field_key(&what, f.key));
        }
    }
    keys.extend(WINDOW_KEYS.iter().map(|k| (*k).to_owned()));
    keys.sort();
    keys.dedup();
    keys
}

// ------------------------------------------------------------------ state

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Op(&'static str),
    Setup,
    Tool,
    Post,
    /// The G-code of the cutting sheet in front.
    Sheet,
}

/// A dialog that stands open.
pub struct Dialog {
    pub what: What,
    /// The operation being changed.
    pub editing: Option<i64>,
    /// What is in the fields: numbers as typed (text), choices as their word, boxes as booleans.
    pub values: Map<String, Value>,
    pub error: Option<String>,
    /// What the planner says about the operation as it is (the preview's warnings).
    pub warnings: Vec<String>,
    /// OK was pressed and the answer is awaited.
    pub sent: bool,
    /// The arguments of the last preview asked for.
    asked: Option<String>,
    in_flight: bool,
    /// The program as text (the Post Process dialog).
    pub text: Option<String>,
}

/// A run of moves to draw: rapid or not, and the points in the part's coordinates.
pub type Run = (bool, Vec<[f64; 3]>);

#[derive(Default)]
pub struct MachineUi {
    /// The Machining window.
    pub open: bool,
    /// The part the window is about.
    pub doc: Option<String>,
    /// The last answer of `cam.machining`.
    pub state: Option<Value>,
    /// The toolpath of the part (for the doc), and the preview of a dialog.
    pub paths: Vec<Run>,
    pub preview: Vec<Run>,
    /// The toolpath is not drawn.
    pub hide: bool,
    /// How many points of the toolpath the last frame put on the picture (for tests).
    pub drawn_points: std::sync::atomic::AtomicUsize,
    pub dialog: Option<Dialog>,
    pub sim_open: bool,
    pub sim: Option<Value>,
    pub sim_cell: String,
    sim_texture: Option<egui::TextureHandle>,
    pub library: Vec<Value>,
    pub error: Option<String>,
    /// How many answers came back (for tests).
    pub answers: u64,
    asked: Option<(String, u64)>,
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => crate::camui::plain_mm(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn defaults(fields: &[Field]) -> Map<String, Value> {
    let mut m = Map::new();
    for f in fields {
        let v = match f.kind {
            Fk::Num(x) => json!(crate::camui::plain_mm(x)),
            Fk::Opt | Fk::Text => json!(""),
            Fk::Choice(c) => json!(c[0].0),
            Fk::Check(b) => json!(b),
            Fk::Sketch { .. } | Fk::Tool | Fk::Library => Value::Null,
            Fk::Faces => json!([]),
            Fk::Origin => json!("stock"),
        };
        m.insert(f.key.to_owned(), v);
    }
    m
}

impl Dialog {
    /// How many faces the operation being changed keeps (until faces or a sketch are given).
    fn kept_faces(&self) -> usize {
        self.values
            .get("faces_kept")
            .and_then(Value::as_u64)
            .map_or(0, |n| n as usize)
    }

    /// Cut down to the picked faces: the start height and the depth are not used (nor sent).
    fn cuts_down(&self) -> bool {
        matches!(self.what, What::Op(_))
            && self.values.get("down_to_face").and_then(Value::as_bool) == Some(true)
            && (self.kept_faces() > 0
                || self
                    .values
                    .get("faces")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty()))
    }

    fn fields(&self) -> Vec<Field> {
        match &self.what {
            What::Op(k) => op_fields(k),
            What::Setup => SETUP_FIELDS.to_vec(),
            What::Tool => {
                let new = self.values.get("source").and_then(Value::as_str) == Some("new");
                TOOL_FIELDS
                    .iter()
                    .filter(|f| match f.key {
                        "source" | "number" => true,
                        "from_library" => !new,
                        _ => new,
                    })
                    .copied()
                    .collect()
            }
            What::Post => POST_FIELDS.to_vec(),
            What::Sheet => SHEET_FIELDS.to_vec(),
        }
    }

    /// The dialog's name without "(change)": the menu entry that opens it.
    fn base_title(&self) -> &'static str {
        match &self.what {
            What::Op(k) => title_of(k),
            What::Setup => "Machine Setup",
            What::Tool => "Tool Library",
            What::Post => "Post Process",
            What::Sheet => "Sheet G-code",
        }
    }

    fn title(&self) -> String {
        match &self.what {
            What::Op(k) if self.editing.is_some() => format!("{} (change)", title_of(k)),
            What::Op(k) => title_of(k).to_owned(),
            What::Setup => "Machine Setup".into(),
            What::Tool => "Tool Library".into(),
            What::Post => "Post Process".into(),
            What::Sheet => "Sheet G-code".into(),
        }
    }

    /// The arguments the fields make, or what is missing.
    fn args(&self) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        // faces picked now (sent), or kept from the operation being changed (left alone)
        let picked = self
            .values
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let has_faces = !picked.is_empty() || self.kept_faces() > 0;
        let cuts_down = self.cuts_down();
        for f in self.fields() {
            if cuts_down && matches!(f.key, "top" | "depth") {
                continue;
            }
            let v = self.values.get(f.key).cloned().unwrap_or(Value::Null);
            match f.kind {
                Fk::Num(_) | Fk::Opt => {
                    let t = text_of(&v);
                    let t = t.trim();
                    if t.is_empty() {
                        if matches!(f.kind, Fk::Num(_)) {
                            return Err(format!("{} needs a number", f.label));
                        }
                        continue;
                    }
                    let n: f64 = t
                        .parse()
                        .map_err(|_| format!("{} is not a number: {t}", f.label))?;
                    out.insert(f.key.into(), json!(n));
                }
                Fk::Choice(_) | Fk::Origin | Fk::Text | Fk::Library => {
                    let t = text_of(&v);
                    if t.is_empty() && matches!(f.kind, Fk::Library) {
                        return Err("pick a tool of the library".into());
                    }
                    out.insert(f.key.into(), json!(t));
                }
                Fk::Check(_) => {
                    out.insert(f.key.into(), json!(v.as_bool().unwrap_or(false)));
                }
                Fk::Sketch { optional } => match v.as_i64() {
                    Some(id) if picked.is_empty() => {
                        out.insert(f.key.into(), json!(id));
                    }
                    _ if optional || has_faces => {}
                    _ => return Err("pick a sketch, or select faces and add them".into()),
                },
                Fk::Faces => {
                    if !picked.is_empty() {
                        out.insert(f.key.into(), Value::Array(picked.clone()));
                    }
                }
                Fk::Tool => match v.as_i64() {
                    Some(n) => {
                        out.insert(f.key.into(), json!(n));
                    }
                    None => return Err("add a tool first (Tool Library)".into()),
                },
            }
        }
        // whole numbers where the command wants them
        for k in ["tabs", "number", "flutes", "wcs"] {
            if let Some(x) = out
                .get(k)
                .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
            {
                out.insert(k.into(), json!(x.round().max(0.0) as u64));
            }
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ the shell side

impl Shell {
    /// The part in front that machining works on.
    fn machine_part(&self) -> Option<String> {
        self.docs
            .get(self.active)
            .filter(|d| {
                !self.home
                    && d.session
                    && d.session_kind == Some(sf_core::model::DocKind::Part)
                    && self.live.is_some()
            })
            .and_then(|d| d.id.clone())
    }

    fn machine_send(&self, name: &str, mut args: Value) {
        if let (Some(l), Some(doc)) = (&self.live, self.machine.doc.as_ref()) {
            args["doc"] = json!(doc);
            l.command(name, args);
        }
    }

    /// Ask again for the machining and the toolpath of the part.
    pub fn machine_refresh(&mut self) {
        self.machine_send("cam.machining", json!({}));
        self.machine_send("cam.toolpath", json!({}));
    }

    /// A machining button was pressed. False when it is not one.
    pub fn machine_button(&mut self, name: &str) -> bool {
        if name == "G-code" {
            self.sheet_code_open();
            return true;
        }
        if !is_label(name) {
            return false;
        }
        let Some(doc) = self.machine_part() else {
            self.status = format!("{name}: it works on a part");
            return true;
        };
        if self.machine.doc.as_deref() != Some(doc.as_str()) {
            self.machine.state = None;
            self.machine.paths.clear();
            self.machine.sim = None;
            self.machine.sim_texture = None;
        }
        self.machine.doc = Some(doc);
        self.machine.error = None;
        match name {
            BUTTON => {
                self.machine.open = true;
                self.machine.hide = false;
            }
            "Simulate" => {
                self.machine.sim_open = true;
                if self.machine.sim_cell.is_empty() {
                    self.machine.sim_cell = "0.25".into();
                }
            }
            "Machine Setup" => self.machine_dialog(What::Setup, None),
            "Tool Library" => {
                self.machine_dialog(What::Tool, None);
                self.machine_send("cam.tool_library", json!({}));
            }
            "Post Process" => self.machine_dialog(What::Post, None),
            _ => {
                if let Some(k) = kind_of(name) {
                    self.machine_dialog(What::Op(k), None);
                }
            }
        }
        self.machine.asked = None;
        self.machine_refresh();
        true
    }

    /// The cutting sheet in front, for its G-code.
    fn sheet_in_front(&self) -> Option<String> {
        self.cam_in_front()
            .then(|| self.docs.get(self.active).and_then(|d| d.id.clone()))
            .flatten()
    }

    /// The document the machining windows work on now: the sheet for its G-code, else the part.
    fn machine_front(&self) -> Option<String> {
        match self.machine.dialog.as_ref().map(|d| &d.what) {
            Some(What::Sheet) => self.sheet_in_front(),
            _ => self.machine_part(),
        }
    }

    /// The G-code button of a cutting sheet: the dialog that writes the sheet's program.
    fn sheet_code_open(&mut self) {
        let Some(doc) = self.sheet_in_front() else {
            self.status = "G-code: it works on a cutting sheet".into();
            return;
        };
        self.machine.open = false;
        self.machine.sim_open = false;
        self.machine.paths.clear();
        self.machine.state = None;
        self.machine.doc = Some(doc);
        self.machine.error = None;
        let mut d = Dialog {
            values: defaults(&SHEET_FIELDS),
            what: What::Sheet,
            editing: None,
            error: None,
            warnings: Vec::new(),
            sent: false,
            asked: None,
            in_flight: false,
            text: None,
        };
        let title = self
            .docs
            .get(self.active)
            .map_or("sheet".to_owned(), |d| d.title.clone());
        let stem = title.trim_end_matches(".sforge").replace(' ', "_");
        d.values.insert("path".into(), json!(format!("{stem}.nc")));
        self.machine.preview.clear();
        self.machine.dialog = Some(d);
    }

    /// Open a dialog, filled from what the part keeps (or the operation being changed).
    pub fn machine_dialog(&mut self, what: What, editing: Option<i64>) {
        let mut d = Dialog {
            values: Map::new(),
            what,
            editing,
            error: None,
            warnings: Vec::new(),
            sent: false,
            asked: None,
            in_flight: false,
            text: None,
        };
        d.values = defaults(&d.fields());
        if let What::Tool = d.what {
            d.values = defaults(&TOOL_FIELDS);
        }
        let state = self.machine.state.clone().unwrap_or(Value::Null);
        match &d.what {
            What::Op(_) => {
                // the first tool, and the sketch picked in the tree (else the last one)
                if let Some(t) = state["tools"].as_array().and_then(|t| t.first()) {
                    d.values.insert("tool".into(), t["number"].clone());
                }
                if editing.is_none()
                    && d.values.contains_key("top")
                    && let Some(z) = state["part_top"].as_f64()
                {
                    d.values
                        .insert("top".into(), json!(crate::camui::plain_mm(z)));
                }
                let doc = self.docs.get(self.active);
                let sketches: Vec<i64> = doc
                    .map(|d| {
                        d.features
                            .iter()
                            .filter(|f| f.kind == "sketch")
                            .map(|f| f.id)
                            .collect()
                    })
                    .unwrap_or_default();
                let picked = doc
                    .and_then(|d| d.selected_feature)
                    .filter(|id| sketches.contains(id))
                    .or(sketches.last().copied());
                if let (Some(id), true) = (picked, d.values.contains_key("sketch")) {
                    let optional = matches!(d.what, What::Op("parallel"));
                    if !optional {
                        d.values.insert("sketch".into(), json!(id));
                    }
                }
                if let Some(id) = editing
                    && let Some(op) = state["operations"]
                        .as_array()
                        .and_then(|l| l.iter().find(|o| o["id"] == json!(id)))
                {
                    for f in d.fields() {
                        let v = &op[f.key];
                        if matches!(f.kind, Fk::Faces) {
                            // the operation's faces are references: they stay as they are unless
                            // faces or a sketch are given
                            let n = v.as_array().map_or(0, Vec::len);
                            d.values.insert("faces_kept".into(), json!(n));
                            if n > 0 {
                                d.values.insert("sketch".into(), Value::Null);
                            }
                        } else if !v.is_null() {
                            let shown = match f.kind {
                                Fk::Num(_) | Fk::Opt => json!(text_of(v)),
                                _ => v.clone(),
                            };
                            d.values.insert(f.key.into(), shown);
                        }
                    }
                }
            }
            What::Setup => {
                for f in SETUP_FIELDS {
                    let v = &state["setup"][f.key];
                    if !v.is_null() {
                        d.values.insert(f.key.into(), json!(text_of(v)));
                    }
                }
            }
            What::Post => {
                for f in POST_FIELDS {
                    let v = &state["post"][f.key];
                    if !v.is_null() {
                        let shown = if v.is_boolean() {
                            v.clone()
                        } else {
                            json!(text_of(v))
                        };
                        d.values.insert(f.key.into(), shown);
                    }
                }
                let title = self
                    .docs
                    .get(self.active)
                    .map_or("part".to_owned(), |d| d.title.clone());
                let stem = title.trim_end_matches(".sforge").replace(' ', "_");
                d.values.insert("path".into(), json!(format!("{stem}.nc")));
            }
            What::Sheet => {}
            What::Tool => {
                let next = state["tools"].as_array().map_or(1, |t| {
                    t.iter()
                        .filter_map(|x| x["number"].as_u64())
                        .max()
                        .unwrap_or(0)
                        + 1
                });
                d.values.insert("number".into(), json!(next.to_string()));
            }
        }
        self.machine.preview.clear();
        self.machine.dialog = Some(d);
    }

    /// What a `cam.*` command answered. True when it was one machining asked for and nothing else
    /// needs to see it.
    pub fn machine_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let message = || {
            let m = result["error"]["message"]
                .as_str()
                .unwrap_or("The command failed.");
            match result["error"]["hint"].as_str().filter(|h| !h.is_empty()) {
                Some(h) => format!("{m} {h}"),
                None => m.to_owned(),
            }
        };
        let mine =
            |s: &Self| s.machine.doc.is_some() && r["doc"].as_str() == s.machine.doc.as_deref();
        match name {
            "cam.machining" => {
                self.machine.answers += 1;
                if ok && mine(self) {
                    self.machine.state = Some(r.clone());
                    self.machine.error = None;
                    // a dialog opened before the part's tools were known gets the first one now
                    if let Some(d) = &mut self.machine.dialog
                        && matches!(d.what, What::Op(_))
                        && d.values.get("tool").is_none_or(Value::is_null)
                        && let Some(t) = r["tools"].as_array().and_then(|t| t.first())
                    {
                        d.values.insert("tool".into(), t["number"].clone());
                        if d.editing.is_none()
                            && d.values.get("top").is_some_and(|v| v == "")
                            && let Some(z) = r["part_top"].as_f64()
                        {
                            d.values
                                .insert("top".into(), json!(crate::camui::plain_mm(z)));
                        }
                    }
                } else if !ok {
                    self.machine.error = Some(message());
                }
                true
            }
            "cam.toolpath" => {
                self.machine.answers += 1;
                let runs: Vec<Run> = r["paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| {
                        let pts = p["points"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|q| {
                                let a = q.as_array()?;
                                Some([
                                    a.first()?.as_f64()?,
                                    a.get(1)?.as_f64()?,
                                    a.get(2)?.as_f64()?,
                                ])
                            })
                            .collect();
                        (p["kind"] == "rapid", pts)
                    })
                    .collect();
                let preview = r["preview"] == json!(true);
                if !ok
                    && let Some(d) = &mut self.machine.dialog
                    && d.in_flight
                {
                    d.in_flight = false;
                    d.error = Some(message());
                    self.machine.preview.clear();
                } else if preview {
                    if let Some(d) = &mut self.machine.dialog {
                        d.in_flight = false;
                        d.warnings = if ok {
                            r["operations"][0]["warnings"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|w| w.as_str().map(str::to_owned))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        d.error = if ok {
                            r["errors"][0]["error"].as_str().map(str::to_owned)
                        } else {
                            Some(message())
                        };
                    }
                    self.machine.preview = if ok { runs } else { vec![] };
                } else if ok && mine(self) {
                    self.machine.paths = runs;
                }
                true
            }
            "cam.tool_library" => {
                self.machine.answers += 1;
                if ok {
                    self.machine.library = r["tools"].as_array().cloned().unwrap_or_default();
                    if let Some(d) = &mut self.machine.dialog
                        && d.what == What::Tool
                        && d.values.get("from_library").is_none_or(Value::is_null)
                        && let Some(first) = self.machine.library.first()
                    {
                        d.values
                            .insert("from_library".into(), first["name"].clone());
                    }
                }
                true
            }
            "cam.post" | "cam.sheet_post" => {
                self.machine.answers += 1;
                let what = if name == "cam.post" {
                    What::Post
                } else {
                    What::Sheet
                };
                if let Some(d) = &mut self.machine.dialog
                    && d.what == what
                {
                    d.in_flight = false;
                    if ok {
                        d.text = r["text"].as_str().map(str::to_owned);
                        d.error = None;
                    } else {
                        d.text = None;
                        d.error = Some(message());
                    }
                }
                true
            }
            "cam.simulate" => {
                self.machine.answers += 1;
                self.machine.sim_texture = None;
                if ok {
                    self.machine.sim = Some(r.clone());
                    self.machine.error = None;
                } else {
                    self.machine.sim = None;
                    self.machine.error = Some(message());
                }
                true
            }
            "cam.setup"
            | "cam.add_tool"
            | "cam.remove_tool"
            | "cam.save_tool"
            | "cam.add_operation"
            | "cam.set_operation"
            | "cam.remove_operation"
            | "cam.set_post"
            | "cam.export_gcode"
            | "cam.sheet_export_gcode" => {
                self.machine.answers += 1;
                let closes = !matches!(name, "cam.set_post" | "cam.save_tool" | "cam.remove_tool");
                if let Some(d) = &mut self.machine.dialog
                    && d.sent
                    && closes
                {
                    if ok {
                        self.machine.dialog = None;
                        self.machine.preview.clear();
                    } else if let Some(d) = &mut self.machine.dialog {
                        d.sent = false;
                        d.error = Some(message());
                    }
                }
                if !ok && self.machine.dialog.is_none() {
                    self.machine.error = Some(message());
                }
                if ok {
                    self.status = match name {
                        "cam.export_gcode" | "cam.sheet_export_gcode" => format!(
                            "G-code written: {} ({} lines)",
                            r["path"].as_str().unwrap_or(""),
                            r["lines"]
                        ),
                        "cam.save_tool" => format!(
                            "Tool kept in the library: {}",
                            r["saved"].as_str().unwrap_or("")
                        ),
                        _ => crate::actions::command_phrase(name),
                    };
                    self.machine.sim = None;
                    if name != "cam.sheet_export_gcode" {
                        self.machine_refresh();
                    }
                } else {
                    self.status = message();
                }
                true
            }
            _ => false,
        }
    }

    /// The windows, every frame: the Machining window, the open dialog, the simulation.
    pub fn machine_ui(&mut self, ctx: &egui::Context) {
        let front = self.machine_front();
        if self.machine.doc.is_some() && front != self.machine.doc {
            // another document came to the front: the windows belong to the part they were opened on
            self.machine.dialog = None;
            self.machine.preview.clear();
            self.machine.open = false;
            self.machine.sim_open = false;
        }
        let sheet = matches!(
            self.machine.dialog.as_ref().map(|d| &d.what),
            Some(What::Sheet)
        );
        let busy =
            !sheet && (self.machine.open || self.machine.dialog.is_some() || self.machine.sim_open);
        if busy && let Some(doc) = &front {
            let generation = self.docs.get(self.active).map_or(0, |d| d.scene_gen);
            let now = (doc.clone(), generation);
            if self.machine.asked.as_ref() != Some(&now) {
                self.machine.asked = Some(now);
                self.machine_refresh();
            }
        }
        self.machine_preview();
        self.machine_window(ctx);
        self.machine_dialog_ui(ctx);
        self.machine_sim_ui(ctx);
    }

    /// Ask for the preview of the dialog's operation when its fields changed.
    fn machine_preview(&mut self) {
        let Some(d) = &mut self.machine.dialog else {
            return;
        };
        if d.in_flight {
            return;
        }
        let (name, args) = match &d.what {
            What::Op(k) => {
                let Ok(mut a) = d.args() else {
                    self.machine.preview.clear();
                    return;
                };
                a.insert("kind".into(), json!(k));
                ("cam.toolpath", json!({"preview": Value::Object(a)}))
            }
            What::Post | What::Sheet => {
                let Ok(mut a) = d.args() else { return };
                a.remove("path");
                a.remove("overwrite");
                let name = if d.what == What::Post {
                    "cam.post"
                } else {
                    "cam.sheet_post"
                };
                (name, Value::Object(a))
            }
            _ => return,
        };
        let key = args.to_string();
        if d.asked.as_deref() == Some(key.as_str()) {
            return;
        }
        d.asked = Some(key);
        d.in_flight = true;
        self.machine_send(name, args);
    }

    fn machine_window(&mut self, ctx: &egui::Context) {
        if !self.machine.open {
            return;
        }
        let mut open = true;
        let mut act: Option<(&'static str, Value)> = None;
        let mut edit: Option<(String, i64)> = None;
        let mut buttons: Vec<&'static str> = Vec::new();
        let state = self.machine.state.clone();
        let error = self.machine.error.clone();
        let mut show = !self.machine.hide;
        // In the dialog shell: the title with its purpose and the close cross, the setup, the
        // tools and the operations in a body that scrolls when the room is short, and under it,
        // always in sight, the footer with Post Process as the one primary (the G-code is what
        // the window is for).
        let keep = self.view_window_keep();
        let purpose = crate::dialogshell::purpose_of(BUTTON).filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new("Machining")
            .purpose(purpose)
            .closable();
        let win = self
            .at_view_bottom_right(egui::Window::new("Machining"))
            .resizable(false)
            .default_width(WINDOW_WIDTH);
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), win, &head, |ui| {
            ui.set_width(WINDOW_WIDTH);
            let room = body_room(ui, keep, purpose.is_some());
            egui::ScrollArea::vertical()
                .id_salt("machining-window-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let Some(s) = state else {
                        ui.label("Reading the machining...");
                        return;
                    };
                    let st = &s["setup"];
                    ui.label(format!(
                        "Work offset G{}, zero at {}; material {}",
                        st["wcs"],
                        st["origin"].as_str().unwrap_or(""),
                        st["material"].as_str().unwrap_or("")
                    ));
                    if let Some(size) = s["stock"]["size"].as_array() {
                        let n: Vec<String> = size
                            .iter()
                            .map(|v| crate::camui::plain_mm(v.as_f64().unwrap_or(0.0)))
                            .collect();
                        ui.label(format!("Stock {} mm", n.join(" x ")));
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("Tools").weak());
                    let tools = s["tools"].as_array().cloned().unwrap_or_default();
                    if tools.is_empty() {
                        ui.label("None yet: add one with Tool Library.");
                    }
                    for t in &tools {
                        ui.label(format!(
                            "T{} {}: {:.0} rpm, {:.0} mm/min",
                            t["number"],
                            t["label"].as_str().unwrap_or(""),
                            t["speeds"]["rpm"].as_f64().unwrap_or(0.0),
                            t["speeds"]["feed"].as_f64().unwrap_or(0.0)
                        ));
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("Operations").weak());
                    let ops = s["operations"].as_array().cloned().unwrap_or_default();
                    if ops.is_empty() {
                        ui.label("None yet: pick one under the arrow of Machining.");
                    }
                    for o in &ops {
                        let name = o["name"].as_str().unwrap_or("").to_owned();
                        let id = o["id"].as_i64().unwrap_or(0);
                        let kind = o["kind"].as_str().unwrap_or("").to_owned();
                        let line = match o["status"].as_str() {
                            Some("ok") => format!(
                                "{name} (T{}): {} min",
                                o["tool"],
                                crate::camui::plain_mm(
                                    o["totals"]["minutes"].as_f64().unwrap_or(0.0)
                                )
                            ),
                            Some("error") => {
                                format!("{name}: {}", o["error"].as_str().unwrap_or(""))
                            }
                            _ => format!("{name}: left out"),
                        };
                        let colour = if o["status"] == "error" {
                            crate::theme::tokens_of(ui).danger
                        } else {
                            ui.visuals().text_color()
                        };
                        let l = ui.label(RichText::new(line.clone()).color(colour));
                        l.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Label, true, line.clone())
                        });
                        for w in o["warnings"].as_array().into_iter().flatten() {
                            if let Some(w) = w.as_str() {
                                ui.label(
                                    RichText::new(w).color(crate::theme::tokens_of(ui).warning),
                                );
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let label = format!("Edit {name}");
                            let b = ui.small_button("Edit");
                            b.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, label.clone())
                            });
                            if crate::tips::on(b, "mill:Edit", "Edit", None).clicked() {
                                edit = Some((kind.clone(), id));
                            }
                            let mut out = o["suppressed"].as_bool().unwrap_or(false);
                            let label = format!("Leave out {name}");
                            let c = crate::theme::paint::checkbox(ui, &mut out, "Leave out");
                            c.widget_info(|| {
                                WidgetInfo::selected(WidgetType::Checkbox, true, out, label.clone())
                            });
                            if crate::tips::on(c.clone(), "mill:Leave out", "Leave out", None)
                                .changed()
                            {
                                act = Some((
                                    "cam.set_operation",
                                    json!({"operation": id, "suppressed": out}),
                                ));
                            }
                            let label = format!("Remove {name}");
                            let x = ui.small_button("Remove");
                            x.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, label.clone())
                            });
                            if crate::tips::on(x, "mill:Remove", "Remove", None).clicked() {
                                act = Some(("cam.remove_operation", json!({"operation": id})));
                            }
                        });
                    }
                    ui.add_space(4.0);
                    let t = &s["totals"];
                    ui.label(format!(
                        "Cutting {} mm, rapid {} mm, about {} min",
                        crate::camui::plain_mm(t["cut_length"].as_f64().unwrap_or(0.0)),
                        crate::camui::plain_mm(t["rapid_length"].as_f64().unwrap_or(0.0)),
                        crate::camui::plain_mm(t["minutes"].as_f64().unwrap_or(0.0))
                    ));
                    let c = crate::theme::paint::checkbox(ui, &mut show, "Show the toolpath");
                    c.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, show, "Show the toolpath")
                    });
                    crate::tips::on(c, "mill:Show the toolpath", "Show the toolpath", None);
                    if let Some(e) = &error {
                        ui.colored_label(crate::theme::tokens_of(ui).danger, e);
                    }
                });
            crate::dialogshell::footer(ui, None, |ui| {
                // (laid out from the right: the primary first)
                let b = crate::dialogshell::primary_button(ui, "Post Process...", true);
                if crate::tips::on(b, "mill:Post", "Post Process...", None).clicked() {
                    buttons.push("Post Process...");
                }
                for (label, key) in [("Simulate...", "mill:Simulate"), ("Setup...", "mill:Setup")] {
                    let b = crate::dialogshell::secondary_button(ui, label, true);
                    if crate::tips::on(b, key, label, None).clicked() {
                        buttons.push(label);
                    }
                }
            });
        });
        if shown.closed {
            open = false;
        }
        self.machine.hide = !show;
        if !open {
            self.machine.open = false;
        }
        for b in buttons {
            match b {
                "Setup..." => self.machine_dialog(What::Setup, None),
                "Simulate..." => {
                    self.machine.sim_open = true;
                    if self.machine.sim_cell.is_empty() {
                        self.machine.sim_cell = "0.25".into();
                    }
                }
                _ => self.machine_dialog(What::Post, None),
            }
        }
        if let Some((kind, id)) = edit
            && let Some(k) = [
                "face",
                "pocket",
                "adaptive",
                "contour",
                "drill",
                "trace",
                "parallel",
                "waterline",
                "trochoidal",
            ]
            .into_iter()
            .find(|k| *k == kind)
        {
            self.machine_dialog(What::Op(k), Some(id));
        }
        if let Some((name, args)) = act {
            self.machine_send(name, args);
        }
    }

    fn machine_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.machine.dialog.take() else {
            ctx.data_mut(|m| m.remove::<bool>(egui::Id::new(DIALOG).with("placed")));
            return;
        };
        // where the G-code goes: a name without a folder is put by the document (shown in full)
        let post_to = matches!(d.what, What::Post | What::Sheet)
            .then(|| {
                d.values
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .flatten()
            .filter(|p| !p.trim().is_empty())
            .map(|p| self.export_path(&p));
        let sketches: Vec<(i64, String)> = self
            .docs
            .get(self.active)
            .map(|doc| {
                doc.features
                    .iter()
                    .filter(|f| f.kind == "sketch")
                    .map(|f| (f.id, f.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let tools: Vec<(i64, String)> = self
            .machine
            .state
            .as_ref()
            .and_then(|s| s["tools"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|t| {
                (
                    t["number"].as_i64().unwrap_or(0),
                    format!("T{} {}", t["number"], t["label"].as_str().unwrap_or("")),
                )
            })
            .collect();
        let library: Vec<String> = self
            .machine
            .library
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect();
        let mut origins: Vec<(String, String)> = vec![
            ("stock".into(), "Stock corner (top front left)".into()),
            ("stock_centre".into(), "Middle of the stock top".into()),
            ("plane:XY".into(), "Plane XY".into()),
            ("plane:XZ".into(), "Plane XZ".into()),
            ("plane:YZ".into(), "Plane YZ".into()),
        ];
        origins.extend(
            sketches
                .iter()
                .map(|(id, n)| (format!("sketch:{id}"), format!("Sketch {n}"))),
        );
        let selected_faces: Vec<[f64; 3]> = self
            .docs
            .get(self.active)
            .map(|doc| doc.selected_face_points())
            .unwrap_or_default();
        let face_report: Vec<String> = self
            .docs
            .get(self.active)
            .map(|doc| doc.selected_face_report())
            .unwrap_or_default();
        let mut ok = false;
        let mut cancel = false;
        let mut save = false;
        let fields = d.fields();
        let check = d.args();
        let cuts_down = d.cuts_down();
        let title = d.title();
        let problem = check.as_ref().err().cloned().or(d.error.clone());
        // In the dialog shell, as Extrude and Fillet: the title with its purpose (the short tip
        // of its menu entry), the fields with their units inside, the notes, and under them,
        // always in sight, the footer "Esc cancels  [Save to library] [Cancel] [OK]".
        let keep = self.view_window_keep();
        let purpose =
            crate::dialogshell::purpose_of(d.base_title()).filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new(&title).purpose(purpose);
        // it opens where it fits at its tallest (its fields, three lines of notes and the shell
        // round them), under the view cube when there is room: a window that egui pushes up as
        // it grows (the preview's notes come a moment later) would move its fields away from
        // under the pointer
        let placed = egui::Id::new(DIALOG).with("placed");
        let opening = ctx.data(|m| m.get_temp::<bool>(placed)) != Some(true);
        let tallest = {
            let sp = ctx.global_style().spacing.clone();
            let line = sp.interact_size.y + sp.item_spacing.y;
            let text = if matches!(d.what, What::Post | What::Sheet) {
                230.0
            } else {
                0.0
            };
            fields.len() as f32 * line + 3.0 * line + text + DIALOG_CHROME
        };
        let (win, _) = self.at_view_right_fitting(
            ctx,
            egui::Window::new(title.clone()),
            egui::Id::new(DIALOG),
            tallest.min(keep.height()),
            opening,
        );
        ctx.data_mut(|m| m.insert_temp(placed, true));
        let win = win.resizable(false);
        crate::dialogshell::show(ctx, egui::Id::new(DIALOG), win, &head, |ui| {
            ui.set_min_width(320.0);
            let room = body_room(ui, keep, purpose.is_some());
            egui::ScrollArea::vertical()
                .id_salt("machining-dialog-scroll")
                .max_height(room)
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    for f in &fields {
                        let tip_key = field_key(&d.what, f.key);
                        let row = ui.horizontal(|ui| {
                            // the unit goes into the field ("Depth" and "mm" in the box); the name a
                            // screen reader (and a test) finds the box by stays the whole label
                            let (shown, unit) = match f.kind {
                                Fk::Num(_) | Fk::Opt | Fk::Text => {
                                    crate::featureui::split_unit(f.label)
                                }
                                _ => (std::borrow::Cow::Borrowed(f.label), ""),
                            };
                            ui.label(shown.as_ref());
                            let id = (DIALOG, f.key);
                            match f.kind {
                                Fk::Num(_) | Fk::Opt | Fk::Text => {
                                    let mut t =
                                        text_of(d.values.get(f.key).unwrap_or(&Value::Null));
                                    // cut down to the faces: where it starts and how deep come from them
                                    let on = !(cuts_down && matches!(f.key, "top" | "depth"));
                                    let r = ui
                                        .add_enabled_ui(on, |ui| {
                                            crate::theme::paint::field(
                                                ui,
                                                egui::TextEdit::singleline(&mut t).desired_width(
                                                    120.0 + crate::dialogshell::unit_room(ui, unit),
                                                ),
                                                unit,
                                            )
                                        })
                                        .inner;
                                    r.widget_info(|| {
                                        WidgetInfo::labeled(WidgetType::TextEdit, on, f.label)
                                    });
                                    if r.changed() {
                                        d.values.insert(f.key.into(), json!(t));
                                    }
                                }
                                Fk::Check(_) => {
                                    let mut b = d
                                        .values
                                        .get(f.key)
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                    let r = crate::theme::paint::checkbox(ui, &mut b, "");
                                    r.widget_info(|| {
                                        WidgetInfo::selected(WidgetType::Checkbox, true, b, f.label)
                                    });
                                    if r.changed() {
                                        d.values.insert(f.key.into(), json!(b));
                                    }
                                }
                                Fk::Choice(choices) => {
                                    let now = text_of(d.values.get(f.key).unwrap_or(&Value::Null));
                                    let shown = choices
                                        .iter()
                                        .find(|c| c.0 == now)
                                        .map_or(now.clone(), |c| c.1.to_owned());
                                    crate::featureui::combo(ui, f.label, id, shown, |ui| {
                                        for (v, l) in choices {
                                            if ui.selectable_label(now == *v, *l).clicked() {
                                                d.values.insert(f.key.into(), json!(v));
                                            }
                                        }
                                    });
                                }
                                Fk::Origin => {
                                    let now = text_of(d.values.get(f.key).unwrap_or(&Value::Null));
                                    let shown = origins
                                        .iter()
                                        .find(|c| c.0 == now)
                                        .map_or(now.clone(), |c| c.1.clone());
                                    crate::featureui::combo(ui, f.label, id, shown, |ui| {
                                        for (v, l) in &origins {
                                            if ui.selectable_label(now == *v, l).clicked() {
                                                d.values.insert(f.key.into(), json!(v));
                                            }
                                        }
                                    });
                                }
                                Fk::Library => {
                                    let now = text_of(d.values.get(f.key).unwrap_or(&Value::Null));
                                    let shown = if now.is_empty() {
                                        "(pick one)".to_owned()
                                    } else {
                                        now.clone()
                                    };
                                    crate::featureui::combo(ui, f.label, id, shown, |ui| {
                                        for l in &library {
                                            if ui.selectable_label(now == *l, l).clicked() {
                                                d.values.insert(f.key.into(), json!(l));
                                            }
                                        }
                                    });
                                }
                                Fk::Sketch { optional } => {
                                    let now = d.values.get(f.key).and_then(Value::as_i64);
                                    let shown = now
                                        .and_then(|id| {
                                            sketches.iter().find(|s| s.0 == id).map(|s| s.1.clone())
                                        })
                                        .unwrap_or_else(|| {
                                            if optional {
                                                "The whole stock".into()
                                            } else {
                                                "(pick one)".into()
                                            }
                                        });
                                    crate::featureui::combo(ui, f.label, id, shown, |ui| {
                                        if optional
                                            && ui
                                                .selectable_label(now.is_none(), "The whole stock")
                                                .clicked()
                                        {
                                            d.values.insert(f.key.into(), Value::Null);
                                        }
                                        for (sid, n) in &sketches {
                                            if ui.selectable_label(now == Some(*sid), n).clicked() {
                                                d.values.insert(f.key.into(), json!(sid));
                                                // a sketch takes the place of faces
                                                d.values.insert("faces".into(), json!([]));
                                                d.values.insert("faces_kept".into(), json!(0));
                                            }
                                        }
                                    });
                                }
                                Fk::Faces => {
                                    let mut picks = d
                                        .values
                                        .get("faces")
                                        .and_then(Value::as_array)
                                        .cloned()
                                        .unwrap_or_default();
                                    let kept = d.kept_faces();
                                    let n = if picks.is_empty() { kept } else { picks.len() };
                                    let shown = match n {
                                        0 => "none picked".to_owned(),
                                        1 => "1 face picked".to_owned(),
                                        n => format!("{n} faces picked"),
                                    };
                                    let l = ui.label(shown.as_str());
                                    l.widget_info(|| {
                                        WidgetInfo::labeled(WidgetType::Label, true, &shown)
                                    });
                                    let several = selected_faces.len() > 1;
                                    let (label, key) = if several {
                                        ("Add selected faces", "dialog:Add selected face")
                                    } else {
                                        ("Add selected face", "dialog:Add selected face")
                                    };
                                    let any = !selected_faces.is_empty();
                                    let b = ui.add_enabled(any, egui::Button::new(label));
                                    b.widget_info(|| {
                                        WidgetInfo::labeled(WidgetType::Button, any, label)
                                    });
                                    let why =
                                        (!any).then_some("Select a face in the 3D view first.");
                                    if crate::tips::on(b, key, label, why).clicked() && any {
                                        // for the next real-window report: what was sent, and why
                                        for line in &face_report {
                                            crate::diagnostics::log(line);
                                        }
                                        for p in &selected_faces {
                                            let pick = json!({"near": p});
                                            if !picks.contains(&pick) {
                                                picks.push(pick);
                                            }
                                        }
                                        d.values
                                            .insert("faces".into(), Value::Array(picks.clone()));
                                        d.values.insert("faces_kept".into(), json!(0));
                                        // faces take the place of the sketch
                                        d.values.insert("sketch".into(), Value::Null);
                                    }
                                    if n > 0 {
                                        let c = ui.button("Clear faces");
                                        c.widget_info(|| {
                                            WidgetInfo::labeled(
                                                WidgetType::Button,
                                                true,
                                                "Clear faces",
                                            )
                                        });
                                        if crate::tips::on(
                                            c,
                                            "mill:Clear faces",
                                            "Clear faces",
                                            None,
                                        )
                                        .clicked()
                                        {
                                            d.values.insert("faces".into(), json!([]));
                                            d.values.insert("faces_kept".into(), json!(0));
                                        }
                                    }
                                }
                                Fk::Tool => {
                                    let now = d.values.get(f.key).and_then(Value::as_i64);
                                    let shown = now
                                        .and_then(|n| {
                                            tools.iter().find(|t| t.0 == n).map(|t| t.1.clone())
                                        })
                                        .unwrap_or_else(|| "(add one in Tool Library)".into());
                                    crate::featureui::combo(ui, f.label, id, shown, |ui| {
                                        for (n, l) in &tools {
                                            if ui.selectable_label(now == Some(*n), l).clicked() {
                                                d.values.insert(f.key.into(), json!(n));
                                            }
                                        }
                                    });
                                }
                            }
                        });
                        let hover = ui.interact(
                            row.response.rect,
                            ui.id().with(&tip_key),
                            egui::Sense::hover(),
                        );
                        crate::tips::on(hover, &tip_key, f.label, None);
                    }
                    if let Some(to) = &post_to {
                        let shown = format!("Writes to {}", to.display());
                        let r = ui.label(RichText::new(shown.as_str()).weak());
                        r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &shown));
                    }
                    if let (What::Post | What::Sheet, Some(text)) = (&d.what, &d.text) {
                        ui.add_space(4.0);
                        let head: String = text.lines().take(14).collect::<Vec<_>>().join("\n");
                        egui::ScrollArea::vertical()
                            .max_height(180.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(head).monospace().small());
                            });
                        ui.label(RichText::new(format!("{} lines", text.lines().count())).weak());
                    }
                    ui.add_space(6.0);
                    if let Some(e) = &problem {
                        ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                    } else {
                        for w in &d.warnings {
                            ui.label(RichText::new(w).color(crate::theme::tokens_of(ui).warning));
                        }
                    }
                });
            crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                // (laid out from the right: the primary first)
                let can = check.is_ok() && !d.sent;
                let b = crate::dialogshell::primary_button(ui, "OK", can);
                if crate::tips::on(b, "dialog:OK", "OK", problem.as_deref()).clicked() && can {
                    ok = true;
                }
                let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
                if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                    cancel = true;
                }
                if d.what == What::Tool {
                    let s = crate::dialogshell::secondary_button(ui, "Save to library", true);
                    if crate::tips::on(s, "mill:Save to library", "Save to library", None).clicked()
                    {
                        save = true;
                    }
                }
            });
        });
        if cancel {
            self.machine.preview.clear();
            return;
        }
        if save && let Ok(a) = d.args() {
            self.machine_send(
                "cam.save_tool",
                json!({"number": a.get("number").cloned().unwrap_or(json!(1))}),
            );
        }
        if ok && let Ok(a) = d.args() {
            d.sent = true;
            d.error = None;
            match &d.what {
                What::Op(k) => {
                    let mut a = a;
                    a.insert("kind".into(), json!(k));
                    match d.editing {
                        Some(id) => {
                            a.insert("operation".into(), json!(id));
                            a.remove("kind");
                            self.machine_send("cam.set_operation", Value::Object(a));
                        }
                        None => self.machine_send("cam.add_operation", Value::Object(a)),
                    }
                }
                What::Setup => {
                    let mut a = a;
                    if let Some(w) = a.get("wcs").and_then(|v| v.as_str()?.parse::<u64>().ok()) {
                        a.insert("wcs".into(), json!(w));
                    }
                    self.machine_send("cam.setup", Value::Object(a));
                }
                What::Tool => {
                    let number = a.get("number").cloned().unwrap_or(json!(1));
                    if a.get("source").and_then(Value::as_str) == Some("new") {
                        let mut tool = a.clone();
                        for k in ["source", "number", "from_library"] {
                            tool.remove(k);
                        }
                        self.machine_send(
                            "cam.add_tool",
                            json!({"tool": Value::Object(tool), "number": number}),
                        );
                    } else {
                        self.machine_send(
                            "cam.add_tool",
                            json!({"from_library": a.get("from_library").cloned().unwrap_or(Value::Null), "number": number}),
                        );
                    }
                }
                What::Post => {
                    let mut keep = a.clone();
                    let typed = keep.remove("path");
                    let typed = typed.as_ref().and_then(Value::as_str).unwrap_or("part.nc");
                    let path = json!(self.export_path(typed).display().to_string());
                    let overwrite = keep.remove("overwrite").unwrap_or(json!(false));
                    self.machine_send("cam.set_post", Value::Object(keep.clone()));
                    let mut e = keep;
                    e.insert("path".into(), path);
                    e.insert("overwrite".into(), overwrite);
                    self.machine_send("cam.export_gcode", Value::Object(e));
                }
                What::Sheet => {
                    let mut e = a.clone();
                    let typed = e.remove("path");
                    let typed = typed.as_ref().and_then(Value::as_str).unwrap_or("sheet.nc");
                    let path = json!(self.export_path(typed).display().to_string());
                    e.insert("path".into(), path);
                    self.machine_send("cam.sheet_export_gcode", Value::Object(e));
                }
            }
        }
        self.machine.dialog = Some(d);
    }

    fn machine_sim_ui(&mut self, ctx: &egui::Context) {
        if !self.machine.sim_open {
            return;
        }
        let mut open = true;
        let mut run = false;
        let sim = self.machine.sim.clone();
        if let Some(s) = &sim
            && self.machine.sim_texture.is_none()
            && let Some(img) = s.get("image")
        {
            let (w, h) = (
                img["width"].as_u64().unwrap_or(0) as usize,
                img["height"].as_u64().unwrap_or(0) as usize,
            );
            let shades: Vec<u8> = img["shades"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| v.as_u64().unwrap_or(0).min(255) as u8)
                .collect();
            if w > 0 && h > 0 && shades.len() == w * h {
                let mut pixels: Vec<Color32> = shades
                    .iter()
                    .map(|g| Color32::from_rgb(*g / 2 + 60, *g / 2 + 70, *g / 2 + 90))
                    .collect();
                for m in img["gouges"].as_array().into_iter().flatten() {
                    if let (Some(x), Some(y)) = (m[0].as_u64(), m[1].as_u64())
                        && let Some(p) = pixels.get_mut(y as usize * w + x as usize)
                    {
                        *p = Color32::from_rgb(230, 40, 40);
                    }
                }
                let image = egui::ColorImage::new([w, h], pixels);
                self.machine.sim_texture =
                    Some(ctx.load_texture("machining-sim", image, egui::TextureOptions::NEAREST));
            }
        }
        let texture = self.machine.sim_texture.clone();
        let mut cell = self.machine.sim_cell.clone();
        let op_warnings: Vec<String> = self
            .machine
            .state
            .as_ref()
            .and_then(|s| s["operations"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .flat_map(|op| {
                let name = op["name"].as_str().unwrap_or("").to_owned();
                op["warnings"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(move |w| w.as_str().map(|w| format!("{name}: {w}")))
            })
            .collect();
        // In the dialog shell: the title with its purpose and the close cross, the cell size
        // (its unit inside the field) and the result in a body that scrolls when the room is
        // short, and under it the footer with Run as the one primary.
        let keep = self.view_window_keep();
        let purpose = crate::dialogshell::purpose_of("Simulate").filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new("Simulate")
            .purpose(purpose)
            .closable();
        let win = self.centred(egui::Window::new("Simulate")).resizable(false);
        let shown = crate::dialogshell::show(ctx, egui::Id::new(SIM_WINDOW), win, &head, |ui| {
            ui.set_width(340.0);
            let room = body_room(ui, keep, purpose.is_some());
            egui::ScrollArea::vertical()
                .id_salt("machining-simulate-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let row = ui.horizontal(|ui| {
                        ui.label("Cell size");
                        let r = crate::theme::paint::field(
                            ui,
                            egui::TextEdit::singleline(&mut cell)
                                .desired_width(80.0 + crate::dialogshell::unit_room(ui, "mm")),
                            "mm",
                        );
                        r.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Cell size (mm)")
                        });
                    });
                    let h = ui.interact(
                        row.response.rect,
                        ui.id().with("sim-cell"),
                        egui::Sense::hover(),
                    );
                    crate::tips::on(h, "field:mill_sim.cell", "Cell size (mm)", None);
                    match &sim {
                        None => {
                            ui.label(
                                RichText::new("Press Run to cut the stock with the program.")
                                    .weak(),
                            );
                        }
                        Some(s) => {
                            let lines = [
                                format!(
                                    "Removed {} of {} mm3",
                                    crate::camui::plain_mm(
                                        s["removed_volume"].as_f64().unwrap_or(0.0)
                                    ),
                                    crate::camui::plain_mm(
                                        s["stock_volume"].as_f64().unwrap_or(0.0)
                                    )
                                ),
                                format!(
                                    "About {} min (cutting {} mm)",
                                    crate::camui::plain_mm(
                                        s["totals"]["minutes"].as_f64().unwrap_or(0.0)
                                    ),
                                    crate::camui::plain_mm(
                                        s["totals"]["cut_length"].as_f64().unwrap_or(0.0)
                                    )
                                ),
                            ];
                            for l in lines {
                                ui.label(l);
                            }
                            let t = crate::theme::tokens_of(ui);
                            let (bad, good, amber) = (t.danger, t.success, t.warning);
                            // the warnings of the operations (where a pocket starts), here too: an
                            // empty result is explained where it is seen
                            if s["removed_volume"].as_f64().unwrap_or(0.0) <= 0.0 {
                                ui.colored_label(amber, NOTHING_REMOVED);
                            }
                            for w in &op_warnings {
                                ui.colored_label(amber, w.as_str());
                            }
                            let g = s["gouges"].as_u64().unwrap_or(0);
                            let worst =
                                crate::camui::plain_mm(s["worst_gouge"].as_f64().unwrap_or(0.0));
                            if g == 0 {
                                ui.colored_label(good, "No gouges");
                            } else if s["model_lacks_cuts"] == json!(true) {
                                ui.colored_label(amber, MODEL_LACKS_CUTS);
                                ui.label(
                                    RichText::new(format!("{g} cells, {worst} mm deep at worst."))
                                        .weak(),
                                );
                            } else {
                                ui.colored_label(
                                    bad,
                                    format!("Gouges in {g} cells, {worst} mm deep at worst"),
                                );
                            }
                            if g > 0 {
                                ui.label(RichText::new(GOUGE_EXPLAINED).weak());
                            }
                            let hc = s["holder_collisions"].as_u64().unwrap_or(0);
                            let rc = s["rapid_collisions"].as_u64().unwrap_or(0);
                            if hc > 0 {
                                ui.colored_label(
                                    bad,
                                    format!("The holder hits the stock in {hc} places"),
                                );
                            }
                            if rc > 0 {
                                ui.colored_label(
                                    bad,
                                    format!("Rapid moves go through material in {rc} places"),
                                );
                            }
                            if let Some(t) = &texture {
                                let size = t.size_vec2();
                                let k = (320.0 / size.x.max(1.0)).min(200.0 / size.y.max(1.0));
                                let im = ui.add(egui::Image::new((t.id(), size * k)));
                                im.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Image, true, "Simulated stock")
                                });
                            }
                        }
                    }
                    if let Some(e) = &self.machine.error {
                        ui.colored_label(crate::theme::tokens_of(ui).danger, e);
                    }
                });
            crate::dialogshell::footer(ui, None, |ui| {
                let b = crate::dialogshell::primary_button(ui, "Run", true);
                if crate::tips::on(b, "mill:Run", "Run", None).clicked() {
                    run = true;
                }
            });
        });
        if shown.closed {
            open = false;
        }
        self.machine.sim_cell = cell;
        if !open {
            self.machine.sim_open = false;
        }
        if run {
            match self.machine.sim_cell.trim().parse::<f64>() {
                Ok(c) => {
                    self.machine.error = None;
                    self.machine_send("cam.simulate", json!({"cell": c, "image": true}));
                }
                Err(_) => self.machine.error = Some("The cell size is not a number".into()),
            }
        }
    }

    /// The toolpath over the 3D view: rapid moves dashed red, cutting moves blue, a preview green.
    pub fn machine_overlay(&mut self, ui: &egui::Ui, view: Rect, i: usize) {
        let Some(doc) = self.docs.get(i) else { return };
        if self.machine.doc.is_none() || doc.id != self.machine.doc || self.home {
            return;
        }
        self.machine
            .drawn_points
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let cam = doc.camera;
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let painter = ui.painter_at(view);
        let (rapid_colour, cut_colour, preview_colour) = {
            let t = crate::theme::tokens_of(ui);
            (t.danger, t.info, t.success)
        };
        let on_view = std::cell::Cell::new(0usize);
        let draw = |runs: &[Run], feed: Color32| {
            for (rapid, pts) in runs {
                let mut line: Vec<Pos2> = Vec::new();
                let flush = |line: &mut Vec<Pos2>| {
                    if line.len() >= 2 {
                        if *rapid {
                            painter.extend(egui::Shape::dashed_line(
                                line,
                                Stroke::new(1.0, rapid_colour),
                                5.0,
                                4.0,
                            ));
                        } else {
                            painter.add(egui::Shape::line(
                                std::mem::take(line),
                                Stroke::new(1.6, feed),
                            ));
                        }
                    }
                    line.clear();
                };
                for p in pts {
                    match cam.project(*p, w, h) {
                        Some((x, y, _)) => {
                            let at = pos2(view.min.x + x as f32, view.min.y + y as f32);
                            if view.contains(at) {
                                on_view.set(on_view.get() + 1);
                            }
                            line.push(at)
                        }
                        None => flush(&mut line),
                    }
                }
                flush(&mut line);
            }
        };
        if !self.machine.hide {
            draw(&self.machine.paths, cut_colour);
            self.machine
                .drawn_points
                .store(on_view.get(), std::sync::atomic::Ordering::Relaxed);
        }
        if self.machine.dialog.is_some() {
            draw(&self.machine.preview, preview_colour);
        }
    }

    /// Esc: the dialog first, then the simulation, then the window.
    pub fn machine_close(&mut self) -> bool {
        if self.machine.dialog.take().is_some() {
            self.machine.preview.clear();
            return true;
        }
        if self.machine.sim_open {
            self.machine.sim_open = false;
            return true;
        }
        if self.machine.open {
            self.machine.open = false;
            return true;
        }
        false
    }
}

/// How many feed and rapid runs there are, and their points (for tests).
pub fn count_points(runs: &[Run]) -> HashMap<bool, usize> {
    let mut m = HashMap::new();
    for (rapid, pts) in runs {
        *m.entry(*rapid).or_insert(0) += pts.len();
    }
    m
}

//! Patterns, copies, mirror images, replaced files and joints of an assembly in the window: the
//! windows that make them, and the sections of the left panel that list, change and remove them.
//! Everything is a command on the session (`assembly.pattern`, `assembly.joint` ...), the commands
//! an agent gives; the window only asks for what the command needs and shows what it answered.

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Map, Value, json};

use crate::featureui::combo;
use crate::shell::Shell;

/// The id of the window of an operation, for a test to find its place by.
/// What the status line says after the name of the button while the window is open.
pub const FILL_IN_HINT: &str = ": fill in the fields";
pub const WINDOW: &str = "assembly_ops_window";

/// The tip key of the cross that takes a pair of faces out of a mate (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 1] = ["assembly:Remove pair"];

/// The ways a direction can be said: (what the command is given, what the person reads).
pub const DIRECTIONS: &[(&str, &str)] = &[
    ("x", "+X"),
    ("-x", "-X"),
    ("y", "+Y"),
    ("-y", "-Y"),
    ("z", "+Z"),
    ("-z", "-Z"),
];

/// The mirror planes.
pub const PLANES: &[(&str, &str)] = &[("XY", "XY plane"), ("XZ", "XZ plane"), ("YZ", "YZ plane")];

/// The kinds of joint, the first the one a new window starts with is `START_KIND`.
pub const JOINT_KINDS: &[(&str, &str)] = &[
    ("fixed", "Fixed"),
    ("revolute", "Revolute"),
    ("slider", "Slider"),
    ("cylindrical", "Cylindrical"),
    ("ball", "Ball"),
    ("planar", "Planar"),
];
const START_KIND: usize = 1;

const MODES: &[&str] = &["Rectangular (a grid)", "Circular (round an axis)"];

// ------------------------------------------------------------------ reading what was typed

fn whole(label: &str, text: &str) -> Result<i64, String> {
    text.trim()
        .parse::<i64>()
        .map_err(|_| format!("{label} needs a whole number."))
}

fn number(label: &str, text: &str) -> Result<f64, String> {
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n),
        _ => Err(format!("{label} needs a number.")),
    }
}

fn optional(label: &str, text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        Ok(None)
    } else {
        number(label, text).map(Some)
    }
}

fn three(label: &str, parts: &[String; 3]) -> Result<[f64; 3], String> {
    let mut out = [0.0; 3];
    for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
        out[k] = number(&format!("{label} {axis}"), &parts[k])?;
    }
    Ok(out)
}

fn zeros() -> [String; 3] {
    ["0".to_owned(), "0".to_owned(), "0".to_owned()]
}

// ------------------------------------------------------------------ the forms

/// What the Pattern window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternForm {
    pub component: String,
    pub circular: bool,
    pub count1: String,
    pub spacing1: String,
    pub dir1: usize,
    pub count2: String,
    pub spacing2: String,
    pub dir2: usize,
    pub count: String,
    pub angle: String,
    pub point: [String; 3],
    pub axis: usize,
}

impl PatternForm {
    pub fn new(component: &str) -> Self {
        PatternForm {
            component: component.to_owned(),
            circular: false,
            count1: "3".into(),
            spacing1: "20".into(),
            dir1: 0,
            count2: "1".into(),
            spacing2: "20".into(),
            dir2: 2,
            count: "6".into(),
            angle: String::new(),
            point: zeros(),
            axis: 4,
        }
    }

    /// The arguments of `assembly.pattern`, or what is missing.
    pub fn args(&self) -> Result<Value, String> {
        if self.component.is_empty() {
            return Err("Choose the component to repeat.".into());
        }
        let mut a = Map::new();
        a.insert("component".into(), json!(self.component));
        if self.circular {
            a.insert("mode".into(), json!("circular"));
            a.insert("count".into(), json!(whole("The count", &self.count)?));
            a.insert(
                "axis".into(),
                json!({"point": three("Axis point", &self.point)?, "direction": DIRECTIONS[self.axis].0}),
            );
            if let Some(t) = optional("The angle", &self.angle)? {
                a.insert("total_angle_deg".into(), json!(t));
            }
        } else {
            a.insert("mode".into(), json!("rectangular"));
            let c1 = whole("The first count", &self.count1)?;
            a.insert("count1".into(), json!(c1));
            let s1 = optional("The first spacing", &self.spacing1)?;
            if c1 > 1 && s1.is_none() {
                return Err("Give the spacing along the first direction.".into());
            }
            if let Some(s) = s1 {
                a.insert("spacing1".into(), json!(s));
            }
            a.insert("direction1".into(), json!(DIRECTIONS[self.dir1].0));
            let c2 = whole("The second count", &self.count2)?;
            a.insert("count2".into(), json!(c2));
            let s2 = optional("The second spacing", &self.spacing2)?;
            if c2 > 1 && s2.is_none() {
                return Err("Give the spacing along the second direction.".into());
            }
            if let Some(s) = s2 {
                a.insert("spacing2".into(), json!(s));
            }
            a.insert("direction2".into(), json!(DIRECTIONS[self.dir2].0));
        }
        Ok(Value::Object(a))
    }
}

/// What the Copy window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyForm {
    pub component: String,
    pub offset: [String; 3],
    pub count: String,
}

impl CopyForm {
    pub fn args(&self) -> Result<Value, String> {
        if self.component.is_empty() {
            return Err("Choose the component to copy.".into());
        }
        Ok(json!({
            "component": self.component,
            "offset": three("Offset", &self.offset)?,
            "count": whole("The number of copies", &self.count)?,
        }))
    }
}

/// What the Mirror window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct MirrorForm {
    pub ticked: BTreeSet<String>,
    pub plane: usize,
    pub offset: String,
}

impl MirrorForm {
    pub fn args(&self) -> Result<Value, String> {
        if self.ticked.is_empty() {
            return Err("Tick the components to mirror.".into());
        }
        Ok(json!({
            "components": self.ticked.iter().collect::<Vec<_>>(),
            "plane": PLANES[self.plane].0,
            "offset": number("The plane's distance", &self.offset)?,
        }))
    }
}

/// What the Replace window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplaceForm {
    pub component: String,
    pub file: String,
    pub keep: bool,
}

impl ReplaceForm {
    pub fn args(&self) -> Result<Value, String> {
        if self.component.is_empty() {
            return Err("Choose the component to replace.".into());
        }
        if self.file.trim().is_empty() {
            return Err("Choose the file to put in its place.".into());
        }
        Ok(json!({
            "component": self.component,
            "path": self.file.trim(),
            "keep_constraints": self.keep,
        }))
    }
}

/// What the Replace in all window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplaceAllForm {
    pub from: String,
    pub to: String,
    pub keep: bool,
}

impl ReplaceAllForm {
    pub fn args(&self) -> Result<Value, String> {
        if self.from.trim().is_empty() {
            return Err("Choose the file that is replaced.".into());
        }
        if self.to.trim().is_empty() {
            return Err("Choose the file to put in its place.".into());
        }
        Ok(json!({
            "from_path": self.from.trim(),
            "to_path": self.to.trim(),
            "keep_constraints": self.keep,
        }))
    }
}

/// A face or an edge of a component, as the window takes it from the selection.
pub type Side = Option<Value>;

/// What the New joint window holds.
#[derive(Debug, Clone, PartialEq)]
pub struct JointForm {
    pub kind: usize,
    pub a: Side,
    pub b: Side,
    /// More pairs, for the kinds that need them (a slider, a fixed joint).
    pub also: Vec<(Side, Side)>,
    pub min: String,
    pub max: String,
    pub slide_min: String,
    pub slide_max: String,
    pub offset: String,
}

impl JointForm {
    pub fn new() -> Self {
        JointForm {
            kind: START_KIND,
            a: None,
            b: None,
            also: Vec::new(),
            min: String::new(),
            max: String::new(),
            slide_min: String::new(),
            slide_max: String::new(),
            offset: String::new(),
        }
    }

    pub fn kind_name(&self) -> &'static str {
        JOINT_KINDS[self.kind.min(JOINT_KINDS.len() - 1)].0
    }

    /// Whether the kind takes more pairs of pieces.
    pub fn takes_more_pairs(&self) -> bool {
        matches!(self.kind_name(), "slider" | "fixed")
    }

    /// Whether the kind has a range to give: (a turn or a slide, a cylinder's slide).
    pub fn ranges(&self) -> (bool, bool) {
        match self.kind_name() {
            "revolute" | "slider" => (true, false),
            "cylindrical" => (true, true),
            _ => (false, false),
        }
    }

    fn range(label: &str, min: &str, max: &str) -> Result<Option<Value>, String> {
        let (lo, hi) = (optional(label, min)?, optional(label, max)?);
        match (lo, hi) {
            (None, None) => Ok(None),
            (Some(lo), Some(hi)) => Ok(Some(json!({"min": lo, "max": hi}))),
            _ => Err(format!(
                "{label}: give the lowest and the highest, or neither."
            )),
        }
    }

    pub fn args(&self) -> Result<Value, String> {
        let (Some(a), Some(b)) = (&self.a, &self.b) else {
            return Err("Choose the first and the second face or edge.".into());
        };
        let kind = self.kind_name();
        let mut m = Map::new();
        m.insert("kind".into(), json!(kind));
        m.insert("a".into(), a.clone());
        m.insert("b".into(), b.clone());
        if self.takes_more_pairs() && !self.also.is_empty() {
            let mut list = Vec::new();
            for (x, y) in &self.also {
                let (Some(x), Some(y)) = (x, y) else {
                    return Err("Finish the extra pair, or take it away.".into());
                };
                list.push(json!({"a": x, "b": y}));
            }
            m.insert("also".into(), json!(list));
        }
        let (turn, slide) = self.ranges();
        if turn && let Some(r) = Self::range("The limits", &self.min, &self.max)? {
            m.insert("limits".into(), r);
        }
        if slide && let Some(r) = Self::range("The slide limits", &self.slide_min, &self.slide_max)?
        {
            m.insert("slide_limits".into(), r);
        }
        if matches!(kind, "revolute" | "planar")
            && let Some(o) = optional("The offset", &self.offset)?
        {
            m.insert("offset".into(), json!(o));
        }
        Ok(Value::Object(m))
    }
}

impl Default for JointForm {
    fn default() -> Self {
        Self::new()
    }
}

/// The window that is open, with what it holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    Pattern(PatternForm),
    Copy(CopyForm),
    Mirror(MirrorForm),
    Replace(ReplaceForm),
    ReplaceAll(ReplaceAllForm),
    Joint(JointForm),
}

impl Form {
    /// The ribbon button that opens the form (its short tip is the window's purpose).
    pub fn button_key(&self) -> &'static str {
        match self {
            Form::Pattern(_) => "Pattern",
            Form::Copy(_) => "Copy",
            Form::Mirror(_) => "Mirror Parts",
            Form::Replace(_) => "Replace",
            Form::ReplaceAll(_) => "Replace All",
            Form::Joint(_) => "Joint",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Form::Pattern(_) => "Pattern of a component",
            Form::Copy(_) => "Copy a component",
            Form::Mirror(_) => "Mirror components",
            Form::Replace(_) => "Replace a component",
            Form::ReplaceAll(_) => "Replace in all",
            Form::Joint(_) => "New joint",
        }
    }

    /// The command this form gives and its arguments, or what is missing.
    pub fn request(&self) -> Result<(&'static str, Value), String> {
        match self {
            Form::Pattern(f) => f.args().map(|a| ("assembly.pattern", a)),
            Form::Copy(f) => f.args().map(|a| ("assembly.copy_component", a)),
            Form::Mirror(f) => f.args().map(|a| ("assembly.mirror_components", a)),
            Form::Replace(f) => f.args().map(|a| ("assembly.replace_component", a)),
            Form::ReplaceAll(f) => f.args().map(|a| ("assembly.replace_all", a)),
            Form::Joint(f) => f.args().map(|a| ("assembly.joint", a)),
        }
    }

    /// A window that shows what a swap left broken stays open to show it.
    fn stays_open(&self) -> bool {
        matches!(self, Form::Replace(_) | Form::ReplaceAll(_))
    }
}

/// A window with the form, what the session said, and the command it is waiting on.
#[derive(Debug, Clone)]
pub struct Win {
    pub form: Form,
    pub error: Option<String>,
    pub done: Option<String>,
    pub broken: Vec<String>,
    pub pending: Option<&'static str>,
    /// What the command was last asked with: a message about it is about that and no other.
    pub asked: Option<Value>,
    /// How tall the fields were when last drawn, and the messages and buttons under them.
    pub content_h: f32,
    pub footer_h: f32,
}

// ------------------------------------------------------------------ the sections of the panel

/// A field of a pattern being changed in the list: (the key in the command, what the person reads,
/// what is typed).
type EditField = (&'static str, &'static str, String);

/// The count and spacing of a pattern being changed in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternEdit {
    pub name: String,
    pub fields: Vec<EditField>,
}

impl PatternEdit {
    pub fn of(p: &sf_bridge::AssemblyPattern) -> Self {
        let n = |v: Option<f64>| v.map_or(String::new(), crate::params::trim_number);
        let c = |v: Option<i64>| v.map_or(String::new(), |c| c.to_string());
        let fields: Vec<EditField> = if p.mode == "circular" {
            vec![
                ("count", "Count", c(p.count)),
                ("total_angle_deg", "Angle (degrees)", n(p.total_angle_deg)),
            ]
        } else {
            vec![
                ("count1", "Count 1", c(p.count1)),
                ("spacing1", "Spacing 1 (mm)", n(p.spacing1)),
                ("count2", "Count 2", c(p.count2)),
                ("spacing2", "Spacing 2 (mm)", n(p.spacing2)),
            ]
        };
        PatternEdit {
            name: p.name.clone(),
            fields,
        }
    }

    /// The arguments of `assembly.update_pattern`.
    pub fn args(&self) -> Result<Value, String> {
        let mut m = Map::new();
        m.insert("pattern".into(), json!(self.name));
        for (key, label, text) in &self.fields {
            if text.trim().is_empty() {
                continue;
            }
            if key.starts_with("count") {
                m.insert((*key).into(), json!(whole(label, text)?));
            } else {
                m.insert((*key).into(), json!(number(label, text)?));
            }
        }
        Ok(Value::Object(m))
    }
}

/// What `assembly.joints` says of a joint beyond the short list in `assembly.info`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JointRow {
    pub name: String,
    pub intact: bool,
    pub problem: Option<String>,
    pub dof: Option<i64>,
    pub limits: Option<[f64; 2]>,
    pub slide_limits: Option<[f64; 2]>,
}

/// A joint being driven by its slider: what was asked last, and whether the session is busy with
/// an earlier ask.
#[derive(Debug, Clone, Default)]
pub struct Drive {
    /// The value shown while the session catches up: joint, turn (or a slider's slide), slide.
    pub shown: Option<(String, f64, f64)>,
    pub inflight: bool,
    /// What waits for the session to be free: joint, value, and a cylinder's slide.
    pub want: Option<(String, f64, Option<f64>)>,
    /// How many drive commands have been given.
    pub sent: u32,
    /// The slider is being dragged: what is sent until it is let go is one undo step.
    pub grouped: bool,
}

/// What the window keeps for patterns, copies, replacing and joints.
#[derive(Default)]
pub struct AsmOps {
    pub win: Option<Win>,
    pub edit: Option<PatternEdit>,
    /// What the session said when a pattern could not be changed or removed.
    pub pattern_note: String,
    /// The field of the open window that waits for a file chosen in the file dialog.
    pub browse: Option<&'static str>,
    pub joint_rows: Vec<JointRow>,
    joint_sig: String,
    joints_asked: bool,
    pub drive: Drive,
    /// What the session said when a joint could not go where it was told.
    pub joint_note: String,
    joint_buf: HashMap<String, String>,
}

fn message(result: &Value) -> String {
    let e = &result["error"];
    let mut t = e["message"].as_str().unwrap_or("it failed").to_owned();
    if let Some(h) = e["hint"].as_str() {
        t.push(' ');
        t.push_str(h);
    }
    t
}

fn pair(v: &Value) -> Option<[f64; 2]> {
    Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?])
}

/// What the window knows of the assembly while a window is drawn.
struct Env<'a> {
    components: &'a [String],
    /// The components that are not a pattern's copies.
    sources: &'a [String],
    files: &'a [(String, String)],
    side: Option<&'a Value>,
}

// ------------------------------------------------------------------ small widgets

fn text_field(ui: &mut egui::Ui, label: &str, text: &mut String, width: f32) {
    ui.horizontal(|ui| {
        ui.label(label);
        let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
    });
}

fn triple(ui: &mut egui::Ui, label: &str, parts: &mut [String; 3]) {
    ui.label(label);
    ui.horizontal(|ui| {
        for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
            ui.label(*axis);
            let r = ui.add(egui::TextEdit::singleline(&mut parts[k]).desired_width(52.0));
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{label} {axis}"))
            });
        }
    });
}

fn pick(ui: &mut egui::Ui, label: &str, list: &[(&str, &str)], cur: &mut usize) {
    ui.horizontal(|ui| {
        ui.label(label);
        let shown = list[(*cur).min(list.len() - 1)].1.to_owned();
        combo(ui, label, label.to_owned(), shown, |ui| {
            for (i, (_, l)) in list.iter().enumerate() {
                if ui.selectable_label(*cur == i, *l).clicked() {
                    *cur = i;
                }
            }
        });
    });
}

fn pick_name(ui: &mut egui::Ui, label: &str, names: &[String], cur: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        let shown = if cur.is_empty() {
            "(none)".to_owned()
        } else {
            cur.clone()
        };
        combo(ui, label, label.to_owned(), shown, |ui| {
            for n in names {
                if ui.selectable_label(cur == n, n).clicked() {
                    *cur = n.clone();
                }
            }
        });
    });
}

fn side_field(ui: &mut egui::Ui, label: &str, value: &mut Side, selected: Option<&Value>) {
    ui.label(label);
    let shown = match value {
        Some(v) if v.is_object() => {
            let (what, k) = if let Some(f) = v.get("face") {
                ("face", f["index"].clone())
            } else {
                ("edge", v["edge"]["index"].clone())
            };
            format!("{}, {what} {k}", v["occurrence"].as_str().unwrap_or("?"))
        }
        _ => "None yet. Select a face or an edge in the view, then use it.".to_owned(),
    };
    ui.label(RichText::new(shown).weak());
    let any = selected.is_some();
    let b = ui.add_enabled(any, egui::Button::new("Use the selected face or edge"));
    b.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            any,
            format!("Use the selected face or edge for {label}"),
        )
    });
    let why = (!any).then_some("Select a face or an edge of a component in the view first.");
    let b = crate::tips::on(
        b,
        "dialog:Use selected",
        "Use the selected face or edge",
        why,
    );
    if b.clicked()
        && let Some(s) = selected
    {
        *value = Some(s.clone());
    }
}

/// A file: typed, chosen with the file dialog, or one of the documents that are open.
fn file_field(
    ui: &mut egui::Ui,
    label: &str,
    key: &'static str,
    text: &mut String,
    files: &[(String, String)],
    browse: &mut Option<&'static str>,
) {
    ui.label(label);
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(text).desired_width(170.0));
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
        let b = ui.button("Browse...");
        b.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, true, format!("Browse for {label}"))
        });
        if crate::tips::on(b, "dialog:Browse", "Browse...", None).clicked() {
            *browse = Some(key);
        }
    });
    if files.is_empty() {
        ui.label(RichText::new("A part is listed here once it has been saved.").weak());
    } else {
        ui.horizontal(|ui| {
            ui.label("or an open document");
            let name = format!("{label}: an open document");
            combo(ui, &name, (key, "open"), "choose".to_owned(), |ui| {
                for (title, path) in files {
                    if ui.selectable_label(false, title).clicked() {
                        *text = path.clone();
                    }
                }
            });
        });
    }
}

fn form_ui(ui: &mut egui::Ui, form: &mut Form, env: &Env, browse: &mut Option<&'static str>) {
    match form {
        Form::Pattern(f) => {
            pick_name(ui, "Component to repeat", env.sources, &mut f.component);
            let mut mode = usize::from(f.circular);
            pick(
                ui,
                "Kind of pattern",
                &[("rectangular", MODES[0]), ("circular", MODES[1])],
                &mut mode,
            );
            f.circular = mode == 1;
            if f.circular {
                text_field(ui, "Count", &mut f.count, 52.0);
                text_field(
                    ui,
                    "Angle in degrees (blank: a full circle)",
                    &mut f.angle,
                    52.0,
                );
                triple(ui, "Axis point", &mut f.point);
                pick(ui, "Axis direction", DIRECTIONS, &mut f.axis);
            } else {
                text_field(ui, "Count 1", &mut f.count1, 52.0);
                text_field(ui, "Spacing 1 (mm)", &mut f.spacing1, 70.0);
                pick(ui, "Direction 1", DIRECTIONS, &mut f.dir1);
                text_field(ui, "Count 2", &mut f.count2, 52.0);
                text_field(ui, "Spacing 2 (mm)", &mut f.spacing2, 70.0);
                pick(ui, "Direction 2", DIRECTIONS, &mut f.dir2);
            }
        }
        Form::Copy(f) => {
            pick_name(ui, "Component to copy", env.components, &mut f.component);
            triple(ui, "Offset", &mut f.offset);
            text_field(ui, "Number of copies", &mut f.count, 52.0);
        }
        Form::Mirror(f) => {
            ui.label("Components to mirror");
            ui.horizontal_wrapped(|ui| {
                for n in env.components {
                    let mut on = f.ticked.contains(n);
                    let r = crate::theme::paint::checkbox(ui, &mut on, n);
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, on, format!("Mirror {n}"))
                    });
                    if r.changed() {
                        if on {
                            f.ticked.insert(n.clone());
                        } else {
                            f.ticked.remove(n);
                        }
                    }
                }
            });
            pick(ui, "Mirror plane", PLANES, &mut f.plane);
            text_field(
                ui,
                "Distance of the plane from the origin (mm)",
                &mut f.offset,
                70.0,
            );
        }
        Form::Replace(f) => {
            pick_name(ui, "Component to replace", env.sources, &mut f.component);
            file_field(ui, "New file", "file", &mut f.file, env.files, browse);
            crate::theme::paint::checkbox(ui, &mut f.keep, "Keep the constraints");
        }
        Form::ReplaceAll(f) => {
            file_field(
                ui,
                "File that is replaced",
                "from",
                &mut f.from,
                env.files,
                browse,
            );
            file_field(
                ui,
                "File that takes its place",
                "to",
                &mut f.to,
                env.files,
                browse,
            );
            crate::theme::paint::checkbox(ui, &mut f.keep, "Keep the constraints");
        }
        Form::Joint(f) => {
            let mut kind = f.kind;
            pick(ui, "Kind of joint", JOINT_KINDS, &mut kind);
            if kind != f.kind {
                f.kind = kind;
                if !f.takes_more_pairs() {
                    f.also.clear();
                }
            }
            side_field(ui, "First face or edge (stays)", &mut f.a, env.side);
            side_field(ui, "Second face or edge (moves)", &mut f.b, env.side);
            if f.takes_more_pairs() {
                let mut drop: Option<usize> = None;
                for (n, (x, y)) in f.also.iter_mut().enumerate() {
                    ui.separator();
                    side_field(
                        ui,
                        &format!("Pair {} first face or edge", n + 2),
                        x,
                        env.side,
                    );
                    side_field(
                        ui,
                        &format!("Pair {} second face or edge", n + 2),
                        y,
                        env.side,
                    );
                    let name = format!("Remove pair {}", n + 2);
                    if crate::dialogshell::remove_button_for(ui, &name, TIP_KEYS[0], None).clicked()
                    {
                        drop = Some(n);
                    }
                }
                if let Some(n) = drop {
                    f.also.remove(n);
                }
                let b = ui.button("Add another pair");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add another pair"));
                if crate::tips::on(b, "assembly:Add pair", "Add another pair", None).clicked() {
                    f.also.push((None, None));
                }
            }
            let (turn, slide) = f.ranges();
            let unit = if f.kind_name() == "slider" {
                "mm"
            } else {
                "degrees"
            };
            if turn {
                text_field(ui, &format!("Lowest value ({unit})"), &mut f.min, 52.0);
                text_field(ui, &format!("Highest value ({unit})"), &mut f.max, 52.0);
            }
            if slide {
                text_field(ui, "Lowest slide (mm)", &mut f.slide_min, 52.0);
                text_field(ui, "Highest slide (mm)", &mut f.slide_max, 52.0);
            }
            if matches!(f.kind_name(), "revolute" | "planar") {
                text_field(
                    ui,
                    "Distance (mm, blank: as they are now)",
                    &mut f.offset,
                    52.0,
                );
            }
        }
    }
}

// ------------------------------------------------------------------ the window

impl Shell {
    /// The documents that are open and saved, to choose a file from: (name, path).
    fn open_files(&self) -> Vec<(String, String)> {
        self.docs
            .iter()
            .filter(|d| {
                matches!(
                    d.session_kind,
                    Some(sf_core::model::DocKind::Part | sf_core::model::DocKind::Assembly)
                )
            })
            .filter_map(|d| Some((d.title.clone(), d.path.clone()?)))
            .collect()
    }

    /// The face or edge selected in the view, as a side of a joint or a constraint.
    fn selected_side(&self) -> Option<Value> {
        let d = self.docs.get(self.active)?;
        let (body, el) = d.selected?;
        let name = d.body(body)?.name.clone();
        match el? {
            sf_viewport::Element::Face(k) => {
                Some(json!({"occurrence": name, "face": {"index": k}}))
            }
            sf_viewport::Element::Edge(k) => {
                Some(json!({"occurrence": name, "edge": {"index": k}}))
            }
        }
    }

    /// Whether a click in the view names a face or an edge (a window that wants sides is open).
    pub fn ops_wants_sides(&self) -> bool {
        self.ops
            .win
            .as_ref()
            .is_some_and(|w| matches!(w.form, Form::Joint(_)))
    }

    /// A button of the ribbon that opens one of the windows. True when it was one.
    pub fn ops_button(&mut self, name: &str) -> bool {
        let kind = match name {
            "Pattern" | "Copy" | "Mirror Parts" | "Replace" | "Replace All" | "Joint" => name,
            _ => return false,
        };
        if !self.assembly_in_front() {
            self.status = format!("{name}: it works on an assembly");
            return true;
        }
        let comps: Vec<(String, bool)> = self.docs[self.active]
            .assembly
            .as_ref()
            .map(|i| {
                i.components
                    .iter()
                    .map(|c| (c.name.clone(), c.pattern.is_some()))
                    .collect()
            })
            .unwrap_or_default();
        if comps.is_empty() && kind != "Replace All" && kind != "Joint" {
            self.status = format!("{name}: place a component first");
            return true;
        }
        let selected = self.selected_component().map(|c| c.name.clone());
        let first_source = comps.iter().find(|c| !c.1).map(|c| c.0.clone());
        let source = selected
            .clone()
            .filter(|s| comps.iter().any(|c| &c.0 == s && !c.1))
            .or(first_source)
            .unwrap_or_default();
        let any = selected
            .clone()
            .or_else(|| comps.first().map(|c| c.0.clone()))
            .unwrap_or_default();
        let form = match kind {
            "Pattern" => Form::Pattern(PatternForm::new(&source)),
            "Copy" => Form::Copy(CopyForm {
                component: any,
                offset: zeros(),
                count: "1".into(),
            }),
            "Mirror Parts" => Form::Mirror(MirrorForm {
                ticked: selected.into_iter().collect(),
                plane: 2,
                offset: "0".into(),
            }),
            "Replace" => Form::Replace(ReplaceForm {
                component: source,
                file: String::new(),
                keep: true,
            }),
            "Replace All" => Form::ReplaceAll(ReplaceAllForm {
                from: String::new(),
                to: String::new(),
                keep: true,
            }),
            _ => Form::Joint(JointForm::new()),
        };
        self.feature_dialog_close(false);
        self.ops.win = Some(Win {
            form,
            error: None,
            done: None,
            broken: Vec::new(),
            pending: None,
            asked: None,
            content_h: 240.0,
            footer_h: 110.0,
        });
        self.status = format!("{name}{FILL_IN_HINT}");
        true
    }

    /// The file the file dialog chose goes to the field that asked for it. True when one asked.
    pub fn ops_file_picked(&mut self, path: &std::path::Path) -> bool {
        let Some(key) = self.ops.browse.take() else {
            return false;
        };
        let text = path.display().to_string();
        if let Some(w) = &mut self.ops.win {
            match (&mut w.form, key) {
                (Form::Replace(f), "file") => f.file = text,
                (Form::ReplaceAll(f), "from") => f.from = text,
                (Form::ReplaceAll(f), "to") => f.to = text,
                _ => {}
            }
        }
        true
    }

    /// The window of the operation being made.
    pub fn ops_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.ops.win.take() else {
            return;
        };
        if !self.assembly_in_front() {
            return;
        }
        let a = self.active;
        let (components, sources): (Vec<String>, Vec<String>) = self.docs[a]
            .assembly
            .as_ref()
            .map(|i| {
                (
                    i.components.iter().map(|c| c.name.clone()).collect(),
                    i.components
                        .iter()
                        .filter(|c| c.pattern.is_none())
                        .map(|c| c.name.clone())
                        .collect(),
                )
            })
            .unwrap_or_default();
        let files = self.open_files();
        let side = self.selected_side();
        let request = w.form.request();
        // what the session said of one set of values is not said of the next
        if w.error.is_some() && w.asked.as_ref() != request.as_ref().ok().map(|r| &r.1) {
            w.error = None;
        }
        // A window that is sized by its content cannot be told how much room there is: it offers
        // what it had last time. So the size is worked out here: the fields as tall as they were,
        // or as the screen allows, and the messages and buttons below them, always in view.
        let cap = {
            let (room, is_view) = self.dialog_room();
            let down = if is_view {
                crate::dialogplace::UNDER_CUBE
            } else {
                12.0
            };
            (room.height() - down - 24.0).max(180.0)
        };
        let inner = (w.content_h + w.footer_h + 8.0).min(cap).max(100.0);
        let room = (inner - w.footer_h - 8.0).max(40.0);
        let mut ok = false;
        let mut cancel = false;
        let mut browse: Option<&'static str> = None;
        let title = w.form.title();
        let head = crate::dialogshell::Head::new(title)
            .purpose(crate::dialogshell::purpose_of(w.form.button_key()));
        crate::dialogshell::show(
            ctx,
            egui::Id::new(WINDOW),
            self.at_view_right(egui::Window::new(title))
                .fixed_size(egui::vec2(330.0, inner)),
            &head,
            |ui| {
                // the title row is counted with the footer: what the fields cannot have
                let head_h = ui.cursor().top() - ui.min_rect().top();
                let scrolled = egui::ScrollArea::vertical()
                    .min_scrolled_height(room)
                    .max_height(room)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let env = Env {
                            components: &components,
                            sources: &sources,
                            files: &files,
                            side: side.as_ref(),
                        };
                        form_ui(ui, &mut w.form, &env, &mut browse);
                    });
                w.content_h = scrolled.content_size.y;
                let top = ui.cursor().top();
                ui.add_space(6.0);
                if let Some(e) = &w.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                } else if let Err(m) = &request {
                    ui.label(RichText::new(m).weak());
                }
                if let Some(d) = &w.done {
                    ui.label(d);
                }
                for b in &w.broken {
                    ui.label(RichText::new(b).color(crate::theme::tokens_of(ui).warning));
                }
                let can = request.is_ok() && w.pending.is_none();
                let why = request.as_ref().err().map(String::as_str);
                let answer = crate::dialogshell::ok_cancel(ui, can, why);
                ok |= answer.ok;
                cancel |= answer.cancel;
                w.footer_h = ui.min_rect().bottom() - top + head_h;
            },
        );
        if !ok && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            cancel = true;
        }
        if let Some(key) = browse {
            self.ops.browse = Some(key);
            self.ask_file(crate::files::Purpose::Model);
        }
        if ok && let Ok((name, args)) = request {
            w.error = None;
            w.done = None;
            w.broken.clear();
            w.asked = Some(args.clone());
            w.pending = Some(name);
            self.assembly_command(name, args);
        }
        if !cancel {
            self.ops.win = Some(w);
        }
    }

    /// An answer to a command of this module. Returns true when it was dealt with in full.
    pub fn ops_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        match name {
            "assembly.joints" => {
                self.ops.joints_asked = false;
                if ok {
                    self.ops.joint_rows = result["result"]["joints"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|j| JointRow {
                            name: j["name"].as_str().unwrap_or("").to_owned(),
                            intact: j["intact"].as_bool().unwrap_or(true),
                            problem: j["problem"].as_str().map(str::to_owned),
                            dof: j["dof"].as_i64(),
                            limits: pair(&j["limits"]),
                            slide_limits: pair(&j["slide_limits"]),
                        })
                        .collect();
                }
                return true;
            }
            "assembly.drive_joint" => {
                self.ops.drive.inflight = false;
                if ok {
                    self.ops.joint_note.clear();
                } else {
                    self.ops.joint_note = message(result);
                    self.ops.drive.shown = None;
                    self.ops.drive.want = None;
                }
                self.ops_drive_tick();
                return false;
            }
            "assembly.update_pattern" | "assembly.remove_pattern" => {
                if ok {
                    self.ops.pattern_note.clear();
                    self.ops.edit = None;
                } else {
                    self.ops.pattern_note = message(result);
                }
                return false;
            }
            "assembly.remove_joint" => {
                if !ok {
                    self.ops.joint_note = message(result);
                }
                return false;
            }
            _ => {}
        }
        let Some(w) = &mut self.ops.win else {
            return false;
        };
        if w.pending != Some(name) {
            return false;
        }
        w.pending = None;
        if !ok {
            w.error = Some(message(result));
            // the window shows the refusal in place: the status line and the History have it
            // too, but no toast card, which would stay after the side is picked again
            let said = crate::actions::said(name, result);
            self.notify_in_place(crate::messages::Severity::Error, said);
            return true;
        }
        if w.form.stays_open() {
            let r = &result["result"];
            let names: Vec<&str> = r["replaced"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            w.done = Some(format!("Replaced: {}.", names.join(", ")));
            w.broken = r["broken"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b.as_str().map(str::to_owned))
                .collect();
        } else {
            self.ops.win = None;
        }
        false
    }

    /// A drag of the slider is one undo step: the group is opened before its first ask.
    fn ops_drive_group(&mut self, joint: &str) {
        if self.ops.drive.grouped {
            return;
        }
        if let Some(l) = &self.live {
            l.command(
                "session.begin_group",
                json!({"label": format!("Drive {joint}")}),
            );
            self.ops.drive.grouped = true;
        }
    }

    /// Close the undo step of a slider drag once the button is up and the last value is on its
    /// way (the session takes commands in the order they are given). Called every frame, also
    /// when the panel with the slider is no longer drawn, so a step is never left open.
    pub fn ops_drive_release(&mut self, ctx: &egui::Context) {
        if !self.ops.drive.grouped
            || self.ops.drive.want.is_some()
            || ctx.input(|i| i.pointer.primary_down())
        {
            return;
        }
        self.ops.drive.grouped = false;
        if let Some(l) = &self.live {
            l.command("session.end_group", json!({}));
        }
    }

    /// Ask the session to drive a joint, if it is not busy with an earlier ask.
    pub fn ops_drive_tick(&mut self) {
        if self.ops.drive.inflight {
            return;
        }
        let Some((joint, value, slide)) = self.ops.drive.want.take() else {
            return;
        };
        self.ops.drive.inflight = true;
        self.ops.drive.sent += 1;
        let mut args = json!({"joint": joint, "value": value});
        if let Some(s) = slide {
            args["slide"] = json!(s);
        }
        self.assembly_command("assembly.drive_joint", args);
    }

    /// The patterns and the joints of the assembly, in the panel on the left.
    pub fn ops_panel(&mut self, ui: &mut egui::Ui) {
        let a = self.active;
        let Some(info) = self.docs[a].assembly.clone() else {
            return;
        };
        ui.add_space(crate::theme::space::MD);
        ui.separator();
        self.patterns_section(ui, &info);
        ui.add_space(4.0);
        self.joints_section(ui, &info);
    }

    fn patterns_section(&mut self, ui: &mut egui::Ui, info: &sf_bridge::AssemblyInfo) {
        let mut cmd: Option<(&'static str, Value)> = None;
        egui::CollapsingHeader::new("Patterns")
            .id_salt("asm_patterns")
            .default_open(true)
            .show(ui, |ui| {
                if info.patterns.is_empty() {
                    crate::theme::panel::empty(ui, "None yet. Use Pattern to repeat a component.");
                }
                for p in &info.patterns {
                    ui.horizontal_wrapped(|ui| {
                        let text = format!("{}: {} x {}", p.name, p.source, p.instances);
                        let l = ui.label(if p.suppressed {
                            RichText::new(text).weak()
                        } else {
                            RichText::new(text)
                        });
                        l.on_hover_text(format!("A {} pattern", p.mode));
                    });
                    ui.horizontal_wrapped(|ui| {
                        crate::theme::panel::indent(ui, 1);
                        let editing = self.ops.edit.as_ref().is_some_and(|e| e.name == p.name);
                        let b = ui.button("Edit");
                        b.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Edit {}", p.name),
                            )
                        });
                        if crate::tips::on(b, "assembly:Edit pattern", "Edit", None).clicked() {
                            self.ops.edit = if editing {
                                None
                            } else {
                                Some(PatternEdit::of(p))
                            };
                            self.ops.pattern_note.clear();
                        }
                        let mut sup = p.suppressed;
                        let s = crate::theme::paint::checkbox(ui, &mut sup, "Suppress");
                        s.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Checkbox,
                                true,
                                p.suppressed,
                                format!("{} suppressed", p.name),
                            )
                        });
                        if s.changed() {
                            cmd = Some((
                                "assembly.update_pattern",
                                json!({"pattern": p.name, "suppressed": sup}),
                            ));
                        }
                        let name = format!("Remove {}", p.name);
                        if crate::dialogshell::remove_button_for(
                            ui,
                            &name,
                            "assembly:Remove pattern",
                            None,
                        )
                        .clicked()
                        {
                            cmd = Some(("assembly.remove_pattern", json!({"pattern": p.name})));
                        }
                    });
                    if let Some(e) = self.ops.edit.as_mut().filter(|e| e.name == p.name) {
                        let name = e.name.clone();
                        ui.horizontal_wrapped(|ui| {
                            crate::theme::panel::indent(ui, 1);
                            for (_, label, text) in &mut e.fields {
                                ui.label(*label);
                                let r =
                                    ui.add(egui::TextEdit::singleline(text).desired_width(52.0));
                                r.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::TextEdit,
                                        true,
                                        format!("{name} {label}"),
                                    )
                                });
                            }
                        });
                        match e.args() {
                            Ok(args) => {
                                ui.horizontal(|ui| {
                                    crate::theme::panel::indent(ui, 1);
                                    let b = ui.button("Apply");
                                    b.widget_info(|| {
                                        WidgetInfo::labeled(
                                            WidgetType::Button,
                                            true,
                                            format!("Apply {name}"),
                                        )
                                    });
                                    if crate::tips::on(b, "assembly:Apply pattern", "Apply", None)
                                        .clicked()
                                    {
                                        cmd = Some(("assembly.update_pattern", args));
                                    }
                                });
                            }
                            Err(why) => {
                                ui.label(RichText::new(why).weak());
                            }
                        }
                    }
                }
                if !self.ops.pattern_note.is_empty() {
                    ui.colored_label(
                        crate::theme::tokens_of(ui).warning,
                        self.ops.pattern_note.clone(),
                    );
                }
            });
        if let Some((name, args)) = cmd {
            self.assembly_command(name, args);
        }
    }

    fn joints_section(&mut self, ui: &mut egui::Ui, info: &sf_bridge::AssemblyInfo) {
        // ask what the short list does not say, when the joints or their constraints changed
        let sig = format!(
            "{:?}|{:?}|{:?}",
            self.docs[self.active].id,
            info.joints,
            info.constraints
                .iter()
                .map(|c| (c.id, c.suppressed))
                .collect::<Vec<_>>()
        );
        if info.joints.is_empty() {
            self.ops.joint_rows.clear();
            self.ops.joint_sig.clear();
        } else if sig != self.ops.joint_sig && !self.ops.joints_asked {
            self.ops.joint_sig = sig;
            self.ops.joints_asked = true;
            self.assembly_command("assembly.joints", json!({}));
        }
        // what was shown while the session caught up is dropped once the session has caught up
        if let Some((n, t, s)) = self.ops.drive.shown.clone()
            && !self.ops.drive.inflight
            && self.ops.drive.want.is_none()
            && info
                .joints
                .iter()
                .find(|j| j.name == n)
                .is_none_or(|j| (j.value - t).abs() < 1e-6 && (j.slide - s).abs() < 1e-6)
        {
            self.ops.drive.shown = None;
        }
        let mut cmd: Option<(&'static str, Value)> = None;
        let mut open = false;
        egui::CollapsingHeader::new("Joints")
            .id_salt("asm_joints")
            .default_open(true)
            .show(ui, |ui| {
                let b = ui.button("New joint");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New joint"));
                if crate::tips::on(b, "assembly:New joint", "New joint", None).clicked() {
                    open = true;
                }
                if info.joints.is_empty() {
                    crate::theme::panel::empty(
                        ui,
                        "None yet. A joint lets one component turn or slide on another.",
                    );
                }
                for j in &info.joints {
                    let row = self
                        .ops
                        .joint_rows
                        .iter()
                        .find(|r| r.name == j.name)
                        .cloned()
                        .unwrap_or(JointRow {
                            name: j.name.clone(),
                            intact: true,
                            ..JointRow::default()
                        });
                    let (turn, slide) = match &self.ops.drive.shown {
                        Some((n, t, s)) if *n == j.name => (*t, *s),
                        _ => (j.value, j.slide),
                    };
                    ui.label(joint_text(j, &row, turn, slide))
                        .on_hover_text(&j.name);
                    if !row.intact {
                        let why = row.problem.clone().unwrap_or_default();
                        ui.colored_label(
                            crate::theme::tokens_of(ui).danger,
                            format!("This joint is broken: {why}."),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        crate::theme::panel::indent(ui, 1);
                        let drivable = row.intact
                            && matches!(j.kind.as_str(), "revolute" | "slider" | "cylindrical");
                        if drivable {
                            self.joint_controls(ui, j, &row, turn, slide);
                        }
                        let name = format!("Remove {}", j.name);
                        if crate::dialogshell::remove_button_for(
                            ui,
                            &name,
                            "assembly:Remove joint",
                            None,
                        )
                        .clicked()
                        {
                            cmd = Some(("assembly.remove_joint", json!({"joint": j.name})));
                        }
                    });
                }
                if !self.ops.joint_note.is_empty() {
                    ui.colored_label(
                        crate::theme::tokens_of(ui).warning,
                        self.ops.joint_note.clone(),
                    );
                }
            });
        if open {
            self.ops_button("Joint");
        }
        if let Some((name, args)) = cmd {
            self.assembly_command(name, args);
        }
        self.ops_drive_tick();
    }

    /// The slider (and a typed value) of a joint's turn or slide.
    fn joint_controls(
        &mut self,
        ui: &mut egui::Ui,
        j: &sf_bridge::AssemblyJoint,
        row: &JointRow,
        turn: f64,
        slide: f64,
    ) {
        let kind = j.kind.as_str();
        // (what it is called, the range, the unit, its value now)
        let mut controls: Vec<(&str, [f64; 2], &str, f64)> = Vec::new();
        if kind == "revolute" || kind == "cylindrical" {
            controls.push(("angle", row.limits.unwrap_or([-180.0, 180.0]), "deg", turn));
        }
        if kind == "slider" || kind == "cylindrical" {
            controls.push((
                "slide",
                row.slide_limits.unwrap_or([-100.0, 100.0]),
                "mm",
                slide,
            ));
        }
        for (what, [lo, hi], unit, now) in controls {
            let mut v = now;
            let label = format!("{} {what}", j.name);
            let r = crate::theme::paint::slider(
                ui,
                egui::Slider::new(&mut v, lo..=hi)
                    .show_value(false)
                    .smart_aim(false),
            );
            r.widget_info(|| WidgetInfo::slider(true, v, label.clone()));
            let mut asked: Option<f64> = r.changed().then_some(v);
            if asked.is_some() && ui.input(|i| i.pointer.primary_down()) {
                self.ops_drive_group(&j.name);
            }
            // a value typed: it goes as it is, and the session says whether it may
            let key = format!("{}|{what}", j.name);
            let buf = self
                .ops
                .joint_buf
                .entry(key.clone())
                .or_insert_with(|| crate::params::trim_number(now));
            let t = ui.add(egui::TextEdit::singleline(buf).desired_width(52.0));
            let value_label = format!("{} {what} value", j.name);
            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, value_label.clone()));
            ui.label(unit);
            if t.lost_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab))
                    && let Ok(n) = buf.trim().parse::<f64>()
                    && n.is_finite()
                {
                    asked = Some(n);
                }
                self.ops.joint_buf.remove(&key);
            } else if !t.has_focus() {
                // not being typed in: it shows what the joint is at
                *buf = crate::params::trim_number(if asked.is_some() { v } else { now });
            }
            if let Some(n) = asked {
                let (value, other) = match (kind, what) {
                    ("slider", _) => (n, None),
                    ("cylindrical", "angle") => (n, Some(slide)),
                    ("cylindrical", _) => (turn, Some(n)),
                    _ => (n, None),
                };
                let shown = match (kind, what) {
                    ("slider", _) => (0.0, n),
                    ("cylindrical", "angle") => (n, slide),
                    ("cylindrical", _) => (turn, n),
                    _ => (n, slide),
                };
                self.ops.drive.shown = Some((j.name.clone(), shown.0, shown.1));
                self.ops.drive.want = Some((j.name.clone(), value, other));
            }
        }
    }
}

/// A joint in a line: `Revolute: pin:1 <-> lever:1, 30 deg, 1 dof`.
pub fn joint_text(j: &sf_bridge::AssemblyJoint, row: &JointRow, turn: f64, slide: f64) -> String {
    let mut kind = j.kind.chars();
    let title = kind.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + kind.as_str()
    });
    let mut t = format!("{title}: {} <-> {}", j.a, j.b);
    match j.kind.as_str() {
        "revolute" => t.push_str(&format!(", {} deg", crate::params::trim_number(turn))),
        "slider" => t.push_str(&format!(", {} mm", crate::params::trim_number(slide))),
        "cylindrical" => t.push_str(&format!(
            ", {} deg, {} mm",
            crate::params::trim_number(turn),
            crate::params::trim_number(slide)
        )),
        _ => {}
    }
    if let (true, Some(d)) = (row.intact, row.dof) {
        t.push_str(&format!(", {d} dof"));
    }
    t
}

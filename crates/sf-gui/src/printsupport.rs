//! The Supports window of the Print tab (F16.4-F16.6, the F16.10a, b, d and the UI points
//! 2.1 and 2.2), shown only with the setting "Show Print (preview)". It gives the
//! `print.support_*` commands (the same an agent gives) and shows their answers:
//!
//! * Suggest supports (overhang angle, fins and thumbtacks or pillars, gap, mouse ears);
//! * a small toolbar to place a Shark Fin, Thumbtack, Mouse Ear, Pillar or Brim with a click on
//!   the model in the 3D view (the engine snaps it: under the face that was clicked, a mouse
//!   ear on the nearest corner resting on the plate);
//! * the list of supports with type, status and clearance, include, Remove, and the gap, slot
//!   and sizes of the selected one (each change is made again against the model);
//! * in the 3D view a support is dragged by its body to move it (`print.support_move` by the
//!   distance dragged on the plate), Delete removes the selected one, Esc stops;
//! * quick On/Off switches for what exists, and honest grey ones for what is not built.
//!
//! The supports are drawn in the 3D view in the colour of their slot on the plate ("Show on
//! plate") and as a lighter ghost of it with the part as modelled. Nothing is worked out here:
//! where a support goes and how it is made is the engine's (`sf-print`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::printview::Shape;
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "print_support_window";

/// The kinds of support: the word the commands take and what the window shows.
pub const KINDS: [(&str, &str); 9] = [
    ("shark_fin", "Shark Fin"),
    ("thumbtack", "Thumbtack"),
    ("mouse_ear", "Mouse Ear"),
    ("pillar", "Pillar"),
    ("brim", "Brim"),
    ("comb", "Support Comb"),
    ("tunnel", "Tunnel Block"),
    ("sprue_ear", "Sprue Ear"),
    ("tree", "Tree"),
];

/// The brim switch's modes: the word the commands take and what the window shows.
pub const BRIM_MODES: [(&str, &str); 3] = [
    ("ring", "Ring"),
    ("mouse_ears", "Mouse ears"),
    ("single_pad", "Single pad"),
];

/// How a tunnel block comes out: the word the commands take and what the window shows.
pub const REMOVALS: [(&str, &str); 4] = [
    ("plain", "Plain"),
    ("labeled", "Labeled"),
    ("crushable", "Crushable"),
    ("twistable", "Twistable"),
];

/// Drawn supports are bodies of the view numbered from here (plus the support's id).
pub const SUPPORT_BODY: u32 = 0x7000_0000;
/// Drawn overhang areas are numbered from here.
pub const OVERHANG_BODY: u32 = 0x7800_0000;

/// The ghost of the support being placed, moved or changed is drawn as this body of the view.
pub const GHOST_BODY: u32 = SUPPORT_BODY + 0x00FF_FFFF;

/// The shortest time between two dry runs of the engine while a ghost follows the pointer.
pub const PREVIEW_EVERY: Duration = Duration::from_millis(100);

/// How far from the pointer a handle still takes the press, in points.
pub const HANDLE_REACH: f32 = 9.0;

/// The colour of the selected support.
pub const ACCENT: [u8; 3] = [0, 200, 220];
/// The colour of the overhang.
pub const OVERHANG: [u8; 3] = [235, 60, 200];

/// The three cavity switches (UI point 2.2, toggles 2, 5 and 6; F16.10k): the name a screen
/// reader gets, what is shown, the key of the tooltip and the cavity kind (`print.cavity_add`).
/// They are marked experimental until a print has shown that they work (Tux, 26 Oct 2026).
pub const CAVITY_SWITCHES: &[(&str, &str, &str, &str)] = &[
    (
        "Sub-Surface Checkerboard Relief (experimental)",
        "Checkerboard relief",
        "print:Checkerboard relief",
        "checkerboard",
    ),
    (
        "Infill Stress Breakers (experimental)",
        "Stress breakers",
        "print:Stress breakers",
        "stress_breakers",
    ),
    (
        "Corrugated / Indented Sidewalls (experimental)",
        "Corrugated walls",
        "print:Corrugated walls",
        "corrugated",
    ),
];

/// What the last `print.get` says about the bottom switches: chamfer with brim on, the rafts
/// (body, kind, on) and the zero-gap interface on the supports.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bottom {
    pub chamfer: bool,
    pub rafts: Vec<(String, String, bool)>,
    pub zero_gap: bool,
    /// The cavity options: (body, kind, on).
    pub cavities: Vec<(String, String, bool)>,
}

impl Bottom {
    pub fn of(state: Option<&Value>) -> Bottom {
        let Some(st) = state else {
            return Bottom::default();
        };
        let list = |k: &str| st[k].as_array().cloned().unwrap_or_default();
        Bottom {
            chamfer: list("chamfer_brims")
                .iter()
                .any(|c| c["enabled"] == json!(true)),
            rafts: list("rafts")
                .iter()
                .map(|r| {
                    (
                        r["body"].as_str().unwrap_or("").to_owned(),
                        r["type"].as_str().unwrap_or("").to_owned(),
                        r["enabled"] == json!(true),
                    )
                })
                .collect(),
            cavities: list("cavities")
                .iter()
                .map(|c| {
                    (
                        c["body"].as_str().unwrap_or("").to_owned(),
                        c["type"].as_str().unwrap_or("").to_owned(),
                        c["enabled"] == json!(true),
                    )
                })
                .collect(),
            zero_gap: list("interfaces")
                .iter()
                .any(|i| i["target"] == json!("supports") && i["enabled"] == json!(true)),
        }
    }
}

/// A kind that lies beside the model on the plate (mouse ear, brim, sprue ear): it has no
/// contact layers, so no zero-gap interface.
pub fn is_flat(kind: &str) -> bool {
    matches!(kind, "mouse_ear" | "brim" | "sprue_ear")
}

/// The words the window uses for a support's status.
pub fn status_words(status: &str) -> &'static str {
    match status {
        "built" => "made",
        "trimmed" => "made shorter (trimmed)",
        "no_model_above" => "nothing of the model over it",
        "blocked" => "no room (blocked)",
        "no_corner" => "no corner near",
        "too_many_triangles" => "the body has too many triangles",
        "left_out" => "its body is off the plate",
        _ => "unknown",
    }
}

/// What the window shows for a kind word.
pub fn kind_label(word: &str) -> &'static str {
    KINDS
        .iter()
        .find(|(w, _)| *w == word)
        .map_or("Support", |(_, l)| l)
}

/// The support a body of the view is, if it is one.
pub fn support_of(body: u32) -> Option<u32> {
    (SUPPORT_BODY..OVERHANG_BODY)
        .contains(&body)
        .then(|| body - SUPPORT_BODY)
        .filter(|_| body != GHOST_BODY)
}

fn nice(x: f64) -> String {
    crate::sheetui::nice(x)
}

/// One line about a support: number, kind, body, status, clearance.
pub fn support_line(s: &Value) -> String {
    let clear = s["clearance_mm"]
        .as_f64()
        .map_or(String::new(), |c| format!(", clearance {} mm", nice(c)));
    let off = if s["include"] == json!(false) {
        ", left out"
    } else {
        ""
    };
    format!(
        "{} - {} under {}: {}{clear}{off}",
        s["id"].as_u64().unwrap_or(0),
        kind_label(s["type"].as_str().unwrap_or("")),
        s["body"].as_str().unwrap_or(""),
        status_words(s["status"].as_str().unwrap_or("")),
    )
}

/// The note shown whenever there are supports: what the slicer makes of them.
pub const SEPARATE_BODIES: &str = "The supports are separate bodies (their own objects in the 3MF). The slicer does not know they hold the model up, so it may still warn about a floating cantilever: that is expected. Leave the slicer's own support off.";

/// A support being dragged in the 3D view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupportDrag {
    pub id: u32,
    /// Where the support was grabbed and where the pointer is now, on the level plane through
    /// the grabbed point (coordinates of the view: the plate, or the part as modelled).
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// The plate's up in the view's coordinates.
    pub up: [f64; 3],
    /// From the view's coordinates to the plate's (turn only).
    pub rot: [[f64; 3]; 3],
}

impl SupportDrag {
    /// The distance dragged on the plate (dx, dy).
    pub fn on_plate(&self) -> [f64; 2] {
        let d = [0, 1, 2].map(|k| self.to[k] - self.from[k]);
        let r = &self.rot;
        [
            r[0][0] * d[0] + r[0][1] * d[1] + r[0][2] * d[2],
            r[1][0] * d[0] + r[1][1] * d[1] + r[1][2] * d[2],
        ]
    }
}

/// Where a support goes when it is placed at a point of the model: the body, the point of the
/// body as modelled (what `near` takes) and the same point in the view's coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Snap {
    pub body: String,
    pub near: [f64; 3],
    pub point: [f64; 3],
}

/// A kind pressed on the toolbar and dragged onto the model.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceDrag {
    pub kind: String,
    /// The point under the pointer, if it is over the model.
    pub snap: Option<Snap>,
}

/// What a handle of the selected support changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    /// The direction on the plate (a fin, a comb, a tunnel block).
    Rotate,
    /// A size (the fin's length, a diameter, a width).
    Scale,
}

/// A handle on the selected support: where it is on the plate and what it changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Handle {
    pub kind: HandleKind,
    /// The size it changes (`angle` for a rotation).
    pub key: String,
    /// On the plate (x, y mm).
    pub plate: [f64; 2],
    /// The way a scale handle is pulled, on the plate (unit).
    pub axis: [f64; 2],
    /// The value now: degrees from +X, or mm.
    pub value: f64,
    /// What the label says.
    pub label: String,
}

/// A handle being dragged. The pointer is followed on the level plane through the support's
/// place on the plate; `grab` and `now` are the pointer there, from the support, on the plate.
#[derive(Debug, Clone, PartialEq)]
pub struct HandleDrag {
    pub id: u32,
    pub kind: HandleKind,
    pub key: String,
    /// The support's place in the view's coordinates, the plate's up there and the turn from the
    /// view to the plate.
    pub centre: [f64; 3],
    pub up: [f64; 3],
    pub rot: [[f64; 3]; 3],
    pub grab: [f64; 2],
    pub now: [f64; 2],
    pub axis: [f64; 2],
    /// The value when it was grabbed and now.
    pub start: f64,
    pub value: f64,
    /// Shift: the rotation goes in steps of [`ROTATE_STEP`].
    pub shift: bool,
}

/// The rotation steps with Shift, degrees.
pub const ROTATE_STEP: f64 = 15.0;

/// The value a handle gives: a rotation turns by the angle the pointer went round the support
/// (`grab` to `now`, both from the support on the plate), to a multiple of [`ROTATE_STEP`]
/// with `shift`; a size grows by twice the distance the pointer went along `axis` (the handle is
/// at the half), but never below `min`.
pub fn handle_value(
    kind: HandleKind,
    start: f64,
    grab: [f64; 2],
    now: [f64; 2],
    axis: [f64; 2],
    shift: bool,
    min: f64,
) -> f64 {
    match kind {
        HandleKind::Rotate => {
            let turn = (now[1].atan2(now[0]) - grab[1].atan2(grab[0])).to_degrees();
            // the short way round
            let turn = (turn + 540.0).rem_euclid(360.0) - 180.0;
            let a = start + turn;
            if shift {
                (a / ROTATE_STEP).round() * ROTATE_STEP
            } else {
                a
            }
        }
        HandleKind::Scale => {
            let along = (now[0] - grab[0]) * axis[0] + (now[1] - grab[1]) * axis[1];
            (((start + 2.0 * along) * 1000.0).round() / 1000.0).max(min)
        }
    }
}

/// The dry runs behind the ghost: the engine makes the support in the background at most every
/// [`PREVIEW_EVERY`], and the last answer is drawn. Nothing of it is kept in the recipe.
#[derive(Debug, Default)]
pub struct Preview {
    /// The ghost's triangles (positions, indices) in the body's coordinates as modelled.
    pub shape: Option<(Vec<f64>, Vec<u32>)>,
    /// The support as the last dry run made it.
    pub info: Option<Value>,
    /// A support whose own picture is not drawn while its ghost is.
    pub hide: Option<u32>,
    /// How many dry runs came back, for tests.
    pub answers: u64,
    wanted: Option<(&'static str, Value)>,
    last_wanted: Option<(&'static str, Value)>,
    sent_at: Option<Instant>,
    pending: u32,
    drop_next: u32,
}

impl Preview {
    /// The next dry run to make (the latest wish wins; the same one again is not asked twice).
    pub fn want(&mut self, name: &'static str, args: Value) {
        let now = (name, args);
        if self.last_wanted.as_ref() == Some(&now) {
            return;
        }
        self.last_wanted = Some(now.clone());
        self.wanted = Some(now);
    }

    /// Stop: no more dry runs, no ghost; one that is still on its way is not drawn.
    pub fn clear(&mut self) {
        self.wanted = None;
        self.last_wanted = None;
        self.shape = None;
        self.info = None;
        self.hide = None;
        self.drop_next = self.pending;
    }

    /// Whether a ghost is wanted or shown.
    pub fn active(&self) -> bool {
        self.wanted.is_some() || self.last_wanted.is_some()
    }
}

/// What the window holds.
pub struct SupportUi {
    pub open: bool,
    /// The last answer of `print.support_list` (with the meshes to draw).
    pub list: Option<Value>,
    /// Its warnings (supports that touch, supports not made).
    pub warnings: Vec<String>,
    pub error: Option<String>,
    /// The notes of the last suggestion.
    pub notes: Vec<String>,
    /// The kind placed by a click in the 3D view, if one is chosen.
    pub tool: Option<String>,
    /// A shark fin's direction on the plate when placed, degrees from +X.
    pub fin_angle: f64,
    pub selected: Option<u32>,
    /// Suggest: the overhang rule (degrees from the vertical), pillars instead of fins and
    /// thumbtacks, the gap, mouse ears on sharp corners.
    pub angle: f64,
    pub pillars: bool,
    pub gap: f64,
    pub mouse_ears: bool,
    /// Mouse ears with a chamfer (a sub-choice of the Mouse ears switch, used by Suggest and by a
    /// mouse ear placed with a click).
    pub ear_chamfer: bool,
    /// Suggest: combs under domes and arches, tunnel blocks under bridges, sprue ears instead
    /// of mouse ears, trees instead of everything else.
    pub combs: bool,
    pub tunnels: bool,
    pub sprue_ears: bool,
    pub tree: bool,
    /// How the Brim switch makes the brim: `ring`, `mouse_ears` or `single_pad`.
    pub brim_mode: String,
    /// Draw the supports, and the overhang.
    pub show: bool,
    pub show_overhang: bool,
    pub drag: Option<SupportDrag>,
    /// A kind pressed on the toolbar and dragged towards the model.
    pub place: Option<PlaceDrag>,
    /// A handle of the selected support being dragged.
    pub handle: Option<HandleDrag>,
    /// The ghost of what is being placed, moved or changed.
    pub preview: Preview,
    /// How many answers came back, for tests.
    pub answers: u64,
    /// The cavity panels and the cut view (F16.10k, experimental).
    pub cavity: crate::printcavity::CavityUi,
    asked: Option<(String, u64, bool, bool)>,
    /// Values being changed in the window and not sent yet: (support, field) to value.
    edits: HashMap<(u32, String), f64>,
}

impl Default for SupportUi {
    fn default() -> Self {
        SupportUi {
            open: false,
            list: None,
            warnings: Vec::new(),
            error: None,
            notes: Vec::new(),
            tool: None,
            fin_angle: 0.0,
            selected: None,
            angle: 45.0,
            pillars: false,
            gap: 0.2,
            mouse_ears: true,
            ear_chamfer: false,
            combs: true,
            tunnels: true,
            sprue_ears: false,
            tree: false,
            brim_mode: "ring".to_owned(),
            show: true,
            show_overhang: false,
            drag: None,
            place: None,
            handle: None,
            preview: Preview::default(),
            answers: 0,
            cavity: crate::printcavity::CavityUi::default(),
            asked: None,
            edits: HashMap::new(),
        }
    }
}

impl SupportUi {
    /// The supports of the last list.
    pub fn supports(&self) -> Vec<Value> {
        self.list
            .as_ref()
            .and_then(|l| l["supports"].as_array().cloned())
            .unwrap_or_default()
    }

    fn support(&self, id: u32) -> Option<Value> {
        self.supports()
            .into_iter()
            .find(|s| s["id"].as_u64() == Some(u64::from(id)))
    }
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

/// An On/Off switch: a small button that says its state. `true` when it was pressed.
fn switch(ui: &mut egui::Ui, on: bool, enabled: bool, name: &str, key: &str) -> bool {
    // (white on a deep green: 5.7:1; the Off state keeps the window's own button colours)
    let (text, fill) = if on {
        ("On", Color32::from_rgb(31, 110, 58))
    } else {
        ("Off", ui.visuals().widgets.inactive.weak_bg_fill)
    };
    let label = RichText::new(text).small();
    let label = if on {
        label.color(Color32::WHITE)
    } else {
        label
    };
    let b = ui.add_enabled(
        enabled,
        egui::Button::new(label)
            .fill(fill)
            .min_size(egui::vec2(34.0, 0.0)),
    );
    b.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, name));
    let why = (!enabled).then_some("Not built yet");
    crate::tips::on(b, key, name, why).clicked()
}

fn drag_value(
    ui: &mut egui::Ui,
    v: &mut f64,
    name: &str,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
) -> egui::Response {
    let r = ui.add(egui::DragValue::new(v).range(range).speed(speed));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::DragValue, true, name));
    crate::tips::on(r, key, name, None)
}

fn hex(h: &str) -> [u8; 3] {
    let h = h.trim_start_matches('#');
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    [b(0), b(2), b(4)]
}

fn ghost(c: [u8; 3]) -> [u8; 3] {
    c.map(|x| (0.55 * f64::from(x) + 0.45 * 255.0).round() as u8)
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default()
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A point `q` of the view's coordinates seen from `centre`, as a vector on the plate (the
/// turn `rot` takes the view to the plate; the first two rows give x and y).
pub fn plate_vec(rot: &[[f64; 3]; 3], centre: [f64; 3], q: [f64; 3]) -> [f64; 2] {
    let d = sub(q, centre);
    [dot(rot[0], d), dot(rot[1], d)]
}

/// Where the ray from `o` along `d` meets the plane through `p` square to `n`.
pub fn on_plane(o: [f64; 3], d: [f64; 3], p: [f64; 3], n: [f64; 3]) -> Option<[f64; 3]> {
    let den = dot(d, n);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = dot(sub(p, o), n) / den;
    Some([o[0] + t * d[0], o[1] + t * d[1], o[2] + t * d[2]])
}

impl Shell {
    /// The rotation of a body on the plate (`p_plate = R p_model + t`) from the last
    /// `print.get`, if it stands on the plate.
    fn print_body_turn(&self, body: &str) -> Option<[[f64; 3]; 3]> {
        let st = self.print.state.as_ref()?;
        let b = st["bodies"]
            .as_array()?
            .iter()
            .find(|b| b["body"] == json!(body))?;
        b.get("translation")?;
        let r = &b["rotation"];
        Some([0, 1, 2].map(|i| [0, 1, 2].map(|j| r[i][j].as_f64().unwrap_or(0.0))))
    }

    /// Whether the supports are worked with now: the Supports window is open, or the Print
    /// window shows the plate.
    pub fn print_support_wanted(&self) -> bool {
        self.show_print
            && self.print_part().is_some()
            && self.print.doc == self.print_part()
            && (self.print.support.open || (self.print.open && self.print.colour.on_plate))
    }

    /// Take the Support tab into use and ask for the recipe and the supports.
    pub fn print_support_open(&mut self) {
        let doc = self.print_part();
        if doc.is_none() {
            self.status = "Supports: open a part first".into();
            return;
        }
        if self.print.doc != doc {
            self.print.check = None;
            self.print.error = None;
            self.print.state = None;
            self.print.at.clear();
            self.print.support.list = None;
            self.print.support.selected = None;
        }
        self.print.doc = doc;
        self.print.support.open = true;
        self.print_request();
        self.print_support_request();
    }

    /// Put away what belongs to the sidebar's Support tab: the cut view, a kind in hand, a drag.
    pub fn print_support_close(&mut self) {
        self.print.support.cavity.cuts_on = false;
        self.print_cuts_apply(false);
        self.print.support.open = false;
        self.print.support.tool = None;
        self.print.support.drag = None;
        self.print.support.place = None;
        self.print.support.handle = None;
        self.print.support.preview.clear();
        self.print_support_draw();
    }

    /// Ask for the supports again (and the overhang when it is shown).
    pub fn print_support_request(&mut self) {
        if !self.print_support_wanted() {
            return;
        }
        let s = &self.print.support;
        let args = json!({
            "meshes": s.show,
            "overhang": s.show_overhang,
            "max_overhang_angle": s.angle,
        });
        let (show, over) = (s.show, s.show_overhang);
        self.print.support.asked = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen, show, over)));
        self.print_send("print.support_list", args);
    }

    /// The session's answers to `print.support_*`. `true`: it was one.
    pub fn print_support_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("print.support_") {
            return false;
        }
        // a dry run (its answer says so), or an error that can only be one's while one is on its way
        let dry = result["result"]["preview"] == json!(true);
        if dry || (result["ok"] != json!(true) && self.print.support.preview.pending > 0) {
            return self.print_support_previewed(result);
        }
        self.print.support.answers += 1;
        if result["ok"] != json!(true) {
            let msg = result["error"]["message"]
                .as_str()
                .unwrap_or("The support command did not work.")
                .to_owned();
            self.status = format!("Supports: {msg}");
            self.print.support.error = Some(msg);
            return true;
        }
        self.print.support.error = None;
        let r = &result["result"];
        let warnings: Vec<String> = result["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str().map(str::to_owned))
            .collect();
        let first = |r: &Value| r["supports"][0].clone();
        match name {
            "print.support_list" => {
                self.print.support.list = Some(r.clone());
                self.print.support.edits.clear();
                let ids: Vec<u64> = self
                    .print
                    .support
                    .supports()
                    .iter()
                    .filter_map(|s| s["id"].as_u64())
                    .collect();
                if let Some(sel) = self.print.support.selected
                    && !ids.contains(&u64::from(sel))
                {
                    self.print.support.selected = None;
                }
                self.print.support.warnings = warnings.clone();
                self.print_support_draw();
                if let Some(w) = warnings.iter().find(|w| w.contains("touch")) {
                    self.status = format!("Supports: {w}");
                }
                return true;
            }
            "print.support_suggest" => {
                self.print.support.notes = r["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str().map(str::to_owned))
                    .collect();
                let n = r["count"].as_u64().unwrap_or(0);
                self.status = if n == 0 {
                    "Suggest supports: nothing needs support (see the notes)".to_owned()
                } else {
                    format!(
                        "Suggest supports: {n} support(s) proposed; move, change or remove them"
                    )
                };
            }
            "print.support_add" => {
                let s = first(r);
                let id = s["id"].as_u64().unwrap_or(0) as u32;
                self.print.support.selected = Some(id);
                self.status = format!(
                    "{} {id} placed: {}",
                    kind_label(s["type"].as_str().unwrap_or("")),
                    status_words(s["status"].as_str().unwrap_or(""))
                );
            }
            "print.support_move" => {
                let s = first(r);
                self.status = format!(
                    "Support {} moved to x {}, y {}: {}",
                    s["id"],
                    nice(s["at"][0].as_f64().unwrap_or(0.0)),
                    nice(s["at"][1].as_f64().unwrap_or(0.0)),
                    status_words(s["status"].as_str().unwrap_or(""))
                );
            }
            "print.support_set" => {
                let s = first(r);
                self.status = format!(
                    "Support {} made again: {}",
                    s["id"],
                    status_words(s["status"].as_str().unwrap_or(""))
                );
            }
            "print.support_remove" => {
                let ids: Vec<String> = r["removed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| v.to_string())
                    .collect();
                self.print.support.selected = None;
                self.status = if ids.is_empty() {
                    "Remove supports: there were none".to_owned()
                } else {
                    format!("Removed support(s) {}", ids.join(", "))
                };
            }
            _ => {}
        }
        if let Some(w) = warnings.first() {
            self.status = format!("{}. {w}", self.status);
        }
        self.print_support_request();
        true
    }

    /// Draw the supports and the overhang of the last list in the 3D view.
    pub fn print_support_draw(&mut self) {
        let s = &self.print.support;
        let mut shapes: Vec<Shape> = Vec::new();
        if self.print_support_wanted()
            && let Some(l) = &s.list
        {
            let st = self.print.state.clone().unwrap_or(Value::Null);
            let slot_colour = |slot: u64| {
                st["filaments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|f| f["slot"].as_u64() == Some(slot))
                    .and_then(|f| f["colour"].as_str())
                    .map(hex)
            };
            let body_colour = |body: &str| {
                st["bodies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|b| b["body"] == json!(body))
                    .and_then(|b| b["colour"].as_str())
                    .map_or([0xD9, 0xD9, 0xD9], hex)
            };
            let ghost_of = s.preview.shape.as_ref().and(s.preview.hide);
            if s.show {
                for sp in l["supports"].as_array().into_iter().flatten() {
                    let m = &sp["mesh"];
                    if m.is_null() {
                        continue;
                    }
                    let id = sp["id"].as_u64().unwrap_or(0) as u32;
                    if ghost_of == Some(id) {
                        continue;
                    }
                    let body = sp["body"].as_str().unwrap_or("").to_owned();
                    let mut colour = sp["slot"]
                        .as_u64()
                        .and_then(slot_colour)
                        .unwrap_or_else(|| body_colour(&body));
                    if sp["include"] == json!(false) {
                        colour = [150, 150, 150];
                    }
                    if s.selected == Some(id) {
                        colour = ACCENT;
                    }
                    shapes.push(Shape {
                        id: SUPPORT_BODY + id,
                        body,
                        name: format!("Support {id}"),
                        colour,
                        ghost: if s.selected == Some(id) {
                            ACCENT
                        } else {
                            ghost(colour)
                        },
                        positions: floats(&m["positions"]),
                        indices: floats(&m["indices"]).iter().map(|&x| x as u32).collect(),
                        lift: 0.0,
                    });
                }
            }
            if let (Some((pos, idx)), Some(info)) = (&s.preview.shape, &s.preview.info) {
                shapes.push(Shape {
                    id: GHOST_BODY,
                    body: info["body"].as_str().unwrap_or("").to_owned(),
                    name: "Preview".into(),
                    colour: ACCENT,
                    ghost: ACCENT,
                    positions: pos.clone(),
                    indices: idx.clone(),
                    lift: 0.0,
                });
            }
            if s.show_overhang {
                for (k, o) in l["overhang"].as_array().into_iter().flatten().enumerate() {
                    shapes.push(Shape {
                        id: OVERHANG_BODY + k as u32,
                        body: o["body"].as_str().unwrap_or("").to_owned(),
                        name: "Overhang".into(),
                        colour: OVERHANG,
                        ghost: OVERHANG,
                        positions: floats(&o["positions"]),
                        indices: floats(&o["indices"]).iter().map(|&x| x as u32).collect(),
                        lift: 0.05,
                    });
                }
            }
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            d.set_print_shapes(shapes);
        }
    }

    /// The support selected in the window or the 3D view.
    pub fn print_support_selected(&self) -> Option<u32> {
        self.print
            .support
            .selected
            .filter(|_| self.print_support_wanted())
    }

    fn print_support_select(&mut self, id: Option<u32>) {
        if self.print.support.selected != id {
            self.print.support.selected = id;
            self.print_support_draw();
        }
    }

    /// Delete: remove the selected support. `true` when there was one.
    pub fn print_support_delete(&mut self) -> bool {
        let Some(id) = self.print_support_selected() else {
            return false;
        };
        self.print_send("print.support_remove", json!({"id": id}));
        self.status = format!("Removing support {id}...");
        true
    }

    /// Esc: stop a placing drag, a handle drag or a move, then the placing tool, then the
    /// selection. `true` when it did one.
    pub fn print_support_escape(&mut self) -> bool {
        let s = &mut self.print.support;
        let stopped = if s.place.take().is_some() {
            "Place support: stopped, nothing placed"
        } else if s.handle.take().is_some() {
            "Change support: stopped, nothing changed"
        } else if s.drag.take().is_some() {
            "Move support: stopped"
        } else {
            ""
        };
        if !stopped.is_empty() {
            s.preview.clear();
            self.status = stopped.into();
            self.print_support_draw();
        } else if s.tool.take().is_some() {
            self.status = "Place support: the tool is off".into();
        } else if s.selected.is_some() && self.print_support_wanted() {
            self.print_support_select(None);
            self.status = "Support selection cleared".into();
        } else {
            return false;
        }
        true
    }

    /// The body of the part a body of the view stands for: its own name, or (on the plate) the
    /// body a cut solid is part of.
    fn print_model_body(&self, i: usize, body: u32) -> Option<String> {
        let d = &self.docs[i];
        let b = d.body(body)?;
        if let Some(v) = &d.plate.view
            && let Some(p) = v.parts.iter().find(|p| p.name == b.name)
        {
            return Some(p.body.clone());
        }
        Some(b.name.clone())
    }

    /// A body's place on the plate from the last `print.get`: its turn and its move.
    fn print_body_stand(&self, body: &str) -> Option<([[f64; 3]; 3], [f64; 3])> {
        let r = self.print_body_turn(body)?;
        let st = self.print.state.as_ref()?;
        let b = st["bodies"]
            .as_array()?
            .iter()
            .find(|b| b["body"] == json!(body))?;
        let t = floats(&b["translation"]);
        Some((r, [0, 1, 2].map(|k| t.get(k).copied().unwrap_or(0.0))))
    }

    /// A point on the plate as the view's coordinates have it (the plate's own, or the body as
    /// modelled).
    fn print_view_point(&self, i: usize, body: &str, p: [f64; 3]) -> Option<[f64; 3]> {
        if self.docs[i].on_plate() {
            return Some(p);
        }
        let (r, t) = self.print_body_stand(body)?;
        let q = [0, 1, 2].map(|k| p[k] - t[k]);
        // (supports are made on the scaled body: out of the print scale to the body as modelled)
        let s = self
            .print
            .state
            .as_ref()
            .and_then(|st| {
                st["bodies"]
                    .as_array()?
                    .iter()
                    .find(|b| b["body"] == json!(body))?["scale"]
                    .as_f64()
            })
            .filter(|s| *s > 0.0)
            .unwrap_or(1.0);
        Some([0, 1, 2].map(|k| (r[0][k] * q[0] + r[1][k] * q[1] + r[2][k] * q[2]) / s))
    }

    /// The plate's up in the view's coordinates and the turn from them to the plate's.
    fn print_view_frame(&self, i: usize, body: &str) -> Option<([f64; 3], [[f64; 3]; 3])> {
        if self.docs[i].on_plate() {
            return Some((
                [0.0, 0.0, 1.0],
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            ));
        }
        // the plate's up as modelled is the third row of the turn
        let r = self.print_body_turn(body)?;
        Some((r[2], r))
    }

    /// The model under pixel `px` of a view `size` pixels big, as a place for a support.
    pub fn print_support_snap(&self, i: usize, px: (f32, f32), size: (u32, u32)) -> Option<Snap> {
        let d = self.docs.get(i)?;
        let (o, dir) = d.camera.ray(
            f64::from(px.0),
            f64::from(px.1),
            f64::from(size.0),
            f64::from(size.1),
        );
        // the model (the overhang that is looked at), not a support
        let h = sf_viewport::ray_hit(
            d.bodies
                .iter()
                .filter(|b| !d.hidden.contains(&b.id) && b.id < SUPPORT_BODY),
            o,
            dir,
        )?;
        let body = self.print_model_body(i, h.body)?;
        let near = if d.on_plate() {
            // the point on the plate back to the body as modelled
            let (r, t) = self.print_body_stand(&body)?;
            let q = [0, 1, 2].map(|k| h.point[k] - t[k]);
            [0, 1, 2].map(|k| r[0][k] * q[0] + r[1][k] * q[1] + r[2][k] * q[2])
        } else {
            h.point
        };
        Some(Snap {
            body,
            near,
            point: h.point,
        })
    }

    /// The same for a point of the screen: `None` when it is not over the 3D view (or a window
    /// is over it there).
    pub fn print_support_snap_at(&self, ctx: &egui::Context, i: usize, p: Pos2) -> Option<Snap> {
        let rect = self.viewport_rects.get(&i).copied()?;
        if !rect.contains(p)
            || ctx
                .layer_id_at(p)
                .is_some_and(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
        {
            return None;
        }
        let ppp = ctx.pixels_per_point();
        let size = (
            ((rect.width() * ppp).round() as u32).max(1),
            ((rect.height() * ppp).round() as u32).max(1),
        );
        self.print_support_snap(
            i,
            ((p.x - rect.min.x) * ppp, (p.y - rect.min.y) * ppp),
            size,
        )
    }

    /// What `print.support_add` takes to put a support of `kind` at `snap`.
    pub fn print_support_add_args(&self, kind: &str, snap: &Snap) -> Value {
        let mut args = json!({"type": kind, "body": snap.body});
        if kind != "brim" {
            args["near"] = json!(snap.near);
        }
        if matches!(kind, "shark_fin" | "comb" | "tunnel") {
            args["angle"] = json!(self.print.support.fin_angle);
        }
        if kind == "mouse_ear" && self.print.support.mouse_ears && self.print.support.ear_chamfer {
            args["chamfer"] = json!(true);
        }
        args
    }

    /// A click in the 3D view at pixel `px` of a view `size` pixels big, while the supports are
    /// worked with: place a support with the chosen kind, or pick one. `true`: it was taken.
    pub fn print_support_click(&mut self, i: usize, px: (f32, f32), size: (u32, u32)) -> bool {
        if i != self.active || !self.print_support_wanted() {
            return false;
        }
        let tool = self.print.support.tool.clone();
        let Some(kind) = tool else {
            // no tool: a click on a support selects it, elsewhere clears the selection
            let d = &self.docs[i];
            let (o, dir) = d.camera.ray(
                f64::from(px.0),
                f64::from(px.1),
                f64::from(size.0),
                f64::from(size.1),
            );
            let hit = sf_viewport::ray_hit(
                d.bodies
                    .iter()
                    .filter(|b| !d.hidden.contains(&b.id) && b.id < OVERHANG_BODY),
                o,
                dir,
            );
            return match hit.and_then(|h| support_of(h.body)) {
                Some(id) => {
                    self.print_support_select(Some(id));
                    let what = self
                        .print
                        .support
                        .support(id)
                        .map_or_else(|| format!("Support {id}"), |s| support_line(&s));
                    self.status = format!(
                        "{what}. Drag it to move it, the handles turn or resize it; Delete removes it"
                    );
                    true
                }
                None => {
                    if self.print.support.selected.is_some() {
                        self.print_support_select(None);
                    }
                    false
                }
            };
        };
        // place: on the model (the overhang that was clicked), not on a support
        let Some(snap) = self.print_support_snap(i, px, size) else {
            self.status = format!(
                "Place {}: click on the model (under an overhang)",
                kind_label(&kind)
            );
            return true;
        };
        self.print_support_add_snapped(&kind, &snap);
        true
    }

    /// Place a support of `kind` at `snap` (a click, or a kind let go over the model).
    fn print_support_add_snapped(&mut self, kind: &str, snap: &Snap) {
        let args = self.print_support_add_args(kind, snap);
        self.print_send("print.support_add", args);
        self.status = format!("Placing a {}...", kind_label(kind));
    }

    /// A kind pressed on the toolbar is dragged to screen point `p`: the ghost of the support
    /// follows the point of the model under it.
    fn print_support_place_move(&mut self, ctx: &egui::Context, p: Pos2) {
        let Some(kind) = self.print.support.place.as_ref().map(|d| d.kind.clone()) else {
            return;
        };
        let snap = self.print_support_snap_at(ctx, self.active, p);
        if let Some(d) = self.print.support.place.as_mut() {
            d.snap = snap.clone();
        }
        match snap {
            Some(sn) => {
                let args = self.print_support_add_args(&kind, &sn);
                self.print.support.preview.want("print.support_add", args);
                self.status = format!(
                    "Place {}: let go to put it here (Esc stops)",
                    kind_label(&kind)
                );
            }
            None => {
                self.print.support.preview.clear();
                self.print_support_draw();
                self.status = format!(
                    "Place {}: drag it onto the model (Esc stops)",
                    kind_label(&kind)
                );
            }
        }
    }

    /// A kind dragged from the toolbar is let go at `p` (`None`: nowhere known): over the
    /// model it is placed there, elsewhere nothing happens.
    fn print_support_place_release(&mut self, ctx: &egui::Context, p: Option<Pos2>) {
        // (egui ends a drag by itself when Esc is pressed: that is a stop, not a release)
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.print_support_escape();
            return;
        }
        let Some(drag) = self.print.support.place.take() else {
            return;
        };
        let snap = p.and_then(|p| self.print_support_snap_at(ctx, self.active, p));
        self.print.support.preview.clear();
        match snap {
            Some(sn) if self.print_support_wanted() => {
                self.print_support_add_snapped(&drag.kind, &sn);
            }
            _ => {
                self.status = format!(
                    "Place {}: it was not let go over the model, so nothing was placed",
                    kind_label(&drag.kind)
                );
            }
        }
        self.print_support_draw();
    }

    /// The handles of the selected support: a rotation for a fin, a comb and a tunnel block,
    /// and the size that sets how big it is (the fin's length, a diameter, a width). While one
    /// is dragged it shows the value it has.
    pub fn print_support_handles(&self) -> Vec<Handle> {
        let s = &self.print.support;
        let Some(x) = self.print_support_selected().and_then(|id| s.support(id)) else {
            return Vec::new();
        };
        if s.tool.is_some() || s.place.is_some() || x["include"] == json!(false) {
            return Vec::new();
        }
        let id = x["id"].as_u64().unwrap_or(0) as u32;
        let Some(at) = x["at"]
            .as_array()
            .filter(|a| a.len() == 2)
            .map(|a| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)])
        else {
            return Vec::new();
        };
        let kind = x["type"].as_str().unwrap_or("");
        let size = |k: &str| x["sizes"][k].as_f64();
        let live = s.handle.as_ref().filter(|h| h.id == id);
        let value = |key: &str, base: f64| live.filter(|h| h.key == key).map_or(base, |h| h.value);
        let angle = value("angle", x["angle"].as_f64().unwrap_or(0.0));
        let (sn, cs) = angle.to_radians().sin_cos();
        let (along, across) = ([cs, sn], [-sn, cs]);
        let off = |d: [f64; 2], r: f64| [at[0] + d[0] * r, at[1] + d[1] * r];
        let scale = |key: &str, axis: [f64; 2], reach: f64| {
            let v = value(key, size(key)?);
            Some(Handle {
                kind: HandleKind::Scale,
                key: key.to_owned(),
                plate: off(axis, 0.5 * v + reach),
                axis,
                value: v,
                label: format!("{} {} mm", key.replace('_', " "), nice(v)),
            })
        };
        let rotate = |axis: [f64; 2], reach: f64| {
            Some(Handle {
                kind: HandleKind::Rotate,
                key: "angle".to_owned(),
                plate: off(axis, reach),
                axis,
                value: angle,
                label: format!("direction {} deg", nice(angle)),
            })
        };
        let mut out: Vec<Option<Handle>> = Vec::new();
        match kind {
            "shark_fin" => {
                out.push(scale("length", along, size("foot_margin").unwrap_or(0.0)));
                out.push(rotate(
                    across,
                    0.5 * size("foot_width").unwrap_or(6.0) + 5.0,
                ));
            }
            "comb" | "tunnel" => {
                out.push(scale("width", across, 0.0));
                out.push(rotate(along, 12.0));
            }
            "thumbtack" => out.push(scale("foot_diameter", [1.0, 0.0], 0.0)),
            "mouse_ear" | "pillar" => out.push(scale("diameter", [1.0, 0.0], 0.0)),
            _ => {}
        }
        out.into_iter().flatten().collect()
    }

    /// Where a handle is on the screen, in points from the view's corner.
    fn print_handle_local(
        &self,
        i: usize,
        body: &str,
        h: &Handle,
        w: f64,
        ht: f64,
    ) -> Option<Pos2> {
        let p = self.print_view_point(i, body, [h.plate[0], h.plate[1], 0.0])?;
        self.docs[i]
            .camera
            .project(p, w, ht)
            .map(|(x, y, _)| egui::pos2(x as f32, y as f32))
    }

    /// The handles of the selected support with their places on the screen, for a view at
    /// `view`.
    pub fn print_support_handle_points(&self, i: usize, view: Rect) -> Vec<(Handle, Pos2)> {
        let Some(body) = self
            .print_support_selected()
            .and_then(|id| self.print.support.support(id))
            .and_then(|x| x["body"].as_str().map(str::to_owned))
        else {
            return Vec::new();
        };
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        self.print_support_handles()
            .into_iter()
            .filter_map(|hd| {
                let q = self.print_handle_local(i, &body, &hd, w, h)?;
                Some((hd, view.min + q.to_vec2()))
            })
            .collect()
    }

    /// The pointer in the 3D view while the supports are worked with: a support pressed and
    /// dragged is moved on the plate by the distance dragged (its ghost follows), a handle of the
    /// selected support pressed and dragged turns or resizes it (its ghost follows too).
    /// `true` while a drag is going (the camera is left alone).
    pub fn print_support_pointer(
        &mut self,
        i: usize,
        resp: &egui::Response,
        to_px: impl Fn(Pos2) -> (f32, f32),
        size: (u32, u32),
    ) -> bool {
        if i != self.active || !self.print_support_wanted() || self.print.support.tool.is_some() {
            if (self.print.support.drag.is_some() || self.print.support.handle.is_some())
                && !resp.dragged()
            {
                self.print.support.drag = None;
                self.print.support.handle = None;
                self.print.support.preview.clear();
            }
            return false;
        }
        let ray = |s: &Shell, p: Pos2| {
            let (x, y) = to_px(p);
            s.docs[i].camera.ray(
                f64::from(x),
                f64::from(y),
                f64::from(size.0),
                f64::from(size.1),
            )
        };
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = resp.ctx.input(|inp| inp.pointer.press_origin())
        {
            if self.print_handle_press(i, p, resp.rect, &ray) {
                return true;
            }
            let (o, dir) = ray(self, p);
            let d = &self.docs[i];
            let hit = sf_viewport::ray_hit(
                d.bodies
                    .iter()
                    .filter(|b| !d.hidden.contains(&b.id) && b.id < OVERHANG_BODY),
                o,
                dir,
            );
            if let Some(h) = hit
                && let Some(id) = support_of(h.body)
            {
                let s = self.print.support.support(id);
                let body = s
                    .as_ref()
                    .and_then(|s| s["body"].as_str())
                    .unwrap_or("")
                    .to_owned();
                if s.as_ref().is_some_and(|s| s["type"] == json!("brim")) {
                    self.status = "A brim goes round the whole body: it is not moved".into();
                    return false;
                }
                let Some((up, rot)) = self.print_view_frame(i, &body) else {
                    return false;
                };
                self.print_support_select(Some(id));
                self.print.support.drag = Some(SupportDrag {
                    id,
                    from: h.point,
                    to: h.point,
                    up,
                    rot,
                });
            }
        }
        if self.print.support.handle.is_some() {
            return self.print_handle_drag(resp, &ray);
        }
        let Some(mut drag) = self.print.support.drag else {
            return false;
        };
        if let Some(p) = resp.interact_pointer_pos() {
            let (o, dir) = ray(self, p);
            if let Some(q) = on_plane(o, dir, drag.from, drag.up) {
                drag.to = q;
                self.print.support.drag = Some(drag);
            }
        }
        let esc = resp.ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if resp.drag_stopped() || !resp.dragged() {
            self.print.support.drag = None;
            self.print.support.preview.clear();
            let by = drag.on_plate();
            if by[0].hypot(by[1]) > 1e-6 && !esc {
                self.print_send(
                    "print.support_move",
                    json!({"id": drag.id, "by": [by[0], by[1]]}),
                );
                self.status = format!(
                    "Moving support {} by {}, {} mm...",
                    drag.id,
                    nice(by[0]),
                    nice(by[1])
                );
            }
        } else {
            let by = drag.on_plate();
            // the ghost: the support made again where it would stand
            if by[0].hypot(by[1]) > 1e-6 {
                let p = &mut self.print.support.preview;
                p.want(
                    "print.support_move",
                    json!({"id": drag.id, "by": [by[0], by[1]]}),
                );
                p.hide = Some(drag.id);
            }
            self.status = format!(
                "Move support {}: by {}, {} mm (let go to place it, Esc stops)",
                drag.id,
                nice(by[0]),
                nice(by[1])
            );
        }
        true
    }

    /// A press at screen point `p`: if it is on a handle of the selected support, start
    /// dragging it. `true` when it was.
    fn print_handle_press(
        &mut self,
        i: usize,
        p: Pos2,
        view: Rect,
        ray: &impl Fn(&Shell, Pos2) -> ([f64; 3], [f64; 3]),
    ) -> bool {
        let Some(id) = self.print_support_selected() else {
            return false;
        };
        let Some(body) = self
            .print
            .support
            .support(id)
            .and_then(|s| s["body"].as_str().map(str::to_owned))
        else {
            return false;
        };
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let local = p - view.min;
        let mut best: Option<(f32, Handle)> = None;
        for hd in self.print_support_handles() {
            if let Some(q) = self.print_handle_local(i, &body, &hd, w, h) {
                let d = (q - local.to_pos2()).length();
                if d <= HANDLE_REACH && best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, hd));
                }
            }
        }
        let Some((_, hd)) = best else {
            return false;
        };
        let Some(at) = self
            .print
            .support
            .support(id)
            .and_then(|s| Some([s["at"][0].as_f64()?, s["at"][1].as_f64()?]))
        else {
            return false;
        };
        let (Some(centre), Some((up, rot))) = (
            self.print_view_point(i, &body, [at[0], at[1], 0.0]),
            self.print_view_frame(i, &body),
        ) else {
            return false;
        };
        let (o, dir) = ray(self, p);
        let Some(q) = on_plane(o, dir, centre, up) else {
            return false;
        };
        let grab = plate_vec(&rot, centre, q);
        self.print.support.handle = Some(HandleDrag {
            id,
            kind: hd.kind,
            key: hd.key.clone(),
            centre,
            up,
            rot,
            grab,
            now: grab,
            axis: hd.axis,
            start: hd.value,
            value: hd.value,
            shift: false,
        });
        self.status = format!("{}: drag to change it (Esc stops)", hd.label);
        true
    }

    /// The pointer while a handle is dragged: the value follows it, the ghost shows it, and
    /// letting go sends it. Always `true` (the camera stays).
    fn print_handle_drag(
        &mut self,
        resp: &egui::Response,
        ray: &impl Fn(&Shell, Pos2) -> ([f64; 3], [f64; 3]),
    ) -> bool {
        let Some(mut hd) = self.print.support.handle.clone() else {
            return false;
        };
        hd.shift = resp.ctx.input(|inp| inp.modifiers.shift);
        if let Some(p) = resp.interact_pointer_pos() {
            let (o, dir) = ray(self, p);
            if let Some(q) = on_plane(o, dir, hd.centre, hd.up) {
                hd.now = plate_vec(&hd.rot, hd.centre, q);
            }
        }
        hd.value = handle_value(hd.kind, hd.start, hd.grab, hd.now, hd.axis, hd.shift, 2.0);
        let (name, args) = match hd.kind {
            HandleKind::Rotate => (
                "print.support_move",
                json!({"id": hd.id, "angle": hd.value}),
            ),
            HandleKind::Scale => (
                "print.support_set",
                json!({"id": hd.id, hd.key.as_str(): hd.value}),
            ),
        };
        let what = match hd.kind {
            HandleKind::Rotate => format!("direction {} deg", nice(hd.value)),
            HandleKind::Scale => format!("{} {} mm", hd.key.replace('_', " "), nice(hd.value)),
        };
        if resp.drag_stopped() || !resp.dragged() {
            self.print.support.handle = None;
            self.print.support.preview.clear();
            let esc = resp.ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if (hd.value - hd.start).abs() > 1e-9 && !esc {
                self.print_send(name, args);
                self.status = format!("Support {}: {what}...", hd.id);
            }
            self.print_support_draw();
        } else {
            if (hd.value - hd.start).abs() > 1e-9 {
                let p = &mut self.print.support.preview;
                p.want(name, args);
                p.hide = Some(hd.id);
            }
            self.status = format!(
                "Support {}: {what} (let go to set it, Esc stops{})",
                hd.id,
                if hd.kind == HandleKind::Rotate {
                    ", Shift: 15 degree steps"
                } else {
                    ""
                }
            );
            self.print.support.handle = Some(hd);
        }
        true
    }

    /// What is drawn over the 3D view while the supports are worked with: where a support was
    /// grabbed and where it goes, the point of the model under a kind dragged from the toolbar,
    /// and the handles of the selected support.
    pub fn print_support_overlay(&self, ui: &egui::Ui, view: Rect, i: usize) {
        if i != self.active || !self.print_support_wanted() {
            return;
        }
        let s = &self.print.support;
        let doc = &self.docs[i];
        let (w, h) = (f64::from(view.width()), f64::from(view.height()));
        let to = |p: [f64; 3]| {
            doc.camera
                .project(p, w, h)
                .map(|(x, y, _)| egui::pos2(view.left() + x as f32, view.top() + y as f32))
        };
        let painter = ui.painter_at(view);
        let ink = Color32::from_rgb(ACCENT[0], ACCENT[1], ACCENT[2]);
        if let Some(drag) = s.drag
            && let (Some(a), Some(b)) = (to(drag.from), to(drag.to))
        {
            painter.line_segment([a, b], Stroke::new(2.0, ink));
            painter.circle_stroke(a, 5.0, Stroke::new(1.5, ink));
            painter.circle_filled(b, 5.0, ink);
        }
        if let Some(d) = &s.place
            && let Some(sn) = &d.snap
            && let Some(p) = to(sn.point)
        {
            painter.circle_stroke(p, 9.0, Stroke::new(2.0, ink));
            painter.circle_filled(p, 2.5, ink);
            painter.text(
                p + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                kind_label(&d.kind),
                egui::FontId::proportional(13.0),
                ink,
            );
        }
        let Some(body) = self
            .print_support_selected()
            .and_then(|id| s.support(id))
            .and_then(|x| x["body"].as_str().map(str::to_owned))
        else {
            return;
        };
        let handles = self.print_support_handles();
        let live = s.handle.as_ref();
        for hd in &handles {
            let Some(p) = self
                .print_view_point(i, &body, [hd.plate[0], hd.plate[1], 0.0])
                .and_then(to)
            else {
                continue;
            };
            let centre = live.map_or_else(|| None, |l| to(l.centre));
            if let (Some(c), true) = (centre, live.is_some_and(|l| l.key == hd.key)) {
                painter.line_segment([c, p], Stroke::new(1.0, ink));
            }
            let fill = Color32::from_rgb(255, 255, 255);
            match hd.kind {
                HandleKind::Rotate => {
                    painter.circle_filled(p, 6.0, fill);
                    painter.circle_stroke(p, 6.0, Stroke::new(2.0, ink));
                    painter.circle_stroke(p, 2.0, Stroke::new(1.5, ink));
                }
                HandleKind::Scale => {
                    let r = Rect::from_center_size(p, egui::vec2(11.0, 11.0));
                    painter.rect_filled(r, 1.0, fill);
                    painter.rect_stroke(r, 1.0, Stroke::new(2.0, ink), egui::StrokeKind::Inside);
                }
            }
            painter.text(
                p + egui::vec2(10.0, -8.0),
                egui::Align2::LEFT_BOTTOM,
                &hd.label,
                egui::FontId::proportional(12.0),
                ink,
            );
        }
    }

    /// Ask for the dry run that is wanted, if the last one is at least [`PREVIEW_EVERY`] ago and
    /// none is on its way.
    fn print_support_preview_pump(&mut self, ctx: &egui::Context) {
        let p = &mut self.print.support.preview;
        if p.pending > 0 || p.wanted.is_none() {
            return;
        }
        if let Some(t) = p.sent_at
            && t.elapsed() < PREVIEW_EVERY
        {
            ctx.request_repaint_after(PREVIEW_EVERY - t.elapsed());
            return;
        }
        let Some((name, mut args)) = p.wanted.take() else {
            return;
        };
        args["preview"] = json!(true);
        p.sent_at = Some(Instant::now());
        p.pending += 1;
        self.print_send(name, args);
    }

    /// The answer of a dry run (`ok`) or an error that may be one's. Always `true`.
    fn print_support_previewed(&mut self, result: &Value) -> bool {
        let p = &mut self.print.support.preview;
        p.pending = p.pending.saturating_sub(1);
        if p.drop_next > 0 {
            // from a ghost that has been put away since
            p.drop_next -= 1;
            return true;
        }
        if result["ok"] != json!(true) {
            let msg = result["error"]["message"]
                .as_str()
                .unwrap_or("The preview did not work.")
                .to_owned();
            p.shape = None;
            p.info = None;
            self.status = format!("Preview: {msg}");
        } else {
            let sp = result["result"]["supports"][0].clone();
            p.shape = (!sp["mesh"].is_null()).then(|| {
                (
                    floats(&sp["mesh"]["positions"]),
                    floats(&sp["mesh"]["indices"])
                        .iter()
                        .map(|&x| x as u32)
                        .collect(),
                )
            });
            p.info = Some(sp);
            p.answers += 1;
        }
        self.print_support_draw();
        true
    }

    /// Every frame: the sidebar is in front or not (the supports are worked with only while it
    /// is), the preview of a support being placed is kept, and the supports are asked for again
    /// when the part or a switch changed.
    pub fn print_support_tick(&mut self, ctx: &egui::Context) {
        if !self.show_print || self.print_part().is_none() {
            self.print.support.open = false;
            self.print.support.tool = None;
            self.print.support.drag = None;
            self.print.support.place = None;
            self.print.support.handle = None;
        }
        let wanted = self.print_support_wanted();
        if wanted {
            self.print_support_preview_pump(ctx);
        } else if self.print.support.preview.active() {
            self.print.support.preview.clear();
        }
        if !wanted {
            if self
                .docs
                .get(self.active)
                .is_some_and(|d| !d.plate.shapes.is_empty())
            {
                self.print_support_draw();
            }
        } else {
            let s = &self.print.support;
            let now = self
                .docs
                .get(self.active)
                .and_then(|d| Some((d.id.clone()?, d.scene_gen, s.show, s.show_overhang)));
            if now.is_some() && now != s.asked {
                if !self.print.open {
                    self.print_request();
                }
                self.print_support_request();
            }
        }
        if !self.print.support.open && self.print.support.cavity.cuts_on {
            // the cut view goes with the sidebar that switches it off
            self.print.support.cavity.cuts_on = false;
            self.print_cuts_apply(false);
        }
    }

    /// The Support tab of the Print sidebar: the quick switches, the cavity switches and panels,
    /// Show cuts, Suggest, the kinds to place, what is said about the supports and the
    /// parameters of the selected one. The list of supports is in the Objects tree
    /// (printsidebar.rs). Commands go to `send`.
    pub fn print_support_tab(&mut self, ui: &mut egui::Ui, send: &mut Vec<(&'static str, Value)>) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        let mut events: Vec<Toolbar> = Vec::new();
        let supports = self.print.support.supports();
        let bodies: Vec<String> = self
            .print
            .state
            .as_ref()
            .and_then(|s| s["bodies"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter(|b| b.get("translation").is_some())
            .filter_map(|b| b["body"].as_str().map(str::to_owned))
            .collect();
        let bottom = Bottom::of(self.print.state.as_ref());
        let cavity_state = self.print.state.clone();
        let cavity_top = self
            .docs
            .get(self.active)
            .and_then(|d| d.bounds)
            .map_or(10.0, |(_, hi)| hi[2]);
        let mut cuts_ask = false;
        {
            let s = &mut self.print.support;
            ui.label(
                    RichText::new(
                        "Supports are separate bodies under the model, kept as settings and made again whenever the model changes.",
                    )
                    .weak()
                    .small(),
                );
            // the quick switches (UI point 2.2)
            egui::CollapsingHeader::new("Quick switches")
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::Grid::new("support switches")
                            .num_columns(2)
                            .spacing(egui::vec2(6.0, 2.0))
                            .show(ui, |ui| {
                                let all_in = !supports.is_empty()
                                    && supports.iter().all(|x| x["include"] != json!(false));
                                let brims: Vec<u64> = supports
                                    .iter()
                                    .filter(|x| x["type"] == json!("brim"))
                                    .filter_map(|x| x["id"].as_u64())
                                    .collect();
                                ui.label("Show supports");
                                if switch(ui, s.show, true, "Show supports", "print:Show supports") {
                                    s.show = !s.show;
                                }
                                ui.end_row();
                                ui.label("Show overhang");
                                if switch(ui, s.show_overhang, true, "Show overhang", "print:Show overhang") {
                                    s.show_overhang = !s.show_overhang;
                                }
                                ui.end_row();
                                ui.label("Print supports");
                                if switch(ui, all_in, !supports.is_empty(), "Print supports", "print:Print supports") {
                                    for x in &supports {
                                        send.push((
                                            "print.support_set",
                                            json!({"id": x["id"], "include": !all_in}),
                                        ));
                                    }
                                }
                                ui.end_row();
                                ui.label("Mouse ears");
                                if switch(ui, s.mouse_ears, true, "Mouse ears", "print:Mouse ears") {
                                    s.mouse_ears = !s.mouse_ears;
                                }
                                ui.end_row();
                                // the chamfer belongs to the ears: a row of its own under them (a
                                // wrapped box in the cell of the switch would lie over the next row),
                                // and only while they are on
                                ui.label("");
                                let c = ui.add_enabled(
                                    s.mouse_ears,
                                    egui::Checkbox::new(&mut s.ear_chamfer, "with chamfer"),
                                );
                                c.widget_info(|| {
                                    WidgetInfo::selected(
                                        WidgetType::Checkbox,
                                        s.mouse_ears,
                                        s.ear_chamfer,
                                        "Mouse ears with chamfer",
                                    )
                                });
                                let why = (!s.mouse_ears).then_some("Switch Mouse ears on first");
                                crate::tips::on(c, "print:Ear chamfer", "Mouse ears with chamfer", why);
                                ui.end_row();
                                ui.label("Brim");
                                if switch(ui, !brims.is_empty(), !bodies.is_empty(), "Brim round the bodies", "print:Brim switch") {
                                    if brims.is_empty() {
                                        for b in &bodies {
                                            send.push((
                                                "print.support_add",
                                                json!({"type": "brim", "body": b, "mode": s.brim_mode}),
                                            ));
                                        }
                                    } else {
                                        send.push(("print.support_remove", json!({"ids": brims})));
                                    }
                                }
                                ui.end_row();
                                ui.label("Support comb");
                                if switch(ui, s.combs, true, "Support comb", "print:Comb switch") {
                                    s.combs = !s.combs;
                                }
                                ui.end_row();
                                ui.label("Tunnel / bridge block");
                                if switch(ui, s.tunnels, true, "Tunnel / bridge block", "print:Tunnel switch") {
                                    s.tunnels = !s.tunnels;
                                }
                                ui.end_row();
                                ui.label("Sprue mouse ear");
                                if switch(ui, s.sprue_ears, true, "Sprue mouse ear", "print:Sprue switch") {
                                    s.sprue_ears = !s.sprue_ears;
                                }
                                ui.end_row();
                                ui.label("Tree support");
                                if switch(ui, s.tree, true, "Tree support", "print:Tree switch") {
                                    s.tree = !s.tree;
                                }
                                // how the Brim switch makes the brim; a brim that exists follows
                                ui.end_row();
                                ui.label("Brim mode");
                                let label = |w: &str| BRIM_MODES.iter().find(|m| m.0 == w).map_or("Ring", |m| m.1);
                                let mut pick = s.brim_mode.clone();
                                let combo = egui::ComboBox::from_id_salt("brim mode")
                                    .selected_text(label(&pick))
                                    .width(100.0)
                                    .show_ui(ui, |ui| {
                                        for (w, l) in BRIM_MODES {
                                            ui.selectable_value(&mut pick, w.to_owned(), l);
                                        }
                                    });
                                combo.response.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Brim mode")
                                });
                                crate::tips::on(combo.response, "print:Brim mode", "Brim mode", None);
                                if pick != s.brim_mode {
                                    for id in &brims {
                                        send.push(("print.support_set", json!({"id": id, "mode": pick})));
                                    }
                                    s.brim_mode = pick;
                                }
                                ui.end_row();
                                // the bottom of the bodies (F16.10i, j) and the zero-gap interface (h)
                                ui.label("Chamfer with brim");
                                if switch(ui, bottom.chamfer, !bodies.is_empty(), "Chamfer with brim", "print:Chamfer with brim") {
                                    for b in &bodies {
                                        send.push(("print.chamfer_brim", json!({"body": b, "enabled": !bottom.chamfer})));
                                    }
                                }
                                // "all": on when every support with contact layers has its own
                                // zero-gap box ticked (the body's setting when there are none)
                                let with_layers: Vec<&Value> = supports
                                    .iter()
                                    .filter(|x| !is_flat(x["type"].as_str().unwrap_or("")))
                                    .collect();
                                let all_zero = if with_layers.is_empty() {
                                    bottom.zero_gap
                                } else {
                                    with_layers.iter().all(|x| x["zero_gap"] == json!(true))
                                };
                                ui.end_row();
                                ui.label("Zero-gap interface");
                                if switch(ui, all_zero, !bodies.is_empty(), "Zero-gap interface on the supports", "print:Zero-gap supports") {
                                    for b in &bodies {
                                        send.push((
                                            "print.region_interface",
                                            json!({"body": b, "target": "supports", "enabled": !all_zero}),
                                        ));
                                    }
                                }
                                ui.end_row();
                                for (kind, label, key) in [
                                    ("anti_warp", "Anti-warp raft", "print:Anti-warp raft"),
                                    ("velcro", "Velcro raft", "print:Velcro raft"),
                                ] {
                                    let on = bottom.rafts.iter().any(|(_, k, e)| k == kind && *e);
                                    ui.label(label);
                                    if switch(ui, on, !bodies.is_empty(), label, key) {
                                        for b in &bodies {
                                            let args = if on {
                                                // off: only the rafts of this kind
                                                if !bottom.rafts.iter().any(|(x, k, _)| x == b && k == kind) {
                                                    continue;
                                                }
                                                json!({"body": b, "enabled": false})
                                            } else {
                                                json!({"body": b, "type": kind, "enabled": true})
                                            };
                                            send.push(("print.raft", args));
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                        // the cavity switches (experimental): on or off for every body
                        egui::Grid::new("cavity switches")
                            .num_columns(2)
                            .spacing(egui::vec2(8.0, 2.0))
                            .show(ui, |ui| {
                                for (name, shown, key, kind) in CAVITY_SWITCHES.iter() {
                                    let on = bottom.cavities.iter().any(|(_, t, e)| t == kind && *e);
                                    ui.label(*shown);
                                    if switch(ui, on, !bodies.is_empty(), name, key) {
                                        for b in &bodies {
                                            let has = bottom.cavities.iter().any(|(x, t, _)| x == b && t == kind);
                                            if on {
                                                if has {
                                                    send.push(("print.cavity_set", json!({"body": b, "type": kind, "enabled": false})));
                                                }
                                            } else if has {
                                                send.push(("print.cavity_set", json!({"body": b, "type": kind, "enabled": true})));
                                            } else {
                                                send.push(("print.cavity_add", json!({"body": b, "type": kind})));
                                            }
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                        // a panel for each cavity kind that is on, and the cut view
                        let kinds: Vec<(&str, &str, &str)> = CAVITY_SWITCHES
                            .iter()
                            .map(|(n, shown, _, kind)| (*n, *shown, *kind))
                            .collect();
                        let any_on = bottom.cavities.iter().any(|(_, _, e)| *e);
                        let top = cavity_top;
                        if any_on {
                            crate::printcavity::panels(
                                ui,
                                &mut s.cavity,
                                cavity_state.as_ref(),
                                &bodies,
                                &kinds,
                                send,
                            );
                            if crate::printcavity::cuts_controls(ui, &mut s.cavity, any_on, top) {
                                cuts_ask = true;
                            }
                        }
                        ui.label(RichText::new("Cavity switches are experimental: cut only in the printed object, not printed yet; the slicer was checked (docs/PRINT-SUPPORT.md).").weak().small());
                    });
            // suggest
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Overhang (deg)");
                drag_value(
                    ui,
                    &mut s.angle,
                    "Overhang angle",
                    "print:Overhang angle",
                    1.0..=89.0,
                    1.0,
                );
                ui.label("Gap (mm)");
                drag_value(
                    ui,
                    &mut s.gap,
                    "Suggest gap",
                    "print:Suggest gap",
                    0.05..=2.0,
                    0.01,
                );
            });
            // (a drop-down cannot wrap inside a row: it has a row of its own)
            ui.horizontal(|ui| {
                let mut pillars = s.pillars;
                let combo = egui::ComboBox::from_id_salt("support kind preference")
                    .selected_text(if pillars {
                        "Pillars"
                    } else {
                        "Fins and thumbtacks"
                    })
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut pillars, false, "Fins and thumbtacks");
                        ui.selectable_value(&mut pillars, true, "Pillars");
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Support types")
                });
                crate::tips::on(combo.response, "print:Support types", "Support types", None);
                s.pillars = pillars;
            });
            ui.horizontal_wrapped(|ui| {
                let why = bodies.is_empty().then_some("Nothing is on the plate");
                if button(
                    ui,
                    why.is_none(),
                    "Suggest supports",
                    "Suggest supports",
                    "print:Suggest supports",
                    why,
                ) {
                    send.push((
                        "print.support_suggest",
                        json!({
                            "max_overhang_angle": s.angle,
                            "gap": s.gap,
                            "pillars": s.pillars,
                            "mouse_ears": s.mouse_ears,
                            "chamfer": s.mouse_ears && s.ear_chamfer,
                            "combs": s.combs,
                            "tunnels": s.tunnels,
                            "sprue_ears": s.sprue_ears,
                            "tree": s.tree,
                        }),
                    ));
                }
                let why = supports.is_empty().then_some("There are no supports");
                if button(
                    ui,
                    why.is_none(),
                    "Remove all",
                    "Remove all supports",
                    "print:Remove all supports",
                    why,
                ) {
                    send.push(("print.support_remove", json!({"all": true})));
                }
            });
            // the toolbar: place with a click in the 3D view
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Place:");
                for (word, label) in KINDS {
                    let on = s.tool.as_deref() == Some(word);
                    // a click chooses the kind for clicks on the model; pressed and dragged it
                    // goes onto the model and is placed where it is let go
                    let b = ui
                        .add(egui::Button::selectable(on, label))
                        .interact(egui::Sense::click_and_drag());
                    b.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, on, label)
                    });
                    if b.drag_started() {
                        events.push(Toolbar::Start(word));
                    }
                    if b.dragged()
                        && let Some(p) = b.interact_pointer_pos()
                    {
                        events.push(Toolbar::Move(p));
                    }
                    if b.drag_stopped() {
                        let p = b.ctx.input(|i| i.pointer.latest_pos());
                        events.push(Toolbar::Release(p));
                    }
                    if crate::tips::on(b, &format!("print:{label}"), label, None).clicked() {
                        s.tool = if on { None } else { Some(word.to_owned()) };
                        s.drag = None;
                    }
                }
            });
            if let Some(t) = s.tool.clone() {
                if matches!(t.as_str(), "shark_fin" | "comb" | "tunnel") {
                    ui.horizontal(|ui| {
                        ui.label("Fin direction (deg)");
                        drag_value(
                            ui,
                            &mut s.fin_angle,
                            "Fin angle",
                            "print:Fin angle",
                            -360.0..=360.0,
                            1.0,
                        );
                    });
                }
                let how = match t.as_str() {
                    "mouse_ear" => {
                        "Click near a corner where the body stands on the plate: the ear snaps to the nearest corner."
                    }
                    "sprue_ear" => {
                        "Click near a sharp tip where the body stands on the plate: the disc goes outside it, joined by a thin channel."
                    }
                    "comb" => {
                        "Click under a dome or an arch: the comb's top follows it, split into lamellae."
                    }
                    "tunnel" => {
                        "Click under a bridge or in a tunnel: the block fills it, 0.3 mm from the walls."
                    }
                    "tree" => {
                        "Click under an overhang: branches go to it and the overhang round it, merging on one trunk."
                    }
                    "brim" => "Click on a body: the brim goes round all of it.",
                    _ => {
                        "Click on the model where it needs support (an overhang): the support snaps under it, the gap below the face."
                    }
                };
                ui.label(
                    RichText::new(format!("{how} Or drag a kind onto the model. Esc stops."))
                        .small(),
                );
            } else if !supports.is_empty() {
                ui.label(
                        RichText::new("Click a support in the 3D view to select it, drag it to move it (a ghost shows where), turn or resize it with its handles, Delete removes it. Drag a kind above onto the model to place it.")
                            .weak()
                            .small(),
                    );
            }
            // what is said about them
            let red = Color32::from_rgb(220, 80, 70);
            for w in &s.warnings {
                ui.label(RichText::new(w).color(red).small());
            }
            if let Some(e) = &s.error {
                ui.label(RichText::new(e).color(red));
            }
            if !supports.is_empty() {
                let l = ui.label(RichText::new(SEPARATE_BODIES).small());
                l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, SEPARATE_BODIES));
            }
            for n in &s.notes {
                ui.label(RichText::new(n).weak().small());
            }

            // the selected one
            if let Some(id) = s.selected
                && let Some(x) = supports
                    .iter()
                    .find(|x| x["id"].as_u64() == Some(u64::from(id)))
            {
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "Support {id}: {} under {}",
                        kind_label(x["type"].as_str().unwrap_or("")),
                        x["body"].as_str().unwrap_or("")
                    ))
                    .strong(),
                );
                if let Some(d) = x["detail"].as_str() {
                    ui.label(RichText::new(d).weak().small());
                }
                let mut fields: Vec<(String, f64, f64, std::ops::RangeInclusive<f64>)> = vec![(
                    "gap".into(),
                    x["gap"].as_f64().unwrap_or(0.2),
                    0.01,
                    0.0..=2.0,
                )];
                for (k, v) in x["sizes"].as_object().into_iter().flatten() {
                    let speed = 0.05;
                    let top = if k == "count" { 50.0 } else { 500.0 };
                    fields.push((k.clone(), v.as_f64().unwrap_or(0.0), speed, 0.0..=top));
                }
                egui::Grid::new(("support sizes", id))
                    .num_columns(4)
                    .show(ui, |ui| {
                        for (n, (k, now, speed, range)) in fields.into_iter().enumerate() {
                            ui.label(k.replace('_', " "));
                            let mut v = *s.edits.get(&(id, k.clone())).unwrap_or(&now);
                            let name = format!("Support {id} {}", k.replace('_', " "));
                            let key = if k == "gap" {
                                "print:Support gap"
                            } else {
                                "print:Support size"
                            };
                            let r = drag_value(ui, &mut v, &name, key, range, speed);
                            if k == "count" {
                                v = v.round().max(1.0);
                            }
                            if r.changed() {
                                s.edits.insert((id, k.clone()), v);
                            }
                            let done = r.drag_stopped()
                                || r.lost_focus()
                                || (r.changed() && !r.dragged() && !r.has_focus());
                            if done && (v - now).abs() > 1e-9 {
                                let val = if k == "count" {
                                    json!(v as u64)
                                } else {
                                    json!(v)
                                };
                                let mut args = json!({"id": id});
                                args[k.as_str()] = val;
                                send.push(("print.support_set", args));
                            }
                            if n % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                if let Some(now) = x["removal"].as_str() {
                    ui.horizontal(|ui| {
                        ui.label("Removal");
                        let mut pick = now.to_owned();
                        let label =
                            |w: &str| REMOVALS.iter().find(|r| r.0 == w).map_or("Plain", |r| r.1);
                        let combo = egui::ComboBox::from_id_salt(("support removal", id))
                            .selected_text(label(now))
                            .width(110.0)
                            .show_ui(ui, |ui| {
                                for (w, l) in REMOVALS {
                                    ui.selectable_value(&mut pick, w.to_owned(), l);
                                }
                            });
                        combo.response.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::ComboBox,
                                true,
                                format!("Removal of support {id}"),
                            )
                        });
                        crate::tips::on(combo.response, "print:Support removal", "Removal", None);
                        if pick != now {
                            send.push(("print.support_set", json!({"id": id, "removal": pick})));
                        }
                    });
                }
                if let Some(now) = x["chamfer"].as_bool() {
                    let mut on = now;
                    let c = ui.checkbox(&mut on, "Chamfer");
                    c.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            on,
                            format!("Chamfer of support {id}"),
                        )
                    });
                    if crate::tips::on(c, "print:Ear chamfer", "Chamfer", None).changed() {
                        send.push(("print.support_set", json!({"id": id, "chamfer": on})));
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Slot");
                    let now = x["slot"].as_u64().map_or(0, |v| v as u32);
                    let mut pick = now;
                    let text = |k: u32| {
                        if k == 0 {
                            "The body's".to_owned()
                        } else {
                            format!("Slot {k}")
                        }
                    };
                    let combo = egui::ComboBox::from_id_salt(("support slot", id))
                        .selected_text(text(now))
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for k in 0..=crate::printui::SLOTS {
                                ui.selectable_value(&mut pick, k, text(k));
                            }
                        });
                    combo.response.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::ComboBox,
                            true,
                            format!("Slot of support {id}"),
                        )
                    });
                    crate::tips::on(combo.response, "print:Support slot", "Slot", None);
                    if pick != now {
                        send.push(("print.support_set", json!({"id": id, "slot": pick})));
                    }
                });
                for n in x["notes"].as_array().into_iter().flatten() {
                    ui.label(RichText::new(n.as_str().unwrap_or("")).weak().small());
                }
            }
            ui.add_space(4.0);
        }
        for e in events {
            match e {
                Toolbar::Start(word) => {
                    self.print.support.place = Some(PlaceDrag {
                        kind: word.to_owned(),
                        snap: None,
                    });
                    self.print.support.drag = None;
                    self.print.support.handle = None;
                }
                Toolbar::Move(p) => self.print_support_place_move(ctx, p),
                Toolbar::Release(p) => self.print_support_place_release(ctx, p),
            }
        }
        self.print_cuts_apply(cuts_ask);
    }
}

/// What the toolbar's buttons saw of the pointer in one frame.
enum Toolbar {
    /// A kind was pressed and dragged away from its button.
    Start(&'static str),
    /// The pointer, while it is dragged.
    Move(Pos2),
    /// Let go (where, if known).
    Release(Option<Pos2>),
}
